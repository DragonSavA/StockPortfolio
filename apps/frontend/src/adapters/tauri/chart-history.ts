import type { Quote } from "@/lib/types";
import { invoke } from "./core";

export function fetchMoexChartHistory(assetId: string, start: string, end: string) {
  return invoke<Quote[]>("fetch_moex_chart_history", { assetId, start, end });
}
