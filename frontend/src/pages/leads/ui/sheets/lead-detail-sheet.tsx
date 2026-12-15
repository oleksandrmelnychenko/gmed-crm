import {
  Suspense,
  lazy,
  memo,
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
} from "react";
import {
  ArrowRight,
  BookUser,
  ClipboardCheck,
  LayoutDashboard,
  LoaderCircle,
  Route,
  ShieldQuestionMark,
  UserPlus,
  type LucideIcon,
} from "lucide-react";

import { knownNoMailEmailError } from "@/components/email-domain-warning";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { portalFilterClass } from "@/components/ui/portal-tab-style";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { toast } from "@/components/ui/toast";
import { StatusBadge } from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import type { LeadDetail } from "@/lib/api/types";
import { appDateKey } from "@/lib/app-time-zone";
import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  downloadLeadAttachment,
  fetchLeadDetail,
  promoteLeadToConsole,
  resolveFailedLead,
  updateLeadGate,
  updateLeadStatus,
} from "../../data/leads-api";
import { runWithFinally } from "../../model/async-runner";
import { leadDisplayName } from "../../model/lead-display-name";
import {
  leadFailureReasonDraft,
  leadFailureReasonError,
  leadFailureReasonValue,
} from "../../model/lead-failure-reasons";
import {
  GATE_SERVER_FIELDS,
  formAfterBackgroundReload,
  leadGateFormErrors,
  type LeadGateErrors,
} from "../../model/lead-gate-form";
import {
  leadServerFieldError,
  leadToGateForm,
  leadTypeFromLead,
  nonempty,
  useLeadLabels,
} from "../../model/leads-model";
import {
  GATE_FIELD_IDS,
  blankFailedLeadForm,
  buildLeadGateUpdatePayload,
  computeLeadDetailDerivedState,
  toLeadFailureReasonDraft,
  type FailedLeadForm,
  type LeadAttachmentItem,
  type LeadDetailDerivedState,
  type LeadPaneTab,
  type LeadTranslator,
  type LoadedFailedLeadFields,
} from "../../model/leads-page-helpers";
import type { LeadDetailRecord, LeadGateForm, LeadPermissions } from "../../model/types";
import { LeadVideoCallButton } from "../lead-video-call-button";
import { OverlayDirtyBaseline } from "../overlay-dirty-baseline";
import { LeadBanner } from "../sections/lead-detail-primitives";
import { LeadOverviewTabSection } from "../sections/lead-overview-tab-section";

const loadLeadDetailsTabSection = () => import("../sections/lead-details-tab-section");
const loadLeadIntakeDetailSection = () => import("../sections/lead-intake-detail-section");
const loadLeadProcessTabSection = () => import("../sections/lead-process-tab-section");
const loadLeadQualificationTabSection = () => import("../sections/lead-qualification-tab-section");

const LazyLeadDetailsTabSection = lazy(() =>
  loadLeadDetailsTabSection().then((module) => ({ default: module.LeadDetailsTabSection })),
);
const LazyLeadIntakeDetailSection = lazy(() =>
  loadLeadIntakeDetailSection().then((module) => ({ default: module.LeadIntakeDetailSection })),
);
const LazyLeadProcessTabSection = lazy(() =>
  loadLeadProcessTabSection().then((module) => ({ default: module.LeadProcessTabSection })),
);
const LazyLeadQualificationTabSection = lazy(() =>
  loadLeadQualificationTabSection().then((module) => ({ default: module.LeadQualificationTabSection })),
);

function preloadLeadDetailTab(tab: LeadPaneTab): void {
  if (tab === "process") {
    void loadLeadProcessTabSection();
  } else if (tab === "qualification") {
    void loadLeadQualificationTabSection();
  } else if (tab === "details") {
    void loadLeadDetailsTabSection();
  }
}

function LeadDetailTabFallback({ label }: { label: string }) {
  return (
    <div
      role="status"
      className="flex min-h-[200px] items-center justify-center gap-2 text-sm text-muted-foreground"
    >
      <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
      <span>{label}</span>
    </div>
  );
}

