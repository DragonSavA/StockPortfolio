use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, SecondsFormat, TimeDelta, Utc};
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Bool, Integer, Nullable, Text};
use rust_decimal::{prelude::ToPrimitive, Decimal};
use wealthfolio_core::assets::{AssetKind, InstrumentType};
use wealthfolio_core::errors::{DatabaseError, Error, Result, ValidationError};
use wealthfolio_core::fx::{denormalization_multiplier, normalize_currency_code, ExchangeRate};
use wealthfolio_core::purchase_limits::{
    evaluate_purchase_limits, purchase_cost, PurchaseAlert, PurchaseLimit, PurchaseLimitStatus,
};

use wealthfolio_market_data::provider::cbr::RUB_CURRENCY_CODES;

use crate::activities::{effective_type_sql, parse_db_datetime};
use crate::db::{get_connection, DbAccess, DbPool, WriteHandle};
use crate::errors::StorageError;

pub struct PurchaseLimitRepository {
    pool: Arc<DbPool>,
    writer: WriteHandle,
}

impl PurchaseLimitRepository {
    pub fn new(pool: Arc<DbPool>, writer: WriteHandle) -> Self {
        Self { pool, writer }
    }

    pub async fn status(&self) -> Result<PurchaseLimitStatus> {
        let (mut status, _) = self.poll(false).await?;
        let mut conn = get_connection(&self.pool)?;
        let today = Utc::now().date_naive();
        status.rubles_per_currency = conn.transaction::<_, StorageError, _>(|conn| {
            RUB_CURRENCY_CODES
                .into_iter()
                .map(|code| {
                    let rate = rub_rate_as_of(conn, code, today)?.map(|rate| rate.to_string());
                    Ok((code.to_string(), rate))
                })
                .collect()
        })?;
        Ok(status)
    }

    pub async fn poll(
        &self,
        include_notification: bool,
    ) -> Result<(PurchaseLimitStatus, Option<PurchaseAlert>)> {
        let (due, status, notification) = read_status(&self.pool, include_notification)?;
        if !due {
            return Ok((status, notification));
        }

        self.writer
            .exec(move |conn| {
                evaluate_if_due(conn, Utc::now())?;
                Ok((
                    load_status(conn)?,
                    pending_notification(conn, include_notification)?,
                ))
            })
            .await
    }

    pub async fn lower_limit(&self, hours: i32, limit_minor: i32, currency: String) -> Result<()> {
        self.writer
            .exec(move |conn| {
                let now = Utc::now();
                let rate = rub_rate_as_of(conn, &currency, now.date_naive())?
                    .ok_or_else(|| invalid_limit("Exchange rate unavailable"))?;
                // This converts hundredths of the selected currency to kopecks.
                // Round down so currency conversion never rounds the ceiling up.
                let rub_minor = Decimal::from(limit_minor)
                    .checked_mul(rate)
                    .and_then(|amount| amount.floor().to_i32())
                    .ok_or_else(|| invalid_limit("Invalid purchase limit amount"))?;
                lower_limit(conn, hours, rub_minor, now)
            })
            .await
    }

    pub async fn acknowledge(&self, id: String) -> Result<()> {
        self.writer
            .exec(move |conn| {
                diesel::sql_query(
                    "UPDATE stock_purchase_alerts SET acknowledged_at = ? \
                     WHERE id = ? AND acknowledged_at IS NULL",
                )
                .bind::<Text, _>(timestamp(Utc::now()))
                .bind::<Text, _>(id)
                .execute(conn)
                .map_err(StorageError::from)?;
                Ok(())
            })
            .await
    }

    pub async fn record_notification(&self, id: String, submitted: bool) -> Result<()> {
        self.writer
            .exec(move |conn| {
                let status = if submitted { "submitted" } else { "failed" };
                diesel::sql_query(
                    "UPDATE stock_purchase_alerts SET notification_status = ? \
                     WHERE id = ? AND notification_status = 'pending'",
                )
                .bind::<Text, _>(status)
                .bind::<Text, _>(id)
                .execute(conn)
                .map_err(StorageError::from)?;
                Ok(())
            })
            .await
    }
}

fn read_status(
    pool: &DbPool,
    include_notification: bool,
) -> Result<(bool, PurchaseLimitStatus, Option<PurchaseAlert>)> {
    let mut conn = get_connection(pool)?;
    conn.transaction::<_, StorageError, _>(|conn| {
        Ok((
            monitor(conn)?.is_due(&timestamp(Utc::now())),
            load_status(conn)?,
            pending_notification(conn, include_notification)?,
        ))
    })
    .map_err(Into::into)
}

#[derive(QueryableByName)]
struct MonitorRow {
    #[diesel(sql_type = BigInt)]
    source_revision: i64,
    #[diesel(sql_type = BigInt)]
    evaluated_revision: i64,
    #[diesel(sql_type = Nullable<Text>)]
    last_checked_at: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    next_check_at: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    initial_entry_started_at: Option<String>,
}

impl MonitorRow {
    fn is_due(&self, now: &str) -> bool {
        self.source_revision != self.evaluated_revision
            || self
                .last_checked_at
                .as_deref()
                .is_none_or(|last| now < last)
            || self
                .next_check_at
                .as_deref()
                .is_some_and(|next| now >= next)
    }
}

