import { usePersistentState } from "@/hooks/use-persistent-state";
import { createContext, useContext, type ReactNode } from "react";
import { isStockPortfolioBuild } from "./build";

const ModeContext = createContext<{
  advancedMode: boolean;
  setAdvancedMode: (value: boolean) => void;
} | null>(null);

export function StockPortfolioModeProvider({ children }: { children: ReactNode }) {
  const [advancedMode, setAdvancedMode] = usePersistentState(
    "stock-portfolio.advanced-mode",
    false,
  );
  return (
    <ModeContext.Provider value={{ advancedMode, setAdvancedMode }}>
      {children}
    </ModeContext.Provider>
  );
}

export function useStockPortfolioMode() {
  const mode = useContext(ModeContext);
  return {
    advancedMode: mode?.advancedMode ?? false,
    setAdvancedMode: mode?.setAdvancedMode,
    isBasicMode: isStockPortfolioBuild && !mode?.advancedMode,
  };
}
