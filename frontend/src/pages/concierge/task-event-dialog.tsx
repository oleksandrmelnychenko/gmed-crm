import { useEffect, useMemo, useRef, useState } from "react";
import { ClipboardPenLine, UserRoundCheck, UsersRound, CalendarClock, MessagesSquare, CalendarPlus, LoaderCircle, MessageSquareText } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import { useOptionalAuthUser } from "@/lib/auth";
import { isValidEmailAddress } from "@/lib/contact-validation";
import {
  appWallClock,
  appWallClockToInstant,
  berlinLocalInputToIso,
  formatAppDateTime,
  isoToBerlinLocalInput,
  appDateKey,
  parseBerlinLocalInput,
} from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { moneyInputMessage, moneyInputPayload, moneyInputProblem, moneyInputText } from "@/lib/money";
import { formatRoleLabel } from "@/lib/role-labels";
import { localizeTaskNote, localizeTaskTitle } from "@/lib/task-labels";

import {
  availableConciergeTaskStatuses,
  conciergeServiceDisplayTitle,
  conciergeTaskErrorMessage,
  isConciergeTaskStaleError,
  saveConciergeTaskWorkLog,
  type ConciergeAssignee,
  type ConciergeService,
  type ConciergeTask,
  type ConciergeTaskComment,
  type ConciergeTaskDetail,
} from "./model";
import {
  ConciergeDialogBody,
  ConciergeDialogFooter,
  ConciergeDialogHeader,
  ConciergeDialogSection,
  ConciergeField,
  conciergeDialogContentClassName,
} from "./dialog-layout";
import {
  ConciergeTaskAttachments,
  ConciergeTaskStagedAttachments,
  filesMissingFromTaskAttachments,
  listConciergeTaskAttachments,
  taskAttachmentFileKey,
  uploadConciergeTaskAttachment,
} from "./task-attachments";
import { useOwnReceipt } from "./own-receipt";
import { quickExpenseTaskTitle, receiptDateOf } from "./quick-expense-model";
import { OwnTaskFields, ownTaskCopy } from "./own-task-fields";
import { ConciergeSwitch, TaskWorkLogFields, taskWorkLogCopy, workLogProblemText } from "./task-work-log-fields";
import { canRecordTaskWorkLog, rebaseTaskWorkLogDraft, sameTaskWorkLog, taskWorkLogDraft, taskWorkLogInput, withWorkTime, workLogMoments } from "./task-work-log-model";
import { closeOpenSubtasks, needsOpenChecklistConfirmation, OpenChecklistCompletionDialog, ParentCloseChoiceDialog, skippedSubtasksNotice, subtaskCloseStatus, type OpenChecklistRequest, type ParentCloseRequest } from "./subtask-flow";

const copy = {
  de: {
    createTitle: "Aufgabe oder Termin anlegen",
    editTitle: "Aufgabe oder Termin bearbeiten",
    task: "Aufgabe",
    event: "Termin",
    title: "Titel",
    titlePlaceholder: "z. B. Fahrer bestätigen",
    note: "Interner Kommentar",
    notePlaceholder: "Absprachen, Checkliste oder Übergabedetail",
    linkedService: "Zugewiesener Service",
    assignee: "Zuständig",
    chooseAssignee: "Zuständige Person auswählen",
    searchAssignee: "Zuständige Person suchen",
    noService: "Ohne Servicebezug",
    dueAt: "Fällig am",
    purchaseLimit: "Einkaufslimit",
    startsAt: "Beginn",
    endsAt: "Ende",
    location: "Ort oder Adresse",
    locationPlaceholder: "Treffpunkt oder Partneradresse",
    priority: "Priorität",
    reminderAt: "Erinnerung",
    noReminder: "Keine Erinnerung",
    low: "Niedrig",
    normal: "Normal",
    high: "Hoch",
    urgent: "Dringend",
    status: "Status",
    open: "Offen",
    in_progress: "In Arbeit",
    on_hold: "Pausiert",
    review: "Zur Prüfung",
    completed: "Erledigt",
    cancelled: "Storniert",
    cancel: "Abbrechen",
    create: "Anlegen",
    save: "Speichern",
    saving: "Wird gespeichert",
    detailsSection: "Details",
    planningSection: "Planung und Status",
    assignmentSection: "Zuordnung",
    audience: "Kategorie",
    internal: "Intern",
    external: "Extern",
    patient: "Patient / Kunde",
    noPatient: "Ohne Patientenzuordnung",
    searchPatient: "Patient suchen",
    provider: "Provider",
    noProvider: "Ohne Providerzuordnung",
    searchProvider: "Provider suchen",
    project: "Projekt",
    noProject: "Ohne Projektbezug",
    searchProject: "Projekt suchen",
    internalOwner: "Verantwortlich in GMED",
    externalType: "Externer Ausführender",
    searchExternalType: "Art des Ausführenden suchen",
    externalName: "Name / Unternehmen",
    externalNamePlaceholder: "z. B. Fahrer Müller oder Hotel Adlon",
    externalPhone: "Telefon",
    externalEmail: "E-Mail",
    driver: "Fahrer",
    hotel: "Hotel",
    clinic: "Klinik",
    partner: "Partner",
    other: "Andere",
    attachmentUploadFailed: "Die Aufgabe wurde angelegt, aber nicht alle Dateien konnten hochgeladen werden. Bitte erneut versuchen.",
    closeChildrenFailed: "Die offenen Unteraufgaben konnten nicht geschlossen werden. Die Aufgabe wurde nicht gespeichert.",
    comments: "Kommentare",
    commentPlaceholder: "Kommentar oder Arbeitsergebnis hinzufügen",
    addComment: "Kommentar hinzufügen",
    noComments: "Noch keine Kommentare",
    commentsLoading: "Kommentare werden geladen",
    commentsLoadFailed: "Kommentare konnten nicht geladen werden.",
    commentAddFailed: "Der Kommentar konnte nicht hinzugefügt werden.",
  },
  ru: {
    createTitle: "Создать задачу или событие",
    editTitle: "Изменить задачу или событие",
    task: "Задача",
    event: "Событие",
    title: "Название",
    titlePlaceholder: "Например, подтвердить водителя",
    note: "Внутренний комментарий",
    notePlaceholder: "Договорённости, чек-лист или детали передачи",
    linkedService: "Назначенная услуга",
    assignee: "Исполнитель",
    chooseAssignee: "Выберите исполнителя",
    searchAssignee: "Найти исполнителя",
    noService: "Без привязки к услуге",
    dueAt: "Срок",
    purchaseLimit: "Лимит на покупку",
    startsAt: "Начало",
    endsAt: "Окончание",
    location: "Место или адрес",
    locationPlaceholder: "Точка встречи или адрес партнёра",
    priority: "Приоритет",
    reminderAt: "Напоминание",
    noReminder: "Без напоминания",
    low: "Низкий",
    normal: "Обычный",
    high: "Высокий",
    urgent: "Срочный",
    status: "Статус",
    open: "Открыто",
    in_progress: "В работе",
    on_hold: "На паузе",
    review: "На проверке",
    completed: "Выполнено",
    cancelled: "Отменено",
    cancel: "Отмена",
    create: "Создать",
    save: "Сохранить",
    saving: "Сохранение",
    detailsSection: "Основные данные",
    planningSection: "Планирование и статус",
    assignmentSection: "Назначение",
    audience: "Категория",
    internal: "Внутренняя",
    external: "Внешняя",
    patient: "Пациент / клиент",
    noPatient: "Без привязки к пациенту",
    searchPatient: "Найти пациента",
    provider: "Провайдер",
    noProvider: "Без привязки к провайдеру",
    searchProvider: "Найти провайдера",
    project: "Проект",
    noProject: "Без привязки к проекту",
    searchProject: "Найти проект",
    internalOwner: "Ответственный в GMED",
    externalType: "Внешний исполнитель",
    searchExternalType: "Найти тип исполнителя",
    externalName: "Имя / компания",
    externalNamePlaceholder: "Например, водитель Мюллер или Hotel Adlon",
    externalPhone: "Телефон",
    externalEmail: "Электронная почта",
    driver: "Водитель",
    hotel: "Отель",
    clinic: "Клиника",
    partner: "Партнёр",
    other: "Другое",
    attachmentUploadFailed: "Задача создана, но не все файлы удалось загрузить. Повторите попытку.",
    closeChildrenFailed: "Не удалось закрыть открытые подзадачи. Задача не сохранена.",
    comments: "Комментарии",
    commentPlaceholder: "Добавить комментарий или результат работы",
    addComment: "Добавить комментарий",
    noComments: "Комментариев пока нет",
    commentsLoading: "Загрузка комментариев",
    commentsLoadFailed: "Не удалось загрузить комментарии.",
    commentAddFailed: "Не удалось добавить комментарий.",
  },
} as const;

