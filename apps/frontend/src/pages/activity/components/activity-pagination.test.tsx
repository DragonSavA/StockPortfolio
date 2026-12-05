import ruActivity from "@/i18n/locales/ru/activity.json";
import { createInstance } from "i18next";
import { I18nextProvider } from "react-i18next";
import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ActivityPagination } from "./activity-pagination";

describe("ActivityPagination", () => {
  it("announces the loaded count through a status live region", () => {
    render(<ActivityPagination isFetching={false} totalFetched={100} totalCount={130} />);

    expect(screen.getByRole("status")).toHaveTextContent("100/130 activities");
  });
});

it("renders the visible operations count in Russian", async () => {
  const i18n = createInstance();
  await i18n.init({ lng: "ru", resources: { ru: { activity: ruActivity } } });
  render(
    <I18nextProvider i18n={i18n}>
      <ActivityPagination isFetching={false} totalFetched={2} totalCount={2} />
    </I18nextProvider>,
  );
  expect(screen.getByRole("status")).toHaveTextContent("2 из 2 операций");
});
