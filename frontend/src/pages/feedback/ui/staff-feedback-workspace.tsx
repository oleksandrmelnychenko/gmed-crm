import {
  startTransition,
  useEffect,
  useMemo,
  useReducer,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";
import {
  BarChart3,
  ChartNoAxesCombined,
  ClipboardPen,
  Hospital,
  Inbox,
  Languages,
  LoaderCircle,
  MessageSquare,
  RefreshCw,
  Star,
  ThumbsUp,
  Users,
} from "lucide-react";

import {
  ADMIN_INLINE_METRICS_GRID,
  AdminInlineMetric,
  AdminTableCard,
} from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Button } from "@/components/ui/button";
import {
  Banner as ShellBanner,
  PageHeader,
  StatusBadge,
  tokens,
  toneForStatus,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { berlinNowNaive } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang, type Lang, type Translations } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import {
  usePortalLabels,
  type PortalFeedbackItem,
  type PortalFeedbackSummary,
} from "@/pages/patients/model/portal-shared";

import {
  captureStaffFeedback,
  fetchFeedbackPatientAppointments,
  fetchFeedbackPatients,
  fetchStaffFeedbackWorkspace,
  reviewFeedback,
} from "../data/feedback-api";
import {
  blankFeedbackForm,
  canReviewStaffFeedback,
  canViewStaffFeedback,
  feedbackScoresPayload,
  formatFeedbackCount,
  formatFeedbackDecimal,
  formatFeedbackPercent,
  formatRatingCount,
  isRateableVisit,
  missingRequiredFeedbackScore,
  roleCanCaptureFeedback,
} from "../model/feedback-model";
import {
  FEEDBACK_DEFAULT_FROZEN_COLUMNS,
  FEEDBACK_DEFAULT_HIDDEN_COLUMNS,
  FEEDBACK_MAX_FROZEN_COLUMNS,
  FEEDBACK_REALTIME_EVENTS,
  FEEDBACK_SOURCES,
  FEEDBACK_STATUSES,
  applyStatePatch,
  buildFeedbackColumnGroups,
  buildFeedbackTableDictionary,
  createStaffFeedbackWorkspaceState,
  feedbackReviewStatusLabel,
  feedbackSourceDisplay,
  type SetFeedbackForm,
  type StaffFeedbackWorkspaceState,
  type StatePatch,
} from "../model/feedback-workspace";
import {
  Banner,
  EmptyState,
  FeedbackSummaryLine,
  LoadingState,
  RankingList,
  titleWithDot,
} from "./feedback-primitives";
import {
  StaffFeedbackCaptureSheet,
  StaffFeedbackReviewSheet,
} from "./staff-feedback-sheets";

