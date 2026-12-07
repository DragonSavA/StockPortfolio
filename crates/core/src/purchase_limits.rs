use chrono::{DateTime, TimeDelta, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseLimit {
    pub hours: i32,
    pub limit_minor: i32,
    #[serde(with = "rust_decimal::serde::str")]
    pub spent: Decimal,
    pub exceeded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseAlert {
    pub id: String,
    pub occurred_at: DateTime<Utc>,
    pub windows: Vec<PurchaseLimit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseLimitStatus {
    pub missing_currencies: Vec<String>,
    /// Values are rubles per unit at the latest stored date, for the editor.
    pub rubles_per_currency: std::collections::BTreeMap<String, Option<String>>,
    pub limits: Vec<PurchaseLimit>,
    pub unread_alert: Option<PurchaseAlert>,
}

/// Use the execution economics when present. Broker imports can supply an
/// already-net cash amount as their only price information.
pub fn purchase_cost(
    quantity: Option<Decimal>,
    unit_price: Option<Decimal>,
    amount: Option<Decimal>,
    fee: Option<Decimal>,
) -> Option<Decimal> {
    let trade_value = quantity.zip(unit_price).and_then(|(quantity, price)| {
        (quantity > Decimal::ZERO && price > Decimal::ZERO)
            .then(|| quantity.checked_mul(price).unwrap_or(Decimal::MAX))
    });
    let cost = match trade_value {
        Some(value) => value
            .checked_add(fee.unwrap_or_default().abs())
            .unwrap_or(Decimal::MAX),
        None => amount?.abs(),
    };
    (cost > Decimal::ZERO).then_some(cost)
}

/// Re-evaluate the exact sliding windows and return the first time they can
/// change again, plus whether at least one window crossed its threshold.
pub fn evaluate_purchase_limits(
    limits: &mut [PurchaseLimit],
    purchases: impl IntoIterator<Item = (DateTime<Utc>, Decimal)>,
    now: DateTime<Utc>,
) -> (Option<DateTime<Utc>>, bool) {
    let mut next = None;
    for limit in limits.iter_mut() {
        limit.spent = Decimal::ZERO;
    }
    for (date, cost) in purchases {
        if date > now {
            next = Some(earlier(next, date));
            continue;
        }
        for limit in limits.iter_mut() {
            let duration = TimeDelta::hours(i64::from(limit.hours));
            if date > now - duration {
                limit.spent = limit.spent.checked_add(cost).unwrap_or(Decimal::MAX);
                next = Some(earlier(next, date + duration));
            }
        }
    }

    let mut crossed = false;
    for limit in limits {
        let exceeded = limit.spent > Decimal::new(i64::from(limit.limit_minor), 2);
        crossed |= exceeded && !limit.exceeded;
        limit.exceeded = exceeded;
    }
    (next, crossed)
}

fn earlier(current: Option<DateTime<Utc>>, date: DateTime<Utc>) -> DateTime<Utc> {
    current.map_or(date, |current| current.min(date))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn purchase_cost_counts_commission_once_even_when_imported_amount_is_net() {
        let rubles = |value| Some(Decimal::from(value));
        assert_eq!(
            purchase_cost(rubles(2), rubles(12_450), rubles(-25_000), rubles(100)),
            rubles(25_000)
        );
        assert_eq!(
            purchase_cost(rubles(2), None, rubles(-25_000), rubles(100)),
            rubles(25_000)
        );
        assert_eq!(purchase_cost(rubles(2), None, None, rubles(100)), None);
    }

    #[test]
    fn every_window_excludes_its_exact_start_and_crosses_only_above_the_limit() {
        let now = "2026-12-05T21:15:00Z".parse::<DateTime<Utc>>().unwrap();
        for hours in [24, 72, 168, 720] {
            let boundary = now - TimeDelta::hours(i64::from(hours));
            let mut limits = [PurchaseLimit {
                hours,
                limit_minor: 2_500_000,
                spent: Decimal::ZERO,
                exceeded: false,
            }];
            let edge = (boundary, Decimal::from(30_000));
            let retained_date = boundary + TimeDelta::nanoseconds(1);
            let exact = (retained_date, Decimal::from(25_000));
            let future = (now + TimeDelta::seconds(1), Decimal::from(40_000));
            let excess = (now, Decimal::from_str("0.01").unwrap());

            assert_eq!(
                evaluate_purchase_limits(&mut limits, [edge, exact, future], now),
                (Some(now + TimeDelta::nanoseconds(1)), false)
            );
            assert_eq!(limits[0].spent, exact.1);
            assert!(evaluate_purchase_limits(&mut limits, [edge, exact, excess], now).1);
            assert!(!evaluate_purchase_limits(&mut limits, [edge, exact, excess], now).1);
            assert!(
                !evaluate_purchase_limits(
                    &mut limits,
                    [edge, exact, excess],
                    now + TimeDelta::nanoseconds(1)
                )
                .1
            );
            assert!(!limits[0].exceeded);
            assert_eq!(
                evaluate_purchase_limits(&mut limits, [future], now),
                (Some(future.0), false),
            );
            assert!(evaluate_purchase_limits(&mut limits, [future], future.0).1);
        }
    }
}
