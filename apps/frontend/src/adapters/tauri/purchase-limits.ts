import type { PurchaseLimitStatus, PurchaseWindowHours } from "../types";
import { invoke } from "./core";

export function getStockPurchaseLimits() {
  return invoke<PurchaseLimitStatus>("get_stock_purchase_limits");
}

export function lowerStockPurchaseLimit(
  hours: PurchaseWindowHours,
  limitMinor: number,
  currency: string,
) {
  return invoke<void>("lower_stock_purchase_limit", { hours, limitMinor, currency });
}

export function acknowledgeStockPurchaseAlert(id: string) {
  return invoke<void>("acknowledge_stock_purchase_alert", { id });
}
