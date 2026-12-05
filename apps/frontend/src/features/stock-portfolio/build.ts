// Tauri supplies this to its development and build commands. A browser build
// keeps the upstream flow even when viewed on a Windows computer.
export const isStockPortfolioBuild = import.meta.env.TAURI_ENV_PLATFORM === "windows";