function StaffFeedbackSummarySection({
  summary,
  lang,
  t,
  formatAverage,
  notSetLabel,
}: {
  summary: PortalFeedbackSummary | null;
  lang: Lang;
  t: Translations;
  formatAverage: (value?: number | null) => string;
  notSetLabel: string;
}) {
  return (
    <>
      <div className={ADMIN_INLINE_METRICS_GRID} data-testid="feedback-metrics">
        <AdminInlineMetric
          icon={MessageSquare}
          label={t.feedback_total_metric}
          value={summary?.total_feedback ?? 0}
          tone="sky"
        />
        <AdminInlineMetric
          icon={Star}
          label={null}
          value={summary?.nps_score ?? 0}
          description={`${summary?.promoters ?? 0} ${t.feedback_promoters_metric} / ${summary?.detractors ?? 0} ${t.feedback_detractors_metric}`}
          tone="emerald"
        />
        <AdminInlineMetric
          icon={BarChart3}
          label={t.feedback_reviewed_metric}
          value={summary?.reviewed_feedback ?? 0}
          tone="amber"
        />
        <AdminInlineMetric
          icon={Users}
          label={t.feedback_average_overall_metric}
          value={formatAverage(summary?.average_scores?.overall)}
          tone="slate"
        />
      </div>

      {summary ? (
        <div className="grid items-start gap-3 md:grid-cols-2 2xl:grid-cols-4">
          <section className="min-w-0 rounded-lg bg-card p-3 md:col-span-2">
            <div className="flex items-start justify-between gap-4">
              <div>
                <h2 className={tokens.text.sectionTitle}>
                  {titleWithDot(t.feedback_summary_title, ChartNoAxesCombined)}
                </h2>
              </div>
            </div>
            <div className="mt-3 grid gap-x-5 gap-y-1.5 sm:grid-cols-2">
              <div className="grid gap-1.5">
                <FeedbackSummaryLine
                  label={t.feedback_overall_average}
                  value={formatAverage(summary.average_scores.overall)}
                />
                <FeedbackSummaryLine
                  label={t.feedback_interpreter_average}
                  value={formatAverage(summary.average_scores.interpreter)}
                />
                <FeedbackSummaryLine
                  label={t.feedback_concierge_average}
                  value={formatAverage(summary.average_scores.concierge)}
                />
                <FeedbackSummaryLine
                  label={t.feedback_treatment_average}
                  value={formatAverage(summary.average_scores.treatment)}
                />
              </div>
              <div className="grid gap-1.5">
                <FeedbackSummaryLine
                  label={t.feedback_service_average}
                  value={formatAverage(summary.average_scores.service)}
                />
                <FeedbackSummaryLine
                  label={t.feedback_ambience_average}
                  value={formatAverage(summary.average_scores.infrastructure)}
                />
                <FeedbackSummaryLine
                  label={t.feedback_value_average}
                  value={formatAverage(summary.average_scores.price_value)}
                />
                <FeedbackSummaryLine
                  label={t.feedback_complication_rate}
                  value={formatFeedbackPercent(summary.complication_rate, lang, notSetLabel)}
                />
              </div>
            </div>
          </section>

          <RankingList
            icon={ThumbsUp}
            title={t.feedback_top_promoters_title}
            empty={t.feedback_no_promoter_ranking}
            rows={summary.top_promoters.slice(0, 5).map((item) => ({
              id: item.patient_id,
              name: item.patient_name,
              subtitle: formatFeedbackCount(lang, item.feedback_count),
              value: formatAverage(item.average_nps),
            }))}
          />

          <RankingList
            icon={Languages}
            title={t.feedback_interpreter_ranking_title}
            empty={t.feedback_no_interpreter_feedback}
            rows={summary.interpreter_ranking.slice(0, 5).map((item) => ({
              id: item.user_id ?? item.name,
              name: item.name,
              subtitle: formatRatingCount(lang, item.feedback_count),
              value: formatAverage(item.average_score),
            }))}
          />

          <div className="md:col-span-2 2xl:col-span-4">
            <RankingList
              icon={Hospital}
              title={t.feedback_clinic_ranking_title}
              empty={t.feedback_no_clinic_ranking}
              horizontal
              rows={summary.clinic_ranking.slice(0, 5).map((item) => ({
                id: item.provider_id ?? item.name,
                name: item.name,
                subtitle: formatRatingCount(lang, item.feedback_count),
                value: formatAverage(item.average_score),
              }))}
            />
          </div>
        </div>
      ) : null}
    </>
  );
}

