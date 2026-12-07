use std::sync::Arc;

use chrono::{DateTime, Utc};
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Bool, Integer, Nullable, Text};
use serde::Serialize;
use wealthfolio_core::errors::{Error, Result, ValidationError};
use wealthfolio_core::stock_market::{price_move, StockMarketSettings};
use wealthfolio_market_data::provider::moex::MoexPriceReference;

use crate::activities::effective_type_sql;
use crate::db::{get_connection, DbPool, WriteHandle};
use crate::errors::StorageError;

pub struct StockMarketRepository {
    pool: Arc<DbPool>,
    writer: WriteHandle,
}

#[derive(QueryableByName)]
pub struct RefreshClock {
    #[diesel(sql_type = Integer)]
    interval_hours: i32,
    #[diesel(sql_type = Integer)]
    threshold_bp: i32,
    #[diesel(sql_type = Nullable<BigInt>)]
    last_attempt: Option<i64>,
    #[diesel(sql_type = Nullable<BigInt>)]
    last_success: Option<i64>,
    #[diesel(sql_type = Integer)]
    consecutive_failures: i32,
    #[diesel(sql_type = Nullable<BigInt>)]
    pub moex_retry_after: Option<i64>,
    #[diesel(sql_type = Bool)]
    last_failed: bool,
}

impl RefreshClock {
    fn settings(&self) -> StockMarketSettings {
        StockMarketSettings {
            interval_hours: self.interval_hours,
            threshold_bp: self.threshold_bp,
        }
    }

    pub fn next_attempt(&self) -> Option<i64> {
        self.settings()
            .next_attempt(self.last_attempt, self.consecutive_failures)
            .max(self.moex_retry_after)
    }
}

#[derive(QueryableByName, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketEvent {
    #[diesel(sql_type = BigInt)]
    pub id: i64,
    #[diesel(sql_type = BigInt)]
    pub occurred_at: i64,
    #[diesel(sql_type = Text)]
    pub kind: String,
    #[diesel(sql_type = Nullable<Text>)]
    pub ticker: Option<String>,
    #[diesel(sql_type = Nullable<Integer>)]
    pub change_bp: Option<i32>,
    #[diesel(sql_type = Text)]
    pub notification_status: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockMarketStatus {
    settings: StockMarketSettings,
    last_attempt: Option<i64>,
    last_success: Option<i64>,
    next_attempt: Option<i64>,
    last_failed: bool,
    events: Vec<MarketEvent>,
}

impl StockMarketRepository {
    pub fn new(pool: Arc<DbPool>, writer: WriteHandle) -> Self {
        Self { pool, writer }
    }

    pub fn clock(&self) -> Result<RefreshClock> {
        let mut conn = get_connection(&self.pool)?;
        load_clock(&mut conn)
    }

    pub fn status(&self) -> Result<StockMarketStatus> {
        let mut conn = get_connection(&self.pool)?;
        let clock = load_clock(&mut conn)?;
        let events = diesel::sql_query(
            "SELECT id, occurred_at, kind, ticker, change_bp, notification_status
             FROM stock_market_events ORDER BY id DESC LIMIT 30",
        )
        .load(&mut conn)
        .map_err(StorageError::from)?;
        Ok(StockMarketStatus {
            settings: clock.settings(),
            last_attempt: clock.last_attempt,
            last_success: clock.last_success,
            next_attempt: clock.next_attempt(),
            last_failed: clock.last_failed,
            events,
        })
    }

    pub async fn save_settings(&self, settings: StockMarketSettings) -> Result<()> {
        if !settings.is_valid() {
            return Err(Error::Validation(ValidationError::InvalidInput(
                "Invalid stock quote settings".into(),
            )));
        }
        self.writer.exec(move |conn| {
            diesel::sql_query("UPDATE stock_market_monitor SET interval_hours = ?, threshold_bp = ? WHERE id = 1")
                .bind::<Integer, _>(settings.interval_hours)
                .bind::<Integer, _>(settings.threshold_bp)
                .execute(conn)
                .map_err(StorageError::from)?;
            Ok(())
        }).await
    }

