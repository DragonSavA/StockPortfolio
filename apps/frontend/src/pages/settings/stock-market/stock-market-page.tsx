import { useId, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button, Input, useDateFormatting, useNumberFormatting } from "@wealthfolio/ui";
import { toast } from "sonner";

import { refreshStockMarket, saveStockMarketSettings } from "@/adapters";
import type { StockMarketSettings, StockMarketStatus } from "@/adapters/types";
import { stockMarketQueryKey, useStockMarketStatus } from "@/features/stock-portfolio/stock-market";
import { SettingsHeader } from "../settings-header";

const intervals = [1, 3, 6, 12, 24] as const;

export default function StockMarketPage() {
  const { t } = useTranslation("stock-portfolio");
  const query = useStockMarketStatus();

  return (
    <div className="space-y-6">
      <SettingsHeader heading={t("market.title")} text={t("market.subtitle")} />
      {query.isError && <p role="alert">{t("market.readError")}</p>}
      {query.isPending && <p role="status">{t("market.loading")}</p>}
      {query.data && (
        <MarketSettings key={JSON.stringify(query.data.settings)} status={query.data} />
      )}
    </div>
  );
}

function MarketSettings({ status }: { status: StockMarketStatus }) {
  const { t } = useTranslation("stock-portfolio");
  const dates = useDateFormatting();
  const numbers = useNumberFormatting();
  const client = useQueryClient();
  const intervalId = useId();
  const thresholdId = useId();
  const [intervalHours, setIntervalHours] = useState(status.settings.intervalHours);
  const [threshold, setThreshold] = useState(String(status.settings.thresholdBp / 100));
  const thresholdBp = Math.round(Number(threshold.replace(",", ".")) * 100);
  const valid = Number.isFinite(thresholdBp) && thresholdBp >= 1 && thresholdBp <= 100_000;

  const save = useMutation({
    mutationFn: (settings: StockMarketSettings) => saveStockMarketSettings(settings),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: stockMarketQueryKey });
      toast.success(t("market.saved"));
    },
    onError: () => toast.error(t("market.saveError")),
  });
  const refresh = useMutation({
    mutationFn: refreshStockMarket,
    onSuccess: () => toast.success(t("market.requested")),
    onError: () => toast.error(t("market.refreshError")),
  });
  const epoch = (value: number | null) =>
    value === null ? t("market.noRun") : dates.formatDateTime(value * 1000);

  return (
    <div className="space-y-6">
      <form
        className="space-y-4 rounded-lg border p-4"
        onSubmit={(event) => {
          event.preventDefault();
          if (valid) save.mutate({ intervalHours, thresholdBp });
        }}
      >
        <div className="grid gap-4 sm:grid-cols-2">
          <div className="space-y-2">
            <label htmlFor={intervalId} className="text-sm font-medium">
              {t("market.interval")}
            </label>
            <select
              id={intervalId}
              value={intervalHours}
              onChange={(event) => setIntervalHours(Number(event.target.value))}
              className="border-input bg-background focus-visible:ring-ring h-9 w-full rounded-md border px-3 text-sm focus-visible:ring-2"
            >
              {intervals.map((hours) => (
                <option key={hours} value={hours}>
                  {t("market.intervalHours", { hours })}
                </option>
              ))}
            </select>
          </div>
          <div className="space-y-2">
            <label htmlFor={thresholdId} className="text-sm font-medium">
              {t("market.threshold")}
            </label>
            <Input
              id={thresholdId}
              inputMode="decimal"
              value={threshold}
              onChange={(event) => setThreshold(event.target.value)}
            />
          </div>
        </div>
        <Button type="submit" disabled={!valid || save.isPending}>
          {t("common:save")}
        </Button>
      </form>

      <section className="space-y-3 rounded-lg border p-4" aria-label={t("market.status")}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="font-medium">{t("market.status")}</h2>
          <Button
            variant="outline"
            type="button"
            onClick={() => refresh.mutate()}
            disabled={refresh.isPending}
          >
            {t("market.refreshNow")}
          </Button>
        </div>
        <dl className="grid gap-3 text-sm sm:grid-cols-2">
          <div>
            <dt className="text-muted-foreground">{t("market.lastSuccess")}</dt>
            <dd>{epoch(status.lastSuccess)}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">{t("market.nextAttempt")}</dt>
            <dd>{epoch(status.nextAttempt)}</dd>
          </div>
        </dl>
        {status.lastFailed && (
          <p role="status" className="text-sm">
            {t("market.stale")}
          </p>
        )}
      </section>

      <section className="space-y-3" aria-label={t("market.journal")}>
        <h2 className="font-medium">{t("market.journal")}</h2>
        {status.events.length === 0 ? (
          <p className="text-muted-foreground text-sm">{t("market.noEvents")}</p>
        ) : (
          <ul className="divide-y rounded-lg border">
            {status.events.map((event) => (
              <li
                key={event.id}
                className="flex flex-wrap items-baseline justify-between gap-2 p-3 text-sm"
              >
                <span>
                  {event.kind === "refresh_failed" || event.changeBp === null
                    ? t("market.fetchFailed")
                    : t("market.priceMove", {
                        symbol: event.ticker,
                        percent: numbers.formatPercent(event.changeBp / 10_000, {
                          signDisplay: "always",
                        }),
                      })}
                </span>
                <span className="text-muted-foreground">
                  {epoch(event.occurredAt)}
                  {event.notificationStatus === "failed" && " · " + t("market.toastFailed")}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
