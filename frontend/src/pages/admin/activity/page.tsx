import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useReducer,
  useState,
} from "react";
import { RefreshCcw } from "lucide-react";

import { AdminGuideButton } from "@/components/admin-guide";
import { PageHeader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { clearApiCache } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { fetchAdminActivity, fetchAdminActivityActions } from "@/pages/admin/data/admin-api";

import {
  ADMIN_ACTIVITY_REALTIME_EVENTS,
  EMPTY_ACTIVITY_METRICS,
  INITIAL_ADMIN_ACTIVITY_PAGE_STATE,
  activityActionOptions,
  activityLabelMatches,
  activityViewQuery,
  adminActivityPageReducer,
  filterLegacyActivity,
  type ActivityRow,
  type ActivityView,
  type AdminActivityLoadParams,
} from "./model/activity-model";
import {
  AdminActivityMetrics,
  AdminActivityViewSelector,
} from "./ui/sections/activity-metrics-section";
import { ActivityTableSection } from "./ui/sections/activity-table-section";

const LazyAdminActivityDetailSheet = lazy(async () => {
  const mod = await import("./ui/sheets/activity-detail-sheet");
  return { default: mod.AdminActivityDetailSheet };
});

export function AdminActivityPage() {
  const { t, lang } = useLang();

  const [activityState, dispatchActivityState] = useReducer(
    adminActivityPageReducer,
    INITIAL_ADMIN_ACTIVITY_PAGE_STATE,
  );
  const {
    activities,
    dateFrom,
    dateTo,
    detailOpen,
    error,
    filterAction,
    loading,
    metrics,
    offset,
    pageSize,
    search,
    selectedIndex,
    total,
    retention,
    view,
  } = activityState;
  const deferredSearch = useDeferredValue(search);

  const setSearch = useCallback(
    (value: string) => dispatchActivityState({ offset: 0, search: value }),
    [],
  );
  const setFilterAction = useCallback(
    (value: string) =>
      dispatchActivityState({
        detailOpen: false,
        filterAction: value,
        offset: 0,
        selectedIndex: null,
      }),
    [],
  );
  const setDateFrom = useCallback(
    (value: string) =>
      dispatchActivityState({
        dateFrom: value,
        detailOpen: false,
        offset: 0,
        selectedIndex: null,
      }),
    [],
  );
  const setDateTo = useCallback(
    (value: string) =>
      dispatchActivityState({
        dateTo: value,
        detailOpen: false,
        offset: 0,
        selectedIndex: null,
      }),
    [],
  );
  const setPageSize = useCallback(
    (value: number) =>
      dispatchActivityState({
        detailOpen: false,
        offset: 0,
        pageSize: Number.isFinite(value) ? value : 50,
        selectedIndex: null,
      }),
    [],
  );
  const setDetailOpen = useCallback(
    (value: boolean) => dispatchActivityState({ detailOpen: value }),
    [],
  );
  const setView = useCallback(
    (value: ActivityView) =>
      dispatchActivityState({
        detailOpen: false,
        filterAction: "",
        offset: 0,
        selectedIndex: null,
        view: value,
      }),
    [],
  );

  const loadData = useCallback(
    async (params: AdminActivityLoadParams) => {
      dispatchActivityState({ loading: true, error: "" });
      try {
        const labelMatches = activityLabelMatches(params.search, t);
        const data = await fetchAdminActivity<ActivityRow>({
          action: params.action,
          dateFrom: params.dateFrom,
          dateTo: params.dateTo,
          limit: params.limit,
          offset: params.offset,
          search: params.search,
          searchActions: labelMatches.actions,
          searchEntities: labelMatches.entities,
          ...activityViewQuery(params.view),
        });
        const legacyResponse = data.view === undefined;
        const visibleItems = legacyResponse
          ? filterLegacyActivity(data.items, params.view)
          : data.items;
        startTransition(() =>
          dispatchActivityState({
            activities: visibleItems,
            error: "",
            hasMore: legacyResponse ? false : data.has_more,
            loading: false,
            offset: data.offset,
            pageSize: data.limit,
            metrics: data.summary
              ? {
                  activity24h: data.summary.activity_24h,
                  activeUsers24h: data.summary.active_users_24h,
                  changes24h: data.summary.changes_24h,
                  security24h: data.summary.security_24h,
                  technical24h: data.summary.technical_24h,
                }
              : EMPTY_ACTIVITY_METRICS,
            retention: data.retention
              ? {
                  technicalDays: data.retention.technical_days,
                  meaningfulDays: data.retention.meaningful_days,
                }
              : { technicalDays: 3, meaningfulDays: 365 },
            selectedIndex: null,
            total: legacyResponse ? visibleItems.length : data.total,
          }),
        );
      } catch (loadError) {
        dispatchActivityState({
          activities: [],
          error: loadError instanceof Error ? loadError.message : t.common_error,
          hasMore: false,
          loading: false,
          selectedIndex: null,
          total: 0,
        });
      }
    },
    [t],
  );

  useEffect(() => {
    void loadData({
      action: filterAction,
      dateFrom,
      dateTo,
      limit: pageSize,
      offset,
      search: deferredSearch,
      view,
    });
  }, [dateFrom, dateTo, deferredSearch, filterAction, loadData, offset, pageSize, view]);

  useDebouncedRealtimeSubscription(
    ADMIN_ACTIVITY_REALTIME_EVENTS,
    () => {
      clearApiCache("/admin/activity");
      void loadData({
        action: filterAction,
        dateFrom,
        dateTo,
        limit: pageSize,
        offset,
        search: deferredSearch,
        view,
      });
    },
    300,
  );

  const [storedActions, setStoredActions] = useState<string[]>([]);
  useEffect(() => {
    let cancelled = false;
    fetchAdminActivityActions()
      .then((response) => {
        if (!cancelled) setStoredActions(response.data ?? []);
      })
      .catch(() => {
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const actionOptions = useMemo(
    () =>
      activityActionOptions(
        [...storedActions, ...activities.map((item) => item.action)],
        t,
        filterAction,
      ),
    [activities, filterAction, storedActions, t],
  );

  const selectedActivity = selectedIndex !== null ? (activities[selectedIndex] ?? null) : null;
  const selectedActivityId = selectedActivity?.id ?? null;

  const anyFilterActive =
    search.trim() !== "" || filterAction !== "" || dateFrom !== "" || dateTo !== "";
  const pageIndex = Math.floor(offset / pageSize);
  const totalPages = Math.max(1, Math.ceil(total / pageSize));

  return (
    <>
      <div data-testid="activity-workspace" className="min-w-0 space-y-3">
        <PageHeader
          title={t.activity_title}
          description={t.activity_subtitle}
          actions={
            <>
              <AdminGuideButton title={t.activity_title} description={t.activity_subtitle} />
              <Button
                type="button"
                variant="default"
                className="h-8 gap-1.5 rounded-lg px-3 text-xs"
                disabled={loading}
                onClick={() =>
                  void loadData({
                    action: filterAction,
                    dateFrom,
                    dateTo,
                    limit: pageSize,
                    offset,
                    search: deferredSearch,
                    view,
                  })
                }
              >
                <RefreshCcw className="size-3.5" />
                {t.common_refresh}
              </Button>
            </>
          }
        />

        <AdminActivityMetrics metrics={metrics} t={t} />

        <AdminActivityViewSelector
          view={view}
          retention={retention}
          lang={lang}
          t={t}
          onChange={setView}
        />

        <ActivityTableSection
          activities={activities}
          loading={loading}
          error={error}
          search={search}
          filterAction={filterAction}
          dateFrom={dateFrom}
          dateTo={dateTo}
          pageSize={pageSize}
          pageIndex={pageIndex}
          totalPages={totalPages}
          total={total}
          actionOptions={actionOptions}
          anyFilterActive={anyFilterActive}
          selectedActivityId={selectedActivityId}
          lang={lang}
          t={t}
          onSearchChange={setSearch}
          onFilterActionChange={setFilterAction}
          onDateFromChange={setDateFrom}
          onDateToChange={setDateTo}
          onPageSizeChange={setPageSize}
          onPageChange={(nextPageIndex) =>
            dispatchActivityState({
              detailOpen: false,
              offset: nextPageIndex * pageSize,
              selectedIndex: null,
            })
          }
          onResetFilters={() =>
            dispatchActivityState({
              dateFrom: "",
              dateTo: "",
              detailOpen: false,
              filterAction: "",
              offset: 0,
              search: "",
              selectedIndex: null,
            })
          }
          onSelectActivity={(activity) => {
            dispatchActivityState({
              detailOpen: true,
              selectedIndex: activities.indexOf(activity),
            });
          }}
        />
      </div>

      {detailOpen ? (
        <Suspense fallback={null}>
          <LazyAdminActivityDetailSheet
            detailOpen={detailOpen}
            lang={lang}
            selectedActivity={selectedActivity}
            t={t}
            onOpenChange={setDetailOpen}
          />
        </Suspense>
      ) : null}
    </>
  );
}
