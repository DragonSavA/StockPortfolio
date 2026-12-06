use std::sync::Arc;
use std::time::Duration;

use tauri::AppHandle;
use tokio::time::{interval, MissedTickBehavior};
use wealthfolio_core::assets::finrange::{FinrangeClient, FinrangeDetails, INDUSTRY_TAXONOMY};
use wealthfolio_core::events::DomainEvent;

use crate::context::ServiceContext;
use crate::events::{emit_for_profile, ASSET_LOGOS_CHANGED};

pub fn spawn_worker(
    handle: AppHandle,
    context: Arc<ServiceContext>,
) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let Ok(client) = FinrangeClient::new() else {
            log::warn!("Finrange client could not be initialized");
            return;
        };
        let mut tick = interval(Duration::from_secs(2));
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if !context.is_active() {
                break;
            }
            let pending = match context.finrange.next_pending() {
                Ok(Some(pending)) => pending,
                Ok(None) => continue,
                Err(_) => {
                    log::warn!("Finrange worker could not read its pending assets");
                    break;
                }
            };
            let details = match pending.ticker.as_deref() {
                Some(ticker) if pending.fetch_logo || pending.fetch_industry => {
                    match client
                        .lookup(
                            &pending.asset_id,
                            ticker,
                            pending.fetch_logo,
                            pending.fetch_industry,
                        )
                        .await
                    {
                        Ok(details) => details,
                        Err(_) => {
                            log::debug!("Finrange lookup failed");
                            FinrangeDetails::default()
                        }
                    }
                }
                _ => FinrangeDetails::default(),
            };
            if !context.is_active() {
                break;
            }
            let asset_id = pending.asset_id.clone();
            match context.finrange.finish(pending, details).await {
                Ok(changes) => {
                    if changes.industry {
                        context
                            .domain_event_sink
                            .emit(DomainEvent::asset_classifications_changed(
                                vec![asset_id],
                                vec![INDUSTRY_TAXONOMY.to_string()],
                            ));
                    }
                    if changes.logo {
                        let _ = emit_for_profile(&handle, &context, ASSET_LOGOS_CHANGED, ());
                    }
                }
                Err(_) => log::warn!("Finrange worker could not save asset details"),
            }
        }
    })
}
