import { usePersistentState } from "@/hooks/use-persistent-state";
import { searchActivities } from "@/adapters";
import HistoryChart, {
  type HistoryChartActivity,
  type HistoryChartActivityMarker,
  type HistoryChartData,
} from "@/components/history-chart-symbol";
import { useBalancePrivacy } from "@/hooks/use-balance-privacy";
import { useSyncMarketDataMutation } from "@/hooks/use-sync-market-data";
import { QueryKeys } from "@/lib/query-keys";
import { ActivityDetails, DateRange, Quote, TimePeriod } from "@/lib/types";
import { cn } from "@/lib/utils";
import { ActivityDateSheet } from "@/pages/activity/components/activity-date-sheet";
import { useQuery } from "@tanstack/react-query";
import {
  AmountDisplay,
  Badge,
  Button,
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  HoverCard,
  HoverCardContent,
  HoverCardTrigger,
  Icons,
  IntervalSelector,
  PriceDisplay,
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
  useDateFormatting,
  useNumberFormatting,
  Spinner,
} from "@wealthfolio/ui";
import { format, subMonths } from "date-fns";
import React, { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ASSET_MARKER_ACTIVITY_TYPES,
  activityMarkerLabel,
  activityMarkerTone,
  activityMarkerVariant,
  isAssetMarkerActivity,
} from "./asset-history-markers";
import { RefreshQuotesConfirmDialog } from "./refresh-quotes-confirm-dialog";
import { useMoexChartHistory } from "./use-moex-chart-history";

const SHOW_ACTIVITY_MARKERS_STORAGE_KEY = "history-chart-show-activity-markers";

interface AssetHistoryProps {
  marketPrice: number;
  currency: string;
  quoteHistory: Quote[];
  assetId: string;
  canFetchMoexHistory?: boolean;
  averageCost?: number;
  className?: string;
}

