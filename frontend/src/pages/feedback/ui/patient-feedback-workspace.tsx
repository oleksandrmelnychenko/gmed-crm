import {
  startTransition,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";
import {
  CalendarDays,
  ChevronRight,
  ClipboardPen,
  History,
  LoaderCircle,
  MessageSquare,
  MessageSquareText,
  RefreshCw,
  Send,
  Star,
  Users,
} from "lucide-react";

import {
  AdminInlineMetric,
  AdminSheetScaffold,
} from "@/components/admin-page-patterns";
import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  CountBadge,
  PageHeader,
  StatusBadge,
  selectClass as shellSelectClassName,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { berlinNowNaive } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import { revealCabinetTarget } from "@/pages/patient-lead/lead-request-field-target";
import {
  usePortalLabels,
  type PortalAppointmentItem,
  type PortalFeedbackItem,
} from "@/pages/patients/model/portal-shared";
import { PortalDateChip, PortalSection } from "@/pages/patients/ui/portal-page-layout";

import {
  fetchPatientFeedbackWorkspace,
  submitPatientFeedback,
} from "../data/feedback-api";
import {
  blankFeedbackForm,
  feedbackScoresPayload,
  isRateableVisit,
  missingRequiredFeedbackScore,
  portalSurveyAsksInterpreter,
} from "../model/feedback-model";
import {
  FEEDBACK_REALTIME_EVENTS,
  FEEDBACK_SCALE_IDS,
  applyStatePatch,
  createPatientFeedbackWorkspaceState,
  feedbackReviewStatusLabel,
  feedbackStatusTone,
  useFeedbackLanguageHelpers,
  type PatientFeedbackWorkspaceState,
  type SetFeedbackForm,
  type StatePatch,
} from "../model/feedback-workspace";
import type { FeedbackFormState } from "../model/types";
import { FeedbackFormNotes, PatientScoreGrid } from "./feedback-forms";
import {
  Banner,
  EmptyState,
  FeedbackCard,
  Field,
  LoadingState,
  titleWithDot,
} from "./feedback-primitives";

const selectClassName = shellSelectClassName;

type PatientFeedbackContentProps = {
  activeFeedback: PortalFeedbackItem | null;
  activeFeedbackId: string;
  availableAppointments: PortalAppointmentItem[];
  averageOverall: number | null;
  error: string;
  feedback: PortalFeedbackItem[];
  feedbackColumns: ColumnDef<PortalFeedbackItem>[];
  form: FeedbackFormState;
  notice: string;
  refreshing: boolean;
  submitting: boolean;
  submitDisabled: boolean;
  withInterpreter: boolean;
  requiredAsked: boolean;
  t: ReturnType<typeof useLang>["t"];
  setActiveFeedbackId: Dispatch<SetStateAction<string>>;
  setForm: SetFeedbackForm;
  setVersion: Dispatch<SetStateAction<number>>;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
};

function PatientFeedbackContent({
  activeFeedback,
  activeFeedbackId,
  availableAppointments,
  averageOverall,
  error,
  feedback,
  feedbackColumns,
  form,
  notice,
  refreshing,
  submitting,
  submitDisabled,
  withInterpreter,
  requiredAsked,
  t,
  setActiveFeedbackId,
  setForm,
  setVersion,
  onSubmit,
}: PatientFeedbackContentProps) {
  const { formatPortalAverage, portalNotSetLabel } = usePortalLabels();
  const requiredMissing = requiredAsked && missingRequiredFeedbackScore(form) !== null;
  const { appointmentOptionLabel } = useFeedbackLanguageHelpers();

  return (
    <div className="portal-feedback w-full min-w-0 space-y-3 [&_label]:font-sans [&_label]:text-sm">
      <PageHeader
        title={t.feedback_patient_page_title}
        description={t.feedback_patient_page_description}
        actions={
          <Button
            variant="outline"
            className="min-h-11 rounded-lg sm:h-9 sm:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11"
            onClick={() => {
              clearApiCache("/me/feedback");
              clearApiCache("/me/appointments");
              setVersion((value) => value + 1);
            }}
          >
            {refreshing ? (
              <LoaderCircle className="size-4 animate-spin" />
            ) : (
              <RefreshCw className="size-4" />
            )}
            {t.common_refresh}
          </Button>
        }
      />

      {notice ? <Banner tone="success">{notice}</Banner> : null}
      {error ? <Banner tone="error">{error}</Banner> : null}

      {feedback.length > 0 ? (
        <>
          <dl className="grid grid-cols-3 divide-x divide-border/60 overflow-hidden rounded-xl border border-border bg-card sm:hidden">
            <div className="flex min-w-0 flex-col-reverse items-center justify-center gap-0.5 px-2 py-2.5 text-center">
              <dt className="w-full break-words text-[11px] leading-tight text-muted-foreground [overflow-wrap:anywhere]">
                {t.feedback_submitted_feedback_metric}
              </dt>
              <dd className="flex items-center gap-1 text-base font-semibold tabular-nums text-foreground">
                <MessageSquare
                  aria-hidden="true"
                  className="size-3.5 shrink-0 text-sky-600 dark:text-sky-400"
                />
                <span>{feedback.length}</span>
              </dd>
            </div>
            <div className="flex min-w-0 flex-col-reverse items-center justify-center gap-0.5 px-2 py-2.5 text-center">
              <dt className="w-full break-words text-[11px] leading-tight text-muted-foreground [overflow-wrap:anywhere]">
                {t.feedback_average_overall_metric}
              </dt>
              <dd className="flex items-center gap-1 text-base font-semibold tabular-nums text-foreground">
                <Star
                  aria-hidden="true"
                  className="size-3.5 shrink-0 text-amber-600 dark:text-amber-400"
                />
                <span>
                  {averageOverall === null
                    ? portalNotSetLabel()
                    : formatPortalAverage(averageOverall)}
                </span>
              </dd>
            </div>
            <div className="flex min-w-0 flex-col-reverse items-center justify-center gap-0.5 px-2 py-2.5 text-center">
              <dt className="w-full break-words text-[11px] leading-tight text-muted-foreground [overflow-wrap:anywhere]">
                {t.feedback_available_visits_metric}
              </dt>
              <dd className="flex items-center gap-1 text-base font-semibold tabular-nums text-foreground">
                <Users
                  aria-hidden="true"
                  className="size-3.5 shrink-0 text-slate-600 dark:text-slate-400"
                />
                <span>{availableAppointments.length}</span>
              </dd>
            </div>
          </dl>
          <div className="hidden overflow-hidden rounded-xl border border-border bg-card px-3 py-3 sm:grid sm:grid-cols-3 [&>article:not(:last-child)_.admin-inline-metric-separator]:sm:block">
            <AdminInlineMetric
              icon={MessageSquare}
              label={t.feedback_submitted_feedback_metric}
              value={feedback.length}
              tone="sky"
            />
            <AdminInlineMetric
              icon={Star}
              label={t.feedback_average_overall_metric}
              value={
                averageOverall === null
                  ? portalNotSetLabel()
                  : formatPortalAverage(averageOverall)
              }
              tone="amber"
            />
            <AdminInlineMetric
              icon={Users}
              label={t.feedback_available_visits_metric}
              value={availableAppointments.length}
              tone="slate"
            />
          </div>
        </>
      ) : null}

      <div className="grid min-w-0 grid-cols-1 gap-3">
        <PortalSection icon={ClipboardPen} title={t.feedback_new_survey_title}>
          <form className="space-y-3" onSubmit={(event) => void onSubmit(event)}>
            <div className="rounded-xl border border-border/70 bg-card p-3">
              <Field label={titleWithDot(t.feedback_visit, CalendarDays)}>
                <NativeComboboxSelect
                  value={form.appointmentId || "__general__"}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      appointmentId:
                        event.target.value === "__general__" || !event.target.value
                          ? ""
                          : event.target.value,
                    }))
                  }
                  className={cn(
                    selectClassName,
                    "min-h-11 text-base! md:min-h-9 lg:pointer-fine:text-sm! pointer-coarse:min-h-11",
                  )}
                >
                  <option value="__general__">{t.feedback_general_feedback}</option>
                  {availableAppointments.map((item) => (
                    <option key={item.id} value={item.id}>
                      {appointmentOptionLabel(item)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <p className="mt-1.5 text-xs text-muted-foreground">
                {t.uiText.feedback_rateable_visits_hint}
              </p>
            </div>

            <PatientScoreGrid
              t={t}
              form={form}
              setForm={setForm}
              withInterpreter={withInterpreter}
              requiredAsked={requiredAsked}
            />

            <section className="space-y-3 rounded-xl border border-border/70 bg-card p-3">
              <FeedbackFormNotes t={t} form={form} setForm={setForm} />
            </section>

            <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
              <Button
                type="submit"
                className="min-h-11 w-full shrink-0 rounded-lg sm:h-9 sm:min-h-0 sm:w-auto pointer-coarse:h-auto pointer-coarse:min-h-11"
                disabled={submitting || submitDisabled}
                aria-describedby={requiredMissing ? "feedback-required-missing" : undefined}
              >
                {submitting ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : (
                  <Send className="size-4" />
                )}
                {t.feedback_submit_button}
              </Button>
              {requiredMissing ? (
                <p
                  id="feedback-required-missing"
                  role="alert"
                  className="text-sm text-destructive"
                  data-testid="feedback-required-missing"
                >
                  {t.uiText.feedback_required_scores_missing}
                </p>
              ) : null}
            </div>
          </form>
        </PortalSection>

        <PortalSection
          icon={History}
          title={t.feedback_history_title}
          accessory={<CountBadge>{feedback.length}</CountBadge>}
        >
          <div className="min-w-0">
            {feedback.length === 0 ? (
              <EmptyState
                title={t.feedback_empty_title}
                description={t.feedback_empty_description}
              />
            ) : (
              <>
                <div className="space-y-2 lg:hidden">
                  {feedback.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      className="flex min-h-11 w-full items-center gap-3 rounded-xl border border-border/70 bg-card p-3 text-left transition-colors hover:border-ring hover:bg-muted/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      onClick={() => setActiveFeedbackId(item.id)}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <StatusBadge tone={feedbackStatusTone(item.status)}>
                            {feedbackReviewStatusLabel(item.status, t)}
                          </StatusBadge>
                          <PortalDateChip timestamp={item.submitted_at} />
                        </div>
                        <p
                          className="mt-2 line-clamp-2 text-sm font-medium text-foreground"
                          title={item.appointment_title || t.feedback_general_feedback}
                        >
                          {item.appointment_title || t.feedback_general_feedback}
                        </p>
                        <p className="mt-1 text-xs text-muted-foreground">
                          {t.feedback_overall}: {item.overall_score} ·{" "}
                          {t.uiText.feedback_nps_label}: {item.nps_score}
                        </p>
                      </div>
                      <ChevronRight className="size-4 shrink-0 text-muted-foreground" />
                    </button>
                  ))}
                </div>
                <div className="hidden lg:block">
                  <DataTable
                    rows={feedback}
                    columns={feedbackColumns}
                    rowId={(row) => row.id}
                    activeRowId={activeFeedbackId || null}
                    onRowClick={(row) => setActiveFeedbackId(row.id)}
                  />
                </div>
              </>
            )}
          </div>
        </PortalSection>
      </div>

      <Sheet
        open={Boolean(activeFeedback)}
        onOpenChange={(open) => !open && setActiveFeedbackId("")}
      >
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 sm:w-[calc(100vw-2rem)] sm:max-w-3xl data-[side=right]:sm:max-w-[min(48rem,calc(100vw-2rem))]"
        >
          <AdminSheetScaffold
            icon={MessageSquareText}
            title={t.feedback_detail_title}
            description={t.feedback_detail_description}
            bodyClassName="min-h-0 overscroll-y-contain [-webkit-overflow-scrolling:touch] space-y-3 px-4 py-3 pb-[max(1rem,var(--safe-area-bottom,env(safe-area-inset-bottom)))]"
          >
            {activeFeedback ? <FeedbackCard item={activeFeedback} t={t} /> : null}
          </AdminSheetScaffold>
        </SheetContent>
      </Sheet>
    </div>
  );
}

