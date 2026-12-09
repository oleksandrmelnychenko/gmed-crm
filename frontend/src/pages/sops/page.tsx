import { SectionHeading } from "@/components/ui/section-heading";
import {
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useState,
  type FormEvent,
  type ReactNode,
  type SetStateAction,
} from "react";
import {
  NotebookPen,
  ClipboardCheck,
  BookOpen,
  FileText,
  Library,
  ListChecks,
  ListTodo,
  LoaderCircle,
  Plus,
  RefreshCw,
  Target,
  type LucideIcon,
} from "lucide-react";

import {
  AdminSheetScaffold,
  AdminTableCard,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { useSearchParams } from "react-router-dom";
import {
  Banner as ShellBanner,
  PageHeader,
  SuccessBanner,
  checkboxClass,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  tokens,
} from "@/components/ui-shell";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { formatEnumLabelFromKeys, useLang, type TranslationKey } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { statusTone } from "./appearance/status-appearance";
import { GwgTrainingSection } from "./ui/gwg-training-section";
import {
  acknowledgeSop,
  fetchSopsWorkspace,
  requestSopAcknowledgement,
  reviewSop,
  saveSopContent,
} from "./data/sops-api";
import {
  emptyForm,
  formDescription,
  formatDate,
  roleCanCreate,
  roleCanOpenLearning,
  roleCanReview,
} from "./model/sops-model";
import type { EligibleUser, SopFormState, SopItem } from "./model/types";

const selectClassName = shellSelectClassName;
const textareaClassName = shellTextareaClass;

const SOP_ROLE_LABEL_KEYS = {
  ceo: "role_ceo",
  ceo_assistant: "role_ceo_assistant",
  patient_manager: "role_patient_manager",
  teamlead_interpreter: "role_teamlead_interpreter",
  interpreter: "role_interpreter",
  concierge: "role_concierge",
  billing: "role_billing",
  sales: "role_sales",
  it_admin: "role_it_admin",
  patient: "role_patient",
} as const satisfies Partial<Record<string, TranslationKey>>;

const SOP_STATUS_LABEL_KEYS = {
  approved: "sops_status_approved",
  pending_approval: "sops_status_pending_approval",
  rejected: "sops_status_rejected",
  archived: "sops_status_archived",
  draft: "sops_status_draft",
} as const satisfies Partial<Record<string, TranslationKey>>;

const SOP_CATEGORY_LABEL_KEYS = {
  sop: "sops_category_sop",
  handbook: "sops_category_handbook",
  training: "sops_category_training",
} as const satisfies Partial<Record<string, TranslationKey>>;

const SOP_ACK_LABEL_KEYS = {
  pending: "sops_ack_pending",
  acknowledged: "sops_ack_acknowledged",
  requested: "sops_ack_requested",
} as const satisfies Partial<Record<string, TranslationKey>>;

const SOP_APPROVAL_ROLE_LABEL_KEYS = {
  ceo: "sops_approval_role_ceo",
  patient_manager: "sops_approval_role_patient_manager",
} as const satisfies Partial<Record<string, TranslationKey>>;

function EmptyState({
  title,
  description,
  action,
}: {
  title: string;
  description: string;
  action?: ReactNode;
}) {
  return (
    <div className={cn("rounded-xl px-6 py-10 text-center", tokens.surface.dashed)}>
      <h3 className="text-lg font-semibold text-foreground">{title}</h3>
      <p className="mx-auto mt-3 max-w-2xl text-sm leading-6 text-muted-foreground">
        {description}
      </p>
      {action ? <div className="mt-5 flex justify-center">{action}</div> : null}
    </div>
  );
}

function LoadingState({ label }: { label: string }) {
  return (
    <div
      className={cn(
        "rounded-xl px-6 py-12 text-center text-sm text-muted-foreground",
        tokens.surface.card,
      )}
    >
      <LoaderCircle className="mx-auto mb-3 size-5 animate-spin" />
      {label}
    </div>
  );
}

function DetailField({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className={cn("rounded-xl p-3", tokens.surface.mutedCard)}>
      <div className={tokens.text.eyebrow}>{label}</div>
      <div className="mt-1.5 text-sm text-foreground">{value}</div>
    </div>
  );
}

function SummaryLine({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex min-w-0 items-center gap-3 py-2">
      <span className="shrink-0 text-sm text-muted-foreground">{label}</span>
      <span className="h-px min-w-6 flex-1 self-center bg-border/70" />
      <span className="min-w-0 max-w-[55%] break-words text-right text-sm font-semibold text-foreground">
        {value}
      </span>
    </div>
  );
}

function DetailSection({
  icon,
  title,
  accessory,
  children,
}: {
  icon: LucideIcon;
  title: ReactNode;
  accessory?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="rounded-lg border border-border/70 bg-card p-6">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <h2 className={tokens.text.sectionTitle}><SectionHeading icon={icon}>{title}</SectionHeading></h2>
        {accessory ? <div className="shrink-0">{accessory}</div> : null}
      </div>
      <div className="mt-5">{children}</div>
    </section>
  );
}

function sopAccentClass(status: string | null | undefined) {
  if (status === "approved") return "bg-emerald-500";
  if (status === "pending_approval") return "bg-amber-500";
  if (status === "rejected") return "bg-rose-500";
  if (status === "archived") return "bg-slate-400";
  return "bg-sky-500";
}

/**
 * A labelled form field. `htmlFor` names the control the label belongs to;
 * `groupId` turns the field into a named group of checkboxes (each checkbox
 * keeps its own label). Labels are never nested (QA E-11: the controls had
 * no accessible names).
 */
function Field({
  label,
  className,
  htmlFor,
  groupId,
  children,
}: {
  label: string;
  className?: string;
  htmlFor?: string;
  groupId?: string;
  children: ReactNode;
}) {
  if (groupId) {
    return (
      <div role="group" aria-labelledby={groupId} className={cn("flex flex-col gap-1.5", className)}>
        <span id={groupId} className={tokens.text.label}>{label}</span>
        {children}
      </div>
    );
  }
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      <label htmlFor={htmlFor} className={tokens.text.label}>{label}</label>
      {children}
    </div>
  );
}

