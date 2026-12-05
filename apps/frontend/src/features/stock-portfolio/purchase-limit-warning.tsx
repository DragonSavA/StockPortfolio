import { acknowledgeStockPurchaseAlert, listenPurchaseLimitsChanged } from "@/adapters";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { useAmountFormatting } from "@wealthfolio/ui";
import { Alert, AlertDescription, AlertTitle } from "@wealthfolio/ui/components/ui/alert";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@wealthfolio/ui/components/ui/alert-dialog";
import { Button } from "@wealthfolio/ui/components/ui/button";
import { Icons } from "@wealthfolio/ui/components/ui/icons";
import { purchaseLimitsQueryKey, purchaseWindowLabel, usePurchaseLimits } from "./purchase-limits";

export function PurchaseLimitWarning({ className }: { className?: string }) {
  const { t } = useTranslation();
  const { formatAmount } = useAmountFormatting();
  const queryClient = useQueryClient();
  const { data } = usePurchaseLimits();
  const acknowledgement = useMutation({
    mutationFn: acknowledgeStockPurchaseAlert,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: purchaseLimitsQueryKey }),
  });

  useEffect(() => {
    let disposed = false;
    const refresh = () => {
      if (!disposed) void queryClient.invalidateQueries({ queryKey: purchaseLimitsQueryKey });
    };
    const listening = listenPurchaseLimitsChanged(refresh);
    // Catch changes committed between the initial read and listener registration.
    void listening.then(refresh, () => undefined);
    return () => {
      disposed = true;
      void listening.then(
        (unlisten) => unlisten(),
        () => undefined,
      );
    };
  }, [queryClient]);

  const exceeded = data?.limits.filter((limit) => limit.exceeded) ?? [];
  const alert = data?.unreadAlert;

  return (
    <>
      {exceeded.length > 0 && (
        <Alert variant="warning" className={className}>
          <Icons.AlertTriangle aria-hidden="true" />
          <AlertTitle>{t("stock-portfolio:purchaseLimits.warningTitle")}</AlertTitle>
          <AlertDescription>
            {exceeded.map((limit) => t(purchaseWindowLabel[limit.hours])).join(", ")} ·{" "}
            <Link to="/settings/purchase-limits">
              {t("stock-portfolio:purchaseLimits.details")}
            </Link>
          </AlertDescription>
        </Alert>
      )}
      <AlertDialog open={!!alert}>
        {alert && (
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>
                {t("stock-portfolio:purchaseLimits.warningTitle")}
              </AlertDialogTitle>
              <AlertDialogDescription>
                {t("stock-portfolio:purchaseLimits.warningDescription")}
              </AlertDialogDescription>
            </AlertDialogHeader>
            <ul className="space-y-2 text-sm">
              {alert.windows.map((limit) => (
                <li key={limit.hours}>
                  <span className="font-medium">{t(purchaseWindowLabel[limit.hours])}</span>
                  {" — "}
                  {t("stock-portfolio:purchaseLimits.warningAmounts", {
                    spent: formatAmount(limit.spent, "RUB"),
                    limit: formatAmount(limit.limitMinor / 100, "RUB"),
                  })}
                </li>
              ))}
            </ul>
            {acknowledgement.isError && (
              <p className="text-destructive text-sm" role="alert">
                {t("stock-portfolio:purchaseLimits.acknowledgementFailed")}
              </p>
            )}
            <AlertDialogFooter>
              <Button
                disabled={acknowledgement.isPending}
                onClick={() => acknowledgement.mutate(alert.id)}
              >
                {t("stock-portfolio:purchaseLimits.acknowledge")}
              </Button>
            </AlertDialogFooter>
          </AlertDialogContent>
        )}
      </AlertDialog>
    </>
  );
}
