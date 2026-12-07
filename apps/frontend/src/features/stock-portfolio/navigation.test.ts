import { expect, it } from "vitest";
import { basicModeRedirect } from "./navigation";

it.each([
  "/holdings",
  "/holdings/asset-id",
  "/activities",
  "/securities",
  "/settings/about",
  "/settings/purchase-limits",
  "/settings/stock-market",
])("keeps %s in basic mode", (path) => expect(basicModeRedirect(path)).toBeUndefined());

it.each([
  ["/", "/holdings"],
  ["/connect", "/holdings"],
  ["/assistant", "/holdings"],
  ["/settings/securities", "/securities"],
  ["/settings/market-data", "/settings"],
  ["/settings/market-data/import", "/settings"],
])("redirects %s to %s in basic mode", (path, target) => {
  expect(basicModeRedirect(path)).toBe(target);
});