interface SopsPageState {
  items: SopItem[];
  reviewQueue: SopItem[];
  eligibleUsers: EligibleUser[];
  allowedTargetRoles: string[];
  loading: boolean;
  refreshing: boolean;
  error: string;
  notice: string;
  version: number;
  formOpen: boolean;
  reviewOpen: boolean;
  saving: boolean;
  reviewBusy: boolean;
  formError: string;
  reviewError: string;
  editing: SopItem | null;
  reviewItem: SopItem | null;
  selectedItemId: string;
  reviewDecision: string;
  reviewNote: string;
  actionBusyId: string | null;
  form: SopFormState;
  librarySearch: string;
  queueSearch: string;
}

type SopsPageAction =
  | Partial<SopsPageState>
  | ((current: SopsPageState) => Partial<SopsPageState>);

function createSopsPageState(): SopsPageState {
  return {
    items: [],
    reviewQueue: [],
    eligibleUsers: [],
    allowedTargetRoles: [],
    loading: true,
    refreshing: false,
    error: "",
    notice: "",
    version: 0,
    formOpen: false,
    reviewOpen: false,
    saving: false,
    reviewBusy: false,
    formError: "",
    reviewError: "",
    editing: null,
    reviewItem: null,
    selectedItemId: "",
    reviewDecision: "approve",
    reviewNote: "",
    actionBusyId: null,
    form: emptyForm(),
    librarySearch: "",
    queueSearch: "",
  };
}

function sopsPageReducer(
  current: SopsPageState,
  action: SopsPageAction,
): SopsPageState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

function resolveSopsStateAction<T>(action: SetStateAction<T>, current: T): T {
  return typeof action === "function"
    ? (action as (value: T) => T)(current)
    : action;
}

