import { matchPath } from "react-router-dom";

export const basicSettingsPages = [
  "general",
  "appearance",
  "accounts",
  "stock-market",
  "purchase-limits",
  "about",
];

const basicRoutes = [
  "/holdings",
  "/holdings/:assetId",
  "/activities",
  "/activities/add",
  "/activities/manage",
  "/accounts/:id",
  "/securities",
  "/import",
  "/settings",
  ...basicSettingsPages.map((page) => `/settings/${page}`),
];

export function basicModeRedirect(pathname: string) {
  if (matchPath("/settings/securities", pathname)) return "/securities";
  if (basicRoutes.some((path) => matchPath(path, pathname))) return undefined;
  return pathname.startsWith("/settings/") ? "/settings" : "/holdings";
}
