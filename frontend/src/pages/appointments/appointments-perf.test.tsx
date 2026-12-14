import fs from "node:fs";
import path from "node:path";
import { createRef, isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { t as getTranslations } from "@/lib/i18n";

import { runWithErrorHandling, runWithFinally } from "./model/async-helpers";
import type {
  AppointmentDetail,
  AppointmentFormState,
  AppointmentListItem,
  AppointmentPermissions,
  AppointmentTimelineEvent,
  CalendarQuickActionMenuState,
  PatientSummary,
} from "./model/types";
import { calendarQuickActionsReducer } from "./ui/hooks/use-appointment-calendar-quick-actions";
import { AppointmentQuickCreate } from "./ui/scheduler/appointment-quick-create";
import { MemoizedAppointmentsPageChrome } from "./ui/scheduler/appointments-page-chrome";
import { AppointmentsSchedulerSurface } from "./ui/scheduler/appointments-scheduler-surface";
import {
  DesktopCalendarSurface,
  MemoizedDesktopCalendarSurface,
} from "./ui/scheduler/desktop-calendar-surface";
import { MemoizedDesktopSchedulerToolbar } from "./ui/scheduler/desktop-scheduler-toolbar";
import {
  InterpreterMobileAgenda,
  MemoizedInterpreterMobileAgenda,
} from "./ui/scheduler/interpreter-mobile-agenda";
import { MemoizedOwnInterpreterBookingsPanel } from "./ui/sections/own-bookings-panel";
import { MemoizedAppointmentTimelineSection } from "./ui/sections/timeline-section";
import { AppointmentsOverlayLayers } from "./ui/workspace/appointments-overlay-layers";
import { MemoizedAppointmentDesktopDetailWorkspaceContent } from "./ui/workspace/desktop-detail-workspace-content";

const mocks = vi.hoisted(() => ({
  fullCalendarProps: [] as Array<Record<string, unknown>>,
  filtersDialogRender: vi.fn(),
  searchSheetRender: vi.fn(),
  queueSheetRender: vi.fn(),
  createSheetLayerRender: vi.fn(),
  mobileDetailSheetRender: vi.fn(),
  linkedPatientRender: vi.fn(),
  linkedProviderRender: vi.fn(),
  linkedDocumentsRender: vi.fn(),
  linkedRecordsRender: vi.fn(),
  editSectionRender: vi.fn(),
  planningDoctorPickerRender: vi.fn(),
}));

vi.mock("@fullcalendar/react", () => ({
  default: (props: Record<string, unknown>) => {
    mocks.fullCalendarProps.push(props);
    return <div data-testid="mock-fullcalendar" />;
  },
}));
vi.mock("@fullcalendar/react/daygrid", () => ({ default: { id: "daygrid" } }));
vi.mock("@fullcalendar/react/timegrid", () => ({ default: { id: "timegrid" } }));
vi.mock("@fullcalendar/react/list", () => ({ default: { id: "list" } }));
vi.mock("@fullcalendar/react/interaction", () => ({ default: { id: "interaction" } }));
vi.mock("@fullcalendar/react/themes/classic", () => ({ default: { id: "classic" } }));
vi.mock("@fullcalendar/react/locales/de", () => ({ default: { code: "de" } }));
vi.mock("@fullcalendar/react/locales/ru", () => ({ default: { code: "ru" } }));
vi.mock("@fullcalendar/react/skeleton.css", () => ({}));
vi.mock("@fullcalendar/react/themes/classic/theme.css", () => ({}));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => "de",
    useLang: () => ({
      lang: "de" as const,
      t: actual.t("de"),
      setLang: () => undefined,
    }),
  };
});

vi.mock("@/pages/orders/ui/order-appointment-entry", () => ({
  PlanningDoctorPicker: () => {
    mocks.planningDoctorPickerRender();
    return <div data-testid="mock-planning-doctor-picker" />;
  },
}));

