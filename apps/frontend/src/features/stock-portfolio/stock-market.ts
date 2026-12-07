import { getStockMarketStatus } from "@/adapters";
import { useQuery } from "@tanstack/react-query";

export const stockMarketQueryKey = ["stock-market-status"] as const;

export function useStockMarketStatus() {
  return useQuery({ queryKey: stockMarketQueryKey, queryFn: getStockMarketStatus });
}
