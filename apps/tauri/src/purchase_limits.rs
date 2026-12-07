use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tauri::{AppHandle, Manager};
use tokio::time::{interval, MissedTickBehavior};
use wealthfolio_core::purchase_limits::PurchaseLimitStatus;

use crate::context::ServiceContext;

pub fn spawn_monitor(
    handle: AppHandle,
    context: Arc<ServiceContext>,
) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let started_at = Utc::now();
        let mut tick = interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut last_status: Option<PurchaseLimitStatus> = None;
        let mut read_failed = false;
        loop {
            tick.tick().await;
            if !context.is_active() {
                break;
            }
            let (status, notification) = match context.purchase_limits.poll(true).await {
                Ok(snapshot) => snapshot,
                Err(_) => {
                    if !read_failed {
                        log::warn!("Stock purchase limit monitor could not read its state");
                    }
                    read_failed = true;
                    continue;
                }
            };
            read_failed = false;
            if !context.is_active() {
                break;
            }
            if last_status.as_ref() != Some(&status)
                && crate::events::emit_for_profile(&handle, &context, "purchase-limits:changed", ())
                    .is_ok()
            {
                last_status = Some(status);
            }
            if let Some(alert) = notification {
                if alert.occurred_at > started_at {
                    reveal_warning(&handle);
                }
                let app_id = handle.config().identifier.clone();
                let id = alert.id.clone();
                let russian = context
                    .settings_service()
                    .get_settings()
                    .map_or(true, |settings| settings.language == "ru");
                let submitted =
                    tokio::task::spawn_blocking(move || notify_windows(&app_id, &id, russian))
                        .await
                        .is_ok_and(|result| result.is_ok());
                if !submitted {
                    log::warn!("Windows refused a Stock Portfolio purchase limit notification");
                }
                if let Err(_error) = context
                    .purchase_limits
                    .record_notification(alert.id, submitted)
                    .await
                {
                    log::warn!("Could not record the Windows notification result");
                }
            }
        }
    })
}

fn reveal_warning(handle: &AppHandle) {
    if let Some(main) = handle.get_webview_window("main") {
        if main.is_minimized().unwrap_or(false) || !main.is_visible().unwrap_or(false) {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
    }
}

fn notify_windows(app_id: &str, id: &str, russian: bool) -> windows::core::Result<()> {
    let tag: String = id.chars().take(16).collect();
    let (title, message) = if russian {
        (
            "Превышен лимит покупок",
            "Суммы и периоды указаны в Stock Portfolio.",
        )
    } else {
        (
            "Purchase limit exceeded",
            "Open Stock Portfolio for amounts and periods.",
        )
    };
    crate::windows_toast::show(app_id, "purchase-limits", &tag, title, message)
}