vi.mock("./data/use-patient-order-options", () => ({
  usePatientOrderOptions: () => [],
  usePatientOrderOptionsState: () => ({ orders: [], loaded: true }),
}));

vi.mock("./ui/scheduler/desktop-scheduler-filters-dialog", () => ({
  DesktopSchedulerFiltersDialog: (props: Record<string, unknown>) => {
    mocks.filtersDialogRender(props);
    return <div data-testid="spy-filters-dialog" />;
  },
}));

vi.mock("./ui/sheets/search-sheet", () => ({
  MemoizedSearchSheet: (props: Record<string, unknown>) => {
    mocks.searchSheetRender(props);
    return <div data-testid="spy-search-sheet" />;
  },
}));

vi.mock("./ui/sheets/queue-sheet", () => ({
  MemoizedQueueSheet: (props: Record<string, unknown>) => {
    mocks.queueSheetRender(props);
    return <div data-testid="spy-queue-sheet" />;
  },
}));

vi.mock("./ui/sheets/create-sheet-layer", () => ({
  CreateSheetLayer: (props: Record<string, unknown>) => {
    mocks.createSheetLayerRender(props);
    return null;
  },
}));

vi.mock("./ui/sheets/mobile-detail-sheet", () => ({
  MobileDetailSheet: (props: Record<string, unknown>) => {
    mocks.mobileDetailSheetRender(props);
    return null;
  },
}));

vi.mock("./ui/sheets/linked-sheet-layers", () => ({
  LinkedPatientSheetLayer: (props: Record<string, unknown>) => {
    mocks.linkedPatientRender(props);
    return null;
  },
  LinkedProviderSheetLayer: (props: Record<string, unknown>) => {
    mocks.linkedProviderRender(props);
    return null;
  },
  LinkedDocumentsSheetLayer: (props: Record<string, unknown>) => {
    mocks.linkedDocumentsRender(props);
    return null;
  },
  LinkedRecordsSheetLayer: (props: Record<string, unknown>) => {
    mocks.linkedRecordsRender(props);
    return null;
  },
}));

vi.mock("./ui/sections/edit-appointment-section", () => ({
  MemoizedEditAppointmentSection: (props: Record<string, unknown>) => {
    mocks.editSectionRender(props);
    return <div data-testid="spy-edit-appointment-section" />;
  },
}));

vi.mock("./ui/sections/overview-section", () => ({
  MemoizedAppointmentOverviewSection: () => <div data-testid="mock-overview-section" />,
}));

vi.mock("./ui/sections/snapshot-section", () => ({
  MemoizedAppointmentSnapshotSection: () => <div data-testid="mock-snapshot-section" />,
}));

vi.mock("./ui/sections/links-section", () => ({
  MemoizedAppointmentLinksSection: () => <div data-testid="mock-links-section" />,
}));

vi.mock("./ui/sections/attention-section", () => ({
  MemoizedAppointmentAttentionSection: () => null,
}));

vi.mock("./ui/sections/workflow/status-section", () => ({
  AppointmentStatusToggleControl: () => <div data-testid="mock-status-toggle" />,
}));

vi.mock("./ui/sections/workflow/interpreter-section", () => ({
  MemoizedAppointmentInterpreterSection: () => <div data-testid="mock-interpreter-section" />,
}));

function syntheticItem(overrides: Partial<AppointmentListItem> = {}): AppointmentListItem {
  return {
    id: "apt-synthetic-1",
    patient_id: "pat-1",
    patient_name: "Synthetic Patient",
    patient_pid: "P-100",
    order_id: "ord-1",
    order_number: "ORD-1",
    provider_id: "prov-1",
    provider_name: "Synthetic Clinic",
    doctor_id: "doc-1",
    doctor_name: "Dr. Synthetic",
    owner_user_id: "u-1",
    owner_name: "Synthetic Manager",
    owner_role: "patient_manager",
    interpreter_id: null,
    interpreter_name: null,
    interpreter_response: null,
    interpreter_needed: false,
    type: "medical",
    care_path_kind: "regular",
    status: "planned",
    title: "Synthetic Consultation",
    date: "2026-09-15",
    end_date: null,
    time_start: "09:00:00",
    time_end: "10:00:00",
    location: "Synthetic Clinic",
    category: null,
    recurrence_frequency: null,
    recurrence_interval: null,
    recurrence_count: null,
    recurrence_until: null,
    recurrence_end_mode: null,
    recurrence_series_size: 0,
    is_blocked: false,
    ...overrides,
  } as unknown as AppointmentListItem;
}

