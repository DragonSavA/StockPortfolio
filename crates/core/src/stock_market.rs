use chrono::{DateTime, TimeDelta, Utc};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use wealthfolio_market_data::provider::moex::MoexPriceReference;

pub const REFRESH_INTERVALS: [i32; 5] = [1, 3, 6, 12, 24];
pub const MAX_THRESHOLD_BP: i32 = 100_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockMarketSettings {
    pub interval_hours: i32,
    pub threshold_bp: i32,
}

impl StockMarketSettings {
    pub fn is_valid(self) -> bool {
        REFRESH_INTERVALS.contains(&self.interval_hours)
            && (1..=MAX_THRESHOLD_BP).contains(&self.threshold_bp)
    }

    pub fn next_attempt(self, last_attempt: Option<i64>, failures: i32) -> Option<i64> {
        let delay = match failures {
            1 => 2 * 60,
            2 => 5 * 60,
            3 => 15 * 60,
            _ => i64::from(self.interval_hours) * 3600,
        };
        last_attempt.map(|last| last.saturating_add(delay))
    }
}

/// Signed basis points from the same board's prior close. The threshold is
/// applied before rounding so a move just below it does not trigger an alert.
pub fn price_move(
    quote: &MoexPriceReference,
    now: DateTime<Utc>,
    threshold_bp: i32,
) -> Option<i32> {
    let moscow = chrono_tz::Europe::Moscow;
    if quote.price <= Decimal::ZERO
        || quote.prev_close <= Decimal::ZERO
        || quote.prev_date >= quote.trade_date
        || quote.trade_date != now.with_timezone(&moscow).date_naive()
        || quote.exchange_time.with_timezone(&moscow).date_naive() != quote.trade_date
        || quote.exchange_time > quote.received_at + TimeDelta::minutes(1)
        || quote.received_at > now + TimeDelta::minutes(1)
    {
        return None;
    }
    let change = quote
        .price
        .checked_sub(quote.prev_close)?
        .checked_mul(Decimal::from(10_000))?
        .checked_div(quote.prev_close)?;
    (change.abs() >= Decimal::from(threshold_bp))
        .then(|| change.round().to_i32())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn computes_each_interval_from_the_persisted_timestamp() {
        for hours in REFRESH_INTERVALS {
            let settings = StockMarketSettings {
                interval_hours: hours,
                threshold_bp: 1000,
            };
            assert!(settings.is_valid());
            assert_eq!(
                settings.next_attempt(Some(100), 0),
                Some(100 + i64::from(hours) * 3600)
            );
            assert_eq!(settings.next_attempt(None, 0), None);
            assert_eq!(settings.next_attempt(Some(100), 2), Some(400));
            assert_eq!(
                settings.next_attempt(Some(100), 4),
                settings.next_attempt(Some(100), 0)
            );
        }
    }

    #[test]
    fn measures_inclusive_changes_and_rejects_stale_dates() {
        let time = Utc.with_ymd_and_hms(2026, 12, 7, 11, 0, 0).unwrap();
        let mut quote = MoexPriceReference {
            board: "TQBR".into(),
            prev_close: 100.into(),
            prev_date: time.date_naive().pred_opt().unwrap(),
            trade_date: time.date_naive(),
            exchange_time: time,
            received_at: time,
            price: 110.into(),
            source: "LAST",
        };
        assert_eq!(price_move(&quote, time, 1000), Some(1000));
        quote.price = 90.into();
        assert_eq!(price_move(&quote, time, 1000), Some(-1000));
        quote.price = Decimal::new(109_999, 3);
        assert_eq!(price_move(&quote, time, 1000), None);
        quote.price = 125.into();
        assert_eq!(price_move(&quote, time + TimeDelta::days(1), 1000), None);
    }
}
