import {
  Suspense,
  lazy,
  useCallback,
  useMemo,
  type ComponentProps,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";
import type { CalendarRef } from "@fullcalendar/react";

import { useLang } from "@/lib/i18n";
import { appointmentFilterControlClassName } from "@/pages/appointments/appearance/surface-appearance";
import type { ConvertAppointmentRequestInput } from "@/pages/appointments/data/appointment-mutations";
import {
  patientName,
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import { countActiveMobileAgendaFilters } from "@/pages/appointments/model/scheduler-page-state";
import type {
  AppointmentAttentionItem,
  AppointmentListItem,
  AppointmentRequestItem,
  AppointmentWorkspaceTab,
  CalendarView,
  DoctorOption,
  FiltersState,
  InterpreterOption,
  OperationalScope,
  PatientSummary,
  ProviderSummary,
  SchedulerQuickScope,
  StaffOption,
} from "@/pages/appointments/model/types";
import { MemoizedAppointmentsPageChrome } from "@/pages/appointments/ui/scheduler/appointments-page-chrome";
import { AppointmentsSchedulerSurface } from "@/pages/appointments/ui/scheduler/appointments-scheduler-surface";
import type { DesktopCalendarSurface } from "@/pages/appointments/ui/scheduler/desktop-calendar-surface";
import type { InterpreterMobileAgenda } from "@/pages/appointments/ui/scheduler/interpreter-mobile-agenda";
import { MemoizedOwnInterpreterBookingsPanel } from "@/pages/appointments/ui/sections/own-bookings-panel";
import type { QueueScheduleDraft } from "@/pages/appointments/ui/sheets/queue-sheet";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";

const loadOwnInterpreterReportsPanel = () =>
  import("@/pages/appointments/ui/sections/own-reports-panel");

const LazyOwnInterpreterReportsPanel = lazy(async () => {
  const mod = await loadOwnInterpreterReportsPanel();
  return { default: mod.OwnInterpreterReportsPanel };
});

type DesktopCalendarSurfaceProps = ComponentProps<typeof DesktopCalendarSurface>;
type MobileAgendaSections = ComponentProps<typeof InterpreterMobileAgenda>["sections"];
type OperationalScopeOption = { id: OperationalScope; label: string };
type QuickScopeOption = { id: SchedulerQuickScope; label: string };

export type AppointmentsSchedulerViewProps = {
  canCreate: boolean;
  canEditSchedule: boolean;
  canManageStatus: boolean;
  canSubmitOwnReports: boolean;
  canReviewAppointmentRequests: boolean;
  reportsFocusActive: boolean;
  returnToOrder: string;
  appointmentsError: string;
  appointmentsNotice: string;
  appointmentsAuxiliaryError: string;
  metadataError: string;
  providersError?: string;
  appointmentsLoading: boolean;
  metadataLoading: boolean;
  appointmentsVersion: number;
  detailVersion: number;
  appointments: AppointmentListItem[];
  patients: PatientSummary[];
  providers: ProviderSummary[];
  taxonomyNodes: ProviderTaxonomyNode[];
  filterDoctors: DoctorOption[];
  staff: StaffOption[];
  interpreters: InterpreterOption[];
  userId?: string;
  userRole?: string;
  useMobileAgenda: boolean;
  todayDate: string;
  weekStart: string;
  weekEnd: string;
  todayAppointments: number;
  mobileAgendaPendingCount: number;
  mobileAgendaWeekCount: number;
  mobileAgendaSections: MobileAgendaSections;
  filters: FiltersState;
  setFilters: Dispatch<SetStateAction<FiltersState>>;
  mineFilterActive: boolean;
  scopeOptions: OperationalScopeOption[];
  activeOperationalScope: OperationalScope;
  selectedOperationalScopeLabel: string;
  schedulerQuickScopeValue: SchedulerQuickScope;
  schedulerQuickScopeOptions: QuickScopeOption[];
  selectedSchedulerQuickScopeLabel: string;
  filtersModalOpen: boolean;
  searchModalOpen: boolean;
  queueModalOpen: boolean;
  queueAppointments: AppointmentListItem[];
  appointmentRequests: AppointmentRequestItem[];
  appointmentRequestsLoading: boolean;
  appointmentRequestsError: string;
  attentionIndex: Map<string, AppointmentAttentionItem>;
  actionBusy: string;
  requestActionBusy: string;
  queueScheduleDraft: QueueScheduleDraft | null;
  calendarRef: RefObject<CalendarRef | null>;
  calendarView: CalendarView;
  calendarDate: string;
  calendarEvents: DesktopCalendarSurfaceProps["events"];
  calendarQuickActionMenu: DesktopCalendarSurfaceProps["calendarQuickActionMenu"];
  calendarQuickActionMenuRef: DesktopCalendarSurfaceProps["calendarQuickActionMenuRef"];
  activeCalendarQuickActionItem: DesktopCalendarSurfaceProps["activeCalendarQuickActionItem"];
  activeCalendarQuickActionScope: DesktopCalendarSurfaceProps["activeCalendarQuickActionScope"];
  onToggleReports?: () => void;
  onCreate: () => void;
  onRefresh: () => void;
  onClearOrderFilter: () => void;
  onOpenDetail: (id: string, tab?: AppointmentWorkspaceTab) => void;
  onApplyTodayScope: () => void;
  onApplyWeekScope: () => void;
  onApplyMineScope: () => void;
  onApplyOperationalScope: (scope: OperationalScope) => void;
  onApplySchedulerQuickScope: (scope: SchedulerQuickScope) => void;
  onResetQuickScopes: () => void;
  onOpenFiltersModal: () => void;
  onFiltersModalOpenChange: (open: boolean) => void;
  onOpenSearchModal: () => void;
  onSearchModalOpenChange: (open: boolean) => void;
  onOpenQueueModal: () => void;
  onQueueModalOpenChange: (open: boolean) => void;
  onResetSearchFilters: () => void;
  onSearchPatientChange: (patientId: string) => void;
  onSearchProviderChange: (providerId: string) => void;
  onSearchDoctorChange: (doctorId: string) => void;
  onScheduleDraftChange: (draft: QueueScheduleDraft | null) => void;
  onStatusChange: DesktopCalendarSurfaceProps["onStatusChange"];
  onReviewRequest: (
    requestId: string,
    status: "approved" | "rejected",
  ) => Promise<void>;
  onConvertRequest: (
    requestId: string,
    input: ConvertAppointmentRequestInput,
  ) => Promise<void>;
  onCancelRequest: (requestId: string, reason: string) => Promise<void>;
  onCalendarSelect: NonNullable<DesktopCalendarSurfaceProps["select"]>;
  onCalendarEventClick: DesktopCalendarSurfaceProps["eventClick"];
  onCalendarEventDrop: DesktopCalendarSurfaceProps["eventDrop"];
  /** A click on an empty day or hour, for a role that plans something other than appointments. */
  onCalendarDateClick?: DesktopCalendarSurfaceProps["dateClick"];
  onCalendarEventResize: DesktopCalendarSurfaceProps["eventResize"];
  onCalendarEventContent: DesktopCalendarSurfaceProps["eventContent"];
  onCalendarDatesSet: DesktopCalendarSurfaceProps["datesSet"];
  onCalendarQuickActionScopeChange: DesktopCalendarSurfaceProps["onCalendarQuickActionScopeChange"];
  onOpenQuickActions?: DesktopCalendarSurfaceProps["onOpenQuickActions"];
};

export function AppointmentsSchedulerView({
  canCreate,
  canEditSchedule,
  canManageStatus,
  canSubmitOwnReports,
  canReviewAppointmentRequests,
  reportsFocusActive,
  returnToOrder,
  appointmentsError,
  appointmentsNotice,
  appointmentsAuxiliaryError,
  metadataError,
  providersError,
  appointmentsLoading,
  metadataLoading,
  appointmentsVersion,
  detailVersion,
  appointments,
  patients,
  providers,
  taxonomyNodes,
  filterDoctors,
  staff,
  interpreters,
  userId,
  userRole,
  useMobileAgenda,
  todayDate,
  weekStart,
  weekEnd,
  todayAppointments,
  mobileAgendaPendingCount,
  mobileAgendaWeekCount,
  mobileAgendaSections,
  filters,
  setFilters,
  mineFilterActive,
  scopeOptions,
  activeOperationalScope,
  selectedOperationalScopeLabel,
  schedulerQuickScopeValue,
  schedulerQuickScopeOptions,
  selectedSchedulerQuickScopeLabel,
  filtersModalOpen,
  searchModalOpen,
  queueModalOpen,
  queueAppointments,
  appointmentRequests,
  appointmentRequestsLoading,
  appointmentRequestsError,
  attentionIndex,
  actionBusy,
  requestActionBusy,
  queueScheduleDraft,
  calendarRef,
  calendarView,
  calendarDate,
  calendarEvents,
  calendarQuickActionMenu,
  calendarQuickActionMenuRef,
  activeCalendarQuickActionItem,
  activeCalendarQuickActionScope,
  onToggleReports,
  onCreate,
  onRefresh,
  onClearOrderFilter,
  onOpenDetail,
  onApplyTodayScope,
  onApplyWeekScope,
  onApplyMineScope,
  onApplyOperationalScope,
  onApplySchedulerQuickScope,
  onResetQuickScopes,
  onOpenFiltersModal,
  onFiltersModalOpenChange,
  onOpenSearchModal,
  onSearchModalOpenChange,
  onOpenQueueModal,
  onQueueModalOpenChange,
  onResetSearchFilters,
  onSearchPatientChange,
  onSearchProviderChange,
  onSearchDoctorChange,
  onScheduleDraftChange,
  onStatusChange,
  onReviewRequest,
  onConvertRequest,
  onCancelRequest,
  onCalendarSelect,
  onCalendarEventClick,
  onCalendarEventDrop,
  onCalendarDateClick,
  onCalendarEventResize,
  onCalendarEventContent,
  onCalendarDatesSet,
  onCalendarQuickActionScopeChange,
  onOpenQuickActions,
}: AppointmentsSchedulerViewProps) {
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const { appointmentText } = useAppointmentLabels();

  const shouldRenderFiltersDialog = filtersModalOpen;
  const shouldRenderSearchSheet = searchModalOpen;
  const shouldRenderQueueSheet = queueModalOpen || queueScheduleDraft !== null;
  const activeFilterCount = countActiveMobileAgendaFilters({
    filters,
    todayDate,
    weekStart,
    weekEnd,
  });

  const queueCountLabel =
    appointmentRequests.length > 0
      ? `${appointmentText("appointments_queue")} (${appointmentRequests.length})`
      : appointmentText("appointments_queue");

  const toolbarPatientOptions = useMemo(
    () =>
      patients.map((patient) => ({
        id: patient.id,
        label: `${patient.patient_id} · ${patientName(patient)}`,
      })),
    [patients],
  );
  const handleMobileSearchChange = useCallback(
    (value: string) =>
      setFilters((current) => ({
        ...current,
        search: value,
      })),
    [setFilters],
  );
  const handleOpenOwnReportAppointment = useCallback(
    (appointmentId: string) => onOpenDetail(appointmentId, "clinical"),
    [onOpenDetail],
  );

  return (
    <div className="space-y-4">
      <MemoizedAppointmentsPageChrome
        title={t.appointments_title}
        createLabel={t.appointments_new}
        refreshTitle={appointmentText("appointments_refresh")}
        canCreate={canCreate}
        reportsToggleLabel={
          canSubmitOwnReports
            ? reportsFocusActive
              ? lang === "de"
                ? "Zum Kalender"
                : "К календарю"
              : lang === "de"
                ? "Meine Berichte"
                : "Мои отчёты"
            : undefined
        }
        reportsToggleActive={reportsFocusActive}
        onToggleReports={onToggleReports}
        backTo={returnToOrder}
        backLabel={t.appointments_back_to_order}
        onCreate={onCreate}
        onRefresh={onRefresh}
        appointmentsError={appointmentsError}
        appointmentsNotice={appointmentsNotice}
        appointmentsAuxiliaryError={appointmentsAuxiliaryError}
        metadataError={metadataError}
      />

      {filters.orderId ? (
        <div
          data-testid="appointments-order-filter-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs text-sky-900 dark:border-sky-900/60 dark:bg-sky-950/30 dark:text-sky-200"
        >
          <span>
            {lang === "de"
              ? "Gefiltert nach dem ausgewählten Auftrag."
              : "Показаны приёмы только выбранного заказа."}
          </span>
          <button
            type="button"
            onClick={onClearOrderFilter}
            className="font-semibold underline underline-offset-2 hover:text-sky-950"
          >
            {lang === "de" ? "Alle Termine anzeigen" : "Показать все приёмы"}
          </button>
        </div>
      ) : null}

      <MemoizedOwnInterpreterBookingsPanel
        onOpenAppointment={onOpenDetail}
        onChanged={onRefresh}
        reloadToken={appointments}
      />

      {reportsFocusActive ? (
        <Suspense fallback={null}>
          <LazyOwnInterpreterReportsPanel
            reloadToken={`${appointmentsVersion}:${detailVersion}`}
            onOpenAppointment={handleOpenOwnReportAppointment}
          />
        </Suspense>
      ) : null}

      <AppointmentsSchedulerSurface
        useMobileAgenda={useMobileAgenda}
        mobileAgenda={{
          todayLabel: lang === "de" ? "Termine heute" : "Приёмы сегодня",
          pendingLabel: lang === "de" ? "Antwort offen" : "Ждут ответа",
          weekLabel: t.dash_this_week,
          searchLabel: t.common_search,
          searchPlaceholder: tr.common_search,
          resetLabel: t.common_reset,
          todayScopeLabel: t.appointments_today,
          weekScopeLabel: t.dash_this_week,
          mineScopeLabel: t.uiText.appointments_scope_mine,
          showMineScope: userRole !== "interpreter",
          todayAppointments,
          mobileAgendaPendingCount,
          mobileAgendaWeekCount,
          searchValue: filters.search,
          onSearchChange: handleMobileSearchChange,
          todayScopeActive:
            filters.dateFrom === todayDate && filters.dateTo === todayDate,
          weekScopeActive:
            filters.dateFrom === weekStart && filters.dateTo === weekEnd,
          mineScopeActive: mineFilterActive,
          onApplyTodayScope,
          onApplyWeekScope,
          onApplyMineScope,
          scopeOptions,
          activeOperationalScope,
          onApplyOperationalScope,
          onResetQuickScopes,
          filtersLabel: appointmentText("appointments_filters"),
          activeFilterCount,
          onOpenFilters: onOpenSearchModal,
          queueLabel: canReviewAppointmentRequests ? queueCountLabel : undefined,
          onOpenQueue: canReviewAppointmentRequests
            ? onOpenQueueModal
            : undefined,
          sections: mobileAgendaSections,
          emptyText: appointmentText(
            "appointments_no_appointments_in_the_current_mobile_scope",
          ),
          onOpenDetail,
        }}
        filtersDialog={{
          open: filtersModalOpen && shouldRenderFiltersDialog,
          onOpenChange: onFiltersModalOpenChange,
          title: appointmentText("appointments_filters"),
          operationalScopeLabel: appointmentText(
            "appointments_operational_scope",
          ),
          quickScopeLabel: appointmentText("appointments_quick_scope"),
          activeOperationalScope,
          onApplyOperationalScope,
          selectedOperationalScopeLabel,
          schedulerQuickScopeValue,
          onApplySchedulerQuickScope,
          selectedSchedulerQuickScopeLabel,
          scopeOptions,
          schedulerQuickScopeOptions,
          controlClassName: appointmentFilterControlClassName,
        }}
        searchSheet={{
          shouldRender: shouldRenderSearchSheet,
          loadingTitle: t.common_search,
          loadingLabel: appointmentText("appointments_loading_search_filters"),
          open: searchModalOpen,
          onOpenChange: onSearchModalOpenChange,
          filters,
          setFilters,
          patients,
          providers,
          taxonomyNodes,
          filterDoctors,
          staff,
          interpreters,
          onReset: onResetSearchFilters,
          onPatientChange: onSearchPatientChange,
          onProviderChange: onSearchProviderChange,
          onDoctorChange: onSearchDoctorChange,
        }}
        queueSheet={{
          shouldRender: shouldRenderQueueSheet,
          loadingTitle: t.appointments_title,
          loadingLabel: appointmentText(
            "appointments_loading_appointment_queue",
          ),
          open: queueModalOpen,
          onOpenChange: onQueueModalOpenChange,
          appointmentsLoading,
          metadataLoading,
          items: queueAppointments,
          appointmentRequests,
          appointmentRequestsLoading,
          appointmentRequestsError,
          currentUserId: userId,
          staff,
          interpreters,
          providers,
          taxonomyNodes,
          providersError,
          openDetailSheet: onOpenDetail,
          operationalScope: activeOperationalScope,
          userRole,
          attentionIndex,
          canManageStatus,
          actionBusy,
          requestActionBusy,
          scheduleDraft: queueScheduleDraft,
          onScheduleDraftChange,
          onStatusChange,
          onReviewRequest,
          onConvertRequest,
          onCancelRequest,
        }}
        toolbar={{
          filtersLabel: appointmentText("appointments_filters"),
          searchPlaceholder: t.common_search.replace(/[.…]+$/u, ""),
          patientFilterLabel: t.orders_patient,
          patientFilterValue: filters.patientId,
          patientOptions: toolbarPatientOptions,
          onPatientChange: onSearchPatientChange,
          queueLabel: queueCountLabel,
          onOpenFilters: onOpenFiltersModal,
          onOpenSearch: onOpenSearchModal,
          onOpenQueue: onOpenQueueModal,
        }}
        calendarSurface={{
          calendarRef,
          lang,
          dictionary: tr,
          calendarView,
          calendarDate,
          canEditSchedule,
          dateClick: onCalendarDateClick,
          select: canCreate ? onCalendarSelect : undefined,
          eventClick: onCalendarEventClick,
          eventDrop: onCalendarEventDrop,
          eventResize: onCalendarEventResize,
          eventContent: onCalendarEventContent,
          datesSet: onCalendarDatesSet,
          events: calendarEvents,
          calendarQuickActionMenu,
          calendarQuickActionMenuRef,
          activeCalendarQuickActionItem,
          activeCalendarQuickActionScope,
          actionBusy,
          onCalendarQuickActionScopeChange,
          onOpenQuickActions: canManageStatus ? onOpenQuickActions : undefined,
          onOpenDetail,
          onStatusChange,
        }}
      />
    </div>
  );
}
