import { ListOrdered, LoaderCircle, Search } from "lucide-react";
import { Suspense, lazy, type ComponentProps } from "react";

import type { QueueSheetProps } from "@/pages/appointments/ui/sheets/queue-sheet";
import type { SearchSheetProps } from "@/pages/appointments/ui/sheets/search-sheet";
import { AppointmentPreviewSheetLoadingState } from "@/pages/appointments/ui/shared/workspace-primitives";
import type { DesktopCalendarSurface } from "@/pages/appointments/ui/scheduler/desktop-calendar-surface";
import type { DesktopSchedulerFiltersDialog } from "@/pages/appointments/ui/scheduler/desktop-scheduler-filters-dialog";
import { DesktopSchedulerShell } from "@/pages/appointments/ui/scheduler/desktop-scheduler-shell";
import { MemoizedDesktopSchedulerToolbar } from "@/pages/appointments/ui/scheduler/desktop-scheduler-toolbar";
import type { InterpreterMobileAgenda } from "@/pages/appointments/ui/scheduler/interpreter-mobile-agenda";

const loadSearchSheet = () =>
  import("@/pages/appointments/ui/sheets/search-sheet");
const loadQueueSheet = () =>
  import("@/pages/appointments/ui/sheets/queue-sheet");
const loadDesktopCalendarSurface = () =>
  import("@/pages/appointments/ui/scheduler/desktop-calendar-surface");
const loadDesktopSchedulerFiltersDialog = () =>
  import("@/pages/appointments/ui/scheduler/desktop-scheduler-filters-dialog");
const loadInterpreterMobileAgenda = () =>
  import("@/pages/appointments/ui/scheduler/interpreter-mobile-agenda");

const LazySearchSheet = lazy(async () => {
  const mod = await loadSearchSheet();
  return { default: mod.MemoizedSearchSheet };
});

const LazyQueueSheet = lazy(async () => {
  const mod = await loadQueueSheet();
  return { default: mod.MemoizedQueueSheet };
});

const LazyDesktopCalendarSurface = lazy(async () => {
  const mod = await loadDesktopCalendarSurface();
  return { default: mod.MemoizedDesktopCalendarSurface };
});

const LazyDesktopSchedulerFiltersDialog = lazy(async () => {
  const mod = await loadDesktopSchedulerFiltersDialog();
  return { default: mod.DesktopSchedulerFiltersDialog };
});

const LazyInterpreterMobileAgenda = lazy(async () => {
  const mod = await loadInterpreterMobileAgenda();
  return { default: mod.MemoizedInterpreterMobileAgenda };
});

export function preloadSchedulerSearchSheet() {
  void loadSearchSheet();
}

export function preloadSchedulerQueueSheet() {
  void loadQueueSheet();
}

type SchedulerSearchLayerProps = SearchSheetProps & {
  shouldRender: boolean;
  loadingTitle: string;
  loadingLabel: string;
};

type SchedulerQueueLayerProps = QueueSheetProps & {
  shouldRender: boolean;
  loadingTitle: string;
  loadingLabel: string;
};

type AppointmentsSchedulerSurfaceProps = {
  useMobileAgenda: boolean;
  mobileAgenda: ComponentProps<typeof InterpreterMobileAgenda>;
  filtersDialog: ComponentProps<typeof DesktopSchedulerFiltersDialog>;
  searchSheet: SchedulerSearchLayerProps;
  queueSheet: SchedulerQueueLayerProps;
  toolbar: ComponentProps<typeof MemoizedDesktopSchedulerToolbar>;
  calendarSurface: ComponentProps<typeof DesktopCalendarSurface>;
};

const schedulerViewportFallback = (
  <div className="flex min-h-[420px] items-center justify-center bg-card text-muted-foreground">
    <LoaderCircle className="size-5 animate-spin" />
  </div>
);

export function AppointmentsSchedulerSurface({
  useMobileAgenda,
  mobileAgenda,
  filtersDialog,
  searchSheet,
  queueSheet,
  toolbar,
  calendarSurface,
}: AppointmentsSchedulerSurfaceProps) {
  const queueLayer = queueSheet.shouldRender ? (
    <Suspense
      fallback={
        <AppointmentPreviewSheetLoadingState
          icon={ListOrdered}
          open={queueSheet.open}
          onOpenChange={queueSheet.onOpenChange}
          title={queueSheet.loadingTitle}
          maxWidthClassName="sm:max-w-[760px]"
          loadingLabel={queueSheet.loadingLabel}
        />
      }
    >
      <LazyQueueSheet {...queueSheet} />
    </Suspense>
  ) : null;

  const searchLayer = searchSheet.shouldRender ? (
    <Suspense
      fallback={
        <AppointmentPreviewSheetLoadingState
          icon={Search}
          open={searchSheet.open}
          onOpenChange={searchSheet.onOpenChange}
          title={searchSheet.loadingTitle}
          maxWidthClassName="sm:max-w-[460px]"
          loadingLabel={searchSheet.loadingLabel}
        />
      }
    >
      <LazySearchSheet {...searchSheet} />
    </Suspense>
  ) : null;

  if (useMobileAgenda) {
    return (
      <>
        <Suspense fallback={schedulerViewportFallback}>
          <LazyInterpreterMobileAgenda {...mobileAgenda} />
        </Suspense>
        {searchLayer}
        {queueLayer}
      </>
    );
  }

  return (
    <DesktopSchedulerShell
      filtersDialog={
        filtersDialog.open ? (
          <Suspense fallback={null}>
            <LazyDesktopSchedulerFiltersDialog {...filtersDialog} />
          </Suspense>
        ) : null
      }
      searchSheet={searchLayer}
      queueSheet={queueLayer}
      toolbar={<MemoizedDesktopSchedulerToolbar {...toolbar} />}
      calendarSurface={
        <Suspense fallback={schedulerViewportFallback}>
          <LazyDesktopCalendarSurface {...calendarSurface} />
        </Suspense>
      }
    />
  );
}
