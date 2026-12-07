use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Days, NaiveDate, NaiveTime, Utc};
use rust_decimal::Decimal;

use crate::errors::MarketDataError;
use crate::models::{Coverage, InstrumentKind, ProviderInstrument, Quote, QuoteContext};
use crate::provider::{MarketDataProvider, ProviderCapabilities, RateLimit};

pub const DATA_SOURCE_CBR: &str = "CBR";

/// The ten most traded foreign currencies in the BIS 2025 FX survey.
pub const RUB_CURRENCY_CODES: [&str; 10] = [
    "USD", "EUR", "JPY", "GBP", "CNY", "CHF", "AUD", "CAD", "HKD", "SGD",
];

fn cbr_currency_id(currency: &str) -> Option<&'static str> {
    Some(match currency {
        "USD" => "R01235",
        "EUR" => "R01239",
        "JPY" => "R01820",
        "GBP" => "R01035",
        "CNY" => "R01375",
        "CHF" => "R01775",
        "AUD" => "R01010",
        "CAD" => "R01350",
        "HKD" => "R01200",
        "SGD" => "R01625",
        _ => return None,
    })
}

pub struct CbrProvider(reqwest::Client);

impl CbrProvider {
    pub fn new() -> Result<Self, MarketDataError> {
        super::http_client_builder()
            .build()
            .map(Self)
            .map_err(provider_error)
    }
}

fn provider_error(error: impl std::fmt::Display) -> MarketDataError {
    MarketDataError::ProviderError {
        provider: DATA_SOURCE_CBR.to_string(),
        message: error.to_string(),
    }
}

#[async_trait]
impl MarketDataProvider for CbrProvider {
    fn id(&self) -> &'static str {
        DATA_SOURCE_CBR
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            instrument_kinds: &[InstrumentKind::Fx],
            coverage: Coverage::global_best_effort(),
            supports_latest: true,
            supports_historical: true,
            supports_search: false,
            supports_profile: false,
            supports_dividends: false,
        }
    }

    fn rate_limit(&self) -> RateLimit {
        RateLimit {
            requests_per_minute: 45,
            max_concurrency: 3,
            min_delay: Duration::from_millis(250),
        }
    }

    async fn get_latest_quote(
        &self,
        context: &QuoteContext,
        instrument: ProviderInstrument,
    ) -> Result<Quote, MarketDataError> {
        let until = Utc::now();
        self.get_historical_quotes(context, instrument, until - Days::new(14), until)
            .await?
            .pop()
            .ok_or(MarketDataError::NoDataForRange)
    }

    async fn get_historical_quotes(
        &self,
        _context: &QuoteContext,
        instrument: ProviderInstrument,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Vec<Quote>, MarketDataError> {
        let ProviderInstrument::FxPair { from, to } = instrument else {
            return Err(MarketDataError::UnsupportedAssetType(
                "non-FX instrument".into(),
            ));
        };
        let (id, invert) = match (from.as_ref(), to.as_ref()) {
            (code, "RUB") => (cbr_currency_id(code), false),
            ("RUB", code) => (cbr_currency_id(code), true),
            _ => (None, false),
        };
        let id = id.ok_or_else(|| MarketDataError::SymbolNotFound(format!("{from}/{to}")))?;

        let start = start.date_naive();
        let end = end.date_naive().min(Utc::now().date_naive());
        if start > end {
            return Err(MarketDataError::NoDataForRange);
        }
        let response = self
            .0
            .get("https://www.cbr.ru/scripts/XML_dynamic.asp")
            .query(&[
                ("date_req1", start.format("%d/%m/%Y").to_string()),
                ("date_req2", end.format("%d/%m/%Y").to_string()),
                ("VAL_NM_RQ", id.to_string()),
            ])
            .send()
            .await
            .map_err(provider_error)?;
        if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(MarketDataError::RateLimited {
                provider: DATA_SOURCE_CBR.to_string(),
            });
        }
        let body = response
            .error_for_status()
            .map_err(provider_error)?
            .text()
            .await
            .map_err(provider_error)?;
        let mut quotes = parse_rates(&body, id, start, end)?;
        if invert {
            for quote in &mut quotes {
                quote.close = Decimal::ONE
                    .checked_div(quote.close)
                    .ok_or_else(|| provider_error("inverse CBR rate out of range"))?;
                quote.currency = to.to_string();
            }
        }
        Ok(quotes)
    }
}

fn parse_rates(
    xml: &str,
    id: &str,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<Vec<Quote>, MarketDataError> {
    let document = roxmltree::Document::parse(xml).map_err(provider_error)?;
    let root = document.root_element();
    if !root.has_tag_name("ValCurs") || root.attribute("ID") != Some(id) {
        return Err(provider_error("unexpected CBR currency in response"));
    }

    let mut quotes = Vec::new();
    for row in root.children().filter(|row| row.has_tag_name("Record")) {
        let field = |key| row.children().find(|node| node.has_tag_name(key))?.text();
        let parsed = (|| {
            let day = NaiveDate::parse_from_str(row.attribute("Date")?, "%d.%m.%Y").ok()?;
            let nominal: Decimal = field("Nominal")?.parse().ok()?;
            let value: Decimal = field("Value")?.replace(',', ".").parse().ok()?;
            let rate = value.checked_div(nominal)?;
            (nominal > Decimal::ZERO && rate > Decimal::ZERO).then_some((day, rate))
        })();
        let Some((day, rate)) = parsed else {
            continue;
        };
        if (start..=end).contains(&day) {
            quotes.push(Quote::new(
                day.and_time(NaiveTime::MIN).and_utc(),
                rate,
                "RUB".to_string(),
                DATA_SOURCE_CBR.to_string(),
            ));
        }
    }
    if quotes.is_empty() {
        return Err(MarketDataError::NoDataForRange);
    }
    quotes.sort_by_key(|quote| quote.timestamp);
    Ok(quotes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_per_currency_unit_and_exclude_future_dates() {
        let xml = r#"<?xml version="1.0" encoding="windows-1251"?>
            <ValCurs ID="R01820">
              <Record Date="02.12.2026"><Nominal>100</Nominal><Value>50,1234</Value></Record>
              <Record Date="03.12.2026"><Nominal>100</Nominal><Value>55,1234</Value></Record>
            </ValCurs>"#;
        let day = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let quotes = parse_rates(xml, "R01820", day, day).unwrap();
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].close, Decimal::new(501234, 6));
        assert_eq!(quotes[0].currency, "RUB");
        assert!(parse_rates(xml, "R01235", day, day).is_err());
        assert!(RUB_CURRENCY_CODES
            .iter()
            .all(|code| cbr_currency_id(code).is_some()));
    }
}
