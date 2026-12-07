use tauri::AppHandle;
use wealthfolio_core::stock_market::StockMarketSettings;
use wealthfolio_storage_sqlite::stock_market::StockMarketStatus;

use crate::events::emit_for_profile;
use crate::profiles::ProfileAccess;
use crate::stock_market::CHANGED;

#[tauri::command]
pub async fn get_stock_market_status(profile: ProfileAccess) -> Result<StockMarketStatus, String> {
    Ok(profile.context()?.stock_market.status()?)
}

#[tauri::command]
pub async fn save_stock_market_settings(
    app: AppHandle,
    profile: ProfileAccess,
    settings: StockMarketSettings,
) -> Result<(), String> {
    let context = profile.context()?;
    context.stock_market.save_settings(settings).await?;
    let _ = emit_for_profile(&app, &context, CHANGED, ());
    Ok(())
}

#[tauri::command]
pub fn refresh_stock_market(profile: ProfileAccess) -> Result<(), String> {
    profile.context()?.stock_market_refresh.notify_one();
    Ok(())
}