export function StaffFeedbackWorkspace() {
  const { formatPortalDateTime, portalNotSetLabel } = usePortalLabels();
  const { user } = useAuth();
  const { lang, t } = useLang();
  const notSetLabel = portalNotSetLabel();
  const formatAverage = (value?: number | null) =>
    formatFeedbackDecimal(value, lang, notSetLabel);
  const feedbackSelectPatientError = t.feedback_select_patient_error;
  const canViewWorkspace = canViewStaffFeedback(user);
  const canCapture = roleCanCaptureFeedback(user);
  const canReview = canReviewStaffFeedback(user);

  const [staffState, dispatchStaffState] = useReducer(
    (
      state: StaffFeedbackWorkspaceState,
      patch: StatePatch<StaffFeedbackWorkspaceState>,
    ) => applyStatePatch(state, patch),
    undefined,
    createStaffFeedbackWorkspaceState,
  );
  const {
    feedback,
    summary,
    patients,
    patientAppointments,
    form,
    selectedPatientId,
    loading,
    refreshing,
    submitting,
    reviewBusy,
    error,
    loadFailed,
    loaded,
    notice,
    version,
    activeReview,
    reviewStatus,
    reviewNote,
    captureOpen,
  } = staffState;

  const setForm = useMemo<SetFeedbackForm>(
    () => (nextValue) => {
      dispatchStaffState((current) => ({
        form: typeof nextValue === "function" ? nextValue(current.form) : nextValue,
      }));
    },
    [],
  );
  const setVersion = useMemo<Dispatch<SetStateAction<number>>>(
    () => (nextValue) => {
      dispatchStaffState((current) => ({
        version: typeof nextValue === "function" ? nextValue(current.version) : nextValue,
      }));
    },
    [],
  );
  const setSelectedPatientId = useMemo<Dispatch<SetStateAction<string>>>(
    () => (nextValue) => {
      dispatchStaffState((current) => {
        const nextPatientId =
          typeof nextValue === "function"
            ? nextValue(current.selectedPatientId)
            : nextValue;
        return {
          selectedPatientId: nextPatientId,
          error:
            nextPatientId && current.error === feedbackSelectPatientError
              ? ""
              : current.error,
        };
      });
    },
    [feedbackSelectPatientError],
  );
  const setCaptureOpen = useMemo<Dispatch<SetStateAction<boolean>>>(
    () => (nextValue) => {
      dispatchStaffState((current) => ({
        captureOpen:
          typeof nextValue === "function" ? nextValue(current.captureOpen) : nextValue,
      }));
    },
    [],
  );
  const setActiveReview = useMemo<Dispatch<SetStateAction<PortalFeedbackItem | null>>>(
    () => (nextValue) => {
      dispatchStaffState((current) => ({
        activeReview:
          typeof nextValue === "function" ? nextValue(current.activeReview) : nextValue,
      }));
    },
    [],
  );
  const setReviewStatus = useMemo<Dispatch<SetStateAction<string>>>(
    () => (nextValue) => {
      dispatchStaffState((current) => ({
        reviewStatus:
          typeof nextValue === "function" ? nextValue(current.reviewStatus) : nextValue,
      }));
    },
    [],
  );
  const setReviewNote = useMemo<Dispatch<SetStateAction<string>>>(
    () => (nextValue) => {
      dispatchStaffState((current) => ({
        reviewNote:
          typeof nextValue === "function" ? nextValue(current.reviewNote) : nextValue,
      }));
    },
    [],
  );

  useDebouncedRealtimeSubscription(
    FEEDBACK_REALTIME_EVENTS,
    () => {
      if (!canViewWorkspace) return;
      clearApiCache("/feedback");
      clearApiCache("/feedback/summary");
      setVersion((value) => value + 1);
    },
    250,
  );

  useEffect(() => {
    let cancelled = false;
    if (!canViewWorkspace) {
      dispatchStaffState({
        feedback: [],
        summary: null,
        loading: false,
        refreshing: false,
      });
      return () => {
        cancelled = true;
      };
    }
    const initialLoad = loading;

    async function load() {
      dispatchStaffState({
        refreshing: !initialLoad,
      });

      try {
        const { feedback: feedbackRows, summary: summaryData } =
          await fetchStaffFeedbackWorkspace("");
        if (cancelled) return;
        startTransition(() => {
          dispatchStaffState({
            feedback: feedbackRows,
            summary: summaryData,
            error: "",
            loadFailed: false,
            loaded: true,
            loading: false,
            refreshing: false,
          });
        });
      } catch {
        if (cancelled) return;
        dispatchStaffState({
          loadFailed: true,
          loading: false,
          refreshing: false,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [canViewWorkspace, version, t]);

  useEffect(() => {
    if (!canViewWorkspace || !canCapture) return;
    let cancelled = false;

    async function loadPatients() {
      try {
        const rows = await fetchFeedbackPatients();
        if (!cancelled) dispatchStaffState({ patients: rows });
      } catch {
        if (!cancelled) dispatchStaffState({ patients: [] });
      }
    }

    void loadPatients();
    return () => {
      cancelled = true;
    };
  }, [canCapture, canViewWorkspace]);

  useEffect(() => {
    if (!canViewWorkspace || !canCapture || !selectedPatientId) {
      dispatchStaffState((current) => ({
        patientAppointments: [],
        form: { ...current.form, appointmentId: "" },
      }));
      return;
    }

    let cancelled = false;
    async function loadAppointments() {
      try {
        const rows = await fetchFeedbackPatientAppointments(selectedPatientId);
        if (!cancelled) dispatchStaffState({ patientAppointments: rows });
      } catch {
        if (!cancelled) dispatchStaffState({ patientAppointments: [] });
      }
    }

    void loadAppointments();
    return () => {
      cancelled = true;
    };
  }, [canCapture, canViewWorkspace, selectedPatientId]);

  const feedbackTableDictionary = useMemo(() => buildFeedbackTableDictionary(t), [t]);
  const feedbackColumnGroups = useMemo(() => buildFeedbackColumnGroups(t), [t]);

  const feedbackColumns = useMemo<ColumnDef<PortalFeedbackItem>[]>(
    () => [
      {
        id: "submitted",
        label: t.feedback_date,
        accessor: (row) => row.submitted_at,
        filterType: "date",
        group: "audit",
        sortable: true,
        width: 170,
        render: (row) => (
          <span className="text-xs text-foreground">{formatPortalDateTime(row.submitted_at)}</span>
        ),
      },
      {
        id: "patient",
        label: t.feedback_patient,
        accessor: (row) => row.patient_name ?? "",
        filterType: "text",
        group: "identity",
        searchable: true,
        sortable: true,
        width: 220,
        pinned: "left",
        render: (row) => (
          <span className="text-xs text-foreground">{row.patient_name || t.feedback_patient}</span>
        ),
      },
      {
        id: "patient_pid",
        label: t.revenue_common_patient_id,
        accessor: (row) => row.patient_pid ?? "",
        filterType: "text",
        group: "identity",
        searchable: true,
        width: 130,
        render: (row) => (
          <span className="text-xs text-foreground">{row.patient_pid || notSetLabel}</span>
        ),
      },
      {
        id: "source",
        label: t.feedback_source,
        accessor: (row) => row.source,
        filterType: "enum",
        filterOptions: FEEDBACK_SOURCES.map((source) => ({
          value: source,
          label: feedbackSourceDisplay(source, t),
        })),
        group: "feedback",
        sortable: true,
        width: 160,
        render: (row) => (
          <span className="text-xs text-foreground">{feedbackSourceDisplay(row.source, t)}</span>
        ),
      },
      {
        id: "status",
        label: t.feedback_status,
        accessor: (row) => row.status,
        filterType: "enum",
        filterOptions: FEEDBACK_STATUSES.map((status) => ({
          value: status,
          label: feedbackReviewStatusLabel(status, t),
        })),
        group: "feedback",
        sortable: true,
        width: 140,
        render: (row) => (
          <StatusBadge tone={toneForStatus(row.status)}>
            {feedbackReviewStatusLabel(row.status, t)}
          </StatusBadge>
        ),
      },
      {
        id: "nps",
        label: t.uiText.feedback_nps_label,
        accessor: (row) => row.nps_score,
        filterType: "number",
        group: "scores",
        sortable: true,
        width: 120,
        render: (row) => <span className="text-xs text-foreground">{row.nps_score}</span>,
      },
      {
        id: "provider",
        label: t.feedback_provider,
        accessor: (row) => row.provider_name ?? "",
        filterType: "text",
        group: "treatment",
        searchable: true,
        width: 220,
        render: (row) => (
          <span className="text-xs text-foreground">{row.provider_name || notSetLabel}</span>
        ),
      },
      {
        id: "doctor",
        label: t.feedback_doctor,
        accessor: (row) => row.doctor_name ?? "",
        filterType: "text",
        group: "treatment",
        searchable: true,
        width: 220,
        render: (row) => (
          <span className="text-xs text-foreground">{row.doctor_name || notSetLabel}</span>
        ),
      },
      {
        id: "comments",
        label: t.feedback_comment,
        accessor: (row) => row.comments ?? "",
        filterType: "text",
        group: "feedback",
        searchable: true,
        width: 260,
        render: (row) => (
          <span className="line-clamp-2 text-xs text-foreground">
            {row.comments || notSetLabel}
          </span>
        ),
      },
      {
        id: "improvement_notes",
        label: t.feedback_improvement_notes,
        accessor: (row) => row.improvement_notes ?? "",
        filterType: "text",
        group: "feedback",
        searchable: true,
        width: 260,
        render: (row) => (
          <span className="line-clamp-2 text-xs text-foreground">
            {row.improvement_notes || notSetLabel}
          </span>
        ),
      },
      {
        id: "internal_note",
        label: t.feedback_internal_note,
        accessor: (row) => row.internal_note ?? "",
        filterType: "text",
        group: "audit",
        searchable: true,
        width: 260,
        render: (row) => (
          <span className="line-clamp-2 text-xs text-foreground">
            {row.internal_note || notSetLabel}
          </span>
        ),
      },
      {
        id: "review_note",
        label: t.feedback_review_note,
        accessor: (row) => row.review_note ?? "",
        filterType: "text",
        group: "audit",
        searchable: true,
        width: 260,
        render: (row) => (
          <span className="line-clamp-2 text-xs text-foreground">
            {row.review_note || notSetLabel}
          </span>
        ),
      },
    ],
    [t, formatPortalDateTime, notSetLabel],
  );

  function openReview(item: PortalFeedbackItem) {
    dispatchStaffState({
      activeReview: item,
      reviewStatus: item.status === "archived" ? "archived" : "reviewed",
      reviewNote: item.review_note || "",
    });
  }

  async function handleCapture(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selectedPatientId) {
      dispatchStaffState({ error: t.feedback_select_patient_error });
      return;
    }
    if (missingRequiredFeedbackScore(form)) {
      dispatchStaffState({ error: t.uiText.feedback_required_scores_missing, notice: "" });
      return;
    }

    dispatchStaffState({
      submitting: true,
      error: "",
      notice: "",
    });

    try {
      await captureStaffFeedback({
        patient_id: selectedPatientId,
        appointment_id: form.appointmentId || null,
        ...feedbackScoresPayload(form, { withInterpreter: true }),
        complication_reported: form.complicationReported,
        comments: form.comments.trim() || null,
        improvement_notes: form.improvementNotes.trim() || null,
        internal_note: form.internalNote.trim() || null,
      });
      dispatchStaffState((current) => ({
        form: blankFeedbackForm(),
        selectedPatientId: "",
        patientAppointments: [],
        captureOpen: false,
        notice: t.feedback_capture_notice,
        version: current.version + 1,
        submitting: false,
      }));
    } catch (err) {
      dispatchStaffState({
        error: err instanceof Error ? err.message : t.feedback_capture_error,
        submitting: false,
      });
    }
  }

  async function handleReview(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!activeReview) return;

    dispatchStaffState({
      reviewBusy: true,
      error: "",
      notice: "",
    });

    try {
      await reviewFeedback(activeReview.id, {
        status: reviewStatus,
        review_note: reviewNote.trim() || null,
      });
      dispatchStaffState((current) => ({
        activeReview: null,
        reviewStatus: "reviewed",
        reviewNote: "",
        notice: t.feedback_review_notice,
        version: current.version + 1,
        reviewBusy: false,
      }));
    } catch (err) {
      dispatchStaffState({
        error: err instanceof Error ? err.message : t.feedback_review_error,
        reviewBusy: false,
      });
    }
  }

  if (loading) {
    return <LoadingState label={t.feedback_loading_workspace} />;
  }

  if (!canViewWorkspace) {
    return <ShellBanner tone="warning">{t.feedback_access_denied}</ShellBanner>;
  }

  const capturePatientError =
    captureOpen && error === feedbackSelectPatientError ? error : "";
  const captureNow = berlinNowNaive();
  const rateableAppointments = patientAppointments.filter((item) =>
    isRateableVisit(item, captureNow),
  );

  return (
    <div className="space-y-3">
      <PageHeader
        title={t.feedback_staff_page_title}
        description={t.feedback_staff_page_description}
        actions={
          <>
            {canCapture ? (
              <Button
                type="button"
                className="h-9 rounded-lg"
                onClick={() => setCaptureOpen(true)}
              >
                <ClipboardPen className="size-4" />
                {t.feedback_capture_button}
              </Button>
            ) : null}
          </>
        }
      />

      {notice ? <Banner tone="success">{notice}</Banner> : null}
      {error && !capturePatientError ? <Banner tone="error">{error}</Banner> : null}
      {loadFailed ? (
        <div
          role="alert"
          data-testid="feedback-load-error"
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-destructive/30 bg-destructive/5 px-4 py-3 text-sm text-destructive"
        >
          <div className="min-w-0 space-y-0.5">
            <p className="font-medium">{t.feedback_workspace_load_error}</p>
            <p className="text-xs text-destructive/80">{t.feedback_workspace_load_error_hint}</p>
          </div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={refreshing}
            onClick={() => {
              clearApiCache("/feedback");
              clearApiCache("/feedback/summary");
              setVersion((value) => value + 1);
            }}
          >
            {refreshing ? (
              <LoaderCircle className="size-4 animate-spin" />
            ) : (
              <RefreshCw className="size-4" />
            )}
            {t.feedback_retry}
          </Button>
        </div>
      ) : null}

      {loadFailed && !loaded ? null : (
        <div className="space-y-3">
          <StaffFeedbackSummarySection
            summary={summary}
            lang={lang}
            t={t}
            formatAverage={formatAverage}
            notSetLabel={notSetLabel}
          />

          <AdminTableCard
            icon={Inbox}
            title={t.feedback_queue_title}
            description={t.feedback_queue_description}
            count={feedback.length}
          >
            <DataTableSurface
              rows={feedback}
              columns={feedbackColumns}
              rowId={(row) => row.id}
              defaultDensity="compact"
              defaultFrozenColumns={FEEDBACK_DEFAULT_FROZEN_COLUMNS}
              defaultHiddenColumns={FEEDBACK_DEFAULT_HIDDEN_COLUMNS}
              dictionary={feedbackTableDictionary}
              groupLabels={feedbackColumnGroups}
              loading={refreshing}
              maxFrozenColumns={FEEDBACK_MAX_FROZEN_COLUMNS}
              tableClassName="min-h-[560px] xl:min-h-[640px]"
              toolbarClassName="border-b border-border/70 bg-card px-3 py-2"
              activeRowId={activeReview?.id ?? null}
              onRowClick={(row) => openReview(row)}
              rowAccent={(row) => {
                if (row.id === activeReview?.id) return "bg-sky-500";
                if (row.status === "submitted") return "bg-amber-500";
                if (row.status === "reviewed") return "bg-emerald-500";
                if (row.status === "archived") return "bg-slate-400";
                return null;
              }}
              rowActionsLabel={feedbackTableDictionary.table_actions}
              emptyState={
                <EmptyState
                  title={t.feedback_queue_empty_title}
                  description={t.feedback_queue_empty_description}
                />
              }
            />
          </AdminTableCard>
        </div>
      )}

      <StaffFeedbackCaptureSheet
        open={captureOpen}
        onOpenChange={setCaptureOpen}
        onSubmit={handleCapture}
        submitting={submitting}
        selectedPatientId={selectedPatientId}
        setSelectedPatientId={setSelectedPatientId}
        capturePatientError={capturePatientError}
        error={error}
        patients={patients}
        rateableAppointments={rateableAppointments}
        form={form}
        setForm={setForm}
        t={t}
      />

      <StaffFeedbackReviewSheet
        activeReview={activeReview}
        onClose={() => setActiveReview(null)}
        onSubmit={handleReview}
        reviewStatus={reviewStatus}
        setReviewStatus={setReviewStatus}
        reviewNote={reviewNote}
        setReviewNote={setReviewNote}
        reviewBusy={reviewBusy}
        canReview={canReview}
        t={t}
      />
    </div>
  );
}