function useSopsPageContent() {
  const { user } = useAuth();
  const { t, lang } = useLang();
  const text = useMemo(
    () => ({
      accessDenied: t.sops_access_denied,
      loadingWorkspace: t.sops_loading_workspace,
      title: t.sops_title,
      subtitle: t.sops_subtitle,
      refresh: t.common_refresh,
      newContent: t.sops_new_content,
      noticesSavedCreate: t.sops_notice_created,
      noticesSavedUpdate: t.sops_notice_updated,
      noticesAckRequested: t.sops_notice_ack_requested,
      noticesAckDone: t.sops_notice_ack_done,
      noticesReviewSaved: t.sops_notice_review_saved,
      failLoad: t.sops_error_load,
      failSave: t.sops_error_save,
      failAckRequest: t.sops_error_ack_request,
      failAck: t.sops_error_ack,
      failReview: t.sops_error_review,
      queueTitle: t.sops_queue_title,
      queueDescription: t.sops_queue_description,
      queueEmptyTitle: t.sops_queue_empty_title,
      queueEmptyDescription: t.sops_queue_empty_description,
      libraryTitle: t.sops_library_title,
      libraryDescription: t.sops_library_description,
      librarySearchPlaceholder: t.sops_library_search_placeholder,
      libraryEmptyTitle: t.sops_library_empty_title,
      libraryEmptyDescription: t.sops_library_empty_description,
      detailTitle: t.sops_detail_title,
      detailDescription: t.sops_detail_description,
      detailOverview: t.sops_detail_overview,
      detailTargeting: t.sops_detail_targeting,
      detailBody: t.sops_detail_body,
      detailActions: t.sops_detail_actions,
      noSelectionTitle: t.sops_no_selection_title,
      noSelectionDescription: t.sops_no_selection_description,
      targetingModelTitle: t.sops_targeting_model_title,
      targetingModelDescription: t.sops_targeting_model_description,
      formCreateTitle: t.sops_form_create_title,
      formEditTitle: t.sops_form_edit_title,
      formTitle: t.sops_form_title,
      formCategory: t.sops_form_category,
      formSummary: t.sops_form_summary,
      formBody: t.sops_form_body,
      formTargetRoles: t.sops_form_target_roles,
      formDirectUsers: t.sops_form_direct_users,
      formRequiresAck: t.sops_form_requires_ack,
      formCancel: t.common_cancel,
      formCreate: t.common_create,
      formSave: t.common_save,
      reviewTitle: t.sops_review_title,
      reviewDescription: t.sops_review_description,
      reviewDecision: t.sops_review_decision,
      reviewNote: t.sops_review_note,
      reviewApprove: t.sops_review_approve,
      reviewReject: t.sops_review_reject,
      reviewSave: t.sops_review_save,
      actionOpenReview: t.sops_action_open_review,
      actionEdit: t.common_edit,
      actionRequestAck: t.sops_action_request_ack,
      actionAcknowledge: t.sops_action_acknowledge,
      statusNotSet: t.common_not_set,
      columns: {
        title: t.sops_column_title,
        summary: t.sops_column_summary,
        status: t.sops_column_status,
        category: t.sops_column_category,
        revision: t.sops_column_revision,
        updated: t.sops_column_updated,
        author: t.sops_column_author,
        ack: t.sops_column_ack,
        approval: t.sops_column_approval,
      },
      directUsers: t.sops_direct_users,
      pendingAck: t.sops_pending_ack,
      acknowledged: t.sops_acknowledged,
      myStatus: t.sops_my_status,
    }),
    [t],
  );
  const [sopsState, dispatchSopsState] = useReducer(
    sopsPageReducer,
    undefined,
    createSopsPageState,
  );
  const {
    actionBusyId,
    allowedTargetRoles,
    editing,
    eligibleUsers,
    error,
    form,
    formError,
    formOpen,
    items,
    librarySearch,
    loading,
    notice,
    queueSearch,
    refreshing,
    reviewBusy,
    reviewDecision,
    reviewError,
    reviewItem,
    reviewOpen,
    reviewNote,
    reviewQueue,
    saving,
    selectedItemId,
    version,
  } = sopsState;
  const setError = (nextValue: SetStateAction<string>) =>
    dispatchSopsState((current) => ({ error: resolveSopsStateAction(nextValue, current.error) }));
  const setNotice = (nextValue: SetStateAction<string>) =>
    dispatchSopsState((current) => ({ notice: resolveSopsStateAction(nextValue, current.notice) }));
  const setVersion = (nextValue: SetStateAction<number>) =>
    dispatchSopsState((current) => ({ version: resolveSopsStateAction(nextValue, current.version) }));
  const setFormOpen = (nextValue: SetStateAction<boolean>) =>
    dispatchSopsState((current) => ({ formOpen: resolveSopsStateAction(nextValue, current.formOpen) }));
  const setReviewOpen = (nextValue: SetStateAction<boolean>) =>
    dispatchSopsState((current) => ({ reviewOpen: resolveSopsStateAction(nextValue, current.reviewOpen) }));
  const setSaving = (nextValue: SetStateAction<boolean>) =>
    dispatchSopsState((current) => ({ saving: resolveSopsStateAction(nextValue, current.saving) }));
  const setReviewBusy = (nextValue: SetStateAction<boolean>) =>
    dispatchSopsState((current) => ({ reviewBusy: resolveSopsStateAction(nextValue, current.reviewBusy) }));
  const setFormError = (nextValue: SetStateAction<string>) =>
    dispatchSopsState((current) => ({ formError: resolveSopsStateAction(nextValue, current.formError) }));
  const setReviewError = (nextValue: SetStateAction<string>) =>
    dispatchSopsState((current) => ({ reviewError: resolveSopsStateAction(nextValue, current.reviewError) }));
  const setEditing = (nextValue: SetStateAction<SopItem | null>) =>
    dispatchSopsState((current) => ({ editing: resolveSopsStateAction(nextValue, current.editing) }));
  const setReviewItem = (nextValue: SetStateAction<SopItem | null>) =>
    dispatchSopsState((current) => ({ reviewItem: resolveSopsStateAction(nextValue, current.reviewItem) }));
  const setSelectedItemId = (nextValue: SetStateAction<string>) =>
    dispatchSopsState((current) => ({ selectedItemId: resolveSopsStateAction(nextValue, current.selectedItemId) }));
  const setReviewDecision = (nextValue: SetStateAction<string>) =>
    dispatchSopsState((current) => ({ reviewDecision: resolveSopsStateAction(nextValue, current.reviewDecision) }));
  const setReviewNote = (nextValue: SetStateAction<string>) =>
    dispatchSopsState((current) => ({ reviewNote: resolveSopsStateAction(nextValue, current.reviewNote) }));
  const setActionBusyId = (nextValue: SetStateAction<string | null>) =>
    dispatchSopsState((current) => ({ actionBusyId: resolveSopsStateAction(nextValue, current.actionBusyId) }));
  const setForm = (nextValue: SetStateAction<SopFormState>) =>
    dispatchSopsState((current) => ({ form: resolveSopsStateAction(nextValue, current.form) }));
  const setLibrarySearch = (nextValue: SetStateAction<string>) =>
    dispatchSopsState((current) => ({ librarySearch: resolveSopsStateAction(nextValue, current.librarySearch) }));
  const setQueueSearch = (nextValue: SetStateAction<string>) =>
    dispatchSopsState((current) => ({ queueSearch: resolveSopsStateAction(nextValue, current.queueSearch) }));

  const canCreate = roleCanCreate(user);
  const canReviewQueue = roleCanReview(user);
  const canOpenPage = roleCanOpenLearning(user);
  const roleLabel = useCallback(
    (role: string) => formatEnumLabelFromKeys(role, SOP_ROLE_LABEL_KEYS, t),
    [t],
  );
  const statusLabel = useCallback(
    (status: string) =>
      formatEnumLabelFromKeys(status, SOP_STATUS_LABEL_KEYS, t),
    [t],
  );
  const categoryLabel = useCallback(
    (category: string) =>
      formatEnumLabelFromKeys(category, SOP_CATEGORY_LABEL_KEYS, t),
    [t],
  );
  const ackLabel = useCallback(
    (ackStatus?: string | null) =>
      formatEnumLabelFromKeys(ackStatus, SOP_ACK_LABEL_KEYS, t),
    [t],
  );
  const approvalRoleLabel = useCallback(
    (value?: string | null) =>
      formatEnumLabelFromKeys(value, SOP_APPROVAL_ROLE_LABEL_KEYS, t),
    [t],
  );

  useEffect(() => {
    if (!canOpenPage) {
      dispatchSopsState({ loading: false, refreshing: false });
      return;
    }

    let cancelled = false;
    dispatchSopsState((current) => ({ refreshing: !current.loading }));

    async function load() {
      try {
        const { library, eligible, queue } = await fetchSopsWorkspace(
          canCreate,
          canReviewQueue,
        );

        if (cancelled) return;

        dispatchSopsState({
          items: library,
          reviewQueue: queue,
          eligibleUsers: eligible?.eligible_users ?? [],
          allowedTargetRoles: eligible?.allowed_target_roles ?? [],
          error: "",
          loading: false,
          refreshing: false,
        });
      } catch (err) {
        if (!cancelled) {
          dispatchSopsState({
            error: err instanceof Error ? err.message : text.failLoad,
            loading: false,
            refreshing: false,
          });
        }
      }
    }

    void load();

    return () => {
      cancelled = true;
    };
  }, [canCreate, canOpenPage, canReviewQueue, text.failLoad, version]);

  const filteredUsers = useMemo(() => {
    if (form.targetRoles.length === 0) return eligibleUsers;
    return eligibleUsers.filter(
      (item) =>
        form.targetRoles.includes(item.role) || form.targetUserIds.includes(item.id),
    );
  }, [eligibleUsers, form.targetRoles, form.targetUserIds]);

  // A long staff list gets a search; ticked people stay visible (QA 2026-11-12 B-14).
  const [directUserQuery, setDirectUserQuery] = useState("");
  const directUserRows = useMemo(() => {
    const base = filteredUsers.length > 0 ? filteredUsers : eligibleUsers;
    const needle = directUserQuery.trim().toLocaleLowerCase();
    if (!needle) return base;
    return base.filter((item) =>
      form.targetUserIds.includes(item.id) || item.name.toLocaleLowerCase().includes(needle));
  }, [directUserQuery, eligibleUsers, filteredUsers, form.targetUserIds]);

  const visibleItems = useMemo(() => {
    const term = librarySearch.trim().toLowerCase();
    if (!term) return items;
    return items.filter((item) =>
      [
        item.title,
        item.summary ?? "",
        item.created_by_name ?? "",
        item.created_by_role,
      ]
        .join(" ")
        .toLowerCase()
        .includes(term),
    );
  }, [items, librarySearch]);

  const visibleQueue = useMemo(() => {
    const term = queueSearch.trim().toLowerCase();
    if (!term) return reviewQueue;
    return reviewQueue.filter((item) =>
      [item.title, item.summary ?? "", item.created_by_name ?? "", item.created_by_role]
        .join(" ")
        .toLowerCase()
        .includes(term),
    );
  }, [queueSearch, reviewQueue]);

  const selectedItem = useMemo(
    () => items.find((item) => item.id === selectedItemId) ?? null,
    [items, selectedItemId],
  );

  // A SOP notification opens its SOP (`/sops?sop=<id>`, QA 2026-11-12 B-04);
  // the parameter is consumed so the next click on the same notice opens it again.
  const [searchParams, setSearchParams] = useSearchParams();
  const linkedSopId = searchParams.get("sop");
  useEffect(() => {
    if (!linkedSopId) return;
    setSelectedItemId(linkedSopId);
    setSearchParams((current) => {
      const next = new URLSearchParams(current);
      next.delete("sop");
      return next;
    }, { replace: true });
  }, [linkedSopId, setSearchParams, setSelectedItemId]);

  const queueColumns = useMemo<ColumnDef<SopItem>[]>(
    () => [
      {
        id: "title",
        label: text.columns.title,
        accessor: (row) => row.title,
        sortable: true,
        required: true,
        width: 260,
        render: (row) => <span className="text-xs text-foreground">{row.title}</span>,
      },
      {
        id: "summary",
        label: text.columns.summary,
        accessor: (row) => row.summary ?? "",
        width: 300,
        render: (row) => <span className="text-xs text-foreground">{row.summary || text.statusNotSet}</span>,
      },
      {
        id: "status",
        label: text.columns.status,
        accessor: (row) => row.status,
        sortable: true,
        width: 180,
        render: (row) => (
          <Badge variant="outline" className={cn("rounded-full", statusTone(row.status))}>
            {statusLabel(row.status)}
          </Badge>
        ),
      },
      {
        id: "category",
        label: text.columns.category,
        accessor: (row) => row.category,
        sortable: true,
        width: 150,
        render: (row) => categoryLabel(row.category),
      },
      {
        id: "approval",
        label: text.columns.approval,
        accessor: (row) => row.approval_required_role ?? "",
        width: 220,
        render: (row) => approvalRoleLabel(row.approval_required_role),
      },
      {
        id: "updated",
        label: text.columns.updated,
        accessor: (row) => row.updated_at,
        sortable: true,
        width: 170,
        render: (row) => formatDate(row.updated_at, t),
      },
      {
        id: "author",
        label: text.columns.author,
        accessor: (row) => row.created_by_name ?? row.created_by_role,
        width: 190,
        render: (row) => row.created_by_name || roleLabel(row.created_by_role),
      },
    ],
    [approvalRoleLabel, categoryLabel, lang, roleLabel, statusLabel, t, text],
  );

  const libraryColumns = useMemo<ColumnDef<SopItem>[]>(
    () => [
      {
        id: "title",
        label: text.columns.title,
        accessor: (row) => row.title,
        sortable: true,
        required: true,
        width: 260,
        pinned: "left",
        render: (row) => <span className="text-xs text-foreground">{row.title}</span>,
      },
      {
        id: "summary",
        label: text.columns.summary,
        accessor: (row) => row.summary ?? "",
        width: 300,
        render: (row) => <span className="text-xs text-foreground">{row.summary || text.statusNotSet}</span>,
      },
      {
        id: "status",
        label: text.columns.status,
        accessor: (row) => row.status,
        sortable: true,
        width: 170,
        render: (row) => (
          <Badge variant="outline" className={cn("rounded-full", statusTone(row.status))}>
            {statusLabel(row.status)}
          </Badge>
        ),
      },
      {
        id: "category",
        label: text.columns.category,
        accessor: (row) => row.category,
        sortable: true,
        width: 140,
        render: (row) => categoryLabel(row.category),
      },
      {
        id: "revision",
        label: text.columns.revision,
        accessor: (row) => row.revision_no,
        sortable: true,
        width: 120,
      },
      {
        id: "ack",
        label: text.columns.ack,
        accessor: (row) => row.my_ack_status ?? "",
        width: 180,
        render: (row) => ackLabel(row.my_ack_status),
      },
      {
        id: "updated",
        label: text.columns.updated,
        accessor: (row) => row.updated_at,
        sortable: true,
        width: 170,
        render: (row) => formatDate(row.updated_at, t),
      },
      {
        id: "author",
        label: text.columns.author,
        accessor: (row) => row.created_by_name ?? row.created_by_role,
        width: 190,
        render: (row) => row.created_by_name || roleLabel(row.created_by_role),
      },
    ],
    [ackLabel, categoryLabel, lang, roleLabel, statusLabel, t, text],
  );

  function resetForm() {
    setEditing(null);
    setForm(emptyForm());
    setFormError("");
  }

  function openCreate() {
    resetForm();
    setFormOpen(true);
  }

  function openEdit(item: SopItem) {
    setEditing(item);
    setForm({
      title: item.title,
      category: item.category,
      summary: item.summary ?? "",
      bodyMarkdown: item.body_markdown,
      requiresAck: item.requires_ack,
      targetRoles: item.target_roles,
      targetUserIds: item.target_user_ids,
    });
    setFormError("");
    setFormOpen(true);
  }

  function openReview(item: SopItem) {
    setReviewItem(item);
    setReviewDecision("approve");
    setReviewNote(item.review_note ?? "");
    setReviewError("");
    setReviewOpen(true);
  }

  async function submitForm(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSaving(true);
    setFormError("");
    setError("");
    setNotice("");

    try {
      await saveSopContent(editing?.id ?? null, {
        title: form.title,
        category: form.category,
        summary: form.summary || null,
        body_markdown: form.bodyMarkdown,
        target_roles: form.targetRoles,
        target_user_ids: form.targetUserIds,
        requires_ack: form.requiresAck,
      });
      setFormOpen(false);
      resetForm();
      setNotice(editing ? text.noticesSavedUpdate : text.noticesSavedCreate);
      setVersion((value) => value + 1);
    } catch (err) {
      setFormError(err instanceof Error ? err.message : text.failSave);
    } finally {
      setSaving(false);
    }
  }

  async function requestAck(item: SopItem) {
    setActionBusyId(`request-ack:${item.id}`);
    setError("");
    setNotice("");
    try {
      await requestSopAcknowledgement(item.id);
      setNotice(text.noticesAckRequested);
      setVersion((value) => value + 1);
    } catch (err) {
      setError(err instanceof Error ? err.message : text.failAckRequest);
    } finally {
      setActionBusyId(null);
    }
  }

  async function acknowledge(item: SopItem) {
    setActionBusyId(`ack:${item.id}`);
    setError("");
    setNotice("");
    try {
      await acknowledgeSop(item.id);
      setNotice(text.noticesAckDone);
      setVersion((value) => value + 1);
    } catch (err) {
      setError(err instanceof Error ? err.message : text.failAck);
    } finally {
      setActionBusyId(null);
    }
  }

  async function submitReview(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!reviewItem) return;

    setReviewBusy(true);
    setReviewError("");
    setError("");
    setNotice("");

    try {
      await reviewSop(reviewItem.id, {
        decision: reviewDecision,
        note: reviewNote || null,
      });
      setReviewOpen(false);
      setReviewItem(null);
      setReviewNote("");
      setNotice(text.noticesReviewSaved);
      setVersion((value) => value + 1);
    } catch (err) {
      setReviewError(err instanceof Error ? err.message : text.failReview);
    } finally {
      setReviewBusy(false);
    }
  }

  if (!canOpenPage) {
    return (
      <ShellBanner tone="warning" withIcon>
        {text.accessDenied}
      </ShellBanner>
    );
  }

  if (loading) {
    return <LoadingState label={text.loadingWorkspace} />;
  }

  return (
    <>
      <div className="min-w-0 space-y-3">
        <PageHeader
          title={text.title}
          description={text.subtitle}
          actions={
            <>
              <Button
                type="button"
                variant="outline"
                className="h-9 rounded-lg px-3.5"
                onClick={() => setVersion((value) => value + 1)}
              >
                {refreshing ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : (
                  <RefreshCw className="size-4" />
                )}
                {text.refresh}
              </Button>
              {canCreate ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg px-3.5"
                  onClick={openCreate}
                >
                  <Plus className="size-4" />
                  {text.newContent}
                </Button>
              ) : null}
            </>
          }
        />

        {notice ? <SuccessBanner>{notice}</SuccessBanner> : null}
        {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}

        {canReviewQueue ? (
          <AdminTableCard
            icon={ListChecks} title={text.queueTitle}
            description={text.queueDescription}
            count={visibleQueue.length}
            accessory={
              <div className="flex min-w-[220px] items-center gap-2">
                <Input
                  data-readonly="exempt"
                  value={queueSearch}
                  onChange={(event) => setQueueSearch(event.target.value)}
                  className={shellInputClassName}
                  placeholder={text.librarySearchPlaceholder}
                />
              </div>
            }
          >
            <DataTable
              rows={visibleQueue}
              columns={queueColumns}
              rowId={(row) => row.id}
              density="compact"
              onRowClick={(row) => openReview(row)}
              rowActions={(row) => (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-10 rounded-lg px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                  onClick={() => openReview(row)}
                >
                  {text.actionOpenReview}
                </Button>
              )}
              rowActionsWidth={140}
              emptyState={
                <EmptyState
                  title={text.queueEmptyTitle}
                  description={text.queueEmptyDescription}
                />
              }
            />
          </AdminTableCard>
        ) : null}

        <section className={cn("grid min-w-0 grid-cols-1 gap-3", allowedTargetRoles.length > 0 && "2xl:grid-cols-[minmax(0,1.3fr)_minmax(0,0.7fr)]")}>
          <AdminTableCard
            icon={Library} title={text.libraryTitle}
            description={text.libraryDescription}
            count={visibleItems.length}
            accessory={
              <div className="flex w-full min-w-0 items-center gap-2 sm:w-auto sm:min-w-[240px]">
                <Input
                  data-readonly="exempt"
                  value={librarySearch}
                  onChange={(event) => setLibrarySearch(event.target.value)}
                  className={cn(
                    shellInputClassName,
                    "h-10 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm",
                  )}
                  placeholder={text.librarySearchPlaceholder}
                />
              </div>
            }
          >
            <DataTable
              rows={visibleItems}
              columns={libraryColumns}
              rowId={(row) => row.id}
              density="compact"
              rowsGrowWithContent
              mobilePrimaryColumnId="title"
              mobileDetailColumnIds={["status", "category", "revision", "ack", "updated", "author"]}
              activeRowId={selectedItemId || null}
              onRowClick={(row) => setSelectedItemId(row.id)}
              rowActions={(row) => (
                <div className="flex flex-wrap items-center justify-end gap-1.5">
                  {row.can_edit ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="min-h-10 rounded-lg px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                      onClick={() => openEdit(row)}
                    >
                      {text.actionEdit}
                    </Button>
                  ) : null}
                  {row.can_request_ack ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="min-h-10 rounded-lg px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                      disabled={actionBusyId === `request-ack:${row.id}`}
                      onClick={() => void requestAck(row)}
                    >
                      {actionBusyId === `request-ack:${row.id}` ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : null}
                      {text.actionRequestAck}
                    </Button>
                  ) : null}
                  {row.can_acknowledge ? (
                    <Button
                      type="button"
                      size="sm"
                      className="min-h-10 rounded-lg px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                      disabled={actionBusyId === `ack:${row.id}`}
                      onClick={() => void acknowledge(row)}
                    >
                      {actionBusyId === `ack:${row.id}` ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : null}
                      {text.actionAcknowledge}
                    </Button>
                  ) : null}
                  {row.can_review ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="min-h-10 rounded-lg px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
                      onClick={() => openReview(row)}
                    >
                      {text.actionOpenReview}
                    </Button>
                  ) : null}
                </div>
              )}
              rowActionsWidth={340}
              emptyState={
                <EmptyState
                  title={text.libraryEmptyTitle}
                  description={text.libraryEmptyDescription}
                />
              }
            />
          </AdminTableCard>

          {/* The roles an author may address; readers who write no SOP see
              nothing here (QA 2026-11-12 B-10: no "Не указано", no developer text). */}
          {allowedTargetRoles.length > 0 ? (
          <div className="min-w-0 space-y-3">
            <AdminTableCard
              icon={Target} title={text.targetingModelTitle}
              description={text.targetingModelDescription}
            >
              <div className="flex flex-wrap gap-2 p-3.5">
                {allowedTargetRoles.map((role) => (
                  <Badge key={role} variant="outline" className="rounded-full">
                    {roleLabel(role)}
                  </Badge>
                ))}
              </div>
            </AdminTableCard>
          </div>
          ) : null}
        </section>

        <GwgTrainingSection />
      </div>

      <Sheet
        open={Boolean(selectedItemId)}
        onOpenChange={(open) => {
          if (!open) setSelectedItemId("");
        }}
      >
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[min(92vw,42rem)] data-[side=right]:md:max-w-[min(88vw,48rem)] data-[side=right]:lg:max-w-3xl"
        >
          <AdminSheetScaffold
            icon={BookOpen}
            title={selectedItem ? selectedItem.title : text.detailTitle}
            description={text.detailDescription}
          >
            {!selectedItem ? (
              <EmptyState
                title={text.noSelectionTitle}
                description={text.noSelectionDescription}
              />
            ) : (
              <div className="space-y-4 rounded-xl">
                <section className="relative overflow-hidden rounded-lg border border-border/70 bg-card">
                  <span
                    aria-hidden
                    className={cn(
                      "absolute left-0 top-4 h-12 w-1 rounded-r-full",
                      sopAccentClass(selectedItem.status),
                    )}
                  />
                  <div className="grid gap-3 p-3.5 pl-7 md:grid-cols-[minmax(0,1fr)_180px]">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="h-px w-8 bg-border" />
                        <Badge variant="outline" className={cn("rounded-full", statusTone(selectedItem.status))}>
                          {statusLabel(selectedItem.status)}
                        </Badge>
                      </div>
                      <h3 className="mt-2 max-w-full break-words text-lg font-semibold leading-snug text-foreground">
                        {selectedItem.title}
                      </h3>
                      <p className="mt-2 break-words text-xs leading-5 text-muted-foreground">
                        {selectedItem.summary || text.statusNotSet}
                      </p>
                      <div className="mt-3 flex flex-wrap gap-2">
                        <Badge variant="outline" className="rounded-full">
                          {categoryLabel(selectedItem.category)}
                        </Badge>
                        <Badge variant="outline" className="rounded-full">
                          {text.columns.revision} {selectedItem.revision_no}
                        </Badge>
                        {selectedItem.requires_ack ? (
                          <Badge variant="outline" className="rounded-full">
                            {text.formRequiresAck}
                          </Badge>
                        ) : null}
                      </div>
                    </div>
                    <div className="flex flex-col justify-between gap-2 border-t border-dashed border-border pt-3 md:gap-3 md:border-t-0 md:border-l md:pt-0 md:pl-4">
                      <span className="text-[10px] text-muted-foreground">
                        {text.columns.updated}
                      </span>
                      <div className="md:text-right">
                        <p className="text-xs font-medium leading-5 text-foreground">
                          {formatDate(selectedItem.updated_at, t)}
                        </p>
                        <p className="mt-1 text-xs leading-5 text-muted-foreground">
                          {selectedItem.created_by_name || roleLabel(selectedItem.created_by_role)}
                        </p>
                      </div>
                    </div>
                  </div>
                </section>

                <DetailSection icon={FileText} title={text.detailOverview}>
                  <div className="grid gap-x-8 gap-y-1 md:grid-cols-2">
                    <SummaryLine label={text.columns.revision} value={selectedItem.revision_no} />
                    <SummaryLine label={text.columns.updated} value={formatDate(selectedItem.updated_at, t)} />
                    <SummaryLine label={text.columns.author} value={selectedItem.created_by_name || roleLabel(selectedItem.created_by_role)} />
                    <SummaryLine label={text.columns.ack} value={ackLabel(selectedItem.my_ack_status)} />
                    <SummaryLine label={text.pendingAck} value={selectedItem.pending_ack_count} />
                    <SummaryLine label={text.acknowledged} value={selectedItem.acknowledged_count} />
                    {/* After approval the route is done: name who approved it and when (QA 2026-11-12 B-13). */}
                    <SummaryLine label={text.columns.approval} value={selectedItem.approved_by_name ? [selectedItem.approved_by_name, selectedItem.approved_at ? formatDate(selectedItem.approved_at, t) : ""].filter(Boolean).join(", ") : approvalRoleLabel(selectedItem.approval_required_role)} />
                    <SummaryLine label={text.myStatus} value={ackLabel(selectedItem.my_ack_status)} />
                  </div>
                </DetailSection>

                <DetailSection
                  icon={Target}
                  title={text.detailTargeting}
                  accessory={
                    <Badge variant="outline" className="rounded-full">
                      {text.directUsers}: {selectedItem.assigned_user_count}
                    </Badge>
                  }
                >
                  <div className="flex flex-wrap gap-2">
                    {selectedItem.target_roles.length > 0 ? (
                      selectedItem.target_roles.map((role) => (
                        <Badge key={`${selectedItem.id}-${role}`} variant="outline" className="rounded-full">
                          {roleLabel(role)}
                        </Badge>
                      ))
                    ) : (
                      <span className="text-sm text-muted-foreground">{text.statusNotSet}</span>
                    )}
                  </div>
                </DetailSection>

                <DetailSection icon={BookOpen} title={text.detailBody}>
                  <div className="space-y-4">
                    {selectedItem.summary ? (
                      <p className="rounded-xl border border-border/50 bg-muted/20 p-4 text-sm leading-6 text-muted-foreground">
                        {selectedItem.summary}
                      </p>
                    ) : null}
                    <pre className="max-h-[520px] overflow-auto whitespace-pre-wrap break-words rounded-xl border border-border/50 bg-background/60 p-4 text-sm leading-6 text-foreground">
                      {selectedItem.body_markdown}
                    </pre>
                  </div>
                </DetailSection>

                <DetailSection icon={ListTodo} title={text.detailActions}>
                  <div className="flex flex-wrap gap-2">
                    {selectedItem.can_edit ? (
                      <Button
                        type="button"
                        variant="outline"
                        className="h-9 rounded-lg px-3.5"
                        onClick={() => openEdit(selectedItem)}
                      >
                        {text.actionEdit}
                      </Button>
                    ) : null}
                    {selectedItem.can_request_ack ? (
                      <Button
                        type="button"
                        variant="outline"
                        className="h-9 rounded-lg px-3.5"
                        disabled={actionBusyId === `request-ack:${selectedItem.id}`}
                        onClick={() => void requestAck(selectedItem)}
                      >
                        {actionBusyId === `request-ack:${selectedItem.id}` ? (
                          <LoaderCircle className="size-4 animate-spin" />
                        ) : null}
                        {text.actionRequestAck}
                      </Button>
                    ) : null}
                    {selectedItem.can_acknowledge ? (
                      <Button
                        type="button"
                        className="h-9 rounded-lg px-3.5"
                        disabled={actionBusyId === `ack:${selectedItem.id}`}
                        onClick={() => void acknowledge(selectedItem)}
                      >
                        {actionBusyId === `ack:${selectedItem.id}` ? (
                          <LoaderCircle className="size-4 animate-spin" />
                        ) : null}
                        {text.actionAcknowledge}
                      </Button>
                    ) : null}
                    {selectedItem.can_review ? (
                      <Button
                        type="button"
                        variant="outline"
                        className="h-9 rounded-lg px-3.5"
                        onClick={() => openReview(selectedItem)}
                      >
                        {text.actionOpenReview}
                      </Button>
                    ) : null}
                  </div>
                </DetailSection>
              </div>
            )}
          </AdminSheetScaffold>
        </SheetContent>
      </Sheet>

      <Sheet requireChanges={Boolean(editing)} open={formOpen} onOpenChange={setFormOpen}>
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[min(92vw,42rem)] data-[side=right]:md:max-w-[min(88vw,48rem)] data-[side=right]:lg:max-w-3xl"
        >
          <form className="flex h-full min-h-0 flex-col" onSubmit={(event) => void submitForm(event)}>
            <AdminSheetScaffold
              icon={NotebookPen}
              title={editing ? text.formEditTitle : text.formCreateTitle}
              description={formDescription(user?.role, t)}
              footer={
                <SheetFormFooter
                  cancelLabel={text.formCancel}
                  submitLabel={editing ? text.formSave : text.formCreate}
                  submittingLabel={editing ? text.formSave : text.formCreate}
                  submitting={saving}
                  onCancel={() => setFormOpen(false)}
                />
              }
            >
              {formError ? <ShellBanner tone="error">{formError}</ShellBanner> : null}
              <div className="space-y-4 rounded-xl">
                <DetailSection icon={FileText} title={text.detailOverview}>
                  <div className="grid gap-4 sm:grid-cols-2">
                    <Field label={text.formTitle} htmlFor="sop-form-title">
                      <Input
                        id="sop-form-title"
                        value={form.title}
                        onChange={(event) =>
                          setForm((current) => ({ ...current, title: event.target.value }))
                        }
                        className={shellInputClassName}
                        required
                      />
                    </Field>
                    <Field label={text.formCategory} htmlFor="sop-form-category">
                      <NativeComboboxSelect
                        id="sop-form-category"
                        aria-label={text.formCategory}
                        value={form.category}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            category: event.target.value as SopFormState["category"],
                          }))
                        }
                        className={selectClassName}
                      >
                        <option value="sop">{categoryLabel("sop")}</option>
                        <option value="handbook">{categoryLabel("handbook")}</option>
                        <option value="training">{categoryLabel("training")}</option>
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={text.formSummary} htmlFor="sop-form-summary" className="sm:col-span-2">
                      <Input
                        id="sop-form-summary"
                        value={form.summary}
                        onChange={(event) =>
                          setForm((current) => ({ ...current, summary: event.target.value }))
                        }
                        className={shellInputClassName}
                      />
                    </Field>
                  </div>
                </DetailSection>

                <DetailSection icon={BookOpen} title={text.detailBody}>
                  <Field label={text.formBody} htmlFor="sop-form-body">
                    <textarea
                      id="sop-form-body"
                      value={form.bodyMarkdown}
                      onChange={(event) =>
                        setForm((current) => ({ ...current, bodyMarkdown: event.target.value }))
                      }
                      className={cn(textareaClassName, "min-h-[260px]")}
                      required
                    />
                  </Field>
                </DetailSection>

                <DetailSection
                  icon={Target}
                  title={text.detailTargeting}
                  accessory={
                    <Badge variant="outline" className="rounded-full">
                      {text.formDirectUsers}: {form.targetUserIds.length}
                    </Badge>
                  }
                >
                  {/* Columns that shrink with the dialog: a 40-character name without spaces widened
                      both lists past a phone screen (QA 2026-12-08, T8-25). */}
                  <div className="grid grid-cols-1 gap-5 lg:grid-cols-2">
                    <Field label={text.formTargetRoles} groupId="sop-form-target-roles" className="min-w-0">
                      <div
                        className={cn(
                          "max-h-72 space-y-2 overflow-y-auto rounded-xl p-3",
                          tokens.surface.mutedCard,
                        )}
                      >
                        {allowedTargetRoles.length > 0 ? (
                          allowedTargetRoles.map((role) => (
                            <label
                              key={role}
                              className="flex items-center gap-3 rounded-lg border border-border bg-card px-3 py-2 text-sm text-foreground"
                            >
                              <input
                                type="checkbox"
                                aria-label={roleLabel(role)}
                                className={checkboxClass}
                                checked={form.targetRoles.includes(role)}
                                onChange={(event) =>
                                  setForm((current) => ({
                                    ...current,
                                    targetRoles: event.target.checked
                                      ? [...current.targetRoles, role]
                                      : current.targetRoles.filter((value) => value !== role),
                                  }))
                                }
                              />
                              <span>{roleLabel(role)}</span>
                            </label>
                          ))
                        ) : (
                          <span className="text-sm text-muted-foreground">{text.statusNotSet}</span>
                        )}
                      </div>
                    </Field>

                    <Field label={text.formDirectUsers} groupId="sop-form-direct-users" className="min-w-0">
                      {eligibleUsers.length > 8 ? (
                        <Input
                          type="search"
                          className="mb-2 h-10 rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
                          value={directUserQuery}
                          placeholder={t.common_search}
                          aria-label={`${text.formDirectUsers}: ${t.common_search}`}
                          onChange={(event) => setDirectUserQuery(event.target.value)}
                        />
                      ) : null}
                      <div
                        className={cn(
                          "max-h-72 space-y-2 overflow-y-auto rounded-xl p-3",
                          tokens.surface.mutedCard,
                        )}
                      >
                        {directUserRows.map((item) => (
                          <label
                            key={item.id}
                            className="flex items-center gap-3 rounded-lg border border-border bg-card px-3 py-2 text-sm text-foreground"
                          >
                            <input
                              type="checkbox"
                              aria-label={`${item.name} · ${roleLabel(item.role)}`}
                              className={checkboxClass}
                              checked={form.targetUserIds.includes(item.id)}
                              onChange={(event) =>
                                setForm((current) => ({
                                  ...current,
                                  targetUserIds: event.target.checked
                                    ? [...current.targetUserIds, item.id]
                                    : current.targetUserIds.filter((value) => value !== item.id),
                                }))
                              }
                            />
                            <div className="min-w-0 [overflow-wrap:anywhere]">
                              <p className="font-medium text-foreground">{item.name}</p>
                              <p className="text-xs text-muted-foreground">{roleLabel(item.role)}</p>
                            </div>
                          </label>
                        ))}
                      </div>
                    </Field>
                  </div>

                  <label
                    className={cn(
                      "mt-4 flex items-center gap-3 rounded-xl px-3 py-3 text-sm text-foreground",
                      tokens.surface.mutedCard,
                    )}
                  >
                    <input
                      type="checkbox"
                      aria-label={text.formRequiresAck}
                      className={checkboxClass}
                      checked={form.requiresAck}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          requiresAck: event.target.checked,
                        }))
                      }
                    />
                    <span>{text.formRequiresAck}</span>
                  </label>
                </DetailSection>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet open={reviewOpen} onOpenChange={setReviewOpen}>
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[min(92vw,40rem)] data-[side=right]:md:max-w-[min(85vw,44rem)] data-[side=right]:lg:max-w-2xl"
        >
          <form className="flex h-full min-h-0 flex-col" onSubmit={(event) => void submitReview(event)}>
            <AdminSheetScaffold
              icon={ClipboardCheck}
              title={text.reviewTitle}
              description={text.reviewDescription}
              footer={
                <SheetFormFooter
                  cancelLabel={text.formCancel}
                  submitLabel={text.reviewSave}
                  submittingLabel={text.reviewSave}
                  submitting={reviewBusy}
                  onCancel={() => setReviewOpen(false)}
                />
              }
            >
              {reviewError ? <ShellBanner tone="error">{reviewError}</ShellBanner> : null}
              {reviewItem ? (
                <AdminTableCard icon={FileText} title={text.detailOverview}>
                  <div className="grid gap-2.5 p-3.5">
                    <DetailField label={text.columns.title} value={reviewItem.title} />
                    <DetailField label={text.columns.author} value={reviewItem.created_by_name || roleLabel(reviewItem.created_by_role)} />
                    <DetailField
                      label={text.columns.updated}
                      value={formatDate(reviewItem.updated_at, t)}
                    />
                  </div>
                </AdminTableCard>
              ) : null}
              {/* The reviewer reads what is approved (QA 2026-11-12 B-13). */}
              {reviewItem ? (
                <AdminTableCard icon={BookOpen} title={text.detailBody}>
                  <div className="space-y-3 p-3.5">
                    {reviewItem.summary ? (
                      <p className="rounded-xl border border-border/50 bg-muted/20 p-3 text-sm leading-6 text-muted-foreground">
                        {reviewItem.summary}
                      </p>
                    ) : null}
                    <pre data-testid="sop-review-body" className="max-h-[360px] overflow-auto whitespace-pre-wrap break-words rounded-xl border border-border/50 bg-background/60 p-3 text-sm leading-6 text-foreground">
                      {reviewItem.body_markdown}
                    </pre>
                  </div>
                </AdminTableCard>
              ) : null}
              <Field label={text.reviewDecision} htmlFor="sop-review-decision">
                <NativeComboboxSelect
                  id="sop-review-decision"
                  aria-label={text.reviewDecision}
                  value={reviewDecision}
                  onChange={(event) => setReviewDecision(event.target.value)}
                  className={selectClassName}
                >
                  <option value="approve">{text.reviewApprove}</option>
                  <option value="reject">{text.reviewReject}</option>
                </NativeComboboxSelect>
              </Field>
              <Field label={text.reviewNote} htmlFor="sop-review-note">
                <textarea
                  id="sop-review-note"
                  value={reviewNote}
                  onChange={(event) => setReviewNote(event.target.value)}
                  className={cn(textareaClassName, "min-h-[160px]")}
                />
              </Field>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>
    </>
  );
}

export function SopsPage(...args: Parameters<typeof useSopsPageContent>) {
  const { user } = useAuth();
  const content = useSopsPageContent(...args);
  return <ReadOnlyScope active={!hasCapability(user, "sops.create")}>{content}</ReadOnlyScope>;
}
