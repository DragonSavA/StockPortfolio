import { fireEvent, render, screen, waitFor } from "@/test/render";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { MemoryRouter } from "react-router-dom";
import { expect, it, vi } from "vitest";

import ruCommon from "@/i18n/locales/ru/common.json";
import ruStock from "@/i18n/locales/ru/stock-portfolio.json";
import StockMarketPage from "./stock-market-page";

const mocks = vi.hoisted(() => ({
  getStockMarketStatus: vi.fn(),
  saveStockMarketSettings: vi.fn(),
  refreshStockMarket: vi.fn(),
}));
vi.mock("@/adapters", () => mocks);

it("saves the chosen interval and Russian decimal threshold and offers a manual refresh", async () => {
  mocks.getStockMarketStatus.mockResolvedValue({
    settings: { intervalHours: 1, thresholdBp: 1000 },
    lastAttempt: null,
    lastSuccess: null,
    nextAttempt: null,
    lastFailed: false,
    events: [],
  });
  const i18n = createInstance();
  await i18n.init({
    lng: "ru",
    resources: { ru: { "stock-portfolio": ruStock, common: ruCommon } },
  });
  render(
    <I18nextProvider i18n={i18n}>
      <QueryClientProvider client={new QueryClient()}>
        <MemoryRouter>
          <StockMarketPage />
        </MemoryRouter>
      </QueryClientProvider>
    </I18nextProvider>,
  );
  const interval = await screen.findByLabelText("Обновлять каждые");
  const threshold = screen.getByLabelText("Порог изменения цены, %");
  expect(interval).toHaveValue("1");
  expect(threshold).toHaveValue("10");
  fireEvent.change(interval, { target: { value: "12" } });
  fireEvent.change(threshold, { target: { value: "12,5" } });
  fireEvent.click(screen.getByRole("button", { name: "Сохранить" }));
  await waitFor(() =>
    expect(mocks.saveStockMarketSettings).toHaveBeenCalledWith({
      intervalHours: 12,
      thresholdBp: 1250,
    }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Обновить сейчас" }));
  await waitFor(() => expect(mocks.refreshStockMarket).toHaveBeenCalled());
});