function syntheticFormSeed(overrides: Partial<AppointmentFormState> = {}): AppointmentFormState {
  return {
    patientId: "pat-1",
    orderId: "ord-1",
    providerId: "prov-1",
    doctorId: "doc-1",
    additionalDoctors: [],
    ownerUserId: "u-1",
    interpreterId: "",
    interpreterNeeded: false,
    type: "medical",
    carePathKind: "regular",
    title: "Synthetic Consultation",
    date: "2026-09-15",
    endDate: "",
    timeStart: "09:00",
    timeEnd: "10:00",
    location: "Synthetic Clinic",
    category: "",
    notes: "",
    patientPlanText: "",
    patientPreparationNote: "",
    recurrenceFrequency: "",
    recurrenceInterval: "1",
    recurrenceEndMode: "count",
    recurrenceCount: "2",
    recurrenceUntil: "",
    ...overrides,
  } as unknown as AppointmentFormState;
}

const fullPermissions: AppointmentPermissions = {
  canCreate: true,
  canEditSchedule: true,
  canDelete: true,
  canManageStatus: true,
  canAssignInterpreter: true,
  canRespondToAssignment: true,
  canManageChecklist: true,
  canViewReminders: true,
  canManageReminders: true,
  canViewTasks: true,
  canManageTasks: true,
  canManageNotes: true,
  canManageConcierge: true,
  canSubmitReport: true,
  canApproveReport: true,
  canRejectReport: true,
  canViewAttention: true,
  canViewRequestsQueue: true,
  canReviewRequests: true,
  canManageHandoff: true,
} as unknown as AppointmentPermissions;

function walkNonTestSourceFiles(rootDir: string): string[] {
  const results: string[] = [];
  for (const entry of fs.readdirSync(rootDir, { withFileTypes: true })) {
    const full = path.join(rootDir, entry.name);
    if (entry.isDirectory()) {
      results.push(...walkNonTestSourceFiles(full));
    } else if (
      (entry.name.endsWith(".ts") || entry.name.endsWith(".tsx")) &&
      !entry.name.includes(".test.") &&
      !entry.name.endsWith(".d.ts")
    ) {
      results.push(full);
    }
  }
  return results;
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.fullCalendarProps.length = 0;
});