const AssetHistoryCard: React.FC<AssetHistoryProps> = ({
  marketPrice,
  currency,
  quoteHistory,
  assetId,
  canFetchMoexHistory = false,
  averageCost,
  className,
}) => {
  const numberFormatting = useNumberFormatting();
  const dateFormatting = useDateFormatting();

  const { t } = useTranslation();
  const syncMarketDataMutation = useSyncMarketDataMutation(true);
  const { isBalanceHidden } = useBalancePrivacy();
  const [refreshConfirmOpen, setRefreshConfirmOpen] = useState(false);
  const [showActivityMarkers, setShowActivityMarkers] = usePersistentState(
    SHOW_ACTIVITY_MARKERS_STORAGE_KEY,
    false,
  );
  const [selectedActivityDate, setSelectedActivityDate] = useState<string | null>(null);
  const [isActivitySheetOpen, setIsActivitySheetOpen] = useState(false);

  const handleRefreshQuotes = useCallback(() => {
    syncMarketDataMutation.mutate([assetId]);
  }, [syncMarketDataMutation, assetId]);

  const [selectedIntervalCode, setSelectedIntervalCode] = useState<TimePeriod>("3M");
  const [dateRange, setDateRange] = useState<DateRange | undefined>(() => {
    const now = new Date();
    return { from: subMonths(now, 3), to: now };
  });
  const selectedIntervalDesc = t("ui:interval." + selectedIntervalCode);
  const activityDateFrom = dateRange?.from ? format(dateRange.from, "yyyy-MM-dd") : undefined;
  const activityDateTo = dateRange?.to ? format(dateRange.to, "yyyy-MM-dd") : undefined;
  const { quotes, isLoading: isHistoryLoading } = useMoexChartHistory({
    assetId,
    canFetch: canFetchMoexHistory,
    period: selectedIntervalCode,
    start: activityDateFrom,
    end: activityDateTo,
    storedQuotes: quoteHistory,
  });

  const filteredData: FilteredData[] = useMemo(() => {
    const sortedQuotes = [...quotes].sort(
      (a, b) => new Date(a.timestamp).getTime() - new Date(b.timestamp).getTime(),
    );
    return sortedQuotes
      .filter((quote) => {
        if (selectedIntervalCode === "ALL") return true;
        if (selectedIntervalCode === "1D" && dateRange?.from && dateRange?.to) {
          const time = new Date(quote.timestamp);
          return time >= dateRange.from && time <= dateRange.to;
        }

        // Daily bars are dated at midnight UTC. Compare calendar days to
        // include the requested first day in every time zone.
        const day = quote.timestamp.slice(0, 10);
        return (
          (!activityDateFrom || day >= activityDateFrom) &&
          (!activityDateTo || day <= activityDateTo)
        );
      })
      .map((quote) => ({
        timestamp: quote.timestamp,
        totalValue: quote.close,
        currency: quote.currency || currency,
      }));
  }, [dateRange, activityDateFrom, activityDateTo, currency, quotes, selectedIntervalCode]);

  const { data: markerActivities = [], isLoading: isMarkerActivitiesLoading } =
    useAssetMarkerActivities({
      assetId,
      dateFrom: activityDateFrom,
      dateTo: activityDateTo,
      enabled: showActivityMarkers,
    });
  const { chartData, activityMarkers } = useMemo(
    () => buildChartActivityData(filteredData, showActivityMarkers ? markerActivities : []),
    [filteredData, showActivityMarkers, markerActivities],
  );
  const selectedDateActivities = useMemo(() => {
    if (!selectedActivityDate) return [];
    return markerActivities.filter((activity) => dateKey(activity) === selectedActivityDate);
  }, [selectedActivityDate, markerActivities]);

  const firstQuote = filteredData[0];
  const lastQuote = filteredData.at(-1);
  const hasChart = filteredData.length > 1;
  const gainAmount = (lastQuote?.totalValue ?? 0) - (firstQuote?.totalValue ?? 0);
  const percentage = firstQuote?.totalValue ? gainAmount / firstQuote.totalValue : null;
  const calculatedAt = lastQuote?.timestamp;

  const handleIntervalSelect = (
    code: TimePeriod,
    _description: string,
    range: DateRange | undefined,
  ) => {
    setSelectedIntervalCode(code);
    setDateRange(range);
  };

  return (
    <>
      <RefreshQuotesConfirmDialog
        open={refreshConfirmOpen}
        onOpenChange={setRefreshConfirmOpen}
        onConfirm={handleRefreshQuotes}
      />
      <Card className={`flex flex-col overflow-hidden ${className}`}>
        <CardHeader className="flex flex-row items-center justify-between space-y-0">
          <CardTitle className="text-md">
            <HoverCard>
              <HoverCardTrigger className="cursor-pointer" render={<div />}>
                <p className="pt-3 text-xl font-bold">
                  <PriceDisplay
                    value={marketPrice}
                    currency={currency}
                    isHidden={isBalanceHidden}
                  />
                </p>
                {!isHistoryLoading && (
                  <p
                    className={cn(
                      "text-sm",
                      hasChart
                        ? gainAmount >= 0
                          ? "text-gain"
                          : "text-loss"
                        : "text-muted-foreground",
                    )}
                  >
                    {hasChart && (
                      <>
                        <AmountDisplay
                          value={gainAmount}
                          currency={currency}
                          isHidden={isBalanceHidden}
                        />{" "}
                      </>
                    )}
                    (
                    {hasChart && percentage != null
                      ? numberFormatting.formatPercent(percentage)
                      : t("asset:historyCard.na")}
                    ) {selectedIntervalDesc}
                  </p>
                )}
              </HoverCardTrigger>
              <HoverCardContent align="start" className="w-80 shadow-none">
                <div className="flex flex-col space-y-4">
                  <div className="space-y-2">
                    <h4 className="flex text-sm font-light">
                      <Icons.Calendar className="me-2 h-4 w-4" />
                      {t("asset:historyCard.as_of")}{" "}
                      <Badge className="ms-1 font-medium" variant="secondary">
                        {calculatedAt ? dateFormatting.formatDateTime(new Date(calculatedAt)) : "-"}
                      </Badge>
                    </h4>
                  </div>
                  <Button
                    onClick={() => setRefreshConfirmOpen(true)}
                    variant="outline"
                    size="sm"
                    className="rounded-full"
                    disabled={syncMarketDataMutation.isPending}
                  >
                    {syncMarketDataMutation.isPending ? (
                      <Spinner className="me-2 h-4 w-4" />
                    ) : (
                      <Icons.Refresh className="me-2 h-4 w-4" />
                    )}
                    {syncMarketDataMutation.isPending
                      ? t("asset:historyCard.refreshing_quotes")
                      : t("asset:historyCard.refresh_quotes")}
                  </Button>
                </div>
              </HoverCardContent>
            </HoverCard>
          </CardTitle>
          <div className="mt-2 flex items-center gap-1 self-start">
            <TooltipProvider>
              <Tooltip>
                <TooltipTrigger
                  render={
                    <Button
                      variant={showActivityMarkers ? "default" : "secondary"}
                      size="icon-xs"
                      className={cn("rounded-full", !showActivityMarkers && "bg-secondary/50")}
                      onClick={() => setShowActivityMarkers((current) => !current)}
                      aria-label={
                        showActivityMarkers
                          ? t("asset:historyCard.hide_activity_markers")
                          : t("asset:historyCard.show_activity_markers")
                      }
                    />
                  }
                >
                  <Icons.History className="size-5" />
                </TooltipTrigger>
                <TooltipContent>
                  <p>
                    {showActivityMarkers
                      ? t("asset:historyCard.hide")
                      : t("asset:historyCard.show")}{" "}
                    {t("asset:historyCard.activity_markers_suffix")}
                  </p>
                </TooltipContent>
              </Tooltip>
            </TooltipProvider>
          </div>
        </CardHeader>
        <CardContent className="relative flex-1 p-0">
          {isHistoryLoading ? (
            <div
              className="text-muted-foreground flex min-h-87.5 flex-col items-center justify-center gap-2 pb-10 text-sm"
              role="status"
            >
              <Spinner className="size-6" aria-hidden="true" />
              <span>{t("stock-portfolio:chart.loading")}</span>
            </div>
          ) : hasChart ? (
            <HistoryChart
              data={chartData}
              activityMarkers={activityMarkers}
              averageCost={showActivityMarkers && !isBalanceHidden ? averageCost : undefined}
              onActivityMarkerClick={(marker) => {
                setSelectedActivityDate(dateKey(marker.point));
                setIsActivitySheetOpen(true);
              }}
            />
          ) : (
            <div className="min-h-87.5" />
          )}
          <IntervalSelector
            onIntervalSelect={handleIntervalSelect}
            className="absolute bottom-2 left-1/2 -translate-x-1/2 transform"
            isLoading={syncMarketDataMutation.isPending}
            value={selectedIntervalCode}
          />
        </CardContent>
      </Card>
      <ActivityDateSheet
        open={isActivitySheetOpen}
        onOpenChange={setIsActivitySheetOpen}
        date={selectedActivityDate}
        activities={selectedDateActivities}
        isLoading={isMarkerActivitiesLoading}
      />
    </>
  );
};

