import { useEffect, useMemo, useRef, useState } from "react";
import { CalendarArrowUp, CheckCircle2, ClipboardCheck, Clock3, Eye, FileText, Inbox, Languages, LoaderCircle, Lock, Receipt, Upload } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { SectionHeading } from "@/components/ui/section-heading";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { Banner, StatusBadge } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import { formatMoneyAmount } from "@/lib/money";
import { appointmentSelectControlClassName } from "@/pages/appointments/appearance/surface-appearance";
import { updateAppointmentStatus } from "@/pages/appointments/data/appointment-mutations";
import { appointmentLastDay } from "@/pages/appointments/model/appointment-span";
import { isAppointmentCompletionTooEarly } from "@/pages/appointments/model/completion-rules";
import { useAppointmentErrorMessages } from "@/pages/appointments/model/error-message";
import { updateDocument, uploadDocument } from "@/pages/documents/data/document-api";

import {
  buildNextVisitById,
  hoursLabel,
  indexAfterVisitDocuments,
  indexAfterVisitInvoices,
  interpreterState,
  missingAfterVisit,
  visitsToCollect,
  type AfterVisitDocument,
  type InterpreterState,
  type VisitInvoice,
} from "../model/order-after-visits";
import { plannedDayLabel, plannedTimeLabel } from "../model/order-planned-appointments";
import {
  ORDER_APPOINTMENT_STATUS,
  localizePipelineAppointments,
  type OrderPipeline,
  type OrderPipelineAppointment,
} from "../model/order-pipeline";

export type VisitClinicInvoiceTarget = {
  id: string;
  providerId: string | null;
  providerName: string | null;
  date: string | null;
  completed: boolean;
};

type AfterVisitDocumentWithPortal = AfterVisitDocument & {
  visibility?: string | null;
  has_active_portal_release?: boolean | null;
};

type OrderAfterVisitsProps = {
  orderId: string;
  patientId: string;
  lang: string;
  reloadNonce: number;
  canEdit: boolean;
  orderRequiresInterpreter?: boolean;
  includeUpcoming?: boolean;
  canCompleteVisits?: boolean;
  appointmentsHref?: string;
  onUploadClinicInvoice?: (visit: VisitClinicInvoiceTarget) => void;
  onChanged?: () => void;
};

type Loaded = {
  orderId: string;
  appointments: OrderPipelineAppointment[];
  documents: AfterVisitDocumentWithPortal[];
  invoices: VisitInvoice[];
};

function documentName(document: AfterVisitDocument) {
  return document.auto_name?.trim() || document.original_filename || document.id;
}

export function buildVisitClinicInvoiceTarget(
  visit: Pick<OrderPipelineAppointment, "id" | "provider_id" | "provider_name" | "date" | "status">,
): VisitClinicInvoiceTarget {
  return {
    id: visit.id,
    providerId: visit.provider_id ?? null,
    providerName: visit.provider_name ?? null,
    date: visit.date ?? null,
    completed: visit.status === "completed",
  };
}

export function VisitClinicInvoiceUploadButton({
  visit,
  lang,
  disabled,
  onUploadClinicInvoice,
}: {
  visit: Pick<OrderPipelineAppointment, "id" | "provider_id" | "provider_name" | "date" | "status">;
  lang: string;
  disabled?: boolean;
  onUploadClinicInvoice: (visit: VisitClinicInvoiceTarget) => void;
}) {
  return (
    <Button
      type="button"
      variant="outline"
      size="sm"
      className="gap-1.5"
      data-testid="order-after-visit-upload-invoice"
      disabled={disabled}
      onClick={() => onUploadClinicInvoice(buildVisitClinicInvoiceTarget(visit))}
    >
      <Upload aria-hidden="true" className="size-3.5" />
      {lang === "de" ? "Rechnung hochladen" : "Загрузить счёт"}
    </Button>
  );
}

