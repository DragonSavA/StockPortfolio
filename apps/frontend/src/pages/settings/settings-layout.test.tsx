import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useEffect } from "react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import copy from "@/i18n/locales/en/settings.json";
import forkCopy from "@/i18n/locales/en/stock-portfolio.json";
import { StockPortfolioModeProvider } from "@/features/stock-portfolio/mode";
import {
  isMoexSearchPriorityEnabled,
  MOEX_SEARCH_PRIORITY_PREFERENCE,
} from "@/features/stock-portfolio/security-search";
import GeneralSettingsPage from "./general/general-page";
import SettingsLayout from "./settings-layout";

const mocks = vi.hoisted(() => ({
  platform: { isTauri: true, isMobile: false },
  stockPortfolio: false,
}));
vi.mock("@/features/stock-portfolio/build", () => ({
  get isStockPortfolioBuild() {
    return mocks.stockPortfolio;
  },
}));
vi.mock("./general/currency-settings", () => ({ BaseCurrencySettings: () => null }));
vi.mock("./general/language-region-settings", () => ({ LanguageRegionSettings: () => null }));
vi.mock("./general/return-method-settings", () => ({
  ReturnMethodSettings: () => <div data-testid="return-method" />,
}));
vi.mock("./general/exchange-rates/exchange-rates-settings", () => ({
  ExchangeRatesSettings: () => null,
}));
vi.mock("./general/database-encryption-settings", () => ({
  DatabaseEncryptionSettings: () => null,
}));
vi.mock("./general/auto-update-settings", () => ({ AutoUpdateSettings: () => null }));
// The real usePlatform asks Tauri for platform info, which jsdom lacks.
vi.mock("@/hooks/use-platform", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/hooks/use-platform")>()),
  usePlatform: () => mocks.platform,
}));

const initialWidth = window.innerWidth;
let mounts = 0;

function CountingPage() {
  useEffect(() => {
    mounts += 1;
  }, []);
  return <div data-testid="settings-page" />;
}

function renderAt(path: string, width: number) {
  window.innerWidth = width;
  mounts = 0;
  const queryClient = new QueryClient();
  return render(
    <QueryClientProvider client={queryClient}>
      <StockPortfolioModeProvider>
        <MemoryRouter initialEntries={[path]}>
          <Routes>
            <Route path="/settings" element={<SettingsLayout />}>
              <Route index element={<CountingPage />} />
              <Route path="connect" element={<CountingPage />} />
              <Route path="general" element={<GeneralSettingsPage />} />
            </Route>
          </Routes>
        </MemoryRouter>
      </StockPortfolioModeProvider>
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  mocks.platform = { isTauri: true, isMobile: false };
  mocks.stockPortfolio = false;
  localStorage.removeItem("stock-portfolio.advanced-mode");
  localStorage.removeItem(MOEX_SEARCH_PRIORITY_PREFERENCE);
});

afterEach(() => {
  window.innerWidth = initialWidth;
});

describe("SettingsLayout", () => {
  // Regression: a second, CSS-hidden copy of the page opened its dialogs twice.
  it.each([
    ["desktop", 1280],
    ["phone", 390],
  ])("mounts a settings page once on %s", (_, width) => {
    renderAt("/settings/connect", width);

    expect(screen.getAllByTestId("settings-page")).toHaveLength(1);
    expect(mounts).toBe(1);
  });

  it("keeps the page mounted when the window crosses the breakpoint", () => {
    renderAt("/settings/connect", 1280);

    act(() => {
      window.innerWidth = 390;
      window.dispatchEvent(new Event("resize"));
    });

    expect(screen.getAllByTestId("settings-page")).toHaveLength(1);
    expect(mounts).toBe(1);
  });

  it("shows the settings list instead of the index page on phones", () => {
    renderAt("/settings", 390);

    expect(screen.queryByTestId("settings-page")).not.toBeInTheDocument();
    expect(mounts).toBe(0);
  });

  // The MCP server ships with the desktop app and the web server, not the phone apps.
  it.each([
    ["the desktop app", 1280, true, false, true],
    ["the web app on a phone", 390, false, true, true],
    ["the phone app", 390, true, true, false],
  ])("lists AI Agent Access in %s", (_, width, isTauri, isMobile, listed) => {
    mocks.platform = { isTauri, isMobile };
    renderAt("/settings", width);

    expect(screen.getByText(copy.nav.items.ai_providers)).toBeInTheDocument();
    if (listed) {
      expect(screen.getByText(copy.nav.items.agent_access)).toBeInTheDocument();
    } else {
      expect(screen.queryByText(copy.nav.items.agent_access)).not.toBeInTheDocument();
    }
  });
});

it("restores the full settings through the fork's persistent advanced mode", () => {
  mocks.stockPortfolio = true;
  const { unmount } = renderAt("/settings/general", 1280);
  const mode = () => screen.getByRole("switch", { name: forkCopy.settings.advancedMode });

  expect(mode()).not.toBeChecked();
  expect(screen.getByText(copy.nav.items.appearance)).toBeVisible();
  expect(screen.getByText(copy.nav.items.accounts)).toBeVisible();
  expect(screen.getByRole("link", { name: copy.nav.items.about })).toBeVisible();
  expect(screen.queryByText(copy.nav.sections.connections)).not.toBeInTheDocument();
  expect(screen.queryByTestId("return-method")).not.toBeInTheDocument();

  fireEvent.click(mode());
  expect(mode()).toBeChecked();
  expect(screen.getByText(copy.nav.items.market_data)).toBeVisible();
  expect(screen.getByText(copy.nav.items.addons)).toBeVisible();
  expect(screen.getByTestId("return-method")).toBeVisible();

  unmount();
  renderAt("/settings/general", 1280);
  expect(mode()).toBeChecked();

  fireEvent.click(mode());
  expect(mode()).not.toBeChecked();
  expect(screen.queryByText(copy.nav.items.market_data)).not.toBeInTheDocument();
  expect(screen.queryByTestId("return-method")).not.toBeInTheDocument();
});

it("persists the MOEX search preference across settings visits", () => {
  mocks.stockPortfolio = true;
  const { unmount } = renderAt("/settings/general", 1280);
  const priority = () => screen.getByRole("switch", { name: forkCopy.settings.moexSearchPriority });

  expect(priority()).toBeChecked();
  expect(isMoexSearchPriorityEnabled()).toBe(true);
  fireEvent.click(priority());
  expect(isMoexSearchPriorityEnabled()).toBe(false);

  unmount();
  renderAt("/settings/general", 1280);
  expect(priority()).not.toBeChecked();
  fireEvent.click(priority());
  expect(isMoexSearchPriorityEnabled()).toBe(true);
});