type DetailLoadState = {
  leadId: string;
  detail: LeadDetailRecord | null;
  loading: boolean;
  error: string;
};

function dateFromKey(dateKey: string): Date {
  const [year, month, day] = dateKey.split("-").map(Number);
  return new Date(Date.UTC(year || 1970, (month || 1) - 1, day || 1, 12, 0, 0));
}

export const LeadDetailHeader = memo(function LeadDetailHeader({
  open,
  isConciergeReadOnly,
  detail,
  paneTab,
  derived,
  permissions,
  canViewPatients,
  actionBusy,
  lang,
  t,
  tx,
  onSetPaneTab,
  onOpenPatient,
  onOpenWizard,
  onUpdateStatus,
  onPromoteToConsole,
  onRequestConvert,
}: {
  open: boolean;
  isConciergeReadOnly: boolean;
  detail: LeadDetailRecord | null;
  paneTab: LeadPaneTab;
  derived: LeadDetailDerivedState;
  permissions: LeadPermissions;
  canViewPatients: boolean;
  actionBusy: string | null;
  lang: Lang;
  t: Translations;
  tx: LeadTranslator;
  onSetPaneTab: (tab: LeadPaneTab) => void;
  onOpenPatient: (patientId: string) => void;
  onOpenWizard: (leadId: string) => void;
  onUpdateStatus: (leadId: string, status: string) => void;
  onPromoteToConsole: (leadId: string) => void;
  onRequestConvert: (lead: LeadDetail) => void;
}) {
  const conciergeTabsRef = useRef<HTMLDivElement | null>(null);
  const conciergeTabPillRef = useRef<HTMLSpanElement | null>(null);
  const conciergeTabPillReadyRef = useRef(false);

  useEffect(() => {
    if (!isConciergeReadOnly || !open) {
      conciergeTabPillReadyRef.current = false;
      return;
    }
    const tabs = conciergeTabsRef.current;
    const pill = conciergeTabPillRef.current;
    if (!tabs || !pill) return;

    const activeTab = () => tabs.querySelector<HTMLElement>(`[data-pane-tab="${paneTab}"]`);
    const movePill = (animate: boolean) => {
      const active = activeTab();
      if (!active) return;
      if (!animate) {
        const previousTransition = pill.style.transition;
        pill.style.transition = "none";
        pill.style.transform = `translateX(${active.offsetLeft}px)`;
        pill.style.width = `${active.offsetWidth}px`;
        void pill.offsetWidth;
        pill.style.transition = previousTransition;
        return;
      }
      pill.style.transform = `translateX(${active.offsetLeft}px)`;
      pill.style.width = `${active.offsetWidth}px`;
    };

    const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const animationFrame = window.requestAnimationFrame(() => {
      movePill(conciergeTabPillReadyRef.current && !reduceMotion);
      conciergeTabPillReadyRef.current = true;
      tabs.dataset.pillReady = "true";
    });
    const handleResize = () => movePill(false);
    window.addEventListener("resize", handleResize);
    return () => {
      window.cancelAnimationFrame(animationFrame);
      window.removeEventListener("resize", handleResize);
    };
  }, [isConciergeReadOnly, open, paneTab]);

  const paneTabs: Array<{
    key: LeadPaneTab;
    label: string;
    icon: LucideIcon;
  }> = [
    { key: "overview", label: t.lead_tab_overview, icon: LayoutDashboard },
    { key: "process", label: t.lead_tab_process, icon: Route },
    { key: "qualification", label: t.lead_tab_qualification, icon: ShieldQuestionMark },
    { key: "details", label: t.lead_tab_details, icon: BookUser },
  ];

  const {
    detailIsConsoleLead,
    detailCanPromoteToConsole,
    detailConvertDisabledReason,
    detailIsConverted,
    detailCanOpenWizard,
    detailCanReopen,
    detailCanConvertNow,
  } = derived;

  return (
    <div className="shrink-0 border-b border-border px-4 pt-3 pb-2 pr-12">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <h2 className="min-w-0 text-base font-medium text-foreground">
          {detail ? leadDisplayName(detail, tx) : t.leads_title}
        </h2>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {isConciergeReadOnly ? (
            <StatusBadge tone="neutral">
              {lang === "de" ? "Nur ansehen" : "Только просмотр"}
            </StatusBadge>
          ) : null}
          {detail && permissions.canEdit ? (
            <LeadVideoCallButton
              leadId={detail.id}
              videoCallTargets={detail.video_call_targets}
              disabled={Boolean(actionBusy)}
              tx={tx}
            />
          ) : null}
          {detail && detailIsConverted && detail.converted_patient_id && canViewPatients ? (
            <Button
              type="button"
              size="sm"
              data-testid="lead-open-patient"
              onClick={() => onOpenPatient(detail.converted_patient_id!)}
            >
              <UserPlus className="size-3.5" />
              {tx("Открыть карточку пациента", "Patientenakte öffnen")}
            </Button>
          ) : null}
          {detail && detailCanOpenWizard ? (
            <Button
              type="button"
              variant={detailIsConverted || detailCanConvertNow || detailCanPromoteToConsole ? "outline" : "default"}
              size="sm"
              data-testid="lead-open-wizard"
              onClick={() => onOpenWizard(detail.id)}
            >
              <ClipboardCheck className="size-3.5" />
              {lang === "de" ? "Bearbeiten" : "Обработать"}
            </Button>
          ) : null}
          {detail && detailCanReopen ? (
            <Button
              type="button"
              size="sm"
              data-testid="lead-reopen"
              disabled={Boolean(actionBusy)}
              onClick={() => onUpdateStatus(detail.id, "in_progress")}
            >
              {actionBusy === `status:${detail.id}:in_progress` ? (
                <LoaderCircle className="size-3.5 animate-spin" />
              ) : null}
              {tx("Вернуть в работу", "Zurück in Bearbeitung")}
            </Button>
          ) : null}
          {detail && permissions.canEdit && detailCanPromoteToConsole ? (
            <Button
              type="button"
              size="sm"
              className="shrink-0"
              disabled={Boolean(actionBusy)}
              title={t.lead_promote_to_console_description}
              onClick={() => onPromoteToConsole(detail.id)}
            >
              {actionBusy === `promote-console:${detail.id}` ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <ArrowRight className="size-4" />
              )}
              {actionBusy === `promote-console:${detail.id}`
                ? t.lead_promoting_to_console
                : t.lead_promote_to_console}
            </Button>
          ) : detail && detailCanConvertNow ? (
            <Button
              type="button"
              size="sm"
              className="shrink-0"
              disabled={Boolean(actionBusy)}
              title={detailConvertDisabledReason}
              onClick={() => onRequestConvert(detail)}
            >
              {actionBusy === `convert:${detail.id}` ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <UserPlus className="size-4" />
              )}
              {t.lead_convert_action}
            </Button>
          ) : null}
        </div>
      </div>

      {detailIsConsoleLead ? (
        isConciergeReadOnly ? (
          <nav
            className="mt-3 overflow-x-auto overscroll-x-contain [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
            aria-label={lang === "de" ? "Lead-Bereiche" : "Разделы лида"}
          >
            <div className="flex w-max min-w-full justify-center py-1">
              <div ref={conciergeTabsRef} className="t-tabs lead-wizard-step-tabs" role="tablist">
                <span
                  ref={conciergeTabPillRef}
                  className="t-tabs-pill lead-wizard-step-pill"
                  aria-hidden="true"
                />
                {paneTabs.map((tab) => {
                  const isActive = paneTab === tab.key;
                  const TabIcon = tab.icon;
                  return (
                    <button
                      key={tab.key}
                      type="button"
                      role="tab"
                      data-pane-tab={tab.key}
                      aria-selected={isActive}
                      onMouseEnter={() => preloadLeadDetailTab(tab.key)}
                      onFocus={() => preloadLeadDetailTab(tab.key)}
                      onClick={() => onSetPaneTab(tab.key)}
                      className="t-tab lead-wizard-step-tab focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      <TabIcon aria-hidden="true" className="size-4 shrink-0" />
                      <span className="whitespace-nowrap">{tab.label}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          </nav>
        ) : (
          <div role="group" aria-label={lang === "de" ? "Lead-Bereiche" : "Разделы лида"} className="mt-2 flex flex-wrap gap-1">
            {paneTabs.map((tab) => {
              const isActive = paneTab === tab.key;
              const TabIcon = tab.icon;
              return (
                <button
                  key={tab.key}
                  type="button"
                  onMouseEnter={() => preloadLeadDetailTab(tab.key)}
                  onFocus={() => preloadLeadDetailTab(tab.key)}
                  onClick={() => onSetPaneTab(tab.key)}
                  className={portalFilterClass(isActive)}
                  aria-pressed={isActive}
                >
                  <TabIcon aria-hidden="true" className="size-4 shrink-0 text-foreground" />
                  {tab.label}
                </button>
              );
            })}
          </div>
        )
      ) : null}
    </div>
  );
});

export function LeadDetailSheet({
  open,
  leadId,
  refreshVersion,
  isConciergeReadOnly,
  permissions,
  canViewPatients,
  canOpenTaskManager,
  userRole,
  lang,
  locale,
  t,
  tx,
  localizeLeadError,
  onOpenChange,
  onOpenPatient,
  onOpenWizard,
  onPromotedToConsole,
  onRequestConvert,
  onReload,
  onPageError,
}: {
  open: boolean;
  leadId: string;
  refreshVersion: number;
  isConciergeReadOnly: boolean;
  permissions: LeadPermissions;
  canViewPatients: boolean;
  canOpenTaskManager: boolean;
  userRole?: string | null;
  lang: Lang;
  locale: string;
  t: Translations;
  tx: LeadTranslator;
  localizeLeadError: (error: unknown, fallback?: string) => string;
  onOpenChange: (open: boolean) => void;
  onOpenPatient: (patientId: string) => void;
  onOpenWizard: (leadId: string) => void;
  onPromotedToConsole: (leadId: string) => void;
  onRequestConvert: (lead: LeadDetail) => void;
  onReload: () => void;
  onPageError?: (message: string) => void;
}) {
  const { computeLeadConversionGate } = useLeadLabels();
  const failedLoadMessage = t.common_failed_load;

  const [detailState, setDetailState] = useState<DetailLoadState | null>(null);
  const [paneTabState, setPaneTabState] = useState<{ leadId: string; tab: LeadPaneTab }>({
    leadId,
    tab: "overview",
  });
  const [actionBusy, setActionBusy] = useState<string | null>(null);
  const [gateForm, setGateForm] = useState<LeadGateForm | null>(null);
  const [gateBusy, setGateBusy] = useState(false);
  const [gateErrors, setGateErrors] = useState<LeadGateErrors>({});
  const [gateBirthDateEntryError, setGateBirthDateEntryError] = useState<string | null>(null);
  const [gateSaveError, setGateSaveError] = useState("");
  const [failedLeadForm, setFailedLeadForm] = useState<FailedLeadForm>(blankFailedLeadForm);
  const [failedLeadBusy, setFailedLeadBusy] = useState(false);
  const [failedReasonError, setFailedReasonError] = useState("");
  const [failedDeleteConfirmOpen, setFailedDeleteConfirmOpen] = useState(false);
  const [leadFormsBaselineVersion, bumpLeadFormsBaseline] = useReducer(
    (version: number) => version + 1,
    0,
  );
  const loadedLeadFormsRef = useRef<{
    leadId: string;
    gate: LeadGateForm;
    failed: LoadedFailedLeadFields;
  } | null>(null);
  const takeStoredLeadFormsRef = useRef(false);

  const setPaneTab = useCallback(
    (tab: LeadPaneTab) => {
      setPaneTabState({ leadId, tab });
    },
    [leadId],
  );
  const paneTab: LeadPaneTab = paneTabState.leadId === leadId ? paneTabState.tab : "overview";

  const activeDetailState = detailState?.leadId === leadId ? detailState : null;
  const detail = activeDetailState?.detail ?? null;
  const detailLoading = Boolean(open && leadId && permissions.canOpen)
    && (!activeDetailState || activeDetailState.loading);
  const detailError = activeDetailState?.error ?? "";

  const setDetailError = useCallback(
    (message: string) => {
      setDetailState((current) =>
        current && current.leadId === leadId
          ? { ...current, error: message }
          : { leadId, detail: null, loading: false, error: message },
      );
    },
    [leadId],
  );

  useEffect(() => {
    if (!permissions.canOpen || !open || !leadId) return;

    let cancelled = false;
    void fetchLeadDetail(leadId)
      .then((item) => {
        if (cancelled) return;
        const storedReason = leadFailureReasonDraft(item.failed_outcome?.reason);
        const storedGate = leadToGateForm(item);
        const storedFailed: LoadedFailedLeadFields = {
          reason: storedReason.choice,
          reasonText: storedReason.text,
          note: item.failed_outcome?.note ?? "",
        };
        const loaded = loadedLeadFormsRef.current;
        const refreshed =
          loaded && loaded.leadId === item.id && !takeStoredLeadFormsRef.current ? loaded : null;
        loadedLeadFormsRef.current = { leadId: item.id, gate: storedGate, failed: storedFailed };
        takeStoredLeadFormsRef.current = false;

        startTransition(() => {
          setDetailState({ leadId, detail: item, loading: false, error: "" });
          if (!refreshed) {
            bumpLeadFormsBaseline();
            setFailedReasonError("");
            setGateErrors({});
            setGateBirthDateEntryError(null);
            setGateSaveError("");
          }
          setGateForm((current) =>
            refreshed && current
              ? formAfterBackgroundReload(current, refreshed.gate, storedGate)
              : storedGate,
          );
          setFailedLeadForm((current) => ({
            resolution: current.resolution,
            ...(refreshed
              ? formAfterBackgroundReload<LoadedFailedLeadFields>(
                  {
                    reason: current.reason,
                    reasonText: current.reasonText,
                    note: current.note,
                  },
                  refreshed.failed,
                  storedFailed,
                )
              : storedFailed),
          }));
        });
      })
      .catch((fetchError: unknown) => {
        if (cancelled) return;
        setDetailState((current) => ({
          leadId,
          detail: current?.leadId === leadId ? current.detail : null,
          loading: false,
          error: localizeLeadError(fetchError, failedLoadMessage),
        }));
      });

    return () => {
      cancelled = true;
    };
  }, [failedLoadMessage, leadId, localizeLeadError, open, permissions.canOpen, refreshVersion]);

  const effectiveFailedLeadForm = useMemo<FailedLeadForm>(
    () =>
      failedLeadForm.resolution === "delete" &&
      userRole !== "patient_manager" &&
      userRole !== "ceo"
        ? { ...failedLeadForm, resolution: "archive" }
        : failedLeadForm,
    [failedLeadForm, userRole],
  );

  const updateStatus = useCallback(
    async (targetLeadId: string, status: string) => {
      if (!permissions.canEdit) return;
      setActionBusy(`status:${targetLeadId}:${status}`);
      await runWithFinally(
        async () => {
          try {
            await updateLeadStatus(targetLeadId, status);
            onReload();
          } catch (actionError) {
            const message = localizeLeadError(actionError, t.common_failed_update);
            onPageError?.(message);
            setDetailError(message);
          }
        },
        () => {
          setActionBusy(null);
        },
      );
    },
    [localizeLeadError, onPageError, onReload, permissions.canEdit, setDetailError, t.common_failed_update],
  );

  const promoteToConsole = useCallback(
    async (targetLeadId: string) => {
      if (!permissions.canEdit) return;
      setActionBusy(`promote-console:${targetLeadId}`);
      setDetailError("");
      await runWithFinally(
        async () => {
          try {
            await promoteLeadToConsole(targetLeadId);
            clearApiCache("/leads");
            clearApiCache(`/leads/${targetLeadId}`);
            setPaneTab("overview");
            onPromotedToConsole(targetLeadId);
          } catch (actionError) {
            const message = localizeLeadError(actionError, t.common_failed_update);
            onPageError?.(message);
            setDetailError(message);
          }
        },
        () => {
          setActionBusy(null);
        },
      );
    },
    [
      localizeLeadError,
      onPageError,
      onPromotedToConsole,
      permissions.canEdit,
      setDetailError,
      setPaneTab,
      t.common_failed_update,
    ],
  );

  const handleSaveGateForm = useCallback(
    async (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (!permissions.canEdit || !leadId || !gateForm || !detail) return;
      const errors = leadGateFormErrors(gateForm, leadToGateForm(detail), appDateKey(), tx);
      const gateEmailNoMail = knownNoMailEmailError(gateForm.email, lang);
      if (gateEmailNoMail && !errors.email) errors.email = gateEmailNoMail;
      if (gateBirthDateEntryError && !errors.dateOfBirth) {
        errors.dateOfBirth = gateBirthDateEntryError;
      }
      setGateErrors(errors);
      setGateSaveError("");
      const firstInvalid = (["email", "phone", "dateOfBirth"] as const).find(
        (field) => errors[field],
      );
      if (firstInvalid) {
        document.getElementById(GATE_FIELD_IDS[firstInvalid])?.focus();
        return;
      }

      setGateBusy(true);
      await runWithFinally(
        async () => {
          try {
            await updateLeadGate(leadId, buildLeadGateUpdatePayload(gateForm, detail));
            takeStoredLeadFormsRef.current = true;
            toast.success(tx("Данные сохранены", "Daten gespeichert"));
            onReload();
          } catch (saveError) {
            const message = localizeLeadError(saveError, t.common_failed_update);
            const field = GATE_SERVER_FIELDS[leadServerFieldError(saveError) ?? ""];
            if (field) {
              setGateErrors({ [field]: message });
              document.getElementById(GATE_FIELD_IDS[field])?.focus();
            } else {
              setGateSaveError(message);
            }
          }
        },
        () => {
          setGateBusy(false);
        },
      );
    },
    [
      detail,
      gateBirthDateEntryError,
      gateForm,
      lang,
      leadId,
      localizeLeadError,
      onReload,
      permissions.canEdit,
      t.common_failed_update,
      tx,
    ],
  );

  const submitFailedLeadResolution = useCallback(async () => {
    if (!permissions.canEdit || !leadId) return;
    const reason = leadFailureReasonValue(toLeadFailureReasonDraft(effectiveFailedLeadForm));
    if (!reason) return;

    setFailedLeadBusy(true);
    setDetailError("");
    await runWithFinally(
      async () => {
        try {
          await resolveFailedLead(leadId, {
            resolution: effectiveFailedLeadForm.resolution,
            reason,
            note: nonempty(effectiveFailedLeadForm.note),
          });
          setFailedDeleteConfirmOpen(false);
          takeStoredLeadFormsRef.current = true;
          onReload();
        } catch (resolveError) {
          setFailedDeleteConfirmOpen(false);
          setDetailError(localizeLeadError(resolveError, t.common_failed_update));
        }
      },
      () => {
        setFailedLeadBusy(false);
      },
    );
  }, [
    effectiveFailedLeadForm,
    leadId,
    localizeLeadError,
    onReload,
    permissions.canEdit,
    setDetailError,
    t.common_failed_update,
  ]);

  const handleResolveFailedLead = useCallback(
    (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (!permissions.canEdit || !leadId) return;
      const reasonError = leadFailureReasonError(
        toLeadFailureReasonDraft(effectiveFailedLeadForm),
        tx,
      );
      setFailedReasonError(reasonError ?? "");
      if (reasonError) return;
      if (effectiveFailedLeadForm.resolution === "delete") {
        setFailedDeleteConfirmOpen(true);
        return;
      }
      void submitFailedLeadResolution();
    },
    [effectiveFailedLeadForm, leadId, permissions.canEdit, submitFailedLeadResolution, tx],
  );

  const handleDownloadAttachment = useCallback(
    async (file: LeadAttachmentItem) => {
      if (!detail) return;
      try {
        const blob = await downloadLeadAttachment(detail.id, file.id);
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = file.file_name;
        document.body.appendChild(a);
        a.click();
        a.remove();
        URL.revokeObjectURL(url);
      } catch (downloadErr) {
        setDetailError(localizeLeadError(downloadErr, t.lead_download_attachment_failed));
      }
    },
    [detail, localizeLeadError, setDetailError, t.lead_download_attachment_failed],
  );

  const todayKey = appDateKey();
  const derived = useMemo(() => {
    const conversionGate =
      detail && leadTypeFromLead(detail) === "console"
        ? computeLeadConversionGate(
            {
              qualification_status: detail.qualification_status,
              conversion_ready: detail.readiness.conversion_ready,
            },
            { canConvert: permissions.canConvert },
          )
        : null;
    return computeLeadDetailDerivedState({
      detail,
      permissions,
      conversionGate,
      t,
      now: dateFromKey(todayKey),
    });
  }, [computeLeadConversionGate, detail, permissions, t, todayKey]);

  const {
    detailLeadType,
    detailMedicalHidden,
    detailIsIntakeLead,
    leadWorkflow,
    detailOutOfWork,
    detailIsConverted,
    gateEditable,
    detailIsMinor,
    detailSanctionsConfirmed,
  } = derived;

  const paneContent = (
    <div className="flex h-full flex-col">
      <LeadDetailHeader
        open={open}
        isConciergeReadOnly={isConciergeReadOnly}
        detail={detail}
        paneTab={paneTab}
        derived={derived}
        permissions={permissions}
        canViewPatients={canViewPatients}
        actionBusy={actionBusy}
        lang={lang}
        t={t}
        tx={tx}
        onSetPaneTab={setPaneTab}
        onOpenPatient={onOpenPatient}
        onOpenWizard={onOpenWizard}
        onUpdateStatus={(targetId, status) => void updateStatus(targetId, status)}
        onPromoteToConsole={(targetId) => void promoteToConsole(targetId)}
        onRequestConvert={onRequestConvert}
      />

      <div className="flex-1 space-y-4 overflow-y-auto px-5 py-4">
        <div className={cn("space-y-4 rounded-xl", isConciergeReadOnly && "mx-auto w-full max-w-6xl")}>
          {detailLoading ? (
            <div className="flex min-h-[320px] items-center justify-center text-sm text-muted-foreground">
              <LoaderCircle className="mr-2 size-4 animate-spin" />
              {t.lead_loading_detail}
            </div>
          ) : detailError && !detail ? (
            <div className="pt-1">
              <LeadBanner tone="error">{detailError}</LeadBanner>
            </div>
          ) : detail ? (
            <>
              {detailError ? <LeadBanner tone="error">{detailError}</LeadBanner> : null}
              {detailIsIntakeLead ? (
                <Suspense fallback={<LeadDetailTabFallback label={t.lead_loading_detail} />}>
                  <LazyLeadIntakeDetailSection
                    detail={detail}
                    detailLeadType={detailLeadType}
                    detailMedicalHidden={detailMedicalHidden}
                    permissions={permissions}
                    actionBusy={actionBusy}
                    lang={lang}
                    locale={locale}
                    t={t}
                    tx={tx}
                    onPromoteToConsole={(targetId) => void promoteToConsole(targetId)}
                    onDownloadAttachment={(file) => void handleDownloadAttachment(file)}
                  />
                </Suspense>
              ) : (
                <div className="space-y-5">
                  {paneTab === "overview" ? (
                    <LeadOverviewTabSection
                      detail={detail}
                      detailIsMinor={detailIsMinor}
                      detailIsConverted={detailIsConverted}
                      detailSanctionsConfirmed={detailSanctionsConfirmed}
                      canOpenTaskManager={canOpenTaskManager}
                      permissions={permissions}
                      lang={lang}
                      locale={locale}
                      t={t}
                      tx={tx}
                      onReload={onReload}
                    />
                  ) : null}

                  {paneTab === "process" ? (
                    <Suspense fallback={<LeadDetailTabFallback label={t.lead_loading_detail} />}>
                      <LazyLeadProcessTabSection
                        detail={detail}
                        leadWorkflow={leadWorkflow}
                        detailIsConverted={detailIsConverted}
                        permissions={permissions}
                        actionBusy={actionBusy}
                        locale={locale}
                        t={t}
                        tx={tx}
                        onSetPaneTab={setPaneTab}
                        onUpdateStatus={(targetId, status) => void updateStatus(targetId, status)}
                        onRequestConvert={onRequestConvert}
                      />
                    </Suspense>
                  ) : null}

                  {paneTab === "qualification" ? (
                    <Suspense fallback={<LeadDetailTabFallback label={t.lead_loading_detail} />}>
                      <LazyLeadQualificationTabSection
                        detail={detail}
                        detailMedicalHidden={detailMedicalHidden}
                        gateForm={gateForm}
                        gateEditable={gateEditable}
                        gateBusy={gateBusy}
                        gateErrors={gateErrors}
                        gateBirthDateEntryError={gateBirthDateEntryError}
                        gateSaveError={gateSaveError}
                        failedLeadForm={effectiveFailedLeadForm}
                        failedLeadBusy={failedLeadBusy}
                        failedReasonError={failedReasonError}
                        failedDeleteConfirmOpen={failedDeleteConfirmOpen}
                        permissions={permissions}
                        userRole={userRole}
                        lang={lang}
                        locale={locale}
                        t={t}
                        tx={tx}
                        onSetGateForm={setGateForm}
                        onSetGateErrors={setGateErrors}
                        onSetGateBirthDateEntryError={setGateBirthDateEntryError}
                        onSaveGateForm={(event) => void handleSaveGateForm(event)}
                        onSetFailedLeadForm={setFailedLeadForm}
                        onSetFailedReasonError={setFailedReasonError}
                        onResolveFailedLead={handleResolveFailedLead}
                        onSubmitFailedLeadResolution={() => void submitFailedLeadResolution()}
                        onSetFailedDeleteConfirmOpen={setFailedDeleteConfirmOpen}
                      />
                    </Suspense>
                  ) : null}

                  {paneTab === "details" ? (
                    <Suspense fallback={<LeadDetailTabFallback label={t.lead_loading_detail} />}>
                      <LazyLeadDetailsTabSection
                        detail={detail}
                        detailMedicalHidden={detailMedicalHidden}
                        detailOutOfWork={detailOutOfWork}
                        detailIsConverted={detailIsConverted}
                        permissions={permissions}
                        lang={lang}
                        t={t}
                        tx={tx}
                        onDownloadAttachment={(file) => void handleDownloadAttachment(file)}
                      />
                    </Suspense>
                  ) : null}
                </div>
              )}
            </>
          ) : (
            <div className="flex min-h-[320px] items-center justify-center text-sm text-muted-foreground">
              {t.lead_select_from_queue}
            </div>
          )}
        </div>
      </div>
    </div>
  );

  if (isConciergeReadOnly) {
    return (
      <Dialog open={open} onOpenChange={onOpenChange}>
        <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] max-w-none flex-col gap-0 overflow-hidden rounded-xl p-0 sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),52rem)] sm:w-[91vw] sm:max-w-[91vw]">
          <DialogTitle className="sr-only">
            {detail ? leadDisplayName(detail, tx) : t.leads_title}
          </DialogTitle>
          <OverlayDirtyBaseline version={leadFormsBaselineVersion} />
          {paneContent}
        </DialogContent>
      </Dialog>
    );
  }

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full max-w-none gap-0 border-l border-border p-0 sm:max-w-3xl xl:max-w-4xl"
      >
        <OverlayDirtyBaseline version={leadFormsBaselineVersion} />
        {paneContent}
      </SheetContent>
    </Sheet>
  );
}
