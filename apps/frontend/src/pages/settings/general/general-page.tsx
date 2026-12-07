import { Separator } from "@wealthfolio/ui/components/ui/separator";
import { Switch } from "@wealthfolio/ui/components/ui/switch";
import { isStockPortfolioBuild } from "@/features/stock-portfolio/build";
import { useStockPortfolioMode } from "@/features/stock-portfolio/mode";
import { MOEX_SEARCH_PRIORITY_PREFERENCE } from "@/features/stock-portfolio/security-search";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useQueryClient } from "@tanstack/react-query";
import { useId } from "react";
import { useTranslation } from "react-i18next";
import { usePlatform } from "@/hooks/use-platform";
import { SettingsHeader } from "../settings-header";
import { AutoUpdateSettings } from "./auto-update-settings";
import { BaseCurrencySettings } from "./currency-settings";
import { DatabaseEncryptionSettings } from "./database-encryption-settings";
import { ExchangeRatesSettings } from "./exchange-rates/exchange-rates-settings";
import { LanguageRegionSettings } from "./language-region-settings";
import { ReturnMethodSettings } from "./return-method-settings";

function MoexSearchSettings() {
  const { t } = useTranslation();
  const id = useId();
  const queryClient = useQueryClient();
  const [enabled, setEnabled] = usePersistentState(MOEX_SEARCH_PRIORITY_PREFERENCE, true);

  return (
    <div className="flex items-center justify-between gap-4">
      <div className="space-y-1">
        <label htmlFor={id} className="text-sm font-medium">
          {t("stock-portfolio:settings.moexSearchPriority")}
        </label>
        <p id={`${id}-description`} className="text-muted-foreground text-sm">
          {t("stock-portfolio:settings.moexSearchPriorityDescription")}
        </p>
      </div>
      <Switch
        id={id}
        aria-describedby={`${id}-description`}
        checked={enabled}
        onCheckedChange={(checked) => {
          setEnabled(checked);
          void queryClient.invalidateQueries({
            predicate: ({ queryKey }) =>
              ["ticker-search", "symbol-ticker-search", "benchmark-ticker-search"].some(
                (key) => key === queryKey[0],
              ),
          });
        }}
      />
    </div>
  );
}

export default function GeneralSettingsPage() {
  const { t } = useTranslation();
  const { isMobile } = usePlatform();
  const { advancedMode, setAdvancedMode, isBasicMode } = useStockPortfolioMode();
  const modeId = useId();

  return (
    <div className="space-y-6">
      <SettingsHeader
        heading={t("settings:nav.items.general")}
        text={t("settings:general_page_description")}
      />
      <Separator />
      {isStockPortfolioBuild && (
        <div className="flex items-center justify-between gap-4">
          <div className="space-y-1">
            <label htmlFor={modeId} className="text-sm font-medium">
              {t("stock-portfolio:settings.advancedMode")}
            </label>
            <p id={`${modeId}-description`} className="text-muted-foreground text-sm">
              {t("stock-portfolio:settings.advancedModeDescription")}
            </p>
          </div>
          <Switch
            id={modeId}
            aria-describedby={`${modeId}-description`}
            checked={advancedMode}
            onCheckedChange={setAdvancedMode}
          />
        </div>
      )}
      {isStockPortfolioBuild && <MoexSearchSettings />}
      <BaseCurrencySettings />
      <LanguageRegionSettings />
      {!isBasicMode && (
        <>
          <div className="pt-6">
            <ReturnMethodSettings />
          </div>
          <div className="pt-6">
            <ExchangeRatesSettings />
          </div>
          <div className="pt-6">
            <DatabaseEncryptionSettings />
          </div>
        </>
      )}
      {!isMobile && (
        <div className="pt-6">
          <AutoUpdateSettings />
        </div>
      )}
    </div>
  );
}
