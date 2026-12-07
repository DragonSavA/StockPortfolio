import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { FormattingProvider } from "@wealthfolio/ui";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { MemoryRouter } from "react-router-dom";
import { expect, it, vi } from "vitest";
import type { PurchaseLimitStatus } from "@/adapters";
import ruStockPortfolio from "@/i18n/locales/ru/stock-portfolio.json";
import { PurchaseLimitWarning } from "./purchase-limit-warning";

const { getStockPurchaseLimits, acknowledgeStockPurchaseAlert, listenPurchaseLimitsChanged } =
  vi.hoisted(() => ({
    getStockPurchaseLimits: vi.fn(),
    acknowledgeStockPurchaseAlert: vi.fn(),
    listenPurchaseLimitsChanged: vi.fn(),
  }));
vi.mock("@/adapters", () => ({
  getStockPurchaseLimits,
  acknowledgeStockPurchaseAlert,
  listenPurchaseLimitsChanged,
}));

it("keeps the active warning after acknowledgement and clears it on a later refresh", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "ru", resources: { ru: { "stock-portfolio": ruStockPortfolio } } });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const limit = { hours: 24 as const, limitMinor: 2_500_000, spent: "26000", exceeded: true };
  let status: PurchaseLimitStatus = {
    rublesPerCurrency: {},
    missingCurrencies: [],
    limits: [limit],
    unreadAlert: { id: "alert-1", occurredAt: "2026-12-05T21:15:00Z", windows: [limit] },
  };
  getStockPurchaseLimits.mockImplementation(() => Promise.resolve(status));
  acknowledgeStockPurchaseAlert.mockImplementation(() => {
    status = { ...status, unreadAlert: null };
    return Promise.resolve();
  });
  const notify = vi.fn<() => void>();
  listenPurchaseLimitsChanged.mockImplementation((handler: () => void) => {
    notify.mockImplementation(handler);
    return Promise.resolve(vi.fn());
  });

  render(
    <I18nextProvider i18n={i18n}>
      <FormattingProvider locale="ru-RU">
        <QueryClientProvider client={client}>
          <MemoryRouter>
            <PurchaseLimitWarning />
          </MemoryRouter>
        </QueryClientProvider>
      </FormattingProvider>
    </I18nextProvider>,
  );
  const dialog = await screen.findByRole("alertdialog", { name: "Превышен лимит покупок" });
  expect(dialog).toHaveTextContent("Последние 24 часа");
  await userEvent.click(screen.getByRole("button", { name: "Понятно" }));
  expect(acknowledgeStockPurchaseAlert).toHaveBeenCalledWith("alert-1", expect.any(Object));
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(screen.getByRole("alert")).toHaveTextContent("Превышен лимит покупок");

  status = { ...status, limits: [{ ...limit, spent: "0", exceeded: false }], unreadAlert: null };
  notify();
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
});