    pub async fn record_cycle(
        &self,
        now: DateTime<Utc>,
        scheduled: bool,
        failed: bool,
        moex_retry_after: Option<i64>,
        references: Vec<(String, MoexPriceReference)>,
    ) -> Result<()> {
        self.writer
            .exec_tx(move |tx| {
                let conn = tx.conn();
                let clock = load_clock(conn)?;
                let failures = if !failed {
                    0
                } else if scheduled {
                    clock.consecutive_failures.saturating_add(1)
                } else {
                    clock.consecutive_failures
                };
                let retry_after = clock
                    .moex_retry_after
                    .max(moex_retry_after)
                    .filter(|deadline| *deadline > now.timestamp());
                diesel::sql_query(
                    "UPDATE stock_market_monitor
                 SET last_attempt = ?, last_success = COALESCE(?, last_success),
                     consecutive_failures = ?, last_failed = ?, moex_retry_after = ?
                 WHERE id = 1",
                )
                .bind::<BigInt, _>(now.timestamp())
                .bind::<Nullable<BigInt>, _>((!failed).then(|| now.timestamp()))
                .bind::<Integer, _>(failures)
                .bind::<Bool, _>(failed)
                .bind::<Nullable<BigInt>, _>(retry_after)
                .execute(conn)
                .map_err(StorageError::from)?;
                if scheduled && failures == 2 {
                    diesel::sql_query(
                        "INSERT INTO stock_market_events (event_key, occurred_at, kind)
                     VALUES (?, ?, 'refresh_failed') ON CONFLICT(event_key) DO NOTHING",
                    )
                    .bind::<Text, _>(format!("refresh:{}", now.timestamp()))
                    .bind::<BigInt, _>(now.timestamp())
                    .execute(conn)
                    .map_err(StorageError::from)?;
                }
                for (asset_id, reference) in references {
                    let Some(change) = price_move(&reference, now, clock.threshold_bp) else {
                        continue;
                    };
                    save_price_event(conn, &asset_id, reference, now, change)?;
                }
                Ok(())
            })
            .await
    }

    pub fn pending_event(&self) -> Result<Option<MarketEvent>> {
        let mut conn = get_connection(&self.pool)?;
        Ok(diesel::sql_query(
            "SELECT id, occurred_at, kind, ticker, change_bp, notification_status
             FROM stock_market_events WHERE notification_status = 'pending' ORDER BY id LIMIT 1",
        )
        .get_result(&mut conn)
        .optional()
        .map_err(StorageError::from)?)
    }

    pub async fn record_notification(&self, id: i64, submitted: bool) -> Result<()> {
        self.writer
            .exec(move |conn| {
                diesel::sql_query(
                    "UPDATE stock_market_events SET notification_status = ? WHERE id = ?",
                )
                .bind::<Text, _>(if submitted { "submitted" } else { "failed" })
                .bind::<BigInt, _>(id)
                .execute(conn)
                .map_err(StorageError::from)?;
                Ok(())
            })
            .await
    }
}

fn load_clock(conn: &mut SqliteConnection) -> Result<RefreshClock> {
    Ok(diesel::sql_query(
        "SELECT interval_hours, threshold_bp, last_attempt, last_success, consecutive_failures, last_failed, moex_retry_after
         FROM stock_market_monitor WHERE id = 1",
    ).get_result(conn).map_err(StorageError::from)?)
}

