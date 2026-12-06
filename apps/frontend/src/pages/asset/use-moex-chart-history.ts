import { useMemo } from "react";
import { fetchMoexChartHistory } from "@/adapters";
import { isStockPortfolioBuild } from "@/features/stock-portfolio/build";
import type { Quote, TimePeriod } from "@/lib/types";
import { useQuery } from "@tanstack/react-query";

const LONG_PERIODS = new Set<TimePeriod>(["6M", "YTD", "1Y", "5Y", "ALL"]);
const ALL_HISTORY_START = "1970-01-01";
const EMPTY_QUOTES: Quote[] = [];

export function needsMoexChartHistory(
  period: TimePeriod,
  start: string | undefined,
  storedQuotes: Quote[],
): boolean {
  if (!LONG_PERIODS.has(period) || !start) return false;
  return period === "ALL" || !storedQuotes.some((quote) => quote.timestamp.slice(0, 10) <= start);
}

/** Preserve the database's price choice when a downloaded and stored bar share a day. */
export function mergeChartHistory(fetched: Quote[], stored: Quote[]): Quote[] {
  const byDay = new Map<string, Quote>();
  for (const quote of [...fetched, ...stored]) {
    byDay.set(quote.timestamp.slice(0, 10), quote);
  }
  return [...byDay.values()];
}

export function useMoexChartHistory({
  assetId,
  canFetch,
  period,
  start,
  end,
  storedQuotes,
}: {
  assetId: string;
  canFetch: boolean;
  period: TimePeriod;
  start: string | undefined;
  end: string | undefined;
  storedQuotes: Quote[];
}) {
  const from = period === "ALL" ? ALL_HISTORY_START : start;
  const needsHistory =
    isStockPortfolioBuild &&
    canFetch &&
    !!assetId &&
    !!end &&
    needsMoexChartHistory(period, from, storedQuotes);
  const remote = useQuery({
    queryKey: ["moex-chart-history", assetId, from, end],
    queryFn: () => (from && end ? fetchMoexChartHistory(assetId, from, end) : []),
    enabled: needsHistory,
    staleTime: 10 * 60_000,
    refetchOnWindowFocus: false,
    networkMode: "always",
    retry: false,
  });
  const fetched = remote.isError ? undefined : remote.data;
  const quotes = useMemo(() => {
    if (!needsHistory) return storedQuotes;
    return fetched?.length ? mergeChartHistory(fetched, storedQuotes) : EMPTY_QUOTES;
  }, [fetched, needsHistory, storedQuotes]);
  return { isLoading: needsHistory && remote.isPending, quotes };
}