export function assigneeRoleLabel(role: string, lang: Lang) {
  return formatRoleLabel(role, lang);
}

export function isConciergeServiceSelectableForTask(
  service: ConciergeService,
  assigneeId: string | null,
  existingServiceId: string | null = null,
) {
  if (service.task_eligible === false) return false;
  if (service.linked_task_id && service.id !== existingServiceId) return false;
  return service.id === existingServiceId
    || !assigneeId
    || !service.assigned_concierge_id
    || service.assigned_concierge_id === assigneeId;
}

const selectClass =
  "flex h-9 w-full rounded-md border border-input bg-field px-3 py-1 text-base lg:text-sm pointer-coarse:text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30";
const textAreaClass =
  "flex min-h-24 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base text-foreground outline-none placeholder:text-[var(--control-placeholder,var(--muted-foreground))] focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30";

/** The roles the server shows the limit to; the others must not send it back. */
const PURCHASE_LIMIT_ROLES: ReadonlySet<string> = new Set([
  "ceo", "ceo_assistant", "patient_manager", "billing", "concierge",
]);

export type SaveConciergeOperationalItemInput = {
  kind: "task" | "event";
  title: string;
  note: string | null;
  concierge_service_id: string | null;
  due_at: string | null;
  starts_at: string | null;
  ends_at: string | null;
  location: string | null;
  priority: string;
  status: string;
  assigned_to: string | null;
  reminder_at: string | null;
  task_audience: "internal" | "external";
  patient_id: string | null;
  provider_id: string | null;
  project_id: string | null;
  external_assignee_type: string | null;
  external_assignee_name: string | null;
  external_assignee_phone: string | null;
  external_assignee_email: string | null;
  /** Absent: the limit stays as it is. */
  purchase_limit?: string | null;
};

export type ConciergeTaskPatientOption = {
  id: string;
  name: string;
};

export type ConciergeTaskProviderOption = {
  id: string;
  name: string;
  phone?: string | null;
  email?: string | null;
};

export type ConciergeTaskProjectOption = {
  id: string;
  name: string;
};

function localDateTimeValue(value: Date | string | null) {
  return isoToBerlinLocalInput(value);
}

function toIso(value: string) {
  return berlinLocalInputToIso(value);
}

function commentDateTime(value: string) {
  return formatAppDateTime(value) || "—";
}

export function selectTaskAssigneeId(
  itemAssignedTo: string | null | undefined,
  currentUserId: string | null,
  assignees: ConciergeAssignee[],
  { serviceLinked = false }: { serviceLinked?: boolean } = {},
) {
  const itemAssignee = assignees.find((assignee) => assignee.id === itemAssignedTo);
  if (itemAssignee) return itemAssignee.id;
  const currentUserAssignee = assignees.find((assignee) => assignee.id === currentUserId);
  if (serviceLinked) return currentUserAssignee?.role === "concierge" ? currentUserAssignee.id : "";
  return currentUserAssignee?.id ?? "";
}

function parseTaskDate(value: string | null | undefined): Date | null {
  if (!value) return null;
  const date = new Date(value);
  return Number.isFinite(date.getTime()) ? date : null;
}

