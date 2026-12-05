import { useQuery } from "@tanstack/react-query";
import { getStockPurchaseLimits } from "@/adapters";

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
