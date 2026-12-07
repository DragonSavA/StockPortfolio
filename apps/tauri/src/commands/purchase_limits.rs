use crate::profiles::ProfileAccess;
use wealthfolio_core::purchase_limits::PurchaseLimitStatus;

#[tauri::command]
pub async fn get_stock_purchase_limits(
    state: ProfileAccess,
) -> Result<PurchaseLimitStatus, String> {
    Ok(state.context()?.purchase_limits.status().await?)
}

#[tauri::command]
pub async fn lower_stock_purchase_limit(
    state: ProfileAccess,
    hours: i32,
    limit_minor: i32,
    currency: Option<String>,
) -> Result<(), String> {
    Ok(state
        .context()?
        .purchase_limits
        .lower_limit(
            hours,
            limit_minor,
            currency.unwrap_or_else(|| "RUB".to_string()),
        )
        .await?)
}

#[tauri::command]
pub async fn acknowledge_stock_purchase_alert(
    state: ProfileAccess,
    id: String,
) -> Result<(), String> {
    Ok(state.context()?.purchase_limits.acknowledge(id).await?)
}