fn monitor(conn: &mut SqliteConnection) -> Result<MonitorRow> {
    Ok(diesel::sql_query(
        "SELECT source_revision, evaluated_revision, last_checked_at, next_check_at, initial_entry_started_at \
         FROM stock_purchase_limit_monitor WHERE singleton = 1",
    )
    .get_result(conn)
    .map_err(StorageError::from)?)
}

#[derive(QueryableByName)]
struct LimitRow {
    #[diesel(sql_type = Integer)]
    hours: i32,
    #[diesel(sql_type = Integer)]
    limit_minor: i32,
    #[diesel(sql_type = Text)]
    spent: String,
    #[diesel(sql_type = Bool)]
    exceeded: bool,
}

fn load_limits(conn: &mut SqliteConnection) -> Result<Vec<PurchaseLimit>> {
    diesel::sql_query(
        "SELECT hours, limit_minor, spent, exceeded FROM stock_purchase_limits ORDER BY hours",
    )
    .load::<LimitRow>(conn)
    .map_err(StorageError::from)?
    .into_iter()
    .map(|row| {
        Ok(PurchaseLimit {
            hours: row.hours,
            limit_minor: row.limit_minor,
            spent: Decimal::from_str(&row.spent)
                .map_err(|_| database_error("Invalid stored purchase total"))?,
            exceeded: row.exceeded,
        })
    })
    .collect()
}

#[derive(QueryableByName)]
struct PurchaseRow {
    #[diesel(sql_type = Text)]
    currency: String,
    #[diesel(sql_type = Text)]
    activity_date: String,
    #[diesel(sql_type = Text)]
    created_at: String,
    #[diesel(sql_type = Nullable<Text>)]
    quantity: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    unit_price: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    amount: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    fee: Option<String>,
    #[diesel(sql_type = Text)]
    kind: String,
    #[diesel(sql_type = Nullable<Text>)]
    instrument_type: Option<String>,
}

impl PurchaseRow {
    fn execution(&self, initial_entry_ends: DateTime<Utc>) -> Option<(DateTime<Utc>, Decimal)> {
        if parse_db_datetime(&self.created_at)? < initial_entry_ends {
            return None;
        }
        let kind = AssetKind::from_db_str(&self.kind)?;
        let instrument_type = self
            .instrument_type
            .as_deref()
            .and_then(InstrumentType::from_db_str);
        if !kind.is_equity_like(instrument_type.as_ref()) {
            return None;
        }
        let decimal = |text: Option<&str>| {
            let text = text?;
            Decimal::from_str(text)
                .or_else(|_| Decimal::from_scientific(text))
                .ok()
        };
        let cost = purchase_cost(
            decimal(self.quantity.as_deref()),
            decimal(self.unit_price.as_deref()),
            decimal(self.amount.as_deref()),
            decimal(self.fee.as_deref()),
        )?;
        Some((parse_db_datetime(&self.activity_date)?, cost))
    }
}

fn purchases(conn: &mut SqliteConnection, now: DateTime<Utc>) -> Result<Vec<PurchaseRow>> {
    // Keep an extra calendar day for old rows with a non-UTC offset. The core
    // calculation applies exact UTC boundaries to the execution timestamps.
    let earliest = (now - TimeDelta::days(31)).format("%Y-%m-%d").to_string();
    let effective_type = effective_type_sql("a");
    Ok(diesel::sql_query(format!(
        "SELECT a.currency, a.activity_date, a.created_at, a.quantity, a.unit_price, a.amount, a.fee, s.kind, s.instrument_type \
         FROM activities a JOIN assets s ON s.id = a.asset_id \
         WHERE a.status = 'POSTED' AND a.activity_date >= ? \
           AND {effective_type} = 'BUY' AND COALESCE(a.source_system, '') <> 'CSV' COLLATE NOCASE \
           AND NOT EXISTS (SELECT 1 FROM import_runs r WHERE r.id = a.import_run_id \
                           AND r.source_system = 'csv' COLLATE NOCASE)"
    ))
    .bind::<Text, _>(earliest)
    .load(conn)
    .map_err(StorageError::from)?)
}

#[derive(QueryableByName)]
struct FxQuote {
    #[diesel(sql_type = Text)]
    close: String,
    #[diesel(sql_type = Bool)]
    inverted: bool,
}

fn rub_rate_as_of(
    conn: &mut SqliteConnection,
    currency: &str,
    date: NaiveDate,
) -> Result<Option<Decimal>> {
    let code = normalize_currency_code(currency);
    if code == "RUB" {
        return Ok(Some(Decimal::ONE));
    }
    let quote = diesel::sql_query(
        "SELECT q.close, a.quote_ccy <> 'RUB' AS inverted \
         FROM quotes q JOIN assets a ON a.id = q.asset_id \
         WHERE a.instrument_key IN (?, ?) AND a.kind = 'FX' AND q.day <= ? \
           AND CAST(q.close AS REAL) > 0 \
         ORDER BY q.day DESC, CASE q.source WHEN 'MANUAL' THEN 0 WHEN 'BROKER' THEN 2 ELSE 1 END, \
                  q.timestamp DESC, inverted, q.id LIMIT 1",
    )
    .bind::<Text, _>(ExchangeRate::make_instrument_key(code, "RUB"))
    .bind::<Text, _>(ExchangeRate::make_instrument_key("RUB", code))
    .bind::<Text, _>(date.to_string())
    .get_result::<FxQuote>(conn)
    .optional()
    .map_err(StorageError::from)?;
    Ok(quote.and_then(|quote| {
        let close = Decimal::from_str(&quote.close).ok()?;
        let rate = if quote.inverted {
            Decimal::ONE.checked_div(close)?
        } else {
            close
        };
        rate.checked_div(denormalization_multiplier(currency))
            .filter(|rate| *rate > Decimal::ZERO)
    }))
}

