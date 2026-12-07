import { invoke } from "./core";
import type { StockMarketSettings, StockMarketStatus } from "../types";

export function getStockMarketStatus() {
  return invoke<StockMarketStatus>("get_stock_market_status");
}

export function saveStockMarketSettings(settings: StockMarketSettings) {
  return invoke<void>("save_stock_market_settings", { settings });
}

export function refreshStockMarket() {
  return invoke<void>("refresh_stock_market");
}