export function initialTaskWindow(
  initialDate: Date | null | undefined,
  parentTask: Pick<ConciergeTask, "kind" | "starts_at" | "due_at" | "ends_at"> | null | undefined,
  now = Date.now(),
  /** The date carries the hour too (a click on a calendar slot). */
  keepTime = false,
  /** The end of the chosen slot; without one the task takes an hour. */
  slotEnd: Date | null = null,
): { start: Date; end: Date } {
  const hour = 60 * 60_000;
  if (initialDate && keepTime) {
    return {
      start: initialDate,
      end: slotEnd && slotEnd.getTime() > initialDate.getTime() ? slotEnd : new Date(initialDate.getTime() + hour),
    };
  }
  if (!initialDate && parentTask) {
    const parentStart = parseTaskDate(parentTask.starts_at);
    const parentEnd = parseTaskDate(
      parentTask.kind === "event" ? parentTask.ends_at : parentTask.due_at ?? parentTask.ends_at,
    );
    const start = parentStart
      ?? new Date(parentEnd ? Math.min(parentEnd.getTime() - hour, now + hour) : now + hour);
    const end = parentEnd && parentEnd.getTime() > start.getTime()
      ? parentEnd
      : new Date(start.getTime() + hour);
    return { start, end };
  }
  let start = new Date(now + hour);
  if (initialDate) {
    const { year, month, day } = appWallClock(initialDate);
    start = appWallClockToInstant(year, month, day, 9);
  }
  return { start, end: new Date(start.getTime() + hour) };
}