pub(crate) fn evaluate_if_due(conn: &mut SqliteConnection, now: DateTime<Utc>) -> Result<()> {
    let now_text = timestamp(now);
    let monitor = monitor(conn)?;
    if !monitor.is_due(&now_text) {
        return Ok(());
    }

    let mut limits = load_limits(conn)?;
    let initial_entry_ends = monitor
        .initial_entry_started_at
        .as_deref()
        .and_then(parse_db_datetime)
        .and_then(|started| started.checked_add_signed(TimeDelta::hours(24)));
    let mut executions = Vec::new();
    let mut missing = BTreeSet::new();
    let mut rates = BTreeMap::new();
    if let Some(initial_entry_ends) = initial_entry_ends {
        for row in purchases(conn, now)? {
            let Some((date, cost)) = row.execution(initial_entry_ends) else {
                continue;
            };
            let rate = match rates.entry((row.currency.clone(), date.date_naive())) {
                std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let rate = rub_rate_as_of(conn, &row.currency, date.date_naive())?;
                    *entry.insert(rate)
                }
            };
            match rate {
                Some(rate) => {
                    executions.push((date, cost.checked_mul(rate).unwrap_or(Decimal::MAX)))
                }
                None => {
                    if date <= now && date > now - TimeDelta::hours(720) {
                        missing.insert(row.currency);
                    }
                    // Still schedule the window boundary so missing-rate notices expire.
                    executions.push((date, Decimal::ZERO));
                }
            }
        }
    }
    let (next, crossed) = evaluate_purchase_limits(&mut limits, executions, now);

    for limit in &limits {
        diesel::sql_query(
            "UPDATE stock_purchase_limits SET spent = ?, exceeded = ? WHERE hours = ?",
        )
        .bind::<Text, _>(limit.spent.to_string())
        .bind::<Bool, _>(limit.exceeded)
        .bind::<Integer, _>(limit.hours)
        .execute(conn)
        .map_err(StorageError::from)?;
    }
    if crossed {
        limits.retain(|limit| limit.exceeded);
        let windows = serde_json::to_string(&limits)
            .map_err(|_| database_error("Could not save the purchase limit warning"))?;
        diesel::sql_query(
            "INSERT INTO stock_purchase_alerts (id, occurred_at, windows) VALUES (?, ?, ?)",
        )
        .bind::<Text, _>(uuid::Uuid::new_v4().simple().to_string())
        .bind::<Text, _>(&now_text)
        .bind::<Text, _>(windows)
        .execute(conn)
        .map_err(StorageError::from)?;
    }
    diesel::sql_query(
        "UPDATE stock_purchase_limit_monitor \
         SET evaluated_revision = source_revision, last_checked_at = ?, next_check_at = ?, \
             missing_currencies = ? WHERE singleton = 1",
    )
    .bind::<Text, _>(now_text)
    .bind::<Nullable<Text>, _>(next.map(timestamp))
    .bind::<Text, _>(
        serde_json::to_string(&missing)
            .map_err(|_| database_error("Could not save missing purchase exchange rates"))?,
    )
    .execute(conn)
    .map_err(StorageError::from)?;
    Ok(())
}

#[derive(QueryableByName)]
struct AlertRow {
    #[diesel(sql_type = Text)]
    id: String,
    #[diesel(sql_type = Text)]
    occurred_at: String,
    #[diesel(sql_type = Text)]
    windows: String,
}

fn read_alert(conn: &mut SqliteConnection, query: &str) -> Result<Option<PurchaseAlert>> {
    diesel::sql_query(query)
        .get_result::<AlertRow>(conn)
        .optional()
        .map_err(StorageError::from)?
        .map(|row| {
            Ok(PurchaseAlert {
                id: row.id,
                occurred_at: parse_db_datetime(&row.occurred_at)
                    .ok_or_else(|| database_error("Invalid purchase warning timestamp"))?,
                windows: serde_json::from_str(&row.windows)
                    .map_err(|_| database_error("Could not read the purchase limit warning"))?,
            })
        })
        .transpose()
}

#[derive(QueryableByName)]
struct MissingCurrencies {
    #[diesel(sql_type = Text)]
    missing_currencies: String,
}

fn load_status(conn: &mut SqliteConnection) -> Result<PurchaseLimitStatus> {
    let row = diesel::sql_query(
        "SELECT missing_currencies FROM stock_purchase_limit_monitor WHERE singleton = 1",
    )
    .get_result::<MissingCurrencies>(conn)
    .map_err(StorageError::from)?;
    Ok(PurchaseLimitStatus {
        missing_currencies: serde_json::from_str(&row.missing_currencies)
            .map_err(|_| database_error("Invalid missing purchase exchange rates"))?,
        rubles_per_currency: BTreeMap::new(),
        limits: load_limits(conn)?,
        unread_alert: read_alert(
            conn,
            "SELECT id, occurred_at, windows FROM stock_purchase_alerts \
             WHERE superseded = 0 AND acknowledged_at IS NULL ORDER BY occurred_at, id LIMIT 1",
        )?,
    })
}

