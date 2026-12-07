import { listenStockMarketChanged } from "@/adapters";
import { useQueryClient } from "@tanstack/react-query";
import { useDateFormatting } from "@wealthfolio/ui";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";

import { QueryKeys } from "@/lib/query-keys";
import { purchaseLimitsQueryKey } from "./purchase-limits";
import { stockMarketQueryKey, useStockMarketStatus } from "./stock-market";

export function StockMarketWarning() {
  const { t } = useTranslation("stock-portfolio");
  const dates = useDateFormatting();
  const queryClient = useQueryClient();
  const { data } = useStockMarketStatus();
  useEffect(() => {
    let disposed = false;
    const refresh = () => {
      if (!disposed) {
        void queryClient.invalidateQueries({ queryKey: stockMarketQueryKey });
        void queryClient.invalidateQueries({ queryKey: purchaseLimitsQueryKey });
        void queryClient.invalidateQueries({ queryKey: [QueryKeys.EXCHANGE_RATES] });
      }
    };
    const listening = listenStockMarketChanged(refresh);
    void listening.then(refresh, () => undefined);
    return () => {
      disposed = true;
      void listening.then((unlisten) => unlisten()).catch(() => undefined);
    };
  }, [queryClient]);

  if (!data?.lastFailed) return null;
  return (
    <div
      role="status"
      className="bg-muted flex flex-wrap items-baseline gap-x-3 gap-y-1 rounded-md border px-3 py-2 text-sm"
    >
      <span>{t("market.stale")}</span>
      {data.lastSuccess !== null && (
        <span className="text-muted-foreground">
          {t("market.lastSuccessfulAt", { date: dates.formatDateTime(data.lastSuccess * 1000) })}
        </span>
      )}
      <Link className="underline underline-offset-2" to="/settings/stock-market">
        {t("market.status")}
      </Link>
    </div>
  );
}