export function PatientFeedbackWorkspace() {
  const { t } = useLang();
  const [patientState, dispatchPatientState] = useReducer(
    (
      state: PatientFeedbackWorkspaceState,
      patch: StatePatch<PatientFeedbackWorkspaceState>,
    ) => applyStatePatch(state, patch),
    undefined,
    createPatientFeedbackWorkspaceState,
  );
  const {
    feedback,
    appointments,
    form,
    sentForm,
    loading,
    refreshing,
    submitting,
    error,
    notice,
    version,
    activeFeedbackId,
  } = patientState;
  const submitInFlight = useRef(false);
  const [requiredAsked, setRequiredAsked] = useState(false);

  const setForm = useMemo<SetFeedbackForm>(
    () => (nextValue) => {
      dispatchPatientState((current) => ({
        form: typeof nextValue === "function" ? nextValue(current.form) : nextValue,
      }));
    },
    [],
  );
  const setVersion = useMemo<Dispatch<SetStateAction<number>>>(
    () => (nextValue) => {
      dispatchPatientState((current) => ({
        version: typeof nextValue === "function" ? nextValue(current.version) : nextValue,
      }));
    },
    [],
  );
  const setActiveFeedbackId = useMemo<Dispatch<SetStateAction<string>>>(
    () => (nextValue) => {
      dispatchPatientState((current) => ({
        activeFeedbackId:
          typeof nextValue === "function" ? nextValue(current.activeFeedbackId) : nextValue,
      }));
    },
    [],
  );

  useDebouncedRealtimeSubscription(
    FEEDBACK_REALTIME_EVENTS,
    () => {
      clearApiCache("/me/feedback");
      clearApiCache("/me/appointments");
      setVersion((value) => value + 1);
    },
    250,
  );

  useEffect(() => {
    let cancelled = false;
    const initialLoad = loading;

    async function load() {
      dispatchPatientState({
        refreshing: !initialLoad,
      });

      try {
        const { feedback: feedbackRows, appointments: appointmentRows } =
          await fetchPatientFeedbackWorkspace();
        if (cancelled) return;
        startTransition(() => {
          dispatchPatientState({
            feedback: feedbackRows,
            appointments: appointmentRows,
            error: "",
            loading: false,
            refreshing: false,
          });
        });
      } catch (err) {
        if (cancelled) return;
        dispatchPatientState({
          error:
            err instanceof Error ? err.message : t.feedback_workspace_load_error,
          loading: false,
          refreshing: false,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [version, t]);

  const ratedAppointmentIds = useMemo(
    () =>
      new Set(
        feedback.flatMap((item) => (item.appointment_id ? [item.appointment_id] : [])),
      ),
    [feedback],
  );

  const availableAppointments = useMemo(() => {
    const now = berlinNowNaive();
    return appointments.filter(
      (item) => !ratedAppointmentIds.has(item.id) && isRateableVisit(item, now),
    );
  }, [appointments, ratedAppointmentIds]);

  const selectedAppointment = useMemo(
    () => availableAppointments.find((item) => item.id === form.appointmentId) ?? null,
    [availableAppointments, form.appointmentId],
  );
  const withInterpreter = portalSurveyAsksInterpreter(selectedAppointment);

  const averageOverall = useMemo(() => {
    if (feedback.length === 0) return null;
    const total = feedback.reduce((sum, item) => sum + item.overall_score, 0);
    return total / feedback.length;
  }, [feedback]);

  const activeFeedback = useMemo(
    () => feedback.find((item) => item.id === activeFeedbackId) ?? null,
    [feedback, activeFeedbackId],
  );

  const feedbackColumns = useMemo<ColumnDef<PortalFeedbackItem>[]>(
    () => [
      {
        id: "submitted",
        label: t.feedback_date,
        accessor: (row) => row.submitted_at,
        sortable: true,
        width: 170,
        render: (row) => <PortalDateChip timestamp={row.submitted_at} />,
      },
      {
        id: "status",
        label: t.feedback_status,
        accessor: (row) => row.status,
        width: 140,
        render: (row) => (
          <StatusBadge tone={feedbackStatusTone(row.status)}>
            {feedbackReviewStatusLabel(row.status, t)}
          </StatusBadge>
        ),
      },
      {
        id: "appointment",
        label: t.feedback_visit,
        accessor: (row) => row.appointment_title ?? "",
        width: 260,
        render: (row) => (
          <span className="text-xs text-foreground">
            {row.appointment_title || t.feedback_general_feedback}
          </span>
        ),
      },
      {
        id: "nps",
        label: t.uiText.feedback_nps_label,
        accessor: (row) => row.nps_score,
        sortable: true,
        width: 110,
        render: (row) => <span className="text-xs text-foreground">{row.nps_score}</span>,
      },
      {
        id: "overall",
        label: t.feedback_overall,
        accessor: (row) => row.overall_score,
        sortable: true,
        width: 110,
        render: (row) => <span className="text-xs text-foreground">{row.overall_score}</span>,
      },
    ],
    [t],
  );

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (submitInFlight.current || form === sentForm) return;
    const missingScale = missingRequiredFeedbackScore(form);
    if (missingScale) {
      setRequiredAsked(true);
      dispatchPatientState({ error: "", notice: "" });
      const scale = document.getElementById(FEEDBACK_SCALE_IDS[missingScale]);
      if (scale) revealCabinetTarget({ element: scale, field: true });
      return;
    }
    setRequiredAsked(false);
    submitInFlight.current = true;
    dispatchPatientState({
      submitting: true,
      error: "",
      notice: "",
    });

    try {
      await submitPatientFeedback({
        appointment_id: form.appointmentId || null,
        ...feedbackScoresPayload(form, { withInterpreter }),
        complication_reported: form.complicationReported,
        comments: form.comments.trim() || null,
        improvement_notes: form.improvementNotes.trim() || null,
      });
      clearApiCache("/me/feedback");
      clearApiCache("/me/appointments");
      const emptyForm = blankFeedbackForm();
      dispatchPatientState((current) => ({
        form: emptyForm,
        sentForm: emptyForm,
        notice: t.feedback_submit_success,
        version: current.version + 1,
        submitting: false,
      }));
    } catch (err) {
      dispatchPatientState({
        error: err instanceof Error ? err.message : t.feedback_submit_error,
        submitting: false,
      });
    } finally {
      submitInFlight.current = false;
    }
  }

  if (loading) {
    return <LoadingState label={t.feedback_loading_workspace} />;
  }

  return (
    <PatientFeedbackContent
      activeFeedback={activeFeedback}
      activeFeedbackId={activeFeedbackId}
      availableAppointments={availableAppointments}
      averageOverall={averageOverall}
      error={error}
      feedback={feedback}
      feedbackColumns={feedbackColumns}
      form={form}
      notice={notice}
      refreshing={refreshing}
      submitting={submitting}
      t={t}
      setActiveFeedbackId={setActiveFeedbackId}
      setForm={setForm}
      setVersion={setVersion}
      onSubmit={handleSubmit}
      submitDisabled={form === sentForm}
      withInterpreter={withInterpreter}
      requiredAsked={requiredAsked}
    />
  );
}