interface FilteredData {
  timestamp: string;
  totalValue: number;
  currency: string;
}

interface UseAssetTradeActivitiesOptions {
  assetId: string;
  dateFrom?: string;
  dateTo?: string;
  enabled: boolean;
}

function useAssetMarkerActivities({
  assetId,
  dateFrom,
  dateTo,
  enabled,
}: UseAssetTradeActivitiesOptions) {
  return useQuery({
    queryKey: [QueryKeys.ACTIVITY_DATA, "asset-activity-markers", assetId, dateFrom, dateTo],
    queryFn: () => fetchAssetMarkerActivities({ assetId, dateFrom, dateTo }),
    enabled: enabled && assetId.length > 0,
  });
}

async function fetchAssetMarkerActivities({
  assetId,
  dateFrom,
  dateTo,
}: {
  assetId: string;
  dateFrom?: string;
  dateTo?: string;
}) {
  const pageSize = 500;
  let page = 0;
  let totalRowCount = 0;
  const activities: ActivityDetails[] = [];

  do {
    const response = await searchActivities(
      page,
      pageSize,
      {
        symbol: assetId,
        dateFrom,
        dateTo,
        activityTypes: [...ASSET_MARKER_ACTIVITY_TYPES],
        needsReview: false,
      },
      "",
      { id: "date", desc: false },
    );
    activities.push(
      ...response.data.filter((activity) => isAssetMarkerActivity(activity, assetId)),
    );
    totalRowCount = response.meta.totalRowCount;
    page += 1;
  } while (page * pageSize < totalRowCount);

  return activities;
}

function buildChartActivityData(
  data: FilteredData[],
  activities: ActivityDetails[],
): {
  chartData: HistoryChartData[];
  activityMarkers: HistoryChartActivityMarker[];
} {
  if (activities.length === 0) {
    return { chartData: data, activityMarkers: [] };
  }

  const activitiesByDate = new Map<string, HistoryChartActivity[]>();
  for (const activity of activities) {
    const key = dateKey(activity);
    const chartActivity = {
      id: activity.id,
      variant: activityMarkerVariant(activity.activityType),
      markerLabel: activityMarkerLabel(activity.activityType),
      markerTone: activityMarkerTone(activity.activityType),
      activityType: activity.activityType,
      date: activity.date,
      quantity: activity.quantity,
      unitPrice: activity.unitPrice,
    };
    const existing = activitiesByDate.get(key);
    if (existing) {
      existing.push(chartActivity);
    } else {
      activitiesByDate.set(key, [chartActivity]);
    }
  }

  const chartData: HistoryChartData[] = [];
  const activityMarkers: HistoryChartActivityMarker[] = [];

  data.forEach((point) => {
    const activitiesForPoint = activitiesByDate.get(dateKey(point));

    if (!activitiesForPoint) {
      chartData.push(point);
      return;
    }

    const chartPoint = { ...point, activities: activitiesForPoint };
    chartData.push(chartPoint);
    for (const activity of activitiesForPoint) {
      activityMarkers.push({
        id: activity.id,
        point: chartPoint,
        variant: activity.variant,
        markerLabel: activity.markerLabel,
        markerTone: activity.markerTone,
      });
    }
  });

  return { chartData, activityMarkers };
}

function dateKey(value: { timestamp: string } | { date?: string | Date }) {
  const date = "timestamp" in value ? value.timestamp : value.date;
  if (!date) return "";
  if (typeof date === "string") return date.slice(0, 10);
  return format(date, "yyyy-MM-dd");
}

export default AssetHistoryCard;