fn save_price_event(
    conn: &mut SqliteConnection,
    asset_id: &str,
    reference: MoexPriceReference,
    time: DateTime<Utc>,
    change: i32,
) -> Result<()> {
    let kind = if change > 0 { "price_up" } else { "price_down" };
    let effective_type = effective_type_sql("activities");
    // At a known split the prior close and latest price may use different units.
    diesel::sql_query(format!(
        "INSERT INTO stock_market_events
         (event_key, occurred_at, kind, ticker, change_bp, quote_board, quote_source, quote_time, received_at)
         SELECT ?, ?, ?, COALESCE(instrument_symbol, display_code), ?, ?, ?, ?, ?
         FROM assets
         WHERE id = ? AND quote_mode = 'MARKET' AND instrument_exchange_mic = 'MISX'
         AND NOT EXISTS (
             SELECT 1 FROM activities
             WHERE activities.asset_id = assets.id AND {effective_type} = 'SPLIT'
             AND activities.status = 'POSTED'
             AND date(activity_date, '+3 hours') > ?
             AND date(activity_date, '+3 hours') <= ?
         ) ON CONFLICT(event_key) DO NOTHING",
    ))
    .bind::<Text, _>(format!("price:{asset_id}:{}:{kind}", reference.trade_date))
    .bind::<BigInt, _>(time.timestamp())
    .bind::<Text, _>(kind)
    .bind::<Integer, _>(change)
    .bind::<Text, _>(reference.board)
    .bind::<Text, _>(reference.source)
    .bind::<BigInt, _>(reference.exchange_time.timestamp())
    .bind::<BigInt, _>(reference.received_at.timestamp())
    .bind::<Text, _>(asset_id)
    .bind::<Text, _>(reference.prev_date.to_string())
    .bind::<Text, _>(reference.trade_date.to_string())
    .execute(conn)
    .map_err(StorageError::from)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{create_pool, run_migrations, write_actor::spawn_writer, TestDir};
    use chrono::{TimeDelta, TimeZone};

    fn setup() -> (StockMarketRepository, TestDir) {
        std::env::set_var("CONNECT_API_URL", "http://test.local");
        let dir = TestDir::new();
        let path = dir.path().join("test.db").to_string_lossy().to_string();
        run_migrations(&path).unwrap();
        let pool = create_pool(&path).unwrap();
        let writer = spawn_writer((*pool).clone()).unwrap();
        (StockMarketRepository::new(pool, writer), dir)
    }

    #[tokio::test]
    async fn applies_settings_and_persists_one_warning_per_failure_episode() {
        let (repo, _dir) = setup();
        let now = Utc.with_ymd_and_hms(2026, 12, 7, 11, 0, 0).unwrap();
        assert_eq!(repo.status().unwrap().settings.threshold_bp, 1000);
        assert!(repo
            .save_settings(StockMarketSettings {
                interval_hours: 2,
                threshold_bp: 500
            })
            .await
            .is_err());
        repo.save_settings(StockMarketSettings {
            interval_hours: 3,
            threshold_bp: 800,
        })
        .await
        .unwrap();
        for (index, scheduled) in [true, false, true, true].into_iter().enumerate() {
            repo.record_cycle(
                now + TimeDelta::minutes(index as i64),
                scheduled,
                true,
                None,
                vec![],
            )
            .await
            .unwrap();
        }
        let status = repo.status().unwrap();
        assert!(status.last_failed);
        assert_eq!(status.events.len(), 1);
        assert_eq!(status.events[0].kind, "refresh_failed");
        let pending = repo.pending_event().unwrap().unwrap();
        repo.record_notification(pending.id, true).await.unwrap();
        assert!(repo.pending_event().unwrap().is_none());
        let recovered = now + TimeDelta::minutes(20);
        repo.record_cycle(recovered, true, false, None, vec![])
            .await
            .unwrap();
        let status = repo.status().unwrap();
        assert_eq!(status.next_attempt, Some(recovered.timestamp() + 3 * 3600));
        assert!(!status.last_failed);
        assert_eq!(status.last_success, Some(recovered.timestamp()));
        for i in [30, 40] {
            repo.record_cycle(now + TimeDelta::minutes(i), true, true, None, vec![])
                .await
                .unwrap();
        }
        assert_eq!(repo.status().unwrap().events.len(), 2);
    }

    #[tokio::test]
    async fn stored_retry_after_can_delay_the_next_scheduled_check() {
        let (repo, _dir) = setup();
        let now = Utc.with_ymd_and_hms(2026, 12, 7, 11, 0, 0).unwrap();
        let deadline = now.timestamp() + 1800;
        repo.record_cycle(now, true, true, Some(deadline), vec![])
            .await
            .unwrap();
        assert_eq!(repo.clock().unwrap().next_attempt(), Some(deadline));
        repo.record_cycle(now + TimeDelta::minutes(31), true, false, None, vec![])
            .await
            .unwrap();
        assert_eq!(repo.clock().unwrap().moex_retry_after, None);
    }

    #[tokio::test]
    async fn deduplicates_price_moves_by_date_and_direction() {
        let (repo, _dir) = setup();
        {
            let mut conn = get_connection(&repo.pool).unwrap();
            diesel::sql_query(
                "INSERT INTO assets (id, kind, quote_mode, quote_ccy, instrument_type,
                                      instrument_symbol, instrument_exchange_mic)
                 VALUES ('gazp', 'INVESTMENT', 'MARKET', 'RUB', 'EQUITY', 'GAZP', 'MISX')",
            )
            .execute(&mut conn)
            .unwrap();
        }
        let now = Utc.with_ymd_and_hms(2026, 12, 7, 11, 0, 0).unwrap();
        let reference = |price| {
            (
                "gazp".into(),
                MoexPriceReference {
                    board: "TQBR".into(),
                    prev_close: 100.into(),
                    prev_date: now.date_naive().pred_opt().unwrap(),
                    trade_date: now.date_naive(),
                    exchange_time: now,
                    received_at: now,
                    price,
                    source: "LAST",
                },
            )
        };
        for price in [110, 125, 90, 85] {
            repo.record_cycle(now, true, false, None, vec![reference(price.into())])
                .await
                .unwrap();
        }
        let status = repo.status().unwrap();
        assert_eq!(status.events.len(), 2);
        assert_eq!(status.events[0].change_bp, Some(-1000));
        assert_eq!(status.events[1].change_bp, Some(1000));
    }
}