fn pending_notification(
    conn: &mut SqliteConnection,
    include: bool,
) -> Result<Option<PurchaseAlert>> {
    if !include {
        return Ok(None);
    }
    read_alert(
        conn,
        "SELECT id, occurred_at, windows FROM stock_purchase_alerts \
         WHERE superseded = 0 AND notification_status = 'pending' ORDER BY occurred_at, id LIMIT 1",
    )
}

fn invalid_limit(message: &str) -> Error {
    Error::Validation(ValidationError::InvalidInput(message.to_string()))
}

fn lower_limit(
    conn: &mut SqliteConnection,
    hours: i32,
    limit_minor: i32,
    now: DateTime<Utc>,
) -> Result<()> {
    let current = load_limits(conn)?
        .into_iter()
        .find(|row| row.hours == hours);
    let Some(current) = current.filter(|row| limit_minor > 0 && limit_minor <= row.limit_minor)
    else {
        return Err(invalid_limit(
            "A stock purchase limit must be positive and may only be lowered",
        ));
    };
    if limit_minor < current.limit_minor {
        diesel::sql_query("UPDATE stock_purchase_limits SET limit_minor = ?, limit_changed_at = ? WHERE hours = ?")
            .bind::<Integer, _>(limit_minor)
            .bind::<Text, _>(timestamp(now))
            .bind::<Integer, _>(hours)
            .execute(conn)
            .map_err(StorageError::from)?;
        diesel::sql_query(
            "UPDATE stock_purchase_limit_monitor SET source_revision = source_revision + 1",
        )
        .execute(conn)
        .map_err(StorageError::from)?;
    }

    evaluate_if_due(conn, now)
}

