import { useQuery } from "@tanstack/react-query";
import { getStockPurchaseLimits, type PurchaseLimitStatus } from "@/adapters";
import { usePersistentState } from "@/hooks/use-persistent-state";
import { useAmountFormatting } from "@wealthfolio/ui";

export const purchaseLimitsQueryKey = ["stock-purchase-limits"] as const;

export const purchaseWindowLabel = {
  24: "stock-portfolio:purchaseLimits.period.day",
  72: "stock-portfolio:purchaseLimits.period.threeDays",
  168: "stock-portfolio:purchaseLimits.period.week",
  720: "stock-portfolio:purchaseLimits.period.month",
} as const;

export function usePurchaseLimits() {
  return useQuery({
    queryKey: purchaseLimitsQueryKey,
    queryFn: getStockPurchaseLimits,
  });
}

export function usePurchaseLimitCurrency(data: PurchaseLimitStatus | undefined) {
  const { formatAmount } = useAmountFormatting();
  const [currency, setCurrency] = usePersistentState(
    "stock-portfolio.purchase-limit-currency",
    "RUB",
  );
  const rate = currency === "RUB" ? 1 : Number(data?.rublesPerCurrency[currency]);
  const hasRate = Number.isFinite(rate) && rate > 0;
  const formatRubles = (rubles: string | number) =>
    hasRate ? formatAmount(Number(rubles) / rate, currency) : formatAmount(rubles, "RUB");
  return { currency, setCurrency, rate, hasRate, formatRubles };
}
