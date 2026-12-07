import { useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { getCurrencyDisplayName, useNumericDraft } from "@wealthfolio/ui";
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@wealthfolio/ui/components/ui/alert-dialog";
import { Button } from "@wealthfolio/ui/components/ui/button";
import { Input } from "@wealthfolio/ui/components/ui/input";
import { Label } from "@wealthfolio/ui/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@wealthfolio/ui/components/ui/select";
import { Separator } from "@wealthfolio/ui/components/ui/separator";
import { Spinner } from "@wealthfolio/ui/components/ui/spinner";
import { lowerStockPurchaseLimit, type PurchaseLimit, type PurchaseWindowHours } from "@/adapters";
import {
  purchaseLimitsQueryKey,
  purchaseWindowLabel,
  usePurchaseLimitCurrency,
  usePurchaseLimits,
} from "@/features/stock-portfolio/purchase-limits";
import { SettingsHeader } from "../settings-header";

interface LowerLimitDialogProps {
  limit: PurchaseLimit;
  currency: string;
  rate: number;
  formatRubles: (rubles: string | number) => string;
  onClose: () => void;
}

function LowerLimitDialog({ limit, currency, rate, formatRubles, onClose }: LowerLimitDialogProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const digits = currency === "JPY" ? 0 : 2;
  const draft = useNumericDraft(undefined, { maximumFractionDigits: digits });
  const result = draft.result;
  const minor = result.status === "valid" ? Math.round(result.value * 100) : 0;
  const canLower =
    result.status === "valid" &&
    minor > 0 &&
    minor / 100 === result.value &&
    Math.floor(minor * rate) < limit.limitMinor;
  const save = useMutation({
    mutationFn: () => lowerStockPurchaseLimit(limit.hours, minor, currency),
    onError: () => queryClient.invalidateQueries({ queryKey: purchaseLimitsQueryKey }),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: purchaseLimitsQueryKey });
      onClose();
    },
  });

  return (
    <AlertDialog open onOpenChange={(open) => !open && !save.isPending && onClose()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t("stock-portfolio:purchaseLimits.lower")}</AlertDialogTitle>
          <AlertDialogDescription>
            {t("stock-portfolio:purchaseLimits.lowerDescription", {
              period: t(purchaseWindowLabel[limit.hours]),
              limit: formatRubles(limit.limitMinor / 100),
            })}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <form
          className="space-y-4"
          onSubmit={(event) => {
            event.preventDefault();
            if (canLower && !save.isPending) save.mutate();
          }}
        >
          <div className="space-y-2">
            <Label htmlFor="stock-purchase-limit-amount">
              {t("stock-portfolio:purchaseLimits.newLimit", { currency })}
            </Label>
            <Input
              id="stock-purchase-limit-amount"
              inputMode="decimal"
              {...draft.inputProps}
              onFocus={(event) => event.target.select()}
              disabled={save.isPending}
            />
            {save.isError && (
              <p className="text-destructive text-sm" role="alert">
                {t("stock-portfolio:purchaseLimits.saveFailed")}
              </p>
            )}
          </div>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={save.isPending}>{t("common:cancel")}</AlertDialogCancel>
            <Button type="submit" disabled={!canLower || save.isPending}>
              {t("stock-portfolio:purchaseLimits.confirmLower")}
            </Button>
          </AlertDialogFooter>
        </form>
      </AlertDialogContent>
    </AlertDialog>
  );
}

export default function PurchaseLimitsPage() {
  const { t, i18n } = useTranslation();
  const { data, isPending, isError, refetch } = usePurchaseLimits();
  const { currency, setCurrency, rate, hasRate, formatRubles } = usePurchaseLimitCurrency(data);
  const currencies = ["RUB", ...Object.keys(data?.rublesPerCurrency ?? {})];
  const [selectedPeriod, setSelectedPeriod] = useState<PurchaseWindowHours>();
  const selected = data?.limits.find((limit) => limit.hours === selectedPeriod);

  return (
    <div className="space-y-6">
      <SettingsHeader heading={t("stock-portfolio:purchaseLimits.title")} />
      <Separator />
      <p className="text-muted-foreground text-sm">
        {t("stock-portfolio:purchaseLimits.description")}{" "}
        {t("stock-portfolio:purchaseLimits.initialEntryExclusions")}
      </p>
      {data && (
        <div className="space-y-2">
          <Label htmlFor="stock-limit-currency">
            {t("stock-portfolio:purchaseLimits.currency")}
          </Label>
          <Select value={currency} onValueChange={(value) => value && setCurrency(value)}>
            <SelectTrigger id="stock-limit-currency" className="w-full sm:w-64">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {currencies.map((code) => (
                <SelectItem key={code} value={code}>
                  {getCurrencyDisplayName(code, i18n.resolvedLanguage ?? i18n.language, t)} ({code})
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          {currency !== "RUB" && (
            <p className="text-muted-foreground text-sm" role="status">
              {hasRate
                ? t("stock-portfolio:purchaseLimits.currencyDescription")
                : t("stock-portfolio:purchaseLimits.currencyUnavailable", { currency })}
            </p>
          )}
          {data.missingCurrencies.length > 0 && (
            <p className="text-muted-foreground text-sm" role="status">
              {t("stock-portfolio:purchaseLimits.missingRates", {
                currencies: data.missingCurrencies.join(", "),
              })}
            </p>
          )}
        </div>
      )}
      {isPending && <Spinner />}
      {isError && (
        <p className="text-destructive flex flex-wrap items-center gap-2 text-sm" role="alert">
          {t("stock-portfolio:purchaseLimits.loadFailed")}
          <Button size="sm" variant="outline" onClick={() => void refetch()}>
            {t("common:retry")}
          </Button>
        </p>
      )}
      <ul className="divide-y rounded-lg border">
        {data?.limits.map((limit) => {
          const period = t(purchaseWindowLabel[limit.hours]);
          return (
            <li key={limit.hours} className="flex flex-wrap items-center justify-between gap-3 p-4">
              <div>
                <h2 className="font-medium">{period}</h2>
                <p className="text-muted-foreground text-sm tabular-nums">
                  {t("stock-portfolio:purchaseLimits.spentOfLimit", {
                    spent: formatRubles(limit.spent),
                    limit: formatRubles(limit.limitMinor / 100),
                  })}
                </p>
                {limit.exceeded && (
                  <p className="text-destructive text-sm">
                    {t("stock-portfolio:purchaseLimits.exceeded")}
                  </p>
                )}
              </div>
              <Button
                size="sm"
                variant="outline"
                disabled={!hasRate || limit.limitMinor <= 1}
                aria-label={t("stock-portfolio:purchaseLimits.lowerPeriod", { period })}
                onClick={() => setSelectedPeriod(limit.hours)}
              >
                {t("stock-portfolio:purchaseLimits.lower")}
              </Button>
            </li>
          );
        })}
      </ul>
      {selected && hasRate && (
        <LowerLimitDialog
          key={`${selected.hours}-${currency}`}
          limit={selected}
          currency={currency}
          rate={rate}
          formatRubles={formatRubles}
          onClose={() => setSelectedPeriod(undefined)}
        />
      )}
    </div>
  );
}
