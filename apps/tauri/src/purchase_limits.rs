use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tauri::{AppHandle, Manager};
use tokio::time::{interval, MissedTickBehavior};
use wealthfolio_core::purchase_limits::PurchaseLimitStatus;
use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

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
                let submitted = tokio::task::spawn_blocking(move || notify_windows(&app_id, &id))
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

fn notify_windows(app_id: &str, id: &str) -> windows::core::Result<()> {
    // WinRT is initialized on this blocking worker thread for the call's lifetime.
    struct Apartment;
    impl Drop for Apartment {
        #[allow(unsafe_code, reason = "Closing the WinRT apartment requires FFI")]
        fn drop(&mut self) {
            // SAFETY: The guard is created after successful initialization and
            // dropped on the same thread, after all WinRT objects.
            unsafe { RoUninitialize() };
        }
    }
    #[allow(unsafe_code, reason = "Opening the WinRT apartment requires FFI")]
    let _apartment = unsafe {
        // SAFETY: The guard balances every successful initialization on this
        // thread, including when its multithreaded apartment already exists.
        RoInitialize(RO_INIT_MULTITHREADED)?;
        Apartment
    };

    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(
        r#"<toast><visual><binding template="ToastGeneric"><text>Превышен лимит покупок</text><text>Суммы и периоды указаны в Stock Portfolio.</text></binding></visual></toast>"#,
    ))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    // Windows replaces the notification with the same tag if the process
    // stopped after Show() but before recording the result in SQLite.
    let tag: String = id.chars().take(16).collect();
    toast.SetTag(&HSTRING::from(tag))?;
    toast.SetGroup(&HSTRING::from("purchase-limits"))?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))?;
    notifier.Show(&toast)
}
