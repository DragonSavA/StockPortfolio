import { expect, it } from "vitest";
import type { SymbolSearchResult } from "@/lib/types";
import { prioritizeMoexSearchResults } from "./security-search";

function result(symbol: string, fields: Partial<SymbolSearchResult> = {}): SymbolSearchResult {
  return {
    symbol,
    exchange: "",
    index: "",
    score: 0,
    shortName: symbol,
    longName: symbol,
    quoteType: "EQUITY",
    typeDisplay: "Equity",
    ...fields,
  };
}

it("leads with exact MOEX listings and keeps the relative order of other exchanges", () => {
  const nasdaq = result("SBER", { exchangeMic: "XNAS", isExisting: true, score: 100 });
  const russianFund = result("SBFR", { canonicalExchangeMic: "MISX", isExisting: true });
  const sber = result("SBER", { providerId: "MOEX", score: 1 });
  const london = result("SBER.L", { exchangeMic: "XLON", score: 9 });
  const original = [nasdaq, russianFund, sber, london];

  expect(prioritizeMoexSearchResults(original, " sber ")).toEqual([
    sber,
    russianFund,
    nasdaq,
    london,
  ]);
  expect(original[0]).toBe(nasdaq);
});

it("ranks the ISS exact ISIN match above MOEX text matches", () => {
  const textMatch = result("FUND", {
    canonicalExchangeMic: "MISX",
    providerId: "MOEX",
    score: 0,
  });
  const exactMatch = result("AFLT", { dataSource: "MOEX", score: 1 });

  expect(prioritizeMoexSearchResults([textMatch, exactMatch], "RU0009062285")).toEqual([
    exactMatch,
    textMatch,
  ]);
});
