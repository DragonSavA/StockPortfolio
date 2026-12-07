import type { SymbolSearchResult } from "@/lib/types";
import { readProfilePreference } from "@/hooks/use-persistent-state";

export const MOEX_SEARCH_PRIORITY_PREFERENCE = "stock-portfolio.prioritize-moex-search";

export function isMoexSearchPriorityEnabled(): boolean {
  try {
    return readProfilePreference(MOEX_SEARCH_PRIORITY_PREFERENCE) !== "false";
  } catch {
    return true;
  }
}

function moexSearchRank(result: SymbolSearchResult, query: string): number {
  const market = result.canonicalExchangeMic ?? result.exchangeMic;
  const fromMoex = (result.providerId ?? result.dataSource) === "MOEX";
  if (market !== "MISX" && !fromMoex) return 0;

  const matchesSymbol = [result.canonicalSymbol, result.providerSymbol, result.symbol].some(
    (symbol) => symbol?.toUpperCase() === query,
  );
  // ISS assigns a positive score to exact SECID and ISIN matches.
  const exact =
    result.exactMatch || matchesSymbol || (fromMoex && !result.isExisting && result.score > 0);
  return exact ? 2 : 1;
}

export function prioritizeMoexSearchResults(
  results: SymbolSearchResult[],
  query: string,
): SymbolSearchResult[] {
  const symbol = query.trim().toUpperCase();
  return [...results].sort((a, b) => moexSearchRank(b, symbol) - moexSearchRank(a, symbol));
}
