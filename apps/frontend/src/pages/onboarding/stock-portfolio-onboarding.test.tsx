import ruCommon from "@/i18n/locales/ru/common.json";
import ruOnboarding from "@/i18n/locales/ru/onboarding.json";
import ruSettings from "@/i18n/locales/ru/settings.json";
import ruStockPortfolio from "@/i18n/locales/ru/stock-portfolio.json";
import { fireEvent, render, screen, waitFor } from "@/test/render";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, expect, it, vi } from "vitest";
import { StockPortfolioOnboarding } from "./stock-portfolio-onboarding";

const mocks = vi.hoisted(() => ({
  completed: false,
  updateSettings: vi.fn(),
  getProviders: vi.fn(),
  updateProvider: vi.fn(),
  refetch: vi.fn(),
  createAccount: vi.fn(),
}));

vi.mock("@/adapters", () => ({
  getMarketDataProviderSettings: mocks.getProviders,
  updateMarketDataProviderSettings: mocks.updateProvider,
  createAccount: mocks.createAccount,
  updateAccount: vi.fn(),
  deleteAccount: vi.fn(),
}));
vi.mock("@/lib/settings-provider", () => ({
  useSettingsContext: () => ({
    settings: { language: "ru", onboardingCompleted: mocks.completed },
    updateSettings: mocks.updateSettings,
  }),
}));
vi.mock("@/hooks/use-platform", () => ({ usePlatform: () => ({ isMobile: false }) }));
vi.mock("@/hooks/use-taxonomies", () => ({ useTaxonomy: () => ({ data: undefined }) }));
vi.mock("@/hooks/use-accounts", () => ({ useAccounts: () => ({ refetch: mocks.refetch }) }));
vi.mock("@/pages/settings/general/timezone-settings", () => ({
  detectBrowserTimezone: () => "Europe/Moscow",
}));

beforeEach(() => {
  vi.clearAllMocks();
  mocks.completed = false;
  mocks.updateSettings.mockImplementation(async ({ onboardingCompleted }) => {
    if (onboardingCompleted) mocks.completed = true;
  });
  mocks.getProviders.mockResolvedValue([{ id: "MOEX", priority: 4, enabled: false }]);
  mocks.updateProvider.mockResolvedValue(undefined);
  mocks.refetch.mockResolvedValue({ data: [], isError: false });
  mocks.createAccount.mockResolvedValue({ id: "test-account" });
});

async function renderOnboarding() {
  const i18n = createInstance();
  await i18n.init({
    lng: "ru",
    fallbackLng: false,
    defaultNS: "common",
    resources: {
      ru: {
        common: ruCommon,
        onboarding: ruOnboarding,
        settings: ruSettings,
        "stock-portfolio": ruStockPortfolio,
      },
    },
  });
  render(
    <I18nextProvider i18n={i18n}>
      <QueryClientProvider client={new QueryClient()}>
        <MemoryRouter initialEntries={["/onboarding"]}>
          <Routes>
            <Route path="/onboarding" element={<StockPortfolioOnboarding />} />
            <Route path="/holdings" element={<h1>Портфель</h1>} />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>
    </I18nextProvider>,
  );
}

it("starts at appearance, enables MOEX, and requires a saved first account", async () => {
  await renderOnboarding();
  expect(screen.getByRole("heading", { name: "Выберите оформление" })).toBeVisible();
  expect(screen.queryByTestId("account-form")).not.toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Продолжить" }));
  const accountForm = await screen.findByTestId("account-form");
  expect(mocks.updateSettings).toHaveBeenCalledExactlyOnceWith({
    baseCurrency: "RUB",
    formattingRegion: "system",
    timezone: "Europe/Moscow",
    language: "ru",
  });
  expect(mocks.updateProvider).toHaveBeenCalledExactlyOnceWith({
    providerId: "MOEX",
    priority: 4,
    enabled: true,
  });
  expect(screen.queryByTestId("account-cancel-button")).not.toBeInTheDocument();
  expect(
    accountForm.closest('[role="dialog"]')?.querySelector('[data-slot="dialog-close"]'),
  ).toBeNull();
  fireEvent.keyDown(accountForm, { key: "Escape" });
  expect(accountForm).toBeVisible();

  fireEvent.change(screen.getByTestId("account-name-input"), {
    target: { value: "Брокерский счёт" },
  });
  fireEvent.click(screen.getByTestId("account-submit-button"));
  expect(await screen.findByRole("heading", { name: "Портфель" })).toBeVisible();
  expect(mocks.createAccount).toHaveBeenCalledOnce();
  expect(mocks.createAccount.mock.calls[0][0]).toMatchObject({
    name: "Брокерский счёт",
    currency: "RUB",
    accountType: "SECURITIES",
    trackingMode: "TRANSACTIONS",
  });
  expect(mocks.updateSettings).toHaveBeenLastCalledWith({ onboardingCompleted: true });
});

it("resumes setup after a previously saved account without making a duplicate", async () => {
  mocks.getProviders.mockResolvedValue([{ id: "MOEX", priority: 4, enabled: true }]);
  mocks.refetch.mockResolvedValue({ data: [{ id: "test-account" }], isError: false });
  await renderOnboarding();

  fireEvent.click(screen.getByRole("button", { name: "Продолжить" }));
  expect(await screen.findByRole("heading", { name: "Портфель" })).toBeVisible();
  expect(mocks.updateProvider).not.toHaveBeenCalled();
  expect(mocks.createAccount).not.toHaveBeenCalled();
  expect(mocks.updateSettings).toHaveBeenLastCalledWith({ onboardingCompleted: true });
});

it("retries saving setup after the first account is already saved", async () => {
  mocks.refetch.mockResolvedValue({ data: [{ id: "test-account" }], isError: false });
  mocks.updateSettings
    .mockImplementationOnce(async () => {})
    .mockRejectedValueOnce(new Error("Write failed"));
  await renderOnboarding();

  fireEvent.click(screen.getByRole("button", { name: "Продолжить" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Счёт сохранён");
  fireEvent.click(screen.getByRole("button", { name: "Повторить" }));
  await waitFor(() => expect(screen.getByRole("heading", { name: "Портфель" })).toBeVisible());
  expect(mocks.createAccount).not.toHaveBeenCalled();
  expect(mocks.updateSettings).toHaveBeenCalledTimes(3);
});
