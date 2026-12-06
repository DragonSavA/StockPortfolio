import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@/test/render";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import ruAsset from "@/i18n/locales/ru/asset.json";
import ruStockPortfolio from "@/i18n/locales/ru/stock-portfolio.json";
import ruUi from "@/i18n/locales/ru/ui.json";
import type { Quote } from "@/lib/types";
import AssetHistoryCard from "./asset-history-card";
import { needsMoexChartHistory } from "./use-moex-chart-history";

const { fetchHistory } = vi.hoisted(() => ({ fetchHistory: vi.fn() }));
vi.mock("@/adapters", () => ({ fetchMoexChartHistory: fetchHistory, searchActivities: vi.fn() }));
vi.mock("@/features/stock-portfolio/build", () => ({ isStockPortfolioBuild: true }));
vi.mock("@/hooks/use-balance-privacy", () => ({
  useBalancePrivacy: () => ({ isBalanceHidden: false }),
}));
vi.mock("@/hooks/use-sync-market-data", () => ({
  useSyncMarketDataMutation: () => ({ isPending: false, mutate: vi.fn() }),
}));
vi.mock("@/pages/activity/components/activity-date-sheet", () => ({
  ActivityDateSheet: () => null,
}));
vi.mock("@/components/history-chart-symbol", () => ({
  default: ({ data }: { data: { timestamp: string; totalValue: number }[] }) => (
    <output data-testid="quote-chart">
      {data.map((point) => point.timestamp + " " + point.totalValue).join(" | ")}
    </output>
  ),
}));

function quote(date: string, close: number): Quote {
  return {
    id: date,
    assetId: "gazp-asset",
    timestamp: date + "T00:00:00Z",
    createdAt: date,
    dataSource: "MOEX",
    close,
    open: close,
    high: close,
    low: close,
    adjclose: close,
    volume: 0,
    currency: "RUB",
  };
}

async function renderHistory(canFetchMoexHistory = true) {
  const language = createInstance();
  await language.init({
    lng: "ru",
    resources: { ru: { asset: ruAsset, ui: ruUi, "stock-portfolio": ruStockPortfolio } },
  });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <I18nextProvider i18n={language}>
      <QueryClientProvider client={client}>
        <AssetHistoryCard
          assetId="gazp-asset"
          currency="RUB"
          marketPrice={95}
          quoteHistory={[quote("2026-10-12", 102), quote("2026-12-04", 95)]}
          canFetchMoexHistory={canFetchMoexHistory}
        />
      </QueryClientProvider>
    </I18nextProvider>,
  );
}

beforeEach(() => {
  fetchHistory.mockReset();
  vi.setSystemTime(new Date(2026, 11, 5, 12));
});
afterEach(() => vi.useRealTimers());

it("loads the requested year and preserves stored prices on dates shared with MOEX", async () => {
  let resolveHistory!: (quotes: Quote[]) => void;
  fetchHistory.mockReturnValueOnce(
    new Promise<Quote[]>((resolve) => {
      resolveHistory = resolve;
    }),
  );
  await renderHistory();

  expect(screen.getByText(/за 3 месяца/)).toBeVisible();
  expect(screen.getByTestId("quote-chart")).toHaveTextContent("2026-10-12");
  expect(fetchHistory).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "1Г" }));
  expect(screen.getByRole("status")).toHaveTextContent("Загрузка данных…");
  expect(screen.queryByTestId("quote-chart")).toBeNull();
  await waitFor(() =>
    expect(fetchHistory).toHaveBeenCalledWith("gazp-asset", "2025-12-05", "2026-12-05"),
  );

  resolveHistory([quote("2025-12-05", 140), quote("2026-10-12", 110)]);
  const chart = await screen.findByTestId("quote-chart");
  expect(chart).toHaveTextContent("2025-12-05T00:00:00Z 140");
  expect(chart).toHaveTextContent("2026-10-12T00:00:00Z 102");
  expect(screen.getByText(/за год/)).toBeVisible();
});

it("shows no data when a requested long history is unavailable and restores the short chart", async () => {
  fetchHistory.mockRejectedValueOnce(new Error("ISS unavailable"));
  await renderHistory();
  fireEvent.click(screen.getByRole("button", { name: "Всё" }));
  await waitFor(() =>
    expect(fetchHistory).toHaveBeenCalledWith("gazp-asset", "1970-01-01", "2026-12-05"),
  );
  expect(await screen.findByText(/\(Нет данных\) за всё время/)).toBeVisible();
  expect(screen.queryByTestId("quote-chart")).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "3М" }));
  expect(screen.getByTestId("quote-chart")).toBeVisible();
  expect(fetchHistory).toHaveBeenCalledTimes(1);
});

it("leaves manually priced assets local when changing periods", async () => {
  await renderHistory(false);
  fireEvent.click(screen.getByRole("button", { name: "6М" }));
  expect(screen.getByText(/за 6 месяцев/)).toBeVisible();
  expect(screen.getByTestId("quote-chart")).toBeVisible();
  expect(fetchHistory).not.toHaveBeenCalled();
});

it("reuses stored coverage for bounded ranges and requests all-time history explicitly", () => {
  const local = [quote("2025-01-01", 100), quote("2026-12-04", 95)];
  expect(needsMoexChartHistory("1Y", "2025-12-05", local)).toBe(false);
  expect(needsMoexChartHistory("5Y", "2021-12-05", local)).toBe(true);
  expect(needsMoexChartHistory("ALL", "1970-01-01", local)).toBe(true);
});
