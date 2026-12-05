import { getMarketDataProviderSettings } from "@/adapters";
import { stockPortfolioIcon, STOCK_PORTFOLIO_NAME } from "@/features/stock-portfolio/branding";
import { useAccounts } from "@/hooks/use-accounts";
import { useSettingsContext } from "@/lib/settings-provider";
import { AccountForm } from "@/pages/settings/accounts/components/account-form";
import { detectBrowserTimezone } from "@/pages/settings/general/timezone-settings";
import { useUpdateMarketDataProviderSettings } from "@/pages/settings/market-data/use-market-data-settings";
import { useMutation } from "@tanstack/react-query";
import { Button } from "@wealthfolio/ui/components/ui/button";
import { Dialog, DialogContent } from "@wealthfolio/ui/components/ui/dialog";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Navigate } from "react-router-dom";
import { OnboardingAppearance } from "./onboarding-appearance";

type Step = "appearance" | "account" | "finish";

export function StockPortfolioOnboarding() {
  const { t } = useTranslation();
  const { settings, updateSettings } = useSettingsContext();
  const { refetch: refetchAccounts } = useAccounts({ filterActive: false, includeArchived: true });
  const { mutateAsync: saveProvider } = useUpdateMarketDataProviderSettings();
  const [step, setStep] = useState<Step>("appearance");
  const [canContinue, setCanContinue] = useState(false);

  const finish = useMutation({
    mutationFn: () => updateSettings({ onboardingCompleted: true }),
  });
  function finishSetup() {
    setStep("finish");
    finish.mutate();
  }

  const prepare = useMutation({
    mutationFn: async () => {
      await updateSettings({
        baseCurrency: "RUB",
        formattingRegion: "system",
        timezone: detectBrowserTimezone(),
        language: "ru",
      });
      const providers = await getMarketDataProviderSettings();
      const moex = providers.find((provider) => provider.id === "MOEX");
      if (!moex) throw new Error("Missing built-in MOEX provider");
      if (!moex.enabled) {
        await saveProvider({ providerId: moex.id, priority: moex.priority, enabled: true });
      }

      const { data: accounts, isError } = await refetchAccounts();
      if (isError || !accounts) throw new Error("Could not check the first account");
      return accounts.length > 0;
    },
    onSuccess: (hasAccount) => {
      if (hasAccount) finishSetup();
      else setStep("account");
    },
  });

  if (settings?.onboardingCompleted) return <Navigate to="/holdings" replace />;

  if (step === "account") {
    return (
      <Dialog open>
        <DialogContent showCloseButton={false} className="max-w-3xl p-0">
          <AccountForm
            allowCancel={false}
            defaultValues={{
              name: "",
              accountType: "SECURITIES",
              currency: "RUB",
              trackingMode: "TRANSACTIONS",
              isActive: true,
              isDefault: true,
            }}
            onSuccess={finishSetup}
          />
        </DialogContent>
      </Dialog>
    );
  }

  if (step === "finish") {
    return (
      <div className="flex min-h-full flex-col items-center justify-center gap-4 p-6 text-center">
        {finish.isError ? (
          <>
            <p role="alert">{t("stock-portfolio:onboarding.finishFailed")}</p>
            <Button onClick={() => finish.mutate()}>{t("common:retry")}</Button>
          </>
        ) : (
          <p role="status">{t("stock-portfolio:onboarding.finishing")}</p>
        )}
      </div>
    );
  }

  function continueSetup() {
    if (!prepare.isPending) prepare.mutate();
  }

  return (
    <div className="onboarding-page flex min-h-full flex-col items-center px-4 sm:px-6">
      <header className="flex flex-col items-center gap-2 pt-5 pb-3">
        <img src={stockPortfolioIcon} alt={STOCK_PORTFOLIO_NAME} className="size-12" />
        <h1 className="text-xl font-semibold">{t("stock-portfolio:onboarding.appearanceTitle")}</h1>
      </header>
      <div className="flex w-full max-w-4xl flex-1 items-center justify-center py-4">
        <OnboardingAppearance onNext={continueSetup} onValidityChange={setCanContinue} />
      </div>
      <footer className="bg-background sticky bottom-0 flex w-full max-w-4xl items-center justify-end gap-3 py-4">
        {prepare.isError && (
          <p className="text-destructive text-sm" role="alert">
            {t("stock-portfolio:onboarding.preparationFailed")}
          </p>
        )}
        <Button
          data-testid="onboarding-continue-button"
          onClick={continueSetup}
          disabled={!canContinue || prepare.isPending}
        >
          {t("onboarding:buttons.continue")}
        </Button>
      </footer>
    </div>
  );
}