export function ConciergeTaskEventDialog({
  item,
  services,
  assignees,
  currentUserId,
  canAssign,
  canModifyAttachments = false,
  showServiceLink = true,
  patients = [],
  providers = [],
  projects = [],
  initialTitle = "",
  initialServiceId = null,
  initialAssigneeId = null,
  initialPatientId = null,
  initialProviderId = null,
  initialProjectId = null,
  initialDate = null,
  initialDateHasTime = false,
  initialEndDate = null,
  initialKind = "task",
  parentTask = null,
  lang,
  open,
  submitting,
  error,
  onOpenChange,
  onSave,
}: {
  item: ConciergeTask | null;
  initialKind?: "task" | "event";
  parentTask?: ConciergeTask | null;
  services: ConciergeService[];
  assignees: ConciergeAssignee[];
  currentUserId: string | null;
  canAssign: boolean;
  canModifyAttachments?: boolean;
  showServiceLink?: boolean;
  patients?: ConciergeTaskPatientOption[];
  providers?: ConciergeTaskProviderOption[];
  projects?: ConciergeTaskProjectOption[];
  initialTitle?: string;
  initialServiceId?: string | null;
  initialAssigneeId?: string | null;
  initialPatientId?: string | null;
  initialProviderId?: string | null;
  initialProjectId?: string | null;
  initialDate?: Date | null;
  initialDateHasTime?: boolean;
  initialEndDate?: Date | null;
  lang: Lang;
  open: boolean;
  submitting: boolean;
  error: string;
  onOpenChange: (open: boolean) => void;
  onSave: (input: SaveConciergeOperationalItemInput) => Promise<ConciergeTask>;
}) {
  const labels = copy[lang];
  const workLogLabels = taskWorkLogCopy[lang];
  const authUser = useOptionalAuthUser();
  const isConcierge = authUser?.role === "concierge";
  const showPurchaseLimit = PURCHASE_LIMIT_ROLES.has(authUser?.role ?? "");
  const [purchaseLimit, setPurchaseLimit] = useState("");
  const [workLog, setWorkLog] = useState(() => taskWorkLogDraft(null));
  const [workLogError, setWorkLogError] = useState("");
  // The concierge writes his own task down in a short form, as a plan or as a report.
  const ownTask = isConcierge && !item;
  const ownLabels = ownTaskCopy[lang];
  const [alreadyDone, setAlreadyDone] = useState(false);
  const workLogSavedRef = useRef(false);
  const workLogBaseRef = useRef<ConciergeTask | null>(null);
  const attachmentsAttemptedRef = useRef(false);
  const [kind, setKind] = useState<"task" | "event">("task");
  const [title, setTitle] = useState("");
  const [note, setNote] = useState("");
  const [serviceId, setServiceId] = useState("");
  const [dueAt, setDueAt] = useState("");
  const [startsAt, setStartsAt] = useState("");
  const [endsAt, setEndsAt] = useState("");
  const [location, setLocation] = useState("");
  const [priority, setPriority] = useState("normal");
  const [status, setStatus] = useState("open");
  const [assigneeId, setAssigneeId] = useState("");
  // The assignee chosen in the form counts: a colleague writes his own record.
  const workLogTask = canAssign && assigneeId
    ? {
        assigned_to: assigneeId,
        assigned_by: item?.assigned_by ?? authUser?.id ?? "",
        assigned_to_role: assignees.find((assignee) => assignee.id === assigneeId)?.role
          ?? (assigneeId === item?.assigned_to ? item.assigned_to_role : null),
      }
    : item;
  const canRecordWorkLog = isConcierge && canRecordTaskWorkLog(workLogTask, authUser?.id);
  // What he wrote as done is also the line the office reads on the patient's basket.
  const boughtItems = ownTask && alreadyDone && workLog.serviceType === "purchase" ? workLog.details.purchased_items.trim() : null;
  const titleToSave = boughtItems === null ? title : boughtItems && quickExpenseTaskTitle("purchase", lang, boughtItems, "");
  const workLogToSave = ownTask && alreadyDone ? { ...workLog, workSummary: (boughtItems ?? title).slice(0, 300) } : workLog;
  const ownDone = ownTask && alreadyDone ? workLogMoments(workLog) : null;
  const [reminderAt, setReminderAt] = useState("");
  const [audience, setAudience] = useState<"internal" | "external">("internal");
  const [patientId, setPatientId] = useState("");
  const [providerId, setProviderId] = useState("");
  const [projectId, setProjectId] = useState("");
  const [externalType, setExternalType] = useState("driver");
  const [externalName, setExternalName] = useState("");
  const [externalPhone, setExternalPhone] = useState("");
  const [externalEmail, setExternalEmail] = useState("");
  const [externalEmailInvalid, setExternalEmailInvalid] = useState(false);
  const [pendingFiles, setPendingFiles] = useState<File[]>([]);
  const [pendingAttachmentError, setPendingAttachmentError] = useState("");
  const [scheduleError, setScheduleError] = useState("");
  const [uploadingPending, setUploadingPending] = useState(false);
  const [comments, setComments] = useState<ConciergeTaskComment[]>([]);
  const currentUserRole = assignees.find((assignee) => assignee.id === currentUserId)?.role ?? null;
  const editableStatuses = item
    ? availableConciergeTaskStatuses(item, currentUserId, currentUserRole)
    : (["open"] as const);
  const [comment, setComment] = useState("");
  const [commentsLoading, setCommentsLoading] = useState(false);
  const [commentBusy, setCommentBusy] = useState(false);
  const [commentError, setCommentError] = useState("");
  const createdTaskRef = useRef<ConciergeTask | null>(null);
  const [parentCloseRequest, setParentCloseRequest] = useState<ParentCloseRequest | null>(null);
  const [openChecklistRequest, setOpenChecklistRequest] = useState<OpenChecklistRequest | null>(null);
  const commentRequestRef = useRef<{ body: string; requestId: string } | null>(null);

  const sortedServices = useMemo(
    () => services
      .filter((service) => isConciergeServiceSelectableForTask(
        service,
        assigneeId || null,
        item?.concierge_service_id ?? null,
      ))
      .sort((left, right) => conciergeServiceDisplayTitle(left, lang).localeCompare(conciergeServiceDisplayTitle(right, lang))),
    [assigneeId, item?.concierge_service_id, lang, services],
  );

  useEffect(() => {
    if (!open || !serviceId) return;
    const selectedService = services.find((service) => service.id === serviceId);
    if (!selectedService) {
      if (item?.concierge_service_id && serviceId === item.concierge_service_id) {
        return;
      }
      setServiceId("");
      return;
    }
    if (
      !isConciergeServiceSelectableForTask(
        selectedService,
        assigneeId || null,
        item?.concierge_service_id ?? null,
      )
    ) {
      setServiceId("");
    }
  }, [assigneeId, item?.concierge_service_id, open, serviceId, services]);

  const purchaseLimitProblem = moneyInputProblem(purchaseLimit);

  const initializedDraftRef = useRef<string | null>(null);
  useEffect(() => {
    if (!open) { initializedDraftRef.current = null; return; }
    const draftKey = item?.id ?? "new";
    if (initializedDraftRef.current === draftKey) return;
    initializedDraftRef.current = draftKey;
    const { start, end } = initialTaskWindow(initialDate, item ? null : parentTask, Date.now(), initialDateHasTime, initialEndDate);
    setScheduleError("");
    setKind(item?.kind ?? initialKind);
    setTitle(item?.title ?? initialTitle);
    setNote(item?.note ?? "");
    setServiceId(item?.concierge_service_id ?? initialServiceId ?? "");
    // He seldom knows when he will be done: only a slot drawn in the calendar sets an end.
    setDueAt(localDateTimeValue(item ? item.due_at : isConcierge && !initialEndDate ? null : end));
    setStartsAt(localDateTimeValue(item ? item.starts_at : start));
    setEndsAt(localDateTimeValue(item ? item.ends_at : end));
    setLocation(item?.location ?? "");
    setPriority(item?.priority ?? "normal");
    setStatus(item?.status ?? "open");
    setAssigneeId(selectTaskAssigneeId(item?.assigned_to ?? initialAssigneeId, currentUserId, assignees, {
      serviceLinked: Boolean(item?.concierge_service_id ?? initialServiceId),
    }));
    setReminderAt(localDateTimeValue(item?.reminder_at ?? null));
    setPurchaseLimit(moneyInputText(item?.purchase_limit));
    setAudience(item?.task_audience ?? "internal");
    setPatientId(item?.patient_id ?? initialPatientId ?? "");
    setProviderId(item?.provider_id ?? initialProviderId ?? "");
    setProjectId(item?.project_id ?? initialProjectId ?? "");
    setExternalType(item?.external_assignee_type ?? "driver");
    setExternalName(item?.external_assignee_name ?? "");
    setExternalPhone(item?.external_assignee_phone ?? "");
    setExternalEmail(item?.external_assignee_email ?? "");
    setWorkLog(taskWorkLogDraft(item));
    setAlreadyDone(false);
  }, [assignees, currentUserId, initialAssigneeId, initialDate, initialDateHasTime, initialEndDate, initialKind, initialPatientId, initialProjectId, initialProviderId, initialServiceId, initialTitle, isConcierge, item, open, parentTask]);

  useEffect(() => {
    if (!open || item || assigneeId || assignees.length === 0) return;
    const nextAssignee = selectTaskAssigneeId(initialAssigneeId, currentUserId, assignees, {
      serviceLinked: Boolean(serviceId || initialServiceId),
    });
    if (nextAssignee) setAssigneeId(nextAssignee);
  }, [assigneeId, assignees, currentUserId, initialAssigneeId, initialServiceId, item, open, serviceId]);

  useEffect(() => {
    if (!open) return;
    setPendingFiles([]);
    setPendingAttachmentError("");
    setUploadingPending(false);
    createdTaskRef.current = null;
    workLogSavedRef.current = false;
    workLogBaseRef.current = null;
    attachmentsAttemptedRef.current = false;
    setWorkLogError("");
  }, [item?.id, open]);

  useEffect(() => {
    if (!open) return;
    setComments([]);
    setComment("");
    setCommentError("");
    setCommentBusy(false);
    commentRequestRef.current = null;
    if (!item) {
      setCommentsLoading(false);
      return;
    }

    let cancelled = false;
    setCommentsLoading(true);
    void apiFetch<ConciergeTaskDetail>(`/concierge-operational-items/${item.id}`, { forceFresh: true })
      .then((detail) => {
        if (!cancelled) setComments(detail.comments);
      })
      .catch(() => {
        if (!cancelled) setCommentError(labels.commentsLoadFailed);
      })
      .finally(() => {
        if (!cancelled) setCommentsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [item, labels.commentsLoadFailed, open]);

  async function addComment() {
    if (!item || !comment.trim() || commentBusy) return;
    const body = comment.trim();
    const requestId = commentRequestRef.current?.body === body
      ? commentRequestRef.current.requestId
      : crypto.randomUUID();
    commentRequestRef.current = { body, requestId };
    setCommentBusy(true);
    setCommentError("");
    try {
      const row = await apiFetch<ConciergeTaskComment>(`/concierge-operational-items/${item.id}/comments`, {
        method: "POST",
        body: JSON.stringify({ request_id: requestId, body }),
      });
      setComments((current) => current.some((entry) => entry.id === row.id) ? current : [...current, row]);
      setComment("");
      commentRequestRef.current = null;
      clearApiCache("/concierge-operational-items");
    } catch {
      setCommentError(labels.commentAddFailed);
    } finally {
      setCommentBusy(false);
    }
  }

  const receipt = useOwnReceipt({
    active: open && ownTask && alreadyDone,
    patientId: patientId || null,
    workDay: workLog.workDate,
    lang,
    disabled: submitting || uploadingPending,
  });

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (uploadingPending) return;
    const endValue = kind === "task" ? dueAt : endsAt;
    const startInstant = parseBerlinLocalInput(startsAt);
    const endInstant = ownTask && alreadyDone ? null : parseBerlinLocalInput(endValue);
    if (startInstant && endInstant && endInstant <= startInstant) {
      setScheduleError(lang === "ru" ? "Окончание должно быть позже начала." : "Das Ende muss nach dem Beginn liegen.");
      return;
    }
    const emailInvalid = audience === "external" && Boolean(externalEmail.trim()) && !isValidEmailAddress(externalEmail);
    setExternalEmailInvalid(emailInvalid);
    if (emailInvalid) {
      setScheduleError(lang === "ru" ? "Электронная почта указана неверно. Пример: name@example.de." : "Die E-Mail-Adresse ist ungültig. Beispiel: name@example.de.");
      return;
    }
    if (canRecordWorkLog) {
      const record = taskWorkLogInput(workLogToSave);
      if (!record.ok) {
        setScheduleError(workLogProblemText(record.field, lang));
        return;
      }
    }
    const receiptProblem = ownTask && alreadyDone ? receipt.problem() : null;
    if (receiptProblem) {
      setScheduleError(receiptProblem);
      return;
    }
    setScheduleError("");
    if (item && !createdTaskRef.current && needsOpenChecklistConfirmation(item, status)) {
      setOpenChecklistRequest({ task: item, run: () => saveAfterChecks() });
      return;
    }
    await saveAfterChecks();
  }

  async function saveAfterChecks() {
    const closeStatus = subtaskCloseStatus(status);
    const openChildren = item && !createdTaskRef.current && closeStatus && item.status !== status
      ? item.child_open_count ?? 0
      : 0;
    if (openChildren > 0 && item && closeStatus) {
      setParentCloseRequest({ task: item, openCount: openChildren, archive: false, status: closeStatus, run: (closeChildren) => save(closeChildren) });
      return;
    }
    await save(false);
  }

  async function save(closeChildren: boolean) {
    setUploadingPending(true);
    setPendingAttachmentError("");
    try {
      let saved = createdTaskRef.current;
      const retryingAttachmentUpload = Boolean(saved) && attachmentsAttemptedRef.current;
      if (!saved && closeChildren && item) {
        try {
          const result = await closeOpenSubtasks(item.id, subtaskCloseStatus(status) ?? "completed");
          const skipped = skippedSubtasksNotice(result, lang);
          if (skipped) setScheduleError(skipped);
        } catch {
          setScheduleError(labels.closeChildrenFailed);
          return;
        }
      }
      if (!saved) {
        const selectedService = services.find((service) => service.id === serviceId);
        const preservedUnloadedServiceId =
          showServiceLink &&
          !selectedService &&
          item?.concierge_service_id &&
          serviceId === item.concierge_service_id
            ? item.concierge_service_id
            : null;
        const selectedServiceId = preservedUnloadedServiceId
          ?? (showServiceLink
            && selectedService
            && isConciergeServiceSelectableForTask(
              selectedService,
              assigneeId || null,
              item?.concierge_service_id ?? null,
            )
            ? selectedService.id
            : null);
        saved = await onSave({
          kind,
          title: item && localizeTaskTitle(title.trim(), lang) === localizeTaskTitle(item.title, lang)
            ? item.title : titleToSave.trim(),
          note: item && localizeTaskNote(note.trim(), lang) === localizeTaskNote(item.note, lang)
            ? item.note : note.trim() || null,
          concierge_service_id: showServiceLink
            ? selectedServiceId
            : item?.concierge_service_id ?? null,
          due_at: kind === "task" ? toIso(ownDone ? ownDone.end : dueAt) : null,
          starts_at: toIso(ownDone ? ownDone.start : startsAt),
          ends_at: kind === "event" ? toIso(endsAt) : null,
          location: location.trim() || null,
          priority,
          status,
          assigned_to: canAssign ? assigneeId || null : null,
          reminder_at: toIso(reminderAt),
          task_audience: audience,
          patient_id: patientId || null,
          provider_id: providerId || null,
          project_id: projectId || null,
          external_assignee_type: audience === "external" ? externalType : null,
          external_assignee_name: audience === "external" ? externalName.trim() || null : null,
          external_assignee_phone: audience === "external" ? externalPhone.trim() || null : null,
          external_assignee_email: audience === "external" ? externalEmail.trim() || null : null,
          ...(showPurchaseLimit && (item || purchaseLimit.trim()) ? { purchase_limit: moneyInputPayload(purchaseLimit) } : {}),
        });
        createdTaskRef.current = saved;
      }
      if (canRecordWorkLog && !workLogSavedRef.current && canRecordTaskWorkLog(saved, authUser?.id)) {
        const record = taskWorkLogInput(workLogToSave);
        const recordedDraft = taskWorkLogDraft(workLogBaseRef.current ?? item);
        const recorded = taskWorkLogInput(recordedDraft);
        if (record.ok && recorded.ok && !sameTaskWorkLog(record.input, recorded.input)) {
          setWorkLogError("");
          try {
            saved = await saveConciergeTaskWorkLog(saved, record.input);
            createdTaskRef.current = saved;
          } catch (workLogFailure) {
            const fresh = isConciergeTaskStaleError(workLogFailure)
              ? await apiFetch<ConciergeTaskDetail>(`/concierge-operational-items/${saved.id}`, { forceFresh: true }).catch(() => null)
              : null;
            if (fresh) {
              createdTaskRef.current = fresh.item;
              workLogBaseRef.current = fresh.item;
              setWorkLog(rebaseTaskWorkLogDraft(workLog, recordedDraft, taskWorkLogDraft(fresh.item)));
              setWorkLogError(workLogLabels.stale);
              return;
            }
            setWorkLogError(workLogFailure instanceof ApiRequestError && workLogFailure.body?.code
              ? conciergeTaskErrorMessage(workLogFailure, lang, workLogLabels.saveFailed)
              : workLogLabels.saveFailed);
            return;
          }
        }
        workLogSavedRef.current = true;
      }
      if (ownTask && alreadyDone) {
        try {
          if (await receipt.submit(saved)) {
            saved = (await apiFetch<ConciergeTaskDetail>(`/concierge-operational-items/${saved.id}`, { forceFresh: true })).item;
            createdTaskRef.current = saved;
          }
        } catch (receiptError) {
          setWorkLogError(receiptError instanceof ApiRequestError || !(receiptError instanceof Error) ? ownLabels.statusFailed : receiptError.message);
          return;
        }
        try {
          // A task is completed from work, never straight from «open».
          for (const next of saved.status === "open" ? ["in_progress", "completed"] : saved.status === "in_progress" ? ["completed"] : []) {
            saved = await apiFetch<ConciergeTask>(`/concierge-operational-items/${saved.id}/status`, {
              method: "POST",
              body: JSON.stringify({ expected_updated_at: saved.updated_at, status: next }),
            });
            createdTaskRef.current = saved;
          }
        } catch {
          setWorkLogError(ownLabels.statusFailed);
          return;
        } finally {
          clearApiCache("/concierge-operational-items");
        }
      }
      attachmentsAttemptedRef.current = true;
      let filesToUpload = pendingFiles;
      if (retryingAttachmentUpload) {
        const existing = await listConciergeTaskAttachments(saved.id);
        filesToUpload = filesMissingFromTaskAttachments(pendingFiles, existing);
        setPendingFiles(filesToUpload);
      }
      for (const file of filesToUpload) {
        await uploadConciergeTaskAttachment(saved.id, file);
        const uploadedKey = taskAttachmentFileKey(file);
        setPendingFiles((current) => current.filter((entry) => taskAttachmentFileKey(entry) !== uploadedKey));
      }
      onOpenChange(false);
    } catch {
      if (createdTaskRef.current) setPendingAttachmentError(labels.attachmentUploadFailed);
    } finally {
      setUploadingPending(false);
    }
  }

  const dialogBusy = submitting || uploadingPending;
  const pickDone = (done: boolean) => {
    setAlreadyDone(done);
    if (!done) return;
    // A slot drawn in the calendar is when he did it; otherwise today, without a clock.
    const slotStart = initialDate ? startsAt : "";
    const slotEnd = initialEndDate ? (kind === "task" ? dueAt : endsAt) : "";
    setWorkLog((current) => withWorkTime(
      { ...current, workDate: receiptDateOf(slotStart, appDateKey()), workTo: slotEnd.slice(11, 16) },
      { workFrom: initialDateHasTime ? slotStart.slice(11, 16) : "" },
    ));
  };

  const stagedFiles = (
    <div>
      <ConciergeTaskStagedAttachments
        files={pendingFiles}
        lang={lang}
        disabled={dialogBusy}
        externalError={pendingAttachmentError}
        onChange={(files) => {
          setPendingFiles(files);
          setPendingAttachmentError("");
        }}
      />
    </div>
  );

  return (
    <Dialog requireChanges={Boolean(item)} open={open} onOpenChange={onOpenChange}>
      <DialogContent className={conciergeDialogContentClassName}>
        <ConciergeDialogHeader icon={CalendarPlus} title={item ? labels.editTitle : ownTask ? ownLabels.title : labels.createTitle} />

        <form noValidate className="flex min-h-0 flex-col" onSubmit={(event) => void submit(event)}>
          <ConciergeDialogBody>
            {error ? <p role="alert" className="mb-4 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">{error}</p> : null}
            {scheduleError ? <p role="alert" className="mb-4 text-sm text-destructive">{scheduleError}</p> : null}
            {workLogError ? <p role="alert" className="mb-4 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-sm text-destructive">{workLogError}</p> : null}
            <div className="space-y-3">
              {ownTask ? (
                <OwnTaskFields
                  done={alreadyDone}
                  value={{ title, patientId, startsAt, until: kind === "task" ? dueAt : endsAt, location, note }}
                  workLog={workLog}
                  patients={patients}
                  lang={lang}
                  onDoneChange={pickDone}
                  onChange={(patch) => {
                    if (patch.title !== undefined) setTitle(patch.title);
                    if (patch.patientId !== undefined) setPatientId(patch.patientId);
                    if (patch.startsAt !== undefined) setStartsAt(patch.startsAt);
                    if (patch.until !== undefined) (kind === "task" ? setDueAt : setEndsAt)(patch.until);
                    if (patch.location !== undefined) setLocation(patch.location);
                    if (patch.note !== undefined) setNote(patch.note);
                  }}
                  onWorkLogChange={(next) => {
                    // What he already wrote as done is what he bought.
                    const named = alreadyDone && next.serviceType === "purchase" && workLog.serviceType !== "purchase" && !next.details.purchased_items.trim() && title.trim();
                    setWorkLog(named ? { ...next, details: { ...next.details, purchased_items: title.trim() } } : next);
                  }}
                  files={alreadyDone ? receipt.fields : stagedFiles}
                />
              ) : (
              <div className="grid items-start gap-3 lg:grid-cols-[minmax(18rem,0.9fr)_minmax(0,1.1fr)]">
                <div className="space-y-3">
                  <ConciergeDialogSection icon={ClipboardPenLine} title={labels.detailsSection}>
                    <div className="space-y-3">
                      <div className="grid grid-cols-2 gap-1 rounded-md bg-muted/30 p-0.5">
                        {(["task", "event"] as const).map((value) => (
                          <Button key={value} type="button" size="sm" className="h-8 rounded-md text-xs" variant="ghost" data-workspace-tab aria-pressed={kind === value} disabled={value === "event" && (item?.child_count ?? 0) > 0} onClick={() => setKind(value)}>
                            {labels[value]}
                          </Button>
                        ))}
                      </div>
                      <ConciergeField label={labels.title}>
                        <Input className="bg-field" value={localizeTaskTitle(title, lang)} maxLength={255} required placeholder={labels.titlePlaceholder} onChange={(event) => setTitle(event.target.value)} />
                      </ConciergeField>
                      {isConcierge ? (
                        <>
                          {canRecordWorkLog ? <TaskWorkLogFields draft={workLog} lang={lang} onChange={setWorkLog} /> : null}
                          <ConciergeField label={workLogLabels.internalComment}>
                            <textarea className={textAreaClass} value={localizeTaskNote(note, lang)} maxLength={4000} onChange={(event) => setNote(event.target.value)} />
                          </ConciergeField>
                        </>
                      ) : (
                        <ConciergeField label={labels.note}>
                          <textarea className={textAreaClass} value={localizeTaskNote(note, lang)} maxLength={4000} placeholder={labels.notePlaceholder} onChange={(event) => setNote(event.target.value)} />
                        </ConciergeField>
                      )}
                    </div>
                  </ConciergeDialogSection>

                  {showServiceLink || canAssign ? (
                    <ConciergeDialogSection icon={UserRoundCheck} title={labels.assignmentSection}>
                      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-1 xl:grid-cols-2">
                        {showServiceLink ? (
                          <ConciergeField label={labels.linkedService}>
                            <NativeComboboxSelect className={selectClass} value={serviceId} onChange={(event) => setServiceId(event.target.value)}>
                              <option value="">{labels.noService}</option>
                              {sortedServices.map((service) => <option key={service.id} value={service.id}>{conciergeServiceDisplayTitle(service, lang)}</option>)}
                            </NativeComboboxSelect>
                          </ConciergeField>
                        ) : null}
                        {canAssign ? (
                          <ConciergeField label={audience === "external" ? labels.internalOwner : labels.assignee}>
                            <NativeComboboxSelect className={selectClass} value={assigneeId} required searchPlaceholder={labels.searchAssignee} onChange={(event) => setAssigneeId(event.target.value)}>
                              <option value="" disabled>{labels.chooseAssignee}</option>
                              {assignees.map((assignee) => <option key={assignee.id} value={assignee.id}>{assignee.name} · {assigneeRoleLabel(assignee.role, lang)}</option>)}
                            </NativeComboboxSelect>
                          </ConciergeField>
                        ) : null}
                      </div>
                    </ConciergeDialogSection>
                  ) : null}
                </div>

                <div className="space-y-3">
                <ConciergeDialogSection icon={UsersRound} title={labels.audience}>
                  {isConcierge ? (
                    <ConciergeSwitch label={workLogLabels.externalContractor} checked={audience === "external"} testId="task-external-contractor" onChange={(checked) => setAudience(checked ? "external" : "internal")} />
                  ) : (
                    <div className="grid grid-cols-2 gap-1 rounded-md bg-muted/30 p-0.5">
                      {(["internal", "external"] as const).map((value) => (
                        <Button key={value} type="button" size="sm" className="h-8 rounded-md text-xs" variant="ghost" data-workspace-tab aria-pressed={audience === value} onClick={() => setAudience(value)}>
                          {labels[value]}
                        </Button>
                      ))}
                    </div>
                  )}
                  <div className="mt-3 grid gap-3 sm:grid-cols-2">
                    <ConciergeField label={labels.patient}>
                      <NativeComboboxSelect className={selectClass} value={patientId} searchPlaceholder={labels.searchPatient} onChange={(event) => setPatientId(event.target.value)}>
                        <option value="">{labels.noPatient}</option>
                        {patients.map((patient) => <option key={patient.id} value={patient.id}>{patient.name}</option>)}
                      </NativeComboboxSelect>
                    </ConciergeField>
                    <ConciergeField label={labels.provider}>
                      <NativeComboboxSelect className={selectClass} value={providerId} searchPlaceholder={labels.searchProvider} onChange={(event) => setProviderId(event.target.value)}>
                        <option value="">{labels.noProvider}</option>
                        {providers.map((provider) => <option key={provider.id} value={provider.id}>{provider.name}</option>)}
                      </NativeComboboxSelect>
                    </ConciergeField>
                    <ConciergeField label={labels.project} className="sm:col-span-2">
                      <NativeComboboxSelect className={selectClass} value={projectId} searchPlaceholder={labels.searchProject} onChange={(event) => setProjectId(event.target.value)}>
                        <option value="">{labels.noProject}</option>
                        {projects.map((project) => <option key={project.id} value={project.id}>{project.name}</option>)}
                      </NativeComboboxSelect>
                    </ConciergeField>
                    {audience === "external" ? (
                      <>
                        <ConciergeField label={labels.externalType}>
                          <NativeComboboxSelect className={selectClass} value={externalType} searchPlaceholder={labels.searchExternalType} onChange={(event) => setExternalType(event.target.value)}>
                            {(["driver", "hotel", "clinic", "partner", "other"] as const).map((value) => <option key={value} value={value}>{labels[value]}</option>)}
                          </NativeComboboxSelect>
                        </ConciergeField>
                        <ConciergeField label={labels.externalName}>
                          <Input value={externalName} required maxLength={255} placeholder={labels.externalNamePlaceholder} onChange={(event) => setExternalName(event.target.value)} />
                        </ConciergeField>
                        <ConciergeField label={labels.externalPhone}><Input value={externalPhone} maxLength={100} onChange={(event) => setExternalPhone(event.target.value)} /></ConciergeField>
                        <ConciergeField label={labels.externalEmail}><Input type="email" value={externalEmail} maxLength={255} aria-invalid={externalEmailInvalid || undefined} onChange={(event) => { setExternalEmail(event.target.value); setExternalEmailInvalid(false); }} /></ConciergeField>
                      </>
                    ) : null}
                  </div>
                </ConciergeDialogSection>
                <ConciergeDialogSection icon={CalendarClock} title={labels.planningSection}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    {parentTask ? (
                      <p className="min-w-0 rounded-md border border-[var(--brand)]/20 bg-[var(--brand)]/5 px-3 py-2.5 text-xs leading-relaxed text-muted-foreground sm:col-span-2">
                        {lang === "ru" ? "Основная задача" : "Übergeordnete Aufgabe"}: <span className="break-words font-medium text-foreground">{localizeTaskTitle(parentTask.title, lang)}</span>
                      </p>
                    ) : null}
                    <ConciergeField label={labels.startsAt}><Input aria-label={labels.startsAt} className="bg-field" type="datetime-local" value={startsAt} required={kind === "event"} onChange={(event) => setStartsAt(event.target.value)} /></ConciergeField>
                    <ConciergeField label={kind === "task" ? `${labels.endsAt} / ${labels.dueAt}` : labels.endsAt}>
                      <Input aria-label={labels.endsAt} className="bg-field" type="datetime-local" value={kind === "task" ? dueAt : endsAt} min={startsAt || undefined} onChange={(event) => kind === "task" ? setDueAt(event.target.value) : setEndsAt(event.target.value)} />
                    </ConciergeField>
                    <ConciergeField label={labels.location} className="sm:col-span-2">
                      <Input className="bg-field" value={location} maxLength={500} placeholder={labels.locationPlaceholder} onChange={(event) => setLocation(event.target.value)} />
                    </ConciergeField>
                    <ConciergeField label={labels.priority}>
                      <NativeComboboxSelect className={selectClass} value={priority} onChange={(event) => setPriority(event.target.value)}>{(["low", "normal", "high", "urgent"] as const).map((value) => <option key={value} value={value}>{labels[value]}</option>)}</NativeComboboxSelect>
                    </ConciergeField>
                    {item ? (
                      <ConciergeField label={labels.status}><NativeComboboxSelect className={selectClass} value={status} onChange={(event) => setStatus(event.target.value)}>{editableStatuses.map((value) => <option key={value} value={value}>{labels[value]}</option>)}</NativeComboboxSelect></ConciergeField>
                    ) : (
                      <div className="grid content-end gap-1.5 text-xs font-medium text-muted-foreground">{labels.status}<Badge variant="outline" className="h-9 w-full justify-center rounded-md bg-field text-foreground">{labels.open}</Badge></div>
                    )}
                    {showPurchaseLimit ? (
                      <ConciergeField label={`${labels.purchaseLimit}, ${item?.currency ?? "EUR"}`} className="sm:col-span-2">
                        <Input
                          className="money bg-field"
                          inputMode="decimal"
                          autoComplete="off"
                          placeholder="0,00"
                          value={purchaseLimit}
                          aria-invalid={purchaseLimitProblem ? true : undefined}
                          data-testid="task-purchase-limit"
                          onChange={(event) => setPurchaseLimit(event.target.value)}
                        />
                        {purchaseLimitProblem ? <span role="alert" className="text-xs text-destructive">{moneyInputMessage(purchaseLimitProblem, lang)}</span> : null}
                      </ConciergeField>
                    ) : null}
                    <ConciergeField label={labels.reminderAt} className="sm:col-span-2"><Input className="bg-field" type="datetime-local" value={reminderAt} aria-label={labels.reminderAt} placeholder={labels.noReminder} onChange={(event) => setReminderAt(event.target.value)} /></ConciergeField>
                  </div>
                </ConciergeDialogSection>
                </div>
              </div>
              )}

              {item ? (
                <div>
                  <ConciergeTaskAttachments taskId={item.id} lang={lang} canModify={canModifyAttachments} />
                </div>
              ) : ownTask ? null : stagedFiles}
              {item ? (
                <div>
                  <ConciergeDialogSection icon={MessagesSquare} title={labels.comments}>
                    {commentError ? <p role="alert" className="mb-3 rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 text-xs text-destructive">{commentError}</p> : null}
                    <div className="overflow-hidden bg-card">
                      {commentsLoading ? (
                        <div className="flex items-center justify-center px-3 py-3 text-xs text-muted-foreground"><LoaderCircle className="mr-2 size-4 animate-spin" />{labels.commentsLoading}</div>
                      ) : comments.length === 0 ? (
                        <p className="px-3 py-3 text-center text-xs text-muted-foreground">{labels.noComments}</p>
                      ) : (
                        <div className="divide-y divide-border/60">
                          {comments.map((entry) => (
                            <article key={entry.id} className="px-3 py-2.5">
                              <div className="flex items-center justify-between gap-3 text-[11px] text-muted-foreground">
                                <strong className="truncate text-foreground">{entry.created_by_name}</strong>
                                <time className="shrink-0">{commentDateTime(entry.created_at)}</time>
                              </div>
                              <p className="mt-1.5 whitespace-pre-wrap text-sm text-foreground">{entry.body}</p>
                            </article>
                          ))}
                        </div>
                      )}
                      <div className="space-y-2 border-t border-border/70 p-3">
                        <textarea
                          className="min-h-20 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base text-foreground outline-none placeholder:text-[var(--control-placeholder,var(--muted-foreground))] focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30"
                          value={comment}
                          maxLength={4000}
                          placeholder={labels.commentPlaceholder}
                          onChange={(event) => setComment(event.target.value)}
                        />
                        <Button type="button" size="sm" className="w-full" disabled={commentBusy || !comment.trim()} onClick={() => void addComment()}>
                          {commentBusy ? <LoaderCircle className="animate-spin" /> : <MessageSquareText />}{labels.addComment}
                        </Button>
                      </div>
                    </div>
                  </ConciergeDialogSection>
                </div>
              ) : null}
            </div>
          </ConciergeDialogBody>

          <ConciergeDialogFooter>
            <Button type="button" className="h-9 rounded-lg" variant="outline" disabled={dialogBusy} onClick={() => onOpenChange(false)}>{labels.cancel}</Button>
            <Button type="submit" className="h-9 rounded-lg px-4" disabled={dialogBusy || !titleToSave.trim() || (showPurchaseLimit && purchaseLimitProblem !== null) || (kind === "event" && !startsAt) || (canAssign && !assigneeId) || (audience === "external" && !externalName.trim())}>
              {dialogBusy ? <LoaderCircle className="animate-spin" /> : null}{dialogBusy ? labels.saving : item ? labels.save : ownTask && alreadyDone ? ownLabels.save : labels.create}
            </Button>
          </ConciergeDialogFooter>
        </form>
      </DialogContent>
      <ParentCloseChoiceDialog
        request={open ? parentCloseRequest : null}
        lang={lang}
        onDone={() => setParentCloseRequest(null)}
      />
      <OpenChecklistCompletionDialog
        request={open ? openChecklistRequest : null}
        lang={lang}
        onDone={() => setOpenChecklistRequest(null)}
      />
    </Dialog>
  );
}