/// Keep every restriction from the live profile when staging a database restore.
pub(crate) fn preserve_tighter_limits(current: &DbAccess, candidate: &DbAccess) -> Result<()> {
    use rusqlite::params;

    let restore_error =
        |error: rusqlite::Error| Error::Database(DatabaseError::RestoreFailed(error.to_string()));
    let current = current.connect_rusqlite()?;
    let has_limits = current.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'stock_purchase_limits')",
        [],
        |row| row.get::<_, bool>(0),
    ).map_err(restore_error)?;
    if !has_limits {
        return Ok(());
    }

    candidate.run_migrations()?;
    let mut restored = candidate.connect_rusqlite()?;
    let transaction = restored.transaction().map_err(restore_error)?;
    let mut limits = current
        .prepare("SELECT hours, limit_minor, limit_changed_at FROM stock_purchase_limits")
        .map_err(restore_error)?;
    let rows = limits
        .query_map([], |row| {
            Ok((
                row.get::<_, i32>(0)?,
                row.get::<_, i32>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(restore_error)?;
    for row in rows {
        let (hours, limit, changed_at) = row.map_err(restore_error)?;
        transaction
            .execute(
                "UPDATE stock_purchase_limits SET limit_minor = ?2, limit_changed_at = ?3 \
             WHERE hours = ?1 AND limit_minor > ?2",
                params![hours, limit, changed_at],
            )
            .map_err(restore_error)?;
    }
    let initial_entry_started_at: Option<String> = current
        .query_row(
            "SELECT initial_entry_started_at FROM stock_purchase_limit_monitor WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .map_err(restore_error)?;
    transaction
        .execute(
            "UPDATE stock_purchase_limit_monitor SET evaluated_revision = -1,
             initial_entry_started_at = CASE
                 WHEN ?1 IS NOT NULL AND (initial_entry_started_at IS NULL
                       OR julianday(?1) < julianday(initial_entry_started_at))
                 THEN ?1 ELSE initial_entry_started_at END
             WHERE singleton = 1",
            [initial_entry_started_at],
        )
        .map_err(restore_error)?;
    transaction.commit().map_err(restore_error)
}

fn timestamp(date: DateTime<Utc>) -> String {
    date.to_rfc3339_opts(SecondsFormat::Nanos, true)
}

fn database_error(message: &str) -> Error {
    Error::Database(DatabaseError::Internal(message.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{maintenance, write_actor, DatabaseOwner};
    use diesel::connection::SimpleConnection;
    use tempfile::TempDir;

    fn database(dir: &TempDir) -> DbAccess {
        let path = dir.path().join("purchase-limits.db");
        let access = DbAccess::new(path.to_str().unwrap(), None);
        access.prepare().unwrap();
        access.run_migrations().unwrap();
        access
    }

    fn seed_records(conn: &mut SqliteConnection) -> Result<()> {
        conn.batch_execute(
            "INSERT INTO accounts (id, name, currency) VALUES ('first', 'First', 'RUB'), ('second', 'Second', 'RUB');
             INSERT INTO assets (id, kind, quote_mode, quote_ccy, instrument_type) VALUES
             ('stock', 'INVESTMENT', 'MANUAL', 'RUB', 'EQUITY'),
             ('bond', 'INVESTMENT', 'MANUAL', 'RUB', 'BOND');",
        )
        .map_err(StorageError::from)?;
        Ok(())
    }

    fn start_after_initial_entry(conn: &mut SqliteConnection) -> Result<()> {
        conn.batch_execute(
            "UPDATE stock_purchase_limit_monitor SET initial_entry_started_at = '2020-01-01T00:00:00Z'"
        ).map_err(StorageError::from)?;
        Ok(())
    }

    fn insert_activity(
        conn: &mut SqliteConnection,
        id: &str,
        time: DateTime<Utc>,
        amount: i32,
    ) -> Result<()> {
        insert_activity_recorded_at(conn, id, time, time, amount)
    }

    fn insert_activity_recorded_at(
        conn: &mut SqliteConnection,
        id: &str,
        time: DateTime<Utc>,
        recorded_at: DateTime<Utc>,
        amount: i32,
    ) -> Result<()> {
        diesel::sql_query(
            "INSERT INTO activities
             (id, account_id, asset_id, activity_type, activity_date, quantity, unit_price,
              amount, fee, currency, created_at, updated_at)
             VALUES (?, 'first', 'stock', 'BUY', ?, '1', ?, ?, '0', 'RUB', ?, CURRENT_TIMESTAMP)",
        )
        .bind::<Text, _>(id)
        .bind::<Text, _>(timestamp(time))
        .bind::<Text, _>(amount.to_string())
        .bind::<Text, _>((-amount).to_string())
        .bind::<Text, _>(timestamp(recorded_at))
        .execute(conn)
        .map_err(StorageError::from)?;
        Ok(())
    }

    #[test]
    fn first_entry_window_uses_recorded_time_and_csv_purchases_are_always_excluded() {
        for first_is_csv in [false, true] {
            let dir = TempDir::new().unwrap();
            let access = database(&dir);
            let pool = access.create_pool().unwrap();
            let mut conn = get_connection(&pool).unwrap();
            seed_records(&mut conn).unwrap();
            let start = "2026-12-03T08:30:00Z".parse::<DateTime<Utc>>().unwrap();
            let end = start + TimeDelta::hours(24);

            let rejected = conn.transaction::<_, StorageError, _>(|conn| {
                insert_activity(conn, "rolled-back", start - TimeDelta::days(1), 400_000)?;
                Err::<(), _>(diesel::result::Error::RollbackTransaction.into())
            });
            assert!(rejected.is_err());
            assert!(monitor(&mut conn)
                .unwrap()
                .initial_entry_started_at
                .is_none());

            insert_activity_recorded_at(
                &mut conn,
                "first",
                start - TimeDelta::days(2),
                start,
                400_000,
            )
            .unwrap();
            if first_is_csv {
                conn.batch_execute(
                    "UPDATE activities SET source_system = 'CSV' WHERE id = 'first'",
                )
                .unwrap();
            }
            // The execution date can be after the initial window. Its entry time
            // still excludes the purchase, even after the execution date arrives.
            insert_activity_recorded_at(
                &mut conn,
                "first-day",
                end,
                end - TimeDelta::nanoseconds(1),
                400_000,
            )
            .unwrap();

            conn.batch_execute("DELETE FROM activities WHERE id = 'first'")
                .unwrap();
            drop(conn);
            drop(pool);

            let pool = access.create_pool().unwrap();
            let mut conn = get_connection(&pool).unwrap();
            let anchor = monitor(&mut conn).unwrap().initial_entry_started_at;
            assert_eq!(anchor.as_deref(), Some(timestamp(start).as_str()));

            insert_activity(&mut conn, "later-csv", end, 400_000).unwrap();
            conn.batch_execute(
                "UPDATE activities SET source_system = 'csv' WHERE id = 'later-csv'",
            )
            .unwrap();
            evaluate_if_due(&mut conn, end).unwrap();
            let status = load_status(&mut conn).unwrap();
            assert!(status.limits.iter().all(|limit| limit.spent.is_zero()));
            assert!(status.unread_alert.is_none());

            insert_activity(&mut conn, "boundary", end, 25_001).unwrap();
            evaluate_if_due(&mut conn, end).unwrap();
            let status = load_status(&mut conn).unwrap();
            assert_eq!(status.limits[0].spent, Decimal::from(25_001));
            assert_eq!(status.unread_alert.unwrap().windows[0].hours, 24);
        }
    }

    fn revert_purchase_fx(conn: &rusqlite::Connection) {
        conn.execute_batch(include_str!(
            "../migrations/2026-12-07-000003_stock_purchase_fx/down.sql"
        ))
        .unwrap();
        conn.execute(
            "DELETE FROM __diesel_schema_migrations WHERE version = '20261207000003'",
            [],
        )
        .unwrap();
    }

    #[test]
    fn updating_an_existing_profile_rebuilds_totals_and_suppresses_old_queued_alerts() {
        let dir = TempDir::new().unwrap();
        let access = database(&dir);
        let conn = access.connect_rusqlite().unwrap();
        revert_purchase_fx(&conn);
        conn.execute_batch(include_str!(
            "../migrations/2026-12-06-000002_stock_purchase_initial_entry/down.sql"
        ))
        .unwrap();
        conn.execute_batch(
            "DELETE FROM __diesel_schema_migrations WHERE version = '20261206000002';
             UPDATE stock_purchase_limits SET spent = '400000', exceeded = 1;
             INSERT INTO stock_purchase_alerts (id, occurred_at, windows)
             VALUES ('old-warning', '2026-12-05T08:00:00Z', '[]');",
        )
        .unwrap();
        drop(conn);

        let pool = access.create_pool().unwrap();
        let mut conn = get_connection(&pool).unwrap();
        let start = "2026-12-05T08:00:00Z".parse::<DateTime<Utc>>().unwrap();
        seed_records(&mut conn).unwrap();
        insert_activity(&mut conn, "initial", start, 400_000).unwrap();
        drop(conn);
        drop(pool);

        access.run_migrations().unwrap();
        let pool = access.create_pool().unwrap();
        let mut conn = get_connection(&pool).unwrap();
        evaluate_if_due(&mut conn, start + TimeDelta::hours(2)).unwrap();
        let status = load_status(&mut conn).unwrap();
        assert!(status
            .limits
            .iter()
            .all(|limit| !limit.exceeded && limit.spent.is_zero()));
        assert!(status.unread_alert.is_none());
        assert!(pending_notification(&mut conn, true).unwrap().is_none());
        let marks = access
            .connect_rusqlite()
            .unwrap()
            .query_row(
                "SELECT superseded FROM stock_purchase_alerts WHERE id = 'old-warning'",
                [],
                |row| row.get::<_, i32>(0),
            )
            .unwrap();
        assert_eq!(marks, 1);
    }

    #[tokio::test]
    async fn cached_fx_rechecks_purchases_and_currency_changes_cannot_raise_a_limit() {
        use crate::fx::FxRepository;
        use wealthfolio_core::quotes::DATA_SOURCE_MANUAL;

        let dir = TempDir::new().unwrap();
        let access = database(&dir);
        let pool = access.create_pool().unwrap();
        let (writer, task) = write_actor::spawn_writer_with_purchase_limits(
            pool.as_ref().clone(),
            Arc::new(|| {}),
            Arc::default(),
        )
        .unwrap();
        let repo = PurchaseLimitRepository::new(pool.clone(), writer.clone());
        let fx = FxRepository::new(pool.clone(), writer.clone());
        let now = Utc::now();
        let trade_time = now - TimeDelta::hours(26);
        writer
            .exec(move |conn| {
                seed_records(conn)?;
                start_after_initial_entry(conn)?;
                insert_activity(conn, "foreign-buy", trade_time, 700)?;
                conn.batch_execute(
                    "UPDATE activities SET currency = 'USD' WHERE id = 'foreign-buy'",
                )
                .map_err(StorageError::from)?;
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(repo.status().await.unwrap().missing_currencies, ["USD"]);

        let usd_id = fx
            .create_fx_asset("USD", "RUB", DATA_SOURCE_MANUAL)
            .await
            .unwrap();
        fx.ensure_stock_rub_pairs().await.unwrap();
        fx.ensure_stock_rub_pairs().await.unwrap();
        assert_eq!(fx.get_exchange_rates().unwrap().len(), 10);
        let rate = |timestamp, value| ExchangeRate {
            id: usd_id.clone(),
            from_currency: "USD".to_string(),
            to_currency: "RUB".to_string(),
            source: DATA_SOURCE_MANUAL.to_string(),
            rate: Decimal::from(value),
            timestamp,
        };
        // A more recent rate sets the editor conversion and cannot value an older trade.
        fx.save_exchange_rate(rate(now, 110)).await.unwrap();
        assert_eq!(repo.status().await.unwrap().missing_currencies, ["USD"]);
        fx.save_exchange_rate(rate(trade_time, 100)).await.unwrap();
        let status = repo.status().await.unwrap();
        assert!(status.missing_currencies.is_empty());
        assert_eq!(status.rubles_per_currency["USD"].as_deref(), Some("110"));
        assert_eq!(status.limits[1].spent, Decimal::from(70_000));
        assert!(status.limits[1].exceeded);
        assert!(status.unread_alert.is_some());
        assert_eq!(
            fx.get_exchange_rates()
                .unwrap()
                .iter()
                .find(|r| r.id == usd_id)
                .unwrap()
                .source,
            DATA_SOURCE_MANUAL
        );

        // $230 would raise the original RUB 25,000 limit. Tightening to $200
        // changes its canonical value to RUB 22,000 and blocks later increases.
        assert!(repo.lower_limit(24, 23_000, "USD".into()).await.is_err());
        repo.lower_limit(24, 20_000, "USD".into()).await.unwrap();
        assert_eq!(
            repo.status().await.unwrap().limits[0].limit_minor,
            2_200_000
        );
        assert!(repo.lower_limit(24, 2_200_001, "RUB".into()).await.is_err());
        assert!(repo.lower_limit(24, 1, "EUR".into()).await.is_err());
        writer.shutdown().await;
        task.join().await;
    }

    #[tokio::test]
    async fn writer_records_one_alert_for_a_batch_then_acknowledges_it_across_reopen() {
        let dir = TempDir::new().unwrap();
        let access = database(&dir);
        let pool = access.create_pool().unwrap();
        let (writer, task) = write_actor::spawn_writer_with_purchase_limits(
            pool.as_ref().clone(),
            Arc::new(|| {}),
            Arc::default(),
        )
        .unwrap();
        let repo = PurchaseLimitRepository::new(pool.clone(), writer.clone());
        writer
            .exec(move |conn| {
                seed_records(conn)?;
                start_after_initial_entry(conn)?;
                let today = Utc::now();
                insert_activity(conn, "commission", today, 24_900)?;
                conn.batch_execute(
                    "UPDATE activities SET fee = '100', amount = '-25000' WHERE id = 'commission'",
                )
                .map_err(StorageError::from)?;
                insert_activity(conn, "sale", today, 400_000)?;
                insert_activity(conn, "draft", today, 400_000)?;
                insert_activity(conn, "bond", today, 400_000)?;
                insert_activity(conn, "foreign", today, 400_000)?;
                insert_activity(conn, "future", today + TimeDelta::days(1), 400_000)?;
                conn.batch_execute(
                    "UPDATE activities SET activity_type_override = 'SELL' WHERE id = 'sale';
                 UPDATE activities SET status = 'DRAFT' WHERE id = 'draft';
                 UPDATE activities SET asset_id = 'bond' WHERE id = 'bond';
                 UPDATE activities SET currency = 'USD' WHERE id = 'foreign';",
                )
                .map_err(StorageError::from)?;
                Ok(())
            })
            .await
            .unwrap();
        let status = repo.status().await.unwrap();
        assert_eq!(
            status
                .limits
                .iter()
                .map(|limit| limit.limit_minor)
                .collect::<Vec<_>>(),
            [2_500_000, 6_000_000, 12_500_000, 35_000_000]
        );
        assert!(status
            .limits
            .iter()
            .all(|limit| limit.spent == Decimal::from(25_000) && !limit.exceeded));
        assert!(status.unread_alert.is_none());

        writer
            .exec(move |conn| {
                insert_activity(conn, "part-one", Utc::now(), 150_000)?;
                insert_activity(conn, "part-two", Utc::now(), 180_000)?;
                conn.batch_execute(
                    "UPDATE activities SET account_id = 'second' WHERE id = 'part-two'",
                )
                .map_err(StorageError::from)?;
                Ok(())
            })
            .await
            .unwrap();
        // Inspect the committed state before polling it, as the app may exit
        // just after the write succeeds.
        let mut conn = get_connection(&pool).unwrap();
        let alert = load_status(&mut conn).unwrap().unread_alert.unwrap();
        assert_eq!(alert.windows.len(), 4);
        assert!(alert
            .windows
            .iter()
            .all(|limit| limit.spent == Decimal::from(355_000)));
        drop(conn);

        writer.shutdown().await;
        task.join().await;
        drop(repo);
        drop(pool);

        let pool = access.create_pool().unwrap();
        let writer = write_actor::spawn_writer(pool.as_ref().clone()).unwrap();
        let repo = PurchaseLimitRepository::new(pool, writer.clone());
        let (state, pending) = repo.poll(true).await.unwrap();
        assert_eq!(state.unread_alert.as_ref(), Some(&alert));
        assert_eq!(pending, Some(alert.clone()));
        repo.acknowledge(alert.id.clone()).await.unwrap();
        repo.record_notification(alert.id, true).await.unwrap();
        let (state, pending) = repo.poll(true).await.unwrap();
        assert!(state.unread_alert.is_none());
        assert!(pending.is_none());
        assert!(state.limits.iter().all(|limit| limit.exceeded));

        assert!(repo.lower_limit(24, 2_500_001, "RUB".into()).await.is_err());
        assert!(repo.lower_limit(24, 0, "RUB".into()).await.is_err());
        assert!(repo.lower_limit(48, 1, "RUB".into()).await.is_err());
        repo.lower_limit(24, 2_000_000, "RUB".into()).await.unwrap();
        assert!(repo.lower_limit(24, 2_000_001, "RUB".into()).await.is_err());
        assert_eq!(
            repo.status().await.unwrap().limits[0].limit_minor,
            2_000_000
        );
        writer.shutdown().await;
    }

    #[tokio::test]
    async fn purchase_after_elapsed_expiry_recrosses_without_waiting_for_a_timer() {
        let dir = TempDir::new().unwrap();
        let pool = database(&dir).create_pool().unwrap();
        let mut conn = get_connection(&pool).unwrap();
        seed_records(&mut conn).unwrap();
        start_after_initial_entry(&mut conn).unwrap();
        let before_sleep = Utc::now() - TimeDelta::minutes(5);
        let old_purchase = before_sleep - TimeDelta::hours(24) + TimeDelta::minutes(1);
        insert_activity(&mut conn, "before-sleep", old_purchase, 26_000).unwrap();
        evaluate_if_due(&mut conn, before_sleep).unwrap();
        conn.batch_execute(
            "UPDATE stock_purchase_alerts SET acknowledged_at = occurred_at, notification_status = 'submitted'"
        ).unwrap();
        drop(conn);

        let (writer, task) = write_actor::spawn_writer_with_purchase_limits(
            pool.as_ref().clone(),
            Arc::new(|| {}),
            Arc::default(),
        )
        .unwrap();
        writer
            .exec(|conn| insert_activity(conn, "after-sleep", Utc::now(), 26_000))
            .await
            .unwrap();
        let mut conn = get_connection(&pool).unwrap();
        let alert = load_status(&mut conn).unwrap().unread_alert.unwrap();
        assert_eq!(alert.windows.len(), 1);
        assert_eq!(alert.windows[0].hours, 24);
        assert_eq!(alert.windows[0].spent, Decimal::from(26_000));
        drop(conn);
        writer.shutdown().await;
        task.join().await;
    }

    #[test]
    fn expiry_and_account_removal_refresh_each_window_and_allow_a_new_crossing() {
        let dir = TempDir::new().unwrap();
        let pool = database(&dir).create_pool().unwrap();
        let mut conn = get_connection(&pool).unwrap();
        seed_records(&mut conn).unwrap();
        start_after_initial_entry(&mut conn).unwrap();
        let now = "2026-12-05T21:15:00Z".parse::<DateTime<Utc>>().unwrap();
        let yesterday = now - TimeDelta::hours(24);
        let purchase = yesterday + TimeDelta::nanoseconds(1);
        insert_activity(&mut conn, "expiring", purchase, 26_000).unwrap();
        evaluate_if_due(&mut conn, now).unwrap();
        let alert = load_status(&mut conn).unwrap().unread_alert.unwrap();
        assert_eq!(
            alert
                .windows
                .iter()
                .map(|row| row.hours)
                .collect::<Vec<_>>(),
            [24]
        );
        evaluate_if_due(&mut conn, now + TimeDelta::nanoseconds(1)).unwrap();
        let limits = load_limits(&mut conn).unwrap();
        assert_eq!(limits[0].spent, Decimal::ZERO);
        assert!(!limits[0].exceeded);
        assert_eq!(limits[1].spent, Decimal::from(26_000));

        insert_activity(&mut conn, "recross", now + TimeDelta::seconds(1), 26_000).unwrap();
        evaluate_if_due(&mut conn, now + TimeDelta::seconds(1)).unwrap();
        diesel::sql_query("UPDATE stock_purchase_alerts SET acknowledged_at = ? WHERE id = ?")
            .bind::<Text, _>(timestamp(now))
            .bind::<Text, _>(alert.id)
            .execute(&mut conn)
            .unwrap();
        assert!(load_status(&mut conn).unwrap().unread_alert.is_some());
        conn.batch_execute("DELETE FROM accounts WHERE id = 'first'")
            .unwrap();
        evaluate_if_due(&mut conn, now + TimeDelta::seconds(2)).unwrap();
        assert!(load_limits(&mut conn)
            .unwrap()
            .iter()
            .all(|limit| limit.spent.is_zero()));
    }

    #[test]
    fn restore_keeps_the_smaller_limits_from_both_profiles_including_an_older_backup() {
        for legacy in [true, false] {
            let origin_dir = TempDir::new().unwrap();
            let backup_dir = TempDir::new().unwrap();
            let origin = database(&origin_dir);
            let backup = database(&backup_dir);
            origin
                .connect_rusqlite()
                .unwrap()
                .execute(
                    "UPDATE stock_purchase_limits SET limit_minor = 1500000 WHERE hours = 24",
                    [],
                )
                .unwrap();
            origin.connect_rusqlite().unwrap().execute(
                "UPDATE stock_purchase_limit_monitor SET initial_entry_started_at = '2025-01-01T00:00:00Z'", [],
            ).unwrap();

            let conn = backup.connect_rusqlite().unwrap();
            if legacy {
                revert_purchase_fx(&conn);
                conn.execute_batch(include_str!(
                    "../migrations/2026-12-06-000002_stock_purchase_initial_entry/down.sql"
                ))
                .unwrap();
                conn.execute_batch(include_str!(
                    "../migrations/2026-12-06-000001_stock_purchase_limits/down.sql"
                ))
                .unwrap();
                conn.execute(
                    "DELETE FROM __diesel_schema_migrations WHERE version IN ('20261206000001', '20261206000002')",
                    [],
                )
                .unwrap();
            } else {
                conn.execute(
                    "UPDATE stock_purchase_limits SET limit_minor = 10000000 WHERE hours = 168",
                    [],
                )
                .unwrap();
            }
            drop(conn);

            let owner = DatabaseOwner::acquire(origin.path()).unwrap();
            maintenance::run(
                origin_dir.path().to_str().unwrap(),
                &origin,
                maintenance::MaintenanceRequest::Restore {
                    backup_path: backup.path().into(),
                    device_key: None,
                },
                &owner,
            )
            .unwrap();
            let conn = origin.connect_rusqlite().unwrap();
            let limit = |hours| {
                conn.query_row(
                    "SELECT limit_minor FROM stock_purchase_limits WHERE hours = ?",
                    [hours],
                    |row| row.get::<_, i32>(0),
                )
                .unwrap()
            };
            let saved_start: String = conn
                .query_row(
                    "SELECT initial_entry_started_at FROM stock_purchase_limit_monitor",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(saved_start, "2025-01-01T00:00:00Z");
            assert_eq!(limit(24), 1_500_000);
            assert_eq!(limit(168), if legacy { 12_500_000 } else { 10_000_000 });
            assert!(conn
                .execute(
                    "UPDATE stock_purchase_limits SET limit_minor = 2500000 WHERE hours = 24",
                    [],
                )
                .is_err());
        }
    }
}
