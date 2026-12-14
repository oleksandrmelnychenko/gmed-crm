import {
  Suspense,
  lazy,
  useMemo,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import {
  ArrowUpRight,
  CalendarClock,
  CheckCircle2,
  ChevronDown,
  CircleSlash,
  ClipboardList,
  History,
  ListTodo,
  LoaderCircle,
  Plus,
  RotateCcw,
  Route,
  UserRound,
} from "lucide-react";
import { AdminInlineMetric } from "@/components/admin-page-patterns";
import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Field,
  inputClass as inputClassName,
  selectClass as selectClassName,
  textareaClass as textareaClassName,
  tokens,
} from "@/components/ui-shell";
import type { User } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { formatCount } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";
import { localizeWorkflowItemText } from "@/lib/workflow-labels";
import {
  priorityBadgeClass,
  statusClassName,
} from "../../appearance/status-appearance";
import { orderCancellationReasonLabel } from "../../model/order-cancellation";
import {
  canCompleteOrderChecklistItem,
  useOrderLabels,
} from "../../model/order-model";
import { mergedOrderHistory } from "../../model/order-status-history";
import {
  buildWorkflowChecklistGroups,
  createOrderPageLabels,
  summarizeWorkflowMetrics,
} from "../../model/orders-page-helpers";
import type {
  OrderDetail,
  OrderFollowupFormState,
  WorkflowChecklistResponse,
} from "../../model/types";
import type { OrderFollowupSubTab } from "../../sections";
import { OrderFollowupMilestones } from "../order-followup-milestones";
import { OrderFollowupSubNav } from "../order-followup-subnav";
import { EmptyState } from "../shared/orders-primitives";

const LazyOrderWorkCenterTasks = lazy(() =>
  import("../order-work-center-tasks").then((module) => ({
    default: module.OrderWorkCenterTasks,
  })),
);

export type OrderFollowupSectionProps = {
  orderDetail: OrderDetail;
  activeFollowupSubTab: OrderFollowupSubTab;
  followupReadinessApplicable: boolean;
  followupForm: OrderFollowupFormState;
  followupBusy: boolean;
  followupDirty: boolean;
  followupError: string | null;
  workflowChecklist: WorkflowChecklistResponse | null;
  workflowBusy: boolean;
  workflowPatientRequired: boolean;
  canManagePhase: boolean;
  orderStepsLocked: boolean;
  user: User | null;
  reloadNonce: number;
  detailPatientId: string | null;
  detailAppointmentsHref: string;
  detailDocumentsHref: string;
  detailSubjectHref: string;
  onSelectSubTab: (sub: OrderFollowupSubTab) => void;
  onFollowupFormChange: Dispatch<SetStateAction<OrderFollowupFormState>>;
  onSaveFollowupFlow: () => void;
  onOpenWorkflowCreate: () => void;
  onCompleteWorkflowItem: (itemId: string) => void;
  onMarkWorkflowItemNotRequired: (itemId: string) => void;
  onReopenWorkflowItem: (itemId: string) => void;
  onReload: () => void;
};