describe("appointments Wave 3 React & rendering optimizations", () => {
  it("runs finally and error callbacks deterministically in async helpers", async () => {
    let cleaned = 0;
    const okValue = await runWithFinally(
      async () => "saved",
      () => {
        cleaned += 1;
      },
    );
    expect(okValue).toBe("saved");
    expect(cleaned).toBe(1);

    await expect(
      runWithFinally(
        async () => {
          throw new Error("synthetic-failure");
        },
        () => {
          cleaned += 1;
        },
      ),
    ).rejects.toThrow("synthetic-failure");
    expect(cleaned).toBe(2);

    const seenErrors: unknown[] = [];
    const recovered = await runWithErrorHandling(
      async () => {
        throw new Error("handled-failure");
      },
      (err) => {
        seenErrors.push(err);
      },
      () => {
        cleaned += 1;
      },
    );
    expect(recovered).toBeUndefined();
    expect(seenErrors).toHaveLength(1);
    expect(cleaned).toBe(3);

    const succeeded = await runWithErrorHandling(
      async () => 42,
      (err) => {
        seenErrors.push(err);
      },
      () => {
        cleaned += 1;
      },
    );
    expect(succeeded).toBe(42);
    expect(seenErrors).toHaveLength(1);
    expect(cleaned).toBe(4);
  });

  it("wraps scheduler chrome, toolbar, calendar, mobile agenda, and own bookings in React.memo", () => {
    const memoSymbol = Symbol.for("react.memo");
    for (const component of [
      MemoizedDesktopCalendarSurface,
      MemoizedAppointmentsPageChrome,
      MemoizedDesktopSchedulerToolbar,
      MemoizedInterpreterMobileAgenda,
      MemoizedOwnInterpreterBookingsPanel,
    ]) {
      expect((component as { $$typeof?: symbol }).$$typeof).toBe(memoSymbol);
    }
  });

  it("isolates FullCalendar viewport from quick-action menu, actionBusy, and dictionary changes", () => {
    const calendarRef = createRef<never>();
    const menuRef = createRef<HTMLDivElement | null>();
    const events = [{ id: "apt-synthetic-1", title: "Synthetic Consultation" }];
    const dateClick = vi.fn();
    const select = vi.fn();
    const eventClick = vi.fn();
    const eventDrop = vi.fn();
    const eventResize = vi.fn();
    const eventContent = vi.fn(() => null);
    const datesSet = vi.fn();
    const onOpenQuickActions = vi.fn();

    const baseProps = {
      calendarRef,
      lang: "de" as const,
      dictionary: getTranslations("de"),
      calendarView: "timeGridWeek" as const,
      calendarDate: "2026-09-15",
      canEditSchedule: true,
      dateClick,
      select,
      eventClick,
      eventDrop,
      eventResize,
      eventContent,
      datesSet,
      events,
      calendarQuickActionMenu: null as CalendarQuickActionMenuState | null,
      calendarQuickActionMenuRef: menuRef,
      activeCalendarQuickActionItem: null as AppointmentListItem | null,
      activeCalendarQuickActionScope: "single" as const,
      actionBusy: false,
      onCalendarQuickActionScopeChange: vi.fn(),
      onOpenQuickActions,
      onOpenDetail: vi.fn(),
      onStatusChange: vi.fn(),
    };

    const closedElement = DesktopCalendarSurface(baseProps) as ReactElement<{
      children: ReactNode[];
    }>;
    const viewportChild = closedElement.props.children[0];
    expect(isValidElement(viewportChild)).toBe(true);
    const memoType = (viewportChild as ReactElement).type as { $$typeof?: symbol };
    expect(memoType.$$typeof).toBe(Symbol.for("react.memo"));
    const viewportPropKeys = Object.keys(
      (viewportChild as ReactElement<Record<string, unknown>>).props,
    ).sort();
    expect(viewportPropKeys).toEqual([
      "calendarDate",
      "calendarRef",
      "calendarView",
      "canEditSchedule",
      "dateClick",
      "datesSet",
      "eventClick",
      "eventContent",
      "eventDrop",
      "eventResize",
      "events",
      "lang",
      "onOpenQuickActions",
      "select",
    ]);

    const closedHtml = renderToStaticMarkup(<DesktopCalendarSurface {...baseProps} />);
    expect(closedHtml).toContain('data-testid="mock-fullcalendar"');
    expect(closedElement.props.children[1]).toBeNull();

    const openHtml = renderToStaticMarkup(
      <DesktopCalendarSurface
        {...baseProps}
        dictionary={getTranslations("ru")}
        actionBusy
        calendarQuickActionMenu={{ appointmentId: "apt-synthetic-1", top: 120, left: 240 }}
        activeCalendarQuickActionItem={syntheticItem()}
        activeCalendarQuickActionScope="series"
      />,
    );
    expect(openHtml).toContain('data-testid="mock-fullcalendar"');
    expect(mocks.fullCalendarProps).toHaveLength(2);
    expect(mocks.fullCalendarProps[0].plugins).toBe(mocks.fullCalendarProps[1].plugins);
    expect(mocks.fullCalendarProps[0].headerToolbar).toBe(
      mocks.fullCalendarProps[1].headerToolbar,
    );
    expect(mocks.fullCalendarProps[0].eventTimeFormat).toBe(
      mocks.fullCalendarProps[1].eventTimeFormat,
    );
    expect(mocks.fullCalendarProps[0].slotHeaderFormat).toBe(
      mocks.fullCalendarProps[1].slotHeaderFormat,
    );
  });

  it("keeps calendarQuickActionsReducer referentially stable on redundant dismiss/scope updates", () => {
    const initial = { menu: null, scope: "single" as const };
    expect(calendarQuickActionsReducer(initial, { type: "dismiss" })).toBe(initial);
    expect(
      calendarQuickActionsReducer(initial, { type: "set-scope", scope: "single" }),
    ).toBe(initial);

    const menu: CalendarQuickActionMenuState = {
      appointmentId: "apt-1",
      top: 80,
      left: 100,
    };
    const opened = calendarQuickActionsReducer(initial, {
      type: "toggle-menu",
      appointmentId: "apt-1",
      menu,
    });
    expect(opened.menu).toEqual(menu);
    expect(opened.scope).toBe("single");

    const updatedScope = calendarQuickActionsReducer(opened, {
      type: "set-scope",
      scope: "series",
    });
    expect(updatedScope.scope).toBe("series");
    expect(
      calendarQuickActionsReducer(updatedScope, { type: "set-scope", scope: "series" }),
    ).toBe(updatedScope);

    const closed = calendarQuickActionsReducer(updatedScope, {
      type: "toggle-menu",
      appointmentId: "apt-1",
      menu,
    });
    expect(closed.menu).toBeNull();
  });

  it("preserves barrel hygiene, linked-sheet direct import, and avoids mixed static+dynamic lazy chunks", () => {
    const barrelSource = fs.readFileSync(path.resolve(__dirname, "index.ts"), "utf8");
    expect(barrelSource).toContain("AppointmentsPage");
    expect(barrelSource).not.toMatch(/DesktopCalendarSurface|CreateAppointmentSheet|QueueSheet/);

    const linkedLayersSource = fs.readFileSync(
      path.resolve(__dirname, "ui/sheets/linked-sheet-layers.tsx"),
      "utf8",
    );
    expect(linkedLayersSource).toContain(
      'import("@/pages/patients/ui/sheets/patient-list-detail-sheet")',
    );
    expect(linkedLayersSource).not.toContain('import("@/pages/patients")');

    const lazyOnlyTargets = [
      "ui/scheduler/desktop-calendar-surface",
      "ui/scheduler/desktop-scheduler-filters-dialog",
      "ui/scheduler/interpreter-mobile-agenda",
      "ui/sections/own-reports-panel",
      "ui/scheduler/appointment-quick-create",
      "ui/sections/workflow/workflow-tab",
    ];
    const sourceFiles = walkNonTestSourceFiles(__dirname);
    for (const filePath of sourceFiles) {
      const content = fs.readFileSync(filePath, "utf8");
      for (const target of lazyOnlyTargets) {
        const staticValueImport = new RegExp(
          `^import\\s+(?!type\\b)[^\\n]*["'][^"']*${target}["']`,
          "m",
        );
        expect(
          staticValueImport.test(content),
          `Unexpected static value import of lazy module ${target} in ${path.relative(__dirname, filePath)}`,
        ).toBe(false);
      }
    }
  });

  it("does not mount closed scheduler dialogs/sheets or closed quick-create/edit layers", () => {
    renderToStaticMarkup(
      <AppointmentsSchedulerSurface
        useMobileAgenda={false}
        mobileAgenda={{
          todayLabel: "Today",
          pendingLabel: "Pending",
          weekLabel: "Week",
          searchLabel: "Search",
          searchPlaceholder: "Search",
          resetLabel: "Reset",
          todayScopeLabel: "Today",
          weekScopeLabel: "Week",
          mineScopeLabel: "Mine",
          todayAppointments: 0,
          mobileAgendaPendingCount: 0,
          mobileAgendaWeekCount: 0,
          searchValue: "",
          onSearchChange: vi.fn(),
          todayScopeActive: false,
          weekScopeActive: false,
          mineScopeActive: false,
          onApplyTodayScope: vi.fn(),
          onApplyWeekScope: vi.fn(),
          onApplyMineScope: vi.fn(),
          scopeOptions: [],
          activeOperationalScope: "all",
          onApplyOperationalScope: vi.fn(),
          onResetQuickScopes: vi.fn(),
          filtersLabel: "Filters",
          activeFilterCount: 0,
          onOpenFilters: vi.fn(),
          sections: [],
          emptyText: "Empty",
          onOpenDetail: vi.fn(),
        }}
        filtersDialog={{
          open: false,
          onOpenChange: vi.fn(),
          filters: {
            search: "",
            patientId: "",
            providerId: "",
            interpreterId: "",
            ownerUserId: "",
            type: "",
            carePathKind: "",
            status: "",
            onlyMine: false,
            onlyUnassignedInterpreter: false,
            onlyPendingResponse: false,
            onlyAttention: false,
          },
          setFilters: vi.fn(),
          patients: [],
          providers: [],
          interpreters: [],
          staff: [],
          canFilterByOwner: true,
          canFilterByInterpreter: true,
          activeFilterCount: 0,
          onReset: vi.fn(),
        } as unknown as Parameters<typeof AppointmentsSchedulerSurface>[0]["filtersDialog"]}
        searchSheet={{
          shouldRender: false,
          loadingTitle: "Search",
          loadingLabel: "Loading",
          open: false,
          onOpenChange: vi.fn(),
        } as unknown as Parameters<typeof AppointmentsSchedulerSurface>[0]["searchSheet"]}
        queueSheet={{
          shouldRender: false,
          loadingTitle: "Queue",
          loadingLabel: "Loading",
          open: false,
          onOpenChange: vi.fn(),
        } as unknown as Parameters<typeof AppointmentsSchedulerSurface>[0]["queueSheet"]}
        toolbar={{
          filtersLabel: "Filters",
          searchPlaceholder: "Search",
          queueLabel: "Queue",
          patientFilterLabel: "Patient",
          patientFilterValue: "__all__",
          patientOptions: [],
          onPatientChange: vi.fn(),
          onOpenFilters: vi.fn(),
          onOpenSearch: vi.fn(),
          onOpenQueue: vi.fn(),
        }}
        calendarSurface={{
          calendarRef: createRef<never>(),
          lang: "de",
          dictionary: getTranslations("de"),
          calendarView: "timeGridWeek",
          calendarDate: "2026-09-15",
          canEditSchedule: true,
          dateClick: vi.fn(),
          select: vi.fn(),
          eventClick: vi.fn(),
          eventDrop: vi.fn(),
          eventResize: vi.fn(),
          eventContent: vi.fn(() => null),
          datesSet: vi.fn(),
          events: [],
          calendarQuickActionMenu: null,
          calendarQuickActionMenuRef: createRef<HTMLDivElement | null>(),
          activeCalendarQuickActionItem: null,
          activeCalendarQuickActionScope: "single",
          actionBusy: false,
          onCalendarQuickActionScopeChange: vi.fn(),
          onOpenQuickActions: vi.fn(),
          onOpenDetail: vi.fn(),
          onStatusChange: vi.fn(),
        }}
      />,
    );
    expect(mocks.filtersDialogRender).not.toHaveBeenCalled();
    expect(mocks.searchSheetRender).not.toHaveBeenCalled();
    expect(mocks.queueSheetRender).not.toHaveBeenCalled();

    renderToStaticMarkup(
      <AppointmentsOverlayLayers
        createOpen={false}
        createSeed={syntheticFormSeed()}
        createDraft={null}
        appointments={[]}
        patients={[]}
        providers={[]}
        providersLoading={false}
        taxonomyNodes={[]}
        interpreters={[]}
        staff={[]}
        onCreateOpenChange={vi.fn()}
        onCreateDraftChange={vi.fn()}
        onCreateDraftDiscard={vi.fn()}
        onCreated={vi.fn()}
        onPlannedNext={vi.fn()}
        linkedPatient={{
          open: false,
          onOpenChange: vi.fn(),
          patient: null,
          loading: false,
          error: "",
          canViewAssignments: false,
          staff: [],
          onReload: vi.fn(),
        } as unknown as Parameters<typeof AppointmentsOverlayLayers>[0]["linkedPatient"]}
        linkedProvider={{
          open: false,
          onOpenChange: vi.fn(),
          provider: null,
          loading: false,
          error: "",
        } as unknown as Parameters<typeof AppointmentsOverlayLayers>[0]["linkedProvider"]}
        linkedDocuments={{
          open: false,
          onOpenChange: vi.fn(),
          patientId: null,
          patientName: "",
          documents: [],
          loading: false,
          error: "",
          onReload: vi.fn(),
        } as unknown as Parameters<typeof AppointmentsOverlayLayers>[0]["linkedDocuments"]}
        linkedPreview={{
          open: false,
          onOpenChange: vi.fn(),
          label: "",
          loading: false,
          error: "",
          payload: null,
          kind: null,
        }}
        isMobile={false}
        detailOpen={false}
        shouldRenderDetailSheetContent={false}
        onMobileDetailOpenChange={vi.fn()}
        mobileDetailProps={{} as Parameters<typeof AppointmentsOverlayLayers>[0]["mobileDetailProps"]}
        pendingCancellationOpen={false}
        cancellationTitle=""
        cancellationDescription=""
        cancellationCancelLabel=""
        cancellationConfirmLabel=""
        onDismissCancellation={vi.fn()}
        onConfirmCancellation={vi.fn()}
        quickCreate={null}
        onCloseQuickCreate={vi.fn()}
        onQuickCreated={vi.fn()}
        onQuickCreateExpand={vi.fn()}
      />,
    );
    expect(mocks.planningDoctorPickerRender).not.toHaveBeenCalled();

    const detail = syntheticItem() as unknown as AppointmentDetail;
    const detailHtml = renderToStaticMarkup(
      <MemoizedAppointmentDesktopDetailWorkspaceContent
        detailLoading={false}
        detailError=""
        detail={detail}
        detailVersion={1}
        detailTab="overview"
        extendedResourcesReady
        appointmentsNotice=""
        detailAttention={null}
        timelineEvents={[]}
        appointments={[]}
        providers={[]}
        taxonomyNodes={[]}
        staff={[]}
        patientAssigneeIds={new Set()}
        interpreters={[]}
        permissions={fullPermissions}
        currentUserId="u-1"
        currentUserRole="patient_manager"
        detailDefaultAssigneeId="u-1"
        doctorFollowUpAssignees={[]}
        handoffStakeholders={[]}
        followUpAssigneeId="u-1"
        setFollowUpAssigneeId={vi.fn()}
        detailChecklist={[]}
        detailReminders={[]}
        detailTasks={[]}
        taskAssignableStaff={[]}
        detailServices={[]}
        detailReport={null}
        doctorDirectedReminders={[]}
        doctorDirectedTasks={[]}
        incomingDataChecklist={[]}
        incomingDataReminders={[]}
        incomingDataTasks={[]}
        packageEndReminders={[]}
        packageEndTasks={[]}
        externalCommunicationEntries={[]}
        externalHandoffReminders={[]}
        externalHandoffTasks={[]}
        findingsChecklist={[]}
        findingsReminders={[]}
        findingsTasks={[]}
        openChecklistCount={0}
        openTaskCount={0}
        pendingReminderCount={0}
        interpreterReportReady={false}
        completionWarnings={[]}
        reportReviewMeta=""
        detailDisplay={{
          canSubmitInterpreterReport: false,
          canResubmitRejectedReport: false,
          showReportReviewActions: false,
          canShowConciergeSection: false,
          canShowBillingHandoffSection: false,
        }}
        nonMedicalProviders={[]}
        conciergeStaff={[]}
        billingStaff={[]}
        billingHandoffReminders={[]}
        billingHandoffTasks={[]}
        openBillingHandoffTasks={[]}
        readyConciergeServices={[]}
        settledConciergeServices={[]}
        billingReadinessWarnings={[]}
        onOpenDetail={vi.fn()}
        onOpenPreview={vi.fn()}
        onRefresh={vi.fn()}
        onError={vi.fn()}
        onNotice={vi.fn()}
        onEditSaved={vi.fn()}
        onDeleteAppointment={vi.fn(async () => undefined)}
        onFollowUpVisitCreated={vi.fn()}
      />,
    );
    expect(detailHtml).toContain('data-testid="mock-overview-section"');
    expect(mocks.editSectionRender).not.toHaveBeenCalled();
  });

  it("renders native dialog in AppointmentQuickCreate and content-visibility on long flat lists", () => {
    const patients: PatientSummary[] = [
      {
        id: "pat-1",
        patient_id: "P-100",
        first_name: "Synthetic",
        last_name: "Patient",
      } as unknown as PatientSummary,
    ];
    const quickCreateHtml = renderToStaticMarkup(
      <AppointmentQuickCreate
        seed={syntheticFormSeed()}
        anchor={{ x: 240, y: 180 }}
        patients={patients}
        lang="de"
        onClose={vi.fn()}
        onCreated={vi.fn()}
        onMore={vi.fn()}
      />,
    );
    expect(quickCreateHtml).toContain("<dialog open");
    expect(quickCreateHtml).not.toContain('role="dialog"');

    const agendaHtml = renderToStaticMarkup(
      <InterpreterMobileAgenda
        todayLabel="Today"
        pendingLabel="Pending"
        weekLabel="Week"
        searchLabel="Search"
        searchPlaceholder="Search"
        resetLabel="Reset"
        todayScopeLabel="Today"
        weekScopeLabel="Week"
        mineScopeLabel="Mine"
        todayAppointments={1}
        mobileAgendaPendingCount={0}
        mobileAgendaWeekCount={1}
        searchValue=""
        onSearchChange={vi.fn()}
        todayScopeActive={false}
        weekScopeActive={false}
        mineScopeActive={false}
        onApplyTodayScope={vi.fn()}
        onApplyWeekScope={vi.fn()}
        onApplyMineScope={vi.fn()}
        scopeOptions={[]}
        activeOperationalScope="all"
        onApplyOperationalScope={vi.fn()}
        onResetQuickScopes={vi.fn()}
        filtersLabel="Filters"
        activeFilterCount={0}
        onOpenFilters={vi.fn()}
        sections={[
          {
            date: "2026-09-15",
            label: "Di., 15.09.2026",
            itemCount: 1,
            pendingResponseCount: 0,
            items: [syntheticItem()],
          },
        ]}
        emptyText="Empty"
        onOpenDetail={vi.fn()}
      />,
    );
    expect(agendaHtml).toContain("[content-visibility:auto]");
    expect(agendaHtml).toContain("[contain-intrinsic-size:auto_132px]");

    const timelineEvents: AppointmentTimelineEvent[] = [
      {
        id: "tl-1",
        timestamp: "2026-09-15T09:00:00Z",
        kind: "workflow",
        tone: "info",
        title: "Synthetic event",
        description: "Synthetic timeline entry",
        actor: "Synthetic Manager",
      } as unknown as AppointmentTimelineEvent,
    ];
    const timelineHtml = renderToStaticMarkup(
      <MemoizedAppointmentTimelineSection timelineEvents={timelineEvents} />,
    );
    expect(timelineHtml).toContain("[content-visibility:auto]");
    expect(timelineHtml).toContain("[contain-intrinsic-size:auto_42px]");
  });
});
