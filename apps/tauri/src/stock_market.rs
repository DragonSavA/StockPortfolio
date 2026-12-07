use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tauri::AppHandle;
use tokio::time::{interval, Instant, MissedTickBehavior};
use wealthfolio_core::quotes::{AssetSkipReason, MarketSyncMode};
use wealthfolio_storage_sqlite::stock_market::MarketEvent;

use crate::context::ServiceContext;
use crate::events::{emit_for_profile, PortfolioRequestPayload};
pub const CHANGED: &str = "stock-market:changed";

pub fn spawn_worker(
    app: AppHandle,
    context: Arc<ServiceContext>,
) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let network_ready = Instant::now() + Duration::from_secs(10);
        let mut tick = interval(Duration::from_secs(3));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            let manual = tokio::select! {
                _ = tick.tick() => false,
                _ = context.stock_market_refresh.notified() => true,
            };
            if !context.is_active() {
                break;
            }
            if let Err(error) = deliver_pending(&app, &context).await {
                log::debug!("Market notification delivery failed: {error}");
            }
            let Ok(clock) = context.stock_market.clock() else {
                continue;
            };
            let now = Utc::now().timestamp();
            if clock
                .moex_retry_after
                .is_some_and(|deadline| deadline > now)
            {
                continue;
            }
            if !manual {
                if Instant::now() < network_ready
                    || clock.next_attempt().is_some_and(|due| due > now)
                {
                    continue;
                }
            }
            let report = crate::portfolio_jobs::run_portfolio_request(
                &app,
                &context,
                PortfolioRequestPayload::builder()
                    .market_sync_mode(MarketSyncMode::Incremental { asset_ids: None })
                    .build(),
            )
            .await;
            if !context.is_active() {
                break;
            }
            let market_result = report
                .and_then(|report| report.market_sync)
                .and_then(Result::ok);
            let failed = market_result.as_ref().is_none_or(|result| {
                result.failed > 0
                    || result.moex_live_failures > 0
                    || result
                        .skipped_reasons
                        .iter()
                        .any(|(_, reason)| matches!(reason, AssetSkipReason::TooManyErrors))
            });
            let retry_after = market_result
                .as_ref()
                .and_then(|result| result.moex_retry_after);
            let references = market_result
                .map(|result| result.moex_references)
                .unwrap_or_default();
            if context
                .stock_market
                .record_cycle(Utc::now(), !manual, failed, retry_after, references)
                .await
                .is_err()
            {
                log::warn!("Could not record Stock Portfolio refresh result");
            }
            let _ = emit_for_profile(&app, &context, CHANGED, ());
        }
    })
}

async fn deliver_pending(
    app: &AppHandle,
    context: &ServiceContext,
) -> wealthfolio_core::Result<()> {
    while context.is_active() {
        let Some(event) = context.stock_market.pending_event()? else {
            break;
        };
        let id = event.id;
        let app_id = app.config().identifier.clone();
        let profile = context.profile_id.simple().to_string();
        let group: String = format!("market-{profile}").chars().take(16).collect();
        let russian = context
            .settings_service()
            .get_settings()
            .map_or(true, |settings| settings.language == "ru");
        let submitted = tokio::task::spawn_blocking(move || {
            let (title, message) = notification_text(event, russian);
            crate::windows_toast::show(&app_id, &group, &format!("{id:x}"), &title, &message)
                .is_ok()
        })
        .await
        .unwrap_or(false);
        context
            .stock_market
            .record_notification(id, submitted)
            .await?;
        let _ = emit_for_profile(app, context, CHANGED, ());
    }
    Ok(())
}

fn notification_text(event: MarketEvent, russian: bool) -> (String, String) {
    if let (Some(ticker), Some(change_bp)) = (event.ticker, event.change_bp) {
        let change = format!("{:+.2}", f64::from(change_bp) / 100.0);
        let (change, message) = if russian {
            (
                change.replace('.', ","),
                "Изменение цены к предыдущему закрытию на Мосбирже.",
            )
        } else {
            (
                change,
                "Price change from the previous Moscow Exchange close.",
            )
        };
        return (format!("{ticker} · {change} %"), message.into());
    }
    if russian {
        (
            "Не удалось обновить котировки".into(),
            "Доступны сохранённые цены. Stock Portfolio повторит попытку.".into(),
        )
    } else {
        (
            "Could not refresh quotes".into(),
            "Saved prices are available. Stock Portfolio will try again.".into(),
        )
    }
}