export function portalBadgeMeta(
  document: AfterVisitDocumentWithPortal,
  de: boolean,
): { icon: "eye" | "clock" | "lock"; label: string; title: string; className: string } | null {
  if (document.has_active_portal_release) {
    return {
      icon: "eye",
      label: de ? "Im Portal" : "В портале",
      title: de
        ? "Für den Patienten im Portal freigegeben"
        : "Опубликован для пациента в портале",
      className:
        "border-emerald-200 bg-emerald-50 text-emerald-700 dark:border-emerald-900 dark:bg-emerald-950/40 dark:text-emerald-300",
    };
  }
  if (document.visibility === "patient_visible") {
    if (document.status === "draft") {
      return {
        icon: "clock",
        label: de ? "Portal-Entwurf" : "Черновик портала",
        title: de
          ? "Für das Portal vorgesehen, aber noch Entwurf"
          : "Предназначен для портала, но ещё в статусе черновика",
        className:
          "border-amber-200 bg-amber-50 text-amber-800 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-300",
      };
    }
    return {
      icon: "eye",
      label: de ? "Im Portal" : "В портале",
      title: de
        ? "Für den Patienten im Portal sichtbar"
        : "Виден пациенту в портале",
      className:
        "border-sky-200 bg-sky-50 text-sky-700 dark:border-sky-900 dark:bg-sky-950/40 dark:text-sky-300",
    };
  }
  if (document.visibility === "internal") {
    return {
      icon: "lock",
      label: de ? "Nur intern" : "Только GMED",
      title: de
        ? "Internes Dokument — nicht im Patientenportal sichtbar"
        : "Внутренний документ — не виден пациенту в портале",
      className: "border-border bg-muted/50 text-muted-foreground",
    };
  }
  return null;
}

const FILE_EXT_RE = /\.[^.]+$/;
const WHITESPACE_RE = /\s+/g;
const EMPTY_AFTER_VISIT_DOCUMENTS: AfterVisitDocumentWithPortal[] = [];
const EMPTY_VISIT_INVOICES: VisitInvoice[] = [];

function fileBaseName(name: string) {
  return name.replace(FILE_EXT_RE, "");
}