export function OrderFollowupSection({
  orderDetail,
  activeFollowupSubTab,
  followupReadinessApplicable,
  followupForm,
  followupBusy,
  followupDirty,
  followupError,
  workflowChecklist,
  workflowBusy,
  workflowPatientRequired,
  canManagePhase,
  orderStepsLocked,
  user,
  reloadNonce,
  detailPatientId,
  detailAppointmentsHref,
  detailDocumentsHref,
  detailSubjectHref,
  onSelectSubTab,
  onFollowupFormChange,
  onSaveFollowupFlow,
  onOpenWorkflowCreate,
  onCompleteWorkflowItem,
  onMarkWorkflowItemNotRequired,
  onReopenWorkflowItem,
  onReload,
}: OrderFollowupSectionProps) {
  const { workflowChecklistLabel } = useOrderLabels();
  const { t, lang } = useLang();
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const {
    l,
    lWorkflow,
    workflowGroupLabels,
    workflowTaskStatusLabel,
    phaseLabel,
    orderStatusLabel,
    followupStatusLabel,
    resultsHandoffStatusLabel,
    priorityLabel,
    transitionKindLabel,
    roleLabel,
    localizedBlockingReason,
    formatDateTimeLabel,
    formatDateOnlyLabel,
  } = labels;

  const [workflowRenderedAtMs] = useState(() => Date.now());
  const detailLeadLabel = lang === "de" ? "Lead" : "Лид";

  const workflowChecklistGroups = useMemo(
    () =>
      buildWorkflowChecklistGroups(
        workflowChecklist?.items ?? [],
        workflowGroupLabels,
        workflowChecklistLabel,
        t,
      ),
    [t, workflowChecklist, workflowChecklistLabel, workflowGroupLabels],
  );

  const workflowMetrics = useMemo(
    () => summarizeWorkflowMetrics(workflowChecklist?.items ?? [], workflowRenderedAtMs),
    [workflowChecklist, workflowRenderedAtMs],
  );

  const orderHistoryEntries = useMemo(
    () =>
      mergedOrderHistory(
        orderDetail.lifecycle?.history,
        orderDetail.lifecycle?.status_history,
      ),
    [orderDetail.lifecycle?.history, orderDetail.lifecycle?.status_history],
  );

  return (
    <>
      <OrderFollowupSubNav
        activeSubTab={activeFollowupSubTab}
        openTasksCount={workflowChecklist?.open_count ?? 0}
        lang={lang}
        onSelect={onSelectSubTab}
      />

      {activeFollowupSubTab === "milestones" && orderDetail.followup_flow ? (
        <section className="rounded-lg border border-border/70 bg-card p-6">
          <div className="flex flex-col gap-3 lg:flex-row lg:items-start lg:justify-between">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className={tokens.text.sectionTitle}>
                <SectionHeading icon={Route}>
                  {l("orders_nachsorge_ablauf")}
                </SectionHeading>
              </h2>
              {followupReadinessApplicable ? (
                <Badge
                  variant="outline"
                  className={cn(
                    "inline-flex items-center gap-1 rounded-full",
                    orderDetail.followup_flow.followup_ready
                      ? "border-border bg-muted/40 text-muted-foreground"
                      : "border-amber-200 bg-amber-50 text-amber-700",
                  )}
                >
                  {orderDetail.followup_flow.followup_ready ? (
                    <CheckCircle2
                      aria-hidden
                      className="size-3 text-emerald-600 dark:text-emerald-400"
                    />
                  ) : null}
                  {orderDetail.followup_flow.followup_ready
                    ? l("orders_bereit")
                    : l("orders_blockiert")}
                </Badge>
              ) : null}
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              {[
                { label: l("orders_termine"), href: detailAppointmentsHref },
                { label: l("orders_dokumente"), href: detailDocumentsHref },
                {
                  label: detailPatientId
                    ? l("orders_patientenprofil")
                    : detailLeadLabel,
                  href: detailSubjectHref,
                },
              ]
                .filter((link) => Boolean(link.href))
                .map((link) => (
                  <StaffLink
                    key={link.label}
                    to={link.href}
                    className={cn(
                      buttonVariants({ variant: "outline", size: "sm" }),
                      "h-7 gap-1 rounded-md px-2.5 text-xs",
                    )}
                  >
                    <span>{link.label}</span>
                    <ArrowUpRight aria-hidden className="size-3" />
                  </StaffLink>
                ))}
            </div>
          </div>

          <div className="mt-3 space-y-3">
            <div className="flex flex-wrap items-center gap-x-5 gap-y-1 rounded-lg border border-border/70 bg-muted/20 px-3 py-2 text-xs text-muted-foreground">
              <span>
                {l("orders_nachsorge_aktivitat")}:{" "}
                <span className="font-medium tabular-nums text-foreground">
                  {l("orders_followup_activity_summary", {
                    appointments:
                      orderDetail.followup_flow.followup_appointments_total,
                    reminders:
                      orderDetail.followup_flow.followup_1w_reminders +
                      orderDetail.followup_flow.followup_1m_reminders +
                      orderDetail.followup_flow.followup_6m_reminders +
                      orderDetail.followup_flow.package_end_reminders,
                  })}
                </span>
              </span>
              <span>
                {l("orders_portal_freigaben")}:{" "}
                <span className="font-medium tabular-nums text-foreground">
                  {orderDetail.followup_flow.results_portal_shares}
                </span>
              </span>
              {orderDetail.followup_flow.closure_anchor_at ? (
                <span>
                  {lang === "de" ? "Basisdatum" : "Базовая дата"}:{" "}
                  <span className="font-mono font-medium text-foreground">
                    {formatDateTimeLabel(
                      orderDetail.followup_flow.closure_anchor_at,
                    )}
                  </span>
                </span>
              ) : null}
              {!followupReadinessApplicable ? (
                <span className="ml-auto text-[11px] text-muted-foreground">
                  {lang === "de"
                    ? "Aktiv ab Phase „Abschluss“"
                    : "Проверка включается на этапе «Закрытие»"}
                </span>
              ) : null}
            </div>

            {followupReadinessApplicable &&
            orderDetail.followup_flow.blocking_reasons.length > 0 ? (
              <div className="rounded-lg border border-amber-200 bg-amber-50/90 px-3 py-2 text-xs text-amber-900">
                <div className="font-semibold text-foreground">
                  {l("orders_blocker_fur_den_start_der_nachsorge")}
                </div>
                <ul className="mt-1 space-y-0.5">
                  {orderDetail.followup_flow.blocking_reasons.map((reason) => (
                    <li key={reason}>• {localizedBlockingReason(reason)}</li>
                  ))}
                </ul>
              </div>
            ) : null}

            {followupError ? (
              <div className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700">
                {followupError}
              </div>
            ) : null}

            <fieldset disabled={!canManagePhase} className="space-y-3">
              <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                <Field label={l("orders_ergebnisubergabe")}>
                  <NativeComboboxSelect
                    aria-label={l("orders_ergebnisubergabe")}
                    value={followupForm.resultsHandoffStatus}
                    onChange={(event) =>
                      onFollowupFormChange((current) => ({
                        ...current,
                        resultsHandoffStatus:
                          event.target.value as OrderFollowupFormState["resultsHandoffStatus"],
                      }))
                    }
                    className={cn(selectClassName, "h-8 min-h-8 py-0 text-xs")}
                  >
                    <option value="pending">
                      {resultsHandoffStatusLabel("pending")}
                    </option>
                    <option value="completed">
                      {resultsHandoffStatusLabel("completed")}
                    </option>
                    <option value="not_required">
                      {resultsHandoffStatusLabel("not_required")}
                    </option>
                  </NativeComboboxSelect>
                </Field>
                <Field label={l("orders_arztgesteuert")}>
                  <NativeComboboxSelect
                    aria-label={l("orders_arztgesteuert")}
                    value={followupForm.doctorFollowupStatus}
                    onChange={(event) =>
                      onFollowupFormChange((current) => ({
                        ...current,
                        doctorFollowupStatus:
                          event.target.value as OrderFollowupFormState["doctorFollowupStatus"],
                      }))
                    }
                    className={cn(selectClassName, "h-8 min-h-8 py-0 text-xs")}
                  >
                    <option value="not_required">
                      {followupStatusLabel("not_required")}
                    </option>
                    <option value="pending">
                      {followupStatusLabel("pending")}
                    </option>
                    <option value="scheduled">
                      {followupStatusLabel("scheduled")}
                    </option>
                    <option value="completed">
                      {followupStatusLabel("completed")}
                    </option>
                  </NativeComboboxSelect>
                </Field>
                <Field label={l("orders_paketende_status")}>
                  <NativeComboboxSelect
                    value={followupForm.packageEndStatus}
                    onChange={(event) =>
                      onFollowupFormChange((current) => ({
                        ...current,
                        packageEndStatus:
                          event.target.value as OrderFollowupFormState["packageEndStatus"],
                      }))
                    }
                    className={cn(selectClassName, "h-8 min-h-8 py-0 text-xs")}
                  >
                    <option value="not_required">
                      {l("orders_paketende_nicht_erforderlich")}
                    </option>
                    <option value="pending">
                      {l("orders_paketende_ausstehend")}
                    </option>
                    <option value="scheduled">
                      {l("orders_paketende_geplant")}
                    </option>
                    <option value="completed">
                      {l("orders_paketende_abgeschlossen")}
                    </option>
                  </NativeComboboxSelect>
                </Field>
                <Field
                  label={
                    orderDetail.followup_flow.recommended_package_end_followup_at
                      ? `${l("orders_paketende")} (${formatDateOnlyLabel(orderDetail.followup_flow.recommended_package_end_followup_at)})`
                      : l("orders_paketende")
                  }
                >
                  <Input
                    type="date"
                    value={followupForm.packageEndDate}
                    onChange={(event) =>
                      onFollowupFormChange((current) => ({
                        ...current,
                        packageEndDate: event.target.value,
                      }))
                    }
                    className={cn(inputClassName, "h-8 text-xs")}
                  />
                </Field>
              </div>

              <OrderFollowupMilestones
                orderId={orderDetail.id}
                patientId={detailPatientId || null}
                flow={orderDetail.followup_flow}
                form={followupForm}
                onFormChange={onFollowupFormChange}
                canManage={canManagePhase}
                currentUserId={user?.id ?? null}
                lang={lang}
                statusLabel={followupStatusLabel}
                onCreated={onReload}
              />

              <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
                <textarea
                  rows={2}
                  value={followupForm.followupSummary}
                  onChange={(event) =>
                    onFollowupFormChange((current) => ({
                      ...current,
                      followupSummary: event.target.value,
                    }))
                  }
                  className={cn(
                    textareaClassName,
                    "min-h-[58px] flex-1 py-2 text-xs",
                  )}
                  placeholder={l(
                    "orders_patientenkommunikation_arztbrief_ubergabe_outreach_plan",
                  )}
                />
                <Button
                  type="button"
                  size="sm"
                  variant={followupDirty ? "default" : "outline"}
                  className="h-8 shrink-0 rounded-md px-3 text-xs"
                  onClick={onSaveFollowupFlow}
                  disabled={followupBusy || !followupDirty || orderStepsLocked}
                >
                  {followupBusy ? (
                    <LoaderCircle className="mr-1.5 size-3.5 animate-spin" />
                  ) : null}
                  {l("orders_nachsorge_stand_speichern")}
                </Button>
              </div>
            </fieldset>
          </div>
        </section>
      ) : null}

      {activeFollowupSubTab === "tasks" ? (
        <>
          <Suspense fallback={null}>
            <LazyOrderWorkCenterTasks
              orderId={orderDetail.id}
              patientId={detailPatientId}
              lang={lang}
              reloadNonce={reloadNonce}
              canCreate={canManagePhase && !orderStepsLocked}
            />
          </Suspense>
          <section className="rounded-lg border border-border/70 bg-card p-6">
            <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
              <h2 className={tokens.text.sectionTitle}>
                <SectionHeading icon={ListTodo}>
                  {l("orders_workflow_checkliste")}
                </SectionHeading>
              </h2>
              <div className="flex flex-wrap items-center gap-2">
                {workflowChecklist ? (
                  <Badge
                    variant="outline"
                    className="rounded-full border-border bg-muted text-muted-foreground"
                  >
                    {l("orders_punkte")}: {workflowMetrics.total}
                  </Badge>
                ) : null}
                {canManagePhase && !workflowPatientRequired && !orderStepsLocked ? (
                  <Button
                    type="button"
                    className="rounded-xl"
                    onClick={onOpenWorkflowCreate}
                  >
                    <Plus className="size-4" />
                    {l("orders_punkt_hinzufugen")}
                  </Button>
                ) : null}
              </div>
            </div>
            {workflowChecklist ? (
              <div className="mt-5 space-y-5">
                <div className="flex flex-wrap gap-6 rounded-xl border border-border px-4 py-3">
                  <AdminInlineMetric
                    icon={ClipboardList}
                    label={l("orders_aktive_workflow_punkte")}
                    value={String(workflowChecklist.open_count)}
                    description={l("orders_offen")}
                    tone="sky"
                  />
                  <AdminInlineMetric
                    icon={CheckCircle2}
                    label={l("orders_erledigte_punkte")}
                    value={String(workflowChecklist.completed_count)}
                    description={l("orders_abgeschlossen_2")}
                    tone="emerald"
                  />
                  {(workflowChecklist.not_required_count ?? 0) > 0 ? (
                    <AdminInlineMetric
                      icon={CircleSlash}
                      label={l("orders_checklist_not_required_count")}
                      value={String(workflowChecklist.not_required_count)}
                      description={l("orders_checklist_not_required_count_hint")}
                      tone="slate"
                    />
                  ) : null}
                  <AdminInlineMetric
                    icon={CalendarClock}
                    label={l("orders_uberfallig_3")}
                    value={String(workflowMetrics.overdue)}
                    description={l("orders_nach_falligkeit")}
                    tone={workflowMetrics.overdue > 0 ? "amber" : "slate"}
                  />
                  <AdminInlineMetric
                    icon={UserRound}
                    label={l("orders_owner_im_workflow")}
                    value={String(workflowMetrics.owners)}
                    description={l("orders_offene_zustandigkeiten")}
                    tone="slate"
                  />
                </div>

                {workflowChecklistGroups.length === 0 ? (
                  <EmptyState
                    title={
                      workflowPatientRequired
                        ? lang === "de"
                          ? "Patient wurde noch nicht angelegt"
                          : "Пациент ещё не создан"
                        : l("orders_noch_keine_workflow_punkte")
                    }
                    description={
                      workflowPatientRequired
                        ? lang === "de"
                          ? "Öffnen Sie den ursprünglichen Lead und schließen Sie die Konvertierung ab. Danach wird die Checkliste automatisch erstellt."
                          : "Откройте исходный лид и завершите конвертацию. После этого чеклист заказа будет создан автоматически."
                        : l(
                            "orders_checklistenpunkte_werden_aus_der_auftragsphase_erzeugt_u",
                          )
                    }
                  />
                ) : (
                  <>
                    <div className="flex items-center gap-2" aria-hidden>
                      <span className="h-px flex-1 bg-gradient-to-r from-transparent via-border to-border" />
                      <span className="size-1.5 rounded-full bg-orange-400" />
                      <span className="size-1.5 rounded-full bg-orange-300" />
                      <span className="size-1.5 rounded-full bg-orange-200" />
                      <span className="h-px flex-1 bg-gradient-to-r from-border via-border to-transparent" />
                    </div>

                    <div className="space-y-4">
                      {workflowChecklistGroups.map((group, index) => {
                        let openItems = 0;
                        let completedItems = 0;
                        for (const item of group.items) {
                          if (!item.is_completed) openItems += 1;
                          else if (!item.not_required) completedItems += 1;
                        }
                        const groupIsActive = openItems > 0;

                        return (
                          <div key={group.key} className="relative pl-9">
                            {index < workflowChecklistGroups.length - 1 ? (
                              <span
                                aria-hidden
                                className="absolute bottom-[-18px] left-[13px] top-11 w-px bg-border/70"
                              />
                            ) : null}
                            <span
                              aria-hidden
                              className={cn(
                                "absolute left-0 top-3 flex size-7 items-center justify-center rounded-full ring-1",
                                groupIsActive
                                  ? "bg-sky-50 text-sky-700 ring-sky-200"
                                  : "bg-emerald-50 text-emerald-700 ring-emerald-200",
                              )}
                            >
                              {groupIsActive ? (
                                <ClipboardList className="size-3.5" />
                              ) : (
                                <CheckCircle2 className="size-3.5" />
                              )}
                            </span>

                            <div className="rounded-xl border border-border bg-muted/60 p-3">
                              <div className="grid gap-1.5 lg:grid-cols-[minmax(0,1fr)_auto] lg:items-start">
                                <div className="min-w-0">
                                  <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                                    <p className="min-w-0 max-w-full break-words text-[15px] font-semibold leading-5 text-foreground">
                                      {group.label}
                                    </p>
                                    <span className="size-1 rounded-full bg-muted-foreground/35" />
                                    <span className="text-xs tabular-nums text-muted-foreground">
                                      {openItems} {l("orders_offen_2")} /{" "}
                                      {group.items.length} {l("orders_gesamt")}
                                    </span>
                                  </div>
                                  <div className="mt-1.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                                    <span className="inline-flex items-center gap-1">
                                      <ClipboardList className="size-3.5 shrink-0 text-muted-foreground/65" />
                                      {formatCount(lang, group.items.length, {
                                        ru: ["запись", "записи", "записей"],
                                        de: ["Eintrag", "Einträge"],
                                      })}
                                    </span>
                                    {completedItems > 0 ? (
                                      <>
                                        <span className="size-1 rounded-full bg-muted-foreground/35" />
                                        <span>
                                          {completedItems}{" "}
                                          {l("orders_abgeschlossen_3")}
                                        </span>
                                      </>
                                    ) : null}
                                  </div>
                                </div>
                                <div className="flex min-w-0 flex-wrap justify-start gap-1.5 lg:justify-end">
                                  <Badge
                                    variant="outline"
                                    className={cn(
                                      "rounded-full text-[10px]",
                                      groupIsActive
                                        ? "border-sky-200 bg-sky-50 text-sky-700"
                                        : "border-emerald-200 bg-emerald-50 text-emerald-700",
                                    )}
                                  >
                                    {groupIsActive
                                      ? l("orders_in_arbeit")
                                      : l("orders_fertig")}
                                  </Badge>
                                  <Badge
                                    variant="outline"
                                    className="rounded-full border-0 bg-card px-2 py-0.5 text-[10px] font-medium text-muted-foreground shadow-sm"
                                  >
                                    {l("orders_offen")}:{" "}
                                    <span className="ml-1 font-semibold text-foreground">
                                      {openItems}
                                    </span>
                                  </Badge>
                                </div>
                              </div>

                              <div className="mt-2.5 grid gap-1.5">
                                {group.items.map((item) => {
                                  const itemStatus = item.is_completed
                                    ? "completed"
                                    : (item.linked_task_status ?? "open");
                                  const notRequired = item.not_required === true;

                                  return (
                                    <article
                                      key={item.id}
                                      className={cn(
                                        "rounded-md bg-card px-3 py-2 text-xs shadow-sm ring-1 ring-border/40",
                                        item.is_completed && "opacity-75",
                                      )}
                                    >
                                      <div className="flex flex-col gap-2 md:flex-row md:items-start md:justify-between">
                                        <div className="min-w-0">
                                          <div className="flex min-w-0 flex-wrap items-center gap-2">
                                            <p className="min-w-0 max-w-full break-words text-sm font-medium text-foreground">
                                              {localizeWorkflowItemText(
                                                item.item_key,
                                                item.item_text,
                                                lWorkflow,
                                              )}
                                            </p>
                                            <Badge
                                              variant="outline"
                                              className={cn(
                                                "rounded-full text-[10px]",
                                                priorityBadgeClass(item.priority),
                                              )}
                                            >
                                              {priorityLabel(item.priority)}
                                            </Badge>
                                            <Badge
                                              variant="outline"
                                              className={cn(
                                                "rounded-full text-[10px]",
                                                notRequired
                                                  ? "border-slate-200 bg-slate-100 text-slate-600"
                                                  : item.is_completed
                                                    ? "border-emerald-200 bg-emerald-100 text-emerald-800"
                                                    : statusClassName(itemStatus),
                                              )}
                                              title={
                                                notRequired &&
                                                item.not_required_reason
                                                  ? l(
                                                      `orders_checklist_not_required_reason_${item.not_required_reason}`,
                                                    )
                                                  : undefined
                                              }
                                            >
                                              {notRequired
                                                ? l(
                                                    "orders_checklist_not_required",
                                                  )
                                                : workflowTaskStatusLabel(
                                                    itemStatus,
                                                  )}
                                            </Badge>
                                          </div>
                                          <div className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-muted-foreground">
                                            <span className="inline-flex items-center gap-1">
                                              <UserRound className="size-3.5 shrink-0 text-muted-foreground/65" />
                                              {item.owner_name
                                                ? `${item.owner_name} · ${roleLabel(item.owner_user_role ?? item.owner_role)}`
                                                : roleLabel(item.owner_role)}
                                            </span>
                                            <span className="size-1 rounded-full bg-muted-foreground/35" />
                                            <span className="inline-flex items-center gap-1">
                                              <CalendarClock className="size-3.5 shrink-0 text-muted-foreground/65" />
                                              {formatDateTimeLabel(item.due_date)}
                                            </span>
                                            <span className="size-1 rounded-full bg-muted-foreground/35" />
                                            <span>
                                              {l("orders_erstellt")}:{" "}
                                              {formatDateTimeLabel(item.created_at)}
                                            </span>
                                            {item.completed_at ? (
                                              <>
                                                <span className="size-1 rounded-full bg-muted-foreground/35" />
                                                <span>
                                                  {notRequired
                                                    ? l(
                                                        "orders_checklist_not_required_since",
                                                      )
                                                    : l("orders_erledigt_2")}
                                                  :{" "}
                                                  {formatDateTimeLabel(
                                                    item.completed_at,
                                                  )}
                                                  {item.completed_by_name
                                                    ? ` · ${item.completed_by_name}`
                                                    : ""}
                                                </span>
                                              </>
                                            ) : null}
                                            {notRequired &&
                                            item.not_required_reason ? (
                                              <>
                                                <span className="size-1 rounded-full bg-muted-foreground/35" />
                                                <span>
                                                  {l(
                                                    `orders_checklist_not_required_reason_${item.not_required_reason}`,
                                                  )}
                                                </span>
                                              </>
                                            ) : null}
                                          </div>
                                        </div>
                                        {!item.is_completed &&
                                        (canCompleteOrderChecklistItem(user, item) ||
                                          canManagePhase) ? (
                                          <div className="flex shrink-0 flex-wrap gap-1.5">
                                            {canCompleteOrderChecklistItem(
                                              user,
                                              item,
                                            ) ? (
                                              <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                className="h-7 shrink-0 gap-1.5 rounded-lg px-2 text-xs"
                                                disabled={workflowBusy}
                                                onClick={() =>
                                                  onCompleteWorkflowItem(item.id)
                                                }
                                              >
                                                <CheckCircle2 className="size-3.5" />
                                                {l("orders_abschliessen")}
                                              </Button>
                                            ) : null}
                                            {canManagePhase ? (
                                              <Button
                                                type="button"
                                                variant="ghost"
                                                size="sm"
                                                className="h-7 shrink-0 gap-1.5 rounded-lg px-2 text-xs text-muted-foreground"
                                                disabled={workflowBusy}
                                                title={l(
                                                  "orders_checklist_mark_not_required_hint",
                                                )}
                                                onClick={() =>
                                                  onMarkWorkflowItemNotRequired(
                                                    item.id,
                                                  )
                                                }
                                              >
                                                <CircleSlash className="size-3.5" />
                                                {l(
                                                  "orders_checklist_mark_not_required",
                                                )}
                                              </Button>
                                            ) : null}
                                          </div>
                                        ) : notRequired &&
                                          item.not_required_reason !==
                                            "order_cancelled" &&
                                          !orderStepsLocked &&
                                          canManagePhase ? (
                                          <Button
                                            type="button"
                                            variant="outline"
                                            size="sm"
                                            className="h-7 shrink-0 gap-1.5 rounded-lg px-2 text-xs"
                                            disabled={workflowBusy}
                                            onClick={() =>
                                              onReopenWorkflowItem(item.id)
                                            }
                                          >
                                            <RotateCcw className="size-3.5" />
                                            {l("orders_checklist_reopen")}
                                          </Button>
                                        ) : null}
                                      </div>
                                    </article>
                                  );
                                })}
                              </div>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </>
                )}
              </div>
            ) : (
              <div className="mt-5">
                <EmptyState
                  title={l("orders_noch_keine_workflow_punkte")}
                  description={l(
                    "orders_checklistenpunkte_werden_aus_der_aktuellen_phase_erzeugt",
                  )}
                />
              </div>
            )}
          </section>
        </>
      ) : null}

      {activeFollowupSubTab === "tasks" && orderHistoryEntries.length > 0 ? (
        <details className="group overflow-hidden rounded-xl border border-border/70 bg-card">
          <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-3 text-sm font-semibold text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
            <SectionHeading icon={History}>
              {l("orders_historie")} ({orderHistoryEntries.length})
            </SectionHeading>
            <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
          </summary>
          <div className="space-y-3 border-t border-border/60 p-4 pl-8">
            {orderHistoryEntries.map((entry, index) => (
              <div
                key={
                  entry.kind === "phase"
                    ? [
                        entry.at,
                        entry.event.from_stage ?? "",
                        entry.event.to_stage,
                        entry.event.transition_kind,
                        entry.event.note ?? "",
                      ].join("|")
                    : [entry.at, "status", entry.change.status].join("|")
                }
                data-testid={
                  entry.kind === "status"
                    ? "order-history-status-change"
                    : undefined
                }
                className={cn(
                  "relative",
                  index < orderHistoryEntries.length - 1 &&
                    "before:absolute before:-bottom-5 before:-left-4 before:top-3 before:w-px before:bg-border",
                )}
              >
                <span className="absolute -left-[1.125rem] top-1.5 z-10 size-2 rounded-full bg-muted-foreground ring-4 ring-background" />
                <div className="flex flex-wrap items-center gap-2">
                  <div className={tokens.text.sectionTitle}>
                    {entry.kind === "status"
                      ? entry.change.from_status
                        ? `${orderStatusLabel(entry.change.from_status)} → ${orderStatusLabel(entry.change.status)}`
                        : orderStatusLabel(entry.change.status)
                      : entry.event.from_stage
                        ? `${phaseLabel(entry.event.from_stage)} → ${phaseLabel(entry.event.to_stage)}`
                        : phaseLabel(entry.event.to_stage)}
                  </div>
                  <span className="text-xs text-muted-foreground">
                    {formatDateTimeLabel(entry.at)}
                  </span>
                </div>
                {entry.kind === "status" ? (
                  entry.change.changed_by_name ||
                  entry.change.note ||
                  entry.change.contract_terminated ? (
                    <div className="mt-1.5 rounded-lg border border-border/70 bg-muted/40 px-3 py-2 text-xs text-muted-foreground">
                      {entry.change.changed_by_name ? (
                        <span className="font-medium text-foreground">
                          {entry.change.changed_by_name}
                        </span>
                      ) : null}
                      {entry.change.contract_terminated ? (
                        <p className="mt-1 leading-snug">
                          {lang === "de"
                            ? "Rahmenvertrag gekündigt"
                            : "Рамочный договор расторгнут"}
                        </p>
                      ) : entry.change.note ? (
                        <p className="mt-1 whitespace-pre-line break-words leading-snug">
                          {orderCancellationReasonLabel(entry.change.note, lang)}
                        </p>
                      ) : null}
                    </div>
                  ) : null
                ) : (
                  <div className="mt-1.5 rounded-lg border border-border/70 bg-muted/40 px-3 py-2 text-xs text-muted-foreground">
                    <span className="font-medium text-foreground">
                      {transitionKindLabel(entry.event.transition_kind)}
                    </span>
                    {entry.event.note ? (
                      <p className="mt-1 leading-snug">{entry.event.note}</p>
                    ) : null}
                  </div>
                )}
              </div>
            ))}
          </div>
        </details>
      ) : null}
    </>
  );
}