export function OrderAfterVisits({
  orderId,
  patientId,
  lang,
  reloadNonce,
  canEdit,
  orderRequiresInterpreter = false,
  includeUpcoming = false,
  canCompleteVisits = false,
  appointmentsHref = "",
  onUploadClinicInvoice,
  onChanged,
}: OrderAfterVisitsProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const { appointmentActionErrorMessage } = useAppointmentErrorMessages();
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [localNonce, setLocalNonce] = useState(0);
  const loadKey = `${orderId}:${reloadNonce}:${localNonce}`;
  const [loadErrorState, setLoadErrorState] = useState<{ key: string; message: string } | null>(null);
  const [actionErrorState, setActionErrorState] = useState<{
    orderId: string;
    message: string;
  } | null>(null);
  const error =
    (actionErrorState?.orderId === orderId ? actionErrorState.message : null) ??
    (loadErrorState?.key === loadKey ? loadErrorState.message : null);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [scope, setScope] = useState<"all" | "collect">("all");
  const fileInput = useRef<HTMLInputElement | null>(null);
  const uploadTarget = useRef<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    Promise.all([
      apiFetch<OrderPipeline>(`/orders/${orderId}/pipeline`, { signal: controller.signal }),
      apiFetch<AfterVisitDocumentWithPortal[]>(`/documents?order_id=${orderId}`, {
        signal: controller.signal,
      }).catch(() => []),
      apiFetch<{ items: VisitInvoice[] }>(`/orders/${orderId}/visit-invoices`, {
        signal: controller.signal,
      })
        .then((result) => (Array.isArray(result?.items) ? result.items : []))
        .catch(() => []),
    ])
      .then(([pipeline, documents, invoices]) => {
        if (cancelled) return;
        if (controller.signal.aborted) return;
        setLoaded({
          orderId,
          appointments: localizePipelineAppointments(pipeline).appointments,
          documents: Array.isArray(documents) ? documents : [],
          invoices,
        });
      })
      .catch((reason: unknown) => {
        if (cancelled) return;
        if (controller.signal.aborted) return;
        setLoadErrorState({
          key: loadKey,
          message: reason instanceof Error ? reason.message : String(reason),
        });
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [loadKey, orderId]);

  const current = loaded?.orderId === orderId ? loaded : null;
  const collectVisits = useMemo(
    () => (current ? visitsToCollect(current.appointments, appDateKey()) : []),
    [current],
  );
  const allActiveVisits = useMemo(
    () =>
      current
        ? current.appointments
            .filter((appointment) => appointment.status !== "cancelled")
            .sort((a, b) =>
              `${a.date} ${a.time_start ?? ""}`.localeCompare(`${b.date} ${b.time_start ?? ""}`),
            )
        : [],
    [current],
  );
  const visits = includeUpcoming
    ? scope === "collect"
      ? collectVisits
      : allActiveVisits
    : collectVisits;
  const docIndex = useMemo(
    () => (current ? indexAfterVisitDocuments(current.documents) : null),
    [current],
  );
  const invoiceIndex = useMemo(
    () => (current ? indexAfterVisitInvoices(current.invoices) : null),
    [current],
  );
  const looseDocuments = docIndex?.unsorted ?? EMPTY_AFTER_VISIT_DOCUMENTS;
  const looseInvoices = invoiceIndex?.unsorted ?? EMPTY_VISIT_INVOICES;
  const nextVisitById = useMemo(
    () => (current ? buildNextVisitById(current.appointments) : new Map<string, OrderPipelineAppointment>()),
    [current],
  );

  if (!current) {
    return error ? <Banner tone="error">{error}</Banner> : null;
  }
  if (
    !includeUpcoming &&
    visits.length === 0 &&
    looseDocuments.length === 0 &&
    looseInvoices.length === 0
  ) {
    return null;
  }

  const run = (key: string, action: () => Promise<unknown>, fallbackError?: string) => {
    if (busyKey) return;
    setBusyKey(key);
    setActionErrorState(null);
    action()
      .then(() => {
        setLocalNonce((value) => value + 1);
        onChanged?.();
      })
      .catch((reason: unknown) =>
        setActionErrorState({
          orderId,
          message: fallbackError
            ? appointmentActionErrorMessage(reason, fallbackError)
            : reason instanceof Error
              ? reason.message
              : String(reason),
        }),
      )
      .finally(() => setBusyKey(null));
  };

  const completeVisit = (visitId: string) =>
    run(
      `complete:${visitId}`,
      () => updateAppointmentStatus(visitId, "completed"),
      tx("Не удалось завершить визит.", "Termin konnte nicht abgeschlossen werden."),
    );

  const startUpload = (appointmentId: string) => {
    uploadTarget.current = appointmentId;
    fileInput.current?.click();
  };
  const onFiles = (files: FileList | null) => {
    const appointmentId = uploadTarget.current;
    uploadTarget.current = null;
    if (!files || files.length === 0 || !appointmentId) return;
    const chosen = [...files];
    run(`upload:${appointmentId}`, () =>
      Promise.all(
        chosen.map((file) => {
          const form = new FormData();
          form.append("file", file);
          form.append("patient_id", patientId);
          form.append("order_id", orderId);
          form.append("appointment_id", appointmentId);
          form.append("auto_name", fileBaseName(file.name));
          form.append("category", "medical");
          form.append("is_medical", "true");
          return uploadDocument(form);
        }),
      ),
    );
  };
  const linkInvoice = (invoice: VisitInvoice, appointmentId: string) =>
    run(`invoice:${invoice.id}`, () =>
      apiFetch(`/orders/${orderId}/external-invoices/${invoice.id}/appointments`, {
        method: "POST",
        body: JSON.stringify({ appointment_ids: [...invoice.appointment_ids, appointmentId] }),
      }),
    );
  const linkDocument = (document: AfterVisitDocument, appointmentId: string) =>
    run(`document:${document.id}`, () => updateDocument(document.id, { appointment_id: appointmentId }));

  const visitLabel = (visit: OrderPipelineAppointment) =>
    `${plannedDayLabel(visit.date, lang)} ${plannedTimeLabel(visit)} ${visit.doctor_name ?? visit.provider_name ?? visit.title}`.replace(
      WHITESPACE_RE,
      " ",
    );
  const interpreterText = (state: InterpreterState) => {
    switch (state.kind) {
      case "approved":
        return { tone: "success" as const, text: `${hoursLabel(state.hours, lang)} · ${tx("утверждено", "freigegeben")}` };
      case "pending":
        return { tone: "warning" as const, text: `${hoursLabel(state.hours, lang)} · ${tx("на проверке", "in Prüfung")}` };
      case "rejected":
        return { tone: "warning" as const, text: `${hoursLabel(state.hours, lang)} · ${tx("отклонено", "abgelehnt")}` };
      case "waiting":
        return { tone: "warning" as const, text: tx("ждём отчёт", "Bericht ausstehend") };
      case "unassigned":
        return { tone: "warning" as const, text: tx("переводчик не назначен", "kein Dolmetscher gebucht") };
      default:
        return { tone: "neutral" as const, text: tx("не нужен", "nicht benötigt") };
    }
  };
  const invoiceText = (invoice: VisitInvoice) =>
    `${invoice.external_invoice_number} · ${formatMoneyAmount(invoice.amount_gross, invoice.currency)}${
      invoice.provider_name ? ` · ${invoice.provider_name}` : ""
    }`;
  const visitOptions = visits.map((visit) => (
    <option key={visit.id} value={visit.id}>
      {visitLabel(visit)}
    </option>
  ));

  return (
    <section data-testid="order-after-visits" className="@container overflow-hidden rounded-xl border border-border bg-card">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-3 py-2.5">
        <h3>
          <SectionHeading icon={ClipboardCheck}>
            {includeUpcoming
              ? tx("Визиты заказа и сбор после приёмов", "Termine & Nachbereitung")
              : tx("После приёмов", "Nach den Terminen")}
          </SectionHeading>
        </h3>
        {includeUpcoming && allActiveVisits.length > 0 ? (
          <div className="inline-flex rounded-lg border border-border/70 bg-muted/30 p-0.5 text-xs">
            <button
              type="button"
              aria-pressed={scope === "all"}
              onClick={() => setScope("all")}
              data-workspace-tab
              className="rounded-md px-2.5 py-1 font-medium transition-colors"
            >
              {tx(`Все (${allActiveVisits.length})`, `Alle (${allActiveVisits.length})`)}
            </button>
            <button
              type="button"
              aria-pressed={scope === "collect"}
              onClick={() => setScope("collect")}
              data-workspace-tab
              className="rounded-md px-2.5 py-1 font-medium transition-colors"
            >
              {tx(
                `Прошедшие и сегодня (${collectVisits.length})`,
                `Bis heute (${collectVisits.length})`,
              )}
            </button>
          </div>
        ) : null}
      </header>
      <input
        ref={fileInput}
        type="file"
        multiple
        hidden
        data-testid="order-after-visits-file"
        onChange={(event) => {
          onFiles(event.target.files);
          event.target.value = "";
        }}
      />
      <div className="space-y-3 p-3">
        {error ? <Banner tone="error">{error}</Banner> : null}
        {includeUpcoming && visits.length === 0 ? (
          <p className="rounded-lg border border-dashed border-border bg-muted/20 px-3 py-4 text-xs text-muted-foreground">
            {allActiveVisits.length === 0
              ? tx(
                  "По этому заказу ещё нет запланированных приёмов. Создайте и подтвердите приёмы на вкладке «План и приёмы».",
                  "Für diesen Auftrag gibt es noch keine Termine. Planen und bestätigen Sie Termine unter «Plan & Termine».",
                )
              : tx(
                  "Прошедших или сегодняшних приёмов пока нет — переключитесь на «Все», чтобы увидеть предстоящие визиты.",
                  "Bisher keine vergangenen oder heutigen Termine – wechseln Sie zu «Alle» für kommende Termine.",
                )}
          </p>
        ) : null}
        {visits.map((visit) => {
          const papers = docIndex?.byAppointmentId.get(visit.id) ?? EMPTY_AFTER_VISIT_DOCUMENTS;
          const invoices = invoiceIndex?.byAppointmentId.get(visit.id) ?? EMPTY_VISIT_INVOICES;
          const interpreter = interpreterState(visit, orderRequiresInterpreter);
          const missing = missingAfterVisit(papers, interpreter, visit.appointment_type);
          const next = nextVisitById.get(visit.id) ?? null;
          const addable =
            canEdit && invoiceIndex
              ? invoiceIndex.active
                  .filter(({ appointmentIdSet }) => !appointmentIdSet.has(visit.id))
                  .map(({ invoice }) => invoice)
              : EMPTY_VISIT_INVOICES;
          const interp = interpreterText(interpreter);
          const missingLabels = missing.map((item) =>
            item === "documents" ? tx("документы", "Dokumente") : tx("отчёт переводчика", "Dolmetscherbericht"),
          );
          const details = [...new Set([visit.doctor_name, visit.provider_name].filter((name) => name && name !== visit.title))];
          const visitStatus = ORDER_APPOINTMENT_STATUS[visit.status];
          const canCompleteThisVisit =
            canCompleteVisits &&
            !visit.is_blocked &&
            visit.status !== "completed" &&
            visit.status !== "cancelled" &&
            !isAppointmentCompletionTooEarly(appointmentLastDay(visit));
          return (
            <article
              key={visit.id}
              data-testid="order-after-visit-row"
              className="min-w-0 overflow-hidden rounded-lg border border-border [content-visibility:auto] [contain-intrinsic-size:auto_220px]"
            >
              <header className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 border-b border-border/70 bg-muted/20 px-3 py-2.5">
                <div className="min-w-0 flex-1 basis-64 space-y-1.5">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <PortalDateChip>{plannedDayLabel(visit.date, lang)}</PortalDateChip>
                    <PortalDateChip icon={Clock3}>{plannedTimeLabel(visit)}</PortalDateChip>
                    {visitStatus ? (
                      <StatusBadge tone={visitStatus.tone}>
                        {de ? visitStatus.de : visitStatus.ru}
                      </StatusBadge>
                    ) : null}
                  </div>
                  <h4 className="break-words text-sm font-semibold text-foreground">
                    {appointmentsHref ? (
                      <StaffLink
                        to={`${appointmentsHref}&appointment=${encodeURIComponent(visit.id)}`}
                        className="hover:underline"
                      >
                        {visit.title}
                      </StaffLink>
                    ) : (
                      visit.title
                    )}
                  </h4>
                  {details.length > 0 && <p className="break-words text-xs leading-5 text-muted-foreground">{details.join(" · ")}</p>}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  {canCompleteThisVisit ? (
                    <Button
                      type="button"
                      size="sm"
                      variant="default"
                      data-testid="order-after-visit-complete"
                      disabled={Boolean(busyKey)}
                      onClick={() => completeVisit(visit.id)}
                      className="h-8 gap-1.5 rounded-md px-2.5 text-xs"
                    >
                      {busyKey === `complete:${visit.id}` ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : (
                        <CheckCircle2 aria-hidden="true" className="size-3.5" />
                      )}
                      {tx("Завершить визит", "Termin abschließen")}
                    </Button>
                  ) : null}
                  <StatusBadge tone={missing.length === 0 ? "success" : "warning"} className="h-auto max-w-full whitespace-normal text-left leading-4">
                    {missing.length === 0
                      ? tx("Всё внесено", "Vollständig")
                      : `${tx("Не хватает", "Es fehlt")}: ${missingLabels.join(", ")}`}
                  </StatusBadge>
                </div>
              </header>

              <div className="grid min-w-0 grid-cols-1 divide-y divide-border/70 @min-[720px]:grid-cols-[minmax(0,1.2fr)_minmax(0,0.8fr)_minmax(0,1fr)] @min-[720px]:divide-x @min-[720px]:divide-y-0">
                <section className="min-w-0 space-y-2 p-3">
                  <h5 className="flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
                    <FileText aria-hidden="true" className="size-3.5 shrink-0" />
                    {tx("Заключения и документы", "Befunde und Dokumente")}
                  </h5>
                  {papers.length > 0 ? (
                    <ul className="space-y-1.5 text-sm">
                      {papers.map((paper) => {
                        const portalMeta = portalBadgeMeta(paper as AfterVisitDocumentWithPortal, de);
                        return (
                          <li key={paper.id} className="min-w-0">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <StaffLink to={`/documents?document=${encodeURIComponent(paper.id)}`} className="break-words font-medium hover:underline">
                                {documentName(paper)}
                              </StaffLink>
                              {portalMeta ? (
                                <span
                                  data-testid="order-after-visit-doc-portal-badge"
                                  title={portalMeta.title}
                                  className={`inline-flex shrink-0 items-center gap-1 rounded-full border px-1.5 py-0.5 text-[10px] font-medium leading-none ${portalMeta.className}`}
                                >
                                  {portalMeta.icon === "eye" ? (
                                    <Eye aria-hidden="true" className="size-2.5" />
                                  ) : portalMeta.icon === "clock" ? (
                                    <Clock3 aria-hidden="true" className="size-2.5" />
                                  ) : (
                                    <Lock aria-hidden="true" className="size-2.5" />
                                  )}
                                  {portalMeta.label}
                                </span>
                              ) : null}
                            </div>
                          </li>
                        );
                      })}
                    </ul>
                  ) : <p className="text-xs text-muted-foreground">{tx("Документы ещё не добавлены", "Noch keine Dokumente")}</p>}
                  {canEdit && (
                    <Button type="button" variant="outline" size="sm" className="gap-1.5"
                      disabled={Boolean(busyKey)} onClick={() => startUpload(visit.id)}>
                      {busyKey === `upload:${visit.id}` ? <LoaderCircle className="size-3.5 animate-spin" /> : <Upload aria-hidden="true" className="size-3.5" />}
                      {tx("Загрузить", "Hochladen")}
                    </Button>
                  )}
                </section>

                <section className="min-w-0 space-y-2 p-3">
                  <h5 className="flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
                    <Languages aria-hidden="true" className="size-3.5 shrink-0" />
                    {tx("Переводчик", "Dolmetscher")}
                  </h5>
                  {visit.interpreter_name && <p className="break-words text-sm font-medium">{visit.interpreter_name}</p>}
                  <StatusBadge tone={interp.tone} className="h-auto max-w-full whitespace-normal text-left leading-4">{interp.text}</StatusBadge>
                </section>

                <section className="min-w-0 space-y-2 p-3">
                  <h5 className="flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs font-medium text-muted-foreground">
                    <Receipt aria-hidden="true" className="size-3.5 shrink-0" />
                    {tx("Счета клиник", "Klinikrechnungen")}
                    <span className="font-normal">· {tx("необязательно", "optional")}</span>
                  </h5>
                  {invoices.length > 0 ? (
                    <ul className="space-y-2 text-sm">
                      {invoices.map((invoice) => (
                        <li key={invoice.id} className="space-y-0.5">
                          <div className="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-1">
                            <span className="min-w-0 break-words font-medium">{invoice.external_invoice_number}</span>
                            <span className="money whitespace-nowrap font-medium">{formatMoneyAmount(invoice.amount_gross, invoice.currency)}</span>
                          </div>
                          {invoice.provider_name && <p className="break-words text-xs leading-5 text-muted-foreground">{invoice.provider_name}</p>}
                          {invoice.appointment_ids.length > 1 && (
                            <p className="text-xs text-muted-foreground">
                              {tx(`На ${invoice.appointment_ids.length} приёма`, `Für ${invoice.appointment_ids.length} Termine`)}
                            </p>
                          )}
                        </li>
                      ))}
                    </ul>
                  ) : <p className="text-xs text-muted-foreground">{tx("Счёт не привязан", "Keine Rechnung zugeordnet")}</p>}
                  {onUploadClinicInvoice ? (
                    <VisitClinicInvoiceUploadButton
                      visit={visit}
                      lang={lang}
                      disabled={Boolean(busyKey)}
                      onUploadClinicInvoice={onUploadClinicInvoice}
                    />
                  ) : null}
                  {canEdit && addable.length > 0 && (
                    <NativeComboboxSelect
                      aria-label={tx("Привязать счёт", "Rechnung zuordnen")}
                      value=""
                      disabled={Boolean(busyKey)}
                      onChange={(event) => {
                        const invoice = addable.find((item) => item.id === event.target.value);
                        if (invoice) linkInvoice(invoice, visit.id);
                      }}
                      className={appointmentSelectControlClassName}
                    >
                      <option value="">{tx("Привязать счёт…", "Rechnung zuordnen…")}</option>
                      {addable.map((invoice) => <option key={invoice.id} value={invoice.id}>{invoiceText(invoice)}</option>)}
                    </NativeComboboxSelect>
                  )}
                </section>
              </div>
              {next && (
                <footer className="flex flex-wrap items-center gap-2 border-t border-border/70 px-3 py-2 text-xs text-muted-foreground">
                  <span className="inline-flex items-center gap-1.5"><CalendarArrowUp aria-hidden="true" className="size-3.5" />{tx("Следующий приём", "Nächster Termin")}</span>
                  <PortalDateChip>{plannedDayLabel(next.date, lang)}</PortalDateChip>
                  <PortalDateChip icon={Clock3}>{plannedTimeLabel(next)}</PortalDateChip>
                </footer>
              )}
            </article>
          );
        })}
        {(looseDocuments.length > 0 || looseInvoices.length > 0) && (
          <section data-testid="order-after-visits-unsorted" className="min-w-0 overflow-hidden rounded-lg border border-border">
            <header className="border-b border-border/70 bg-muted/20 px-3 py-2.5">
              <h4><SectionHeading icon={Inbox}>{tx("Без приёма", "Ohne Termin")}</SectionHeading></h4>
            </header>
            <div className="grid min-w-0 grid-cols-1 divide-y divide-border/70 @min-[720px]:grid-cols-2 @min-[720px]:divide-x @min-[720px]:divide-y-0">
              {looseDocuments.length > 0 && (
                <section className="min-w-0 space-y-2 p-3">
                  <h5 className="flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
                    <FileText aria-hidden="true" className="size-3.5" />{tx("Заключения и документы", "Befunde und Dokumente")}
                  </h5>
                  <ul className="space-y-3 text-sm">
                    {looseDocuments.map((paper) => (
                      <li key={paper.id} className="min-w-0 space-y-1.5">
                        <StaffLink to={`/documents?document=${encodeURIComponent(paper.id)}`} className="break-words font-medium hover:underline">
                          {documentName(paper)}
                        </StaffLink>
                        {canEdit && visits.length > 0 && (
                          <NativeComboboxSelect
                            aria-label={`${tx("Привязать к приёму", "Termin zuordnen")}: ${documentName(paper)}`}
                            value=""
                            disabled={Boolean(busyKey)}
                            onChange={(event) => { if (event.target.value) linkDocument(paper, event.target.value); }}
                            className={appointmentSelectControlClassName}
                          >
                            <option value="">{tx("Привязать к приёму…", "Termin zuordnen…")}</option>
                            {visitOptions}
                          </NativeComboboxSelect>
                        )}
                      </li>
                    ))}
                  </ul>
                </section>
              )}
              {looseInvoices.length > 0 && (
                <section className="min-w-0 space-y-2 p-3">
                  <h5 className="flex flex-wrap items-center gap-1.5 text-xs font-medium text-muted-foreground">
                    <Receipt aria-hidden="true" className="size-3.5" />{tx("Счета клиник", "Klinikrechnungen")}
                    <span className="font-normal">· {tx("можно оставить без приёма", "kann ohne Termin bleiben")}</span>
                  </h5>
                  <ul className="space-y-3 text-sm">
                    {looseInvoices.map((invoice) => (
                      <li key={invoice.id} className="min-w-0 space-y-1.5">
                        <p className="break-words">{invoiceText(invoice)}</p>
                        {canEdit && visits.length > 0 && (
                          <NativeComboboxSelect
                            aria-label={`${tx("Привязать к приёму", "Termin zuordnen")}: ${invoice.external_invoice_number}`}
                            value=""
                            disabled={Boolean(busyKey)}
                            onChange={(event) => { if (event.target.value) linkInvoice(invoice, event.target.value); }}
                            className={appointmentSelectControlClassName}
                          >
                            <option value="">{tx("Привязать к приёму…", "Termin zuordnen…")}</option>
                            {visitOptions}
                          </NativeComboboxSelect>
                        )}
                      </li>
                    ))}
                  </ul>
                </section>
              )}
            </div>
          </section>
        )}
      </div>
    </section>
  );
}
