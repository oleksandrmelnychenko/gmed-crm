import { SectionHeading } from "@/components/ui/section-heading";
import { Suspense, lazy, useEffect, useId, useRef, useState } from "react";
import { CalendarCheck2, Check, Eye, FileCheck2, FileSearch, LoaderCircle, PencilLine, RefreshCw, Send } from "lucide-react";
import { PdfFileIcon } from "@/components/pdf-file-icon";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";

import { StaffLink } from "@/components/staff-link";
import { Banner, StatusBadge } from "@/components/ui-shell";
import { formatAppDateTime } from "@/lib/app-time-zone";
import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import {
  createDocumentPreviewObjectUrl,
  fetchDocuments,
  generateDocument,
  revokeDocumentPreviewObjectUrl,
  type DocumentPreviewObjectUrl,
} from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";

import { updateOrderPlanningPreparation } from "../data/order-api";
import { runWithFinally } from "../model/async-task";
import {
  PLAN_AGREEMENT_STATUS,
  planAgreementSteps,
  planChangedSince,
  planNotePayload,
} from "../model/order-plan-agreement";
import type { TreatmentPlanStatus } from "../model/types";

const DocumentPreviewSurface = lazy(() =>
  import("@/pages/documents/ui/document-preview-surface").then((module) => ({
    default: module.DocumentPreviewSurface,
  })),
);
const DetachDocumentButton = lazy(() =>
  import("@/pages/documents/ui/floating-viewer/detach-document-button").then((module) => ({
    default: module.DetachDocumentButton,
  })),
);

type OrderPlanAgreementProps = {
  orderId: string;
  patientId: string | null | undefined;
  lang: string;
  status: TreatmentPlanStatus;
  note: string | null | undefined;
  statusUpdatedAt?: string | null;
  statusUpdatedByName?: string | null;
  appointmentsLastAddedAt?: string | null;
  canEdit: boolean;
  reloadNonce: number;
  onChanged: () => void;
};

const STEP_ICONS: Partial<Record<TreatmentPlanStatus, typeof Send>> = {
  sent: Send, agreed: Check, correction_requested: PencilLine, finalized: FileCheck2,
};

function latestPlanDocument(documents: DocumentItem[], orderId: string) {
  return (
    documents.find(
      (doc) =>
        doc.order_id === orderId &&
        !doc.appointment_id &&
        doc.generated_template_id === "treatment_plan" &&
        doc.is_latest_version &&
        doc.status !== "archived",
    ) ?? null
  );
}

export function PlanAgreementSteps({
  status,
  lang,
  busy,
  onStep,
}: {
  status: TreatmentPlanStatus;
  lang: string;
  busy: boolean;
  onStep: (status: TreatmentPlanStatus) => void;
}) {
  return (
    <>
      {planAgreementSteps(status).map((step) => {
        const Icon = STEP_ICONS[step.status];
        return (
          <Button
            key={step.status}
            type="button"
            data-testid={`order-plan-step-${step.status}`}
            disabled={busy}
            onClick={() => onStep(step.status)}
            variant={step.primary ? "default" : "outline"}
            size="sm"
            className="h-auto min-h-8 max-w-full gap-1.5 whitespace-normal py-1.5 text-left"
          >
            {Icon && <Icon aria-hidden="true" className="size-3.5" />}
            {lang === "de" ? step.de : step.ru}
          </Button>
        );
      })}
    </>
  );
}

export function OrderPlanAgreement({
  orderId,
  patientId,
  lang,
  status,
  note,
  statusUpdatedAt,
  statusUpdatedByName,
  appointmentsLastAddedAt,
  canEdit,
  reloadNonce,
  onChanged,
}: OrderPlanAgreementProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const docKey = `${orderId}:${patientId ?? ""}:${reloadNonce}`;
  const [planDocumentState, setPlanDocumentState] = useState<{
    key: string;
    doc: DocumentItem | null;
  } | null>(null);
  const planDocument =
    patientId && planDocumentState?.key === docKey ? planDocumentState.doc : null;
  const serverNote = note ?? "";
  const [noteDraftState, setNoteDraftState] = useState<{
    orderId: string;
    serverNote: string;
    value: string;
  } | null>(null);
  const noteDraft =
    noteDraftState &&
    noteDraftState.orderId === orderId &&
    noteDraftState.serverNote === serverNote
      ? noteDraftState.value
      : serverNote;
  const [busy, setBusy] = useState<"pdf" | "step" | "note" | null>(null);
  const [confirmRevertFinalized, setConfirmRevertFinalized] = useState(false);
  const busyRef = useRef(false);
  const [errorState, setErrorState] = useState<{ key: string; message: string } | null>(null);
  const error = errorState?.key === docKey ? errorState.message : null;
  const noteId = useId();

  useEffect(() => {
    if (!patientId) return;
    let cancelled = false;
    fetchDocuments(`/documents?order_id=${encodeURIComponent(orderId)}`)
      .then((documents) => {
        if (!cancelled) {
          setPlanDocumentState({ key: docKey, doc: latestPlanDocument(documents, orderId) });
        }
      })
      .catch(() => {
        if (!cancelled) {
          setPlanDocumentState({ key: docKey, doc: null });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [docKey, orderId, patientId]);

  const [planPreview, setPlanPreview] = useState<DocumentPreviewObjectUrl | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const mountedRef = useRef(true);
  const planPreviewRef = useRef<DocumentPreviewObjectUrl | null>(null);
  useEffect(() => {
    planPreviewRef.current = planPreview;
  }, [planPreview]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (planPreviewRef.current) {
        revokeDocumentPreviewObjectUrl(planPreviewRef.current.url);
        planPreviewRef.current = null;
      }
    };
  }, []);

  const closePlanPreview = () => {
    setPlanPreview((current) => {
      if (current) revokeDocumentPreviewObjectUrl(current.url);
      return null;
    });
  };
  const openPlanPreview = async () => {
    if (!planDocument?.id || previewLoading) return;
    setPreviewLoading(true);
    setErrorState(null);
    await runWithFinally(
      async () => {
        try {
          const preview = await createDocumentPreviewObjectUrl(planDocument.id);
          if (!mountedRef.current) {
            revokeDocumentPreviewObjectUrl(preview.url);
            return;
          }
          setPlanPreview((current) => {
            if (current) revokeDocumentPreviewObjectUrl(current.url);
            return preview;
          });
        } catch (cause) {
          if (mountedRef.current) {
            setErrorState({
              key: docKey,
              message: cause instanceof Error ? cause.message : String(cause),
            });
          }
        }
      },
      () => {
        if (mountedRef.current) {
          setPreviewLoading(false);
        }
      },
    );
  };
  const planTitle = tx("Программа обследований", "Untersuchungsplan");

  const statusInfo = PLAN_AGREEMENT_STATUS[status];

  const noVisitsText = tx(
    "Сначала запланируйте хотя бы один приём заказа — план формируется из приёмов.",
    "Zuerst mindestens einen Termin des Auftrags planen – der Plan entsteht aus den Terminen.",
  );
  const noVisits = !appointmentsLastAddedAt;

  const generatePdf = async () => {
    if (!patientId || busyRef.current) return;
    busyRef.current = true;
    setBusy("pdf");
    setErrorState(null);
    await runWithFinally(
      async () => {
        try {
          const created = await generateDocument({
            template_id: "treatment_plan",
            order_id: orderId,
            patient_id: patientId,
            language: "de",
            replace_document_id: planDocument?.id,
          });
          const refreshed = await fetchDocuments(
            `/documents?order_id=${encodeURIComponent(orderId)}`,
          )
            .then((documents) => latestPlanDocument(documents, orderId))
            .catch(() => null);
          setPlanDocumentState({
            key: docKey,
            doc:
              refreshed ??
              ({
                ...(planDocument ?? {}),
                id: created.id,
                order_id: orderId,
                appointment_id: null,
                generated_template_id: "treatment_plan",
                is_latest_version: true,
                status: "draft",
                created_at: new Date().toISOString(),
              } as DocumentItem),
          });
          onChanged();
        } catch (cause) {
          const message = cause instanceof Error ? cause.message : String(cause);
          setErrorState({
            key: docKey,
            message: message.includes(
              "Treatment plan template requires at least one appointment",
            )
              ? noVisitsText
              : message,
          });
        }
      },
      () => {
        busyRef.current = false;
        setBusy(null);
      },
    );
  };

  const pendingNote = planNotePayload(noteDraft, note);
  const noteDirty = pendingNote !== undefined;

  const saveNote = async () => {
    if (busyRef.current || pendingNote === undefined) return;
    busyRef.current = true;
    setBusy("note");
    setErrorState(null);
    await runWithFinally(
      async () => {
        try {
          await updateOrderPlanningPreparation(orderId, {
            treatment_plan_note: pendingNote,
          });
          onChanged();
        } catch (cause) {
          setErrorState({
            key: docKey,
            message: cause instanceof Error ? cause.message : String(cause),
          });
        }
      },
      () => {
        busyRef.current = false;
        setBusy(null);
      },
    );
  };

  const recordStep = async (next: TreatmentPlanStatus) => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy("step");
    setErrorState(null);
    await runWithFinally(
      async () => {
        try {
          const notePayload = planNotePayload(noteDraft, note);
          await updateOrderPlanningPreparation(orderId, {
            treatment_plan_status: next,
            ...(notePayload === undefined ? {} : { treatment_plan_note: notePayload }),
          });
          onChanged();
        } catch (cause) {
          setErrorState({
            key: docKey,
            message: cause instanceof Error ? cause.message : String(cause),
          });
        }
      },
      () => {
        busyRef.current = false;
        setBusy(null);
      },
    );
  };

  const handleStep = (next: TreatmentPlanStatus) => {
    if (status === "finalized" && next === "correction_requested") {
      setConfirmRevertFinalized(true);
      return;
    }
    void recordStep(next);
  };

  const { pdfStale, statusStale } = planChangedSince({
    status,
    statusUpdatedAt,
    pdfCreatedAt: planDocument?.created_at,
    appointmentsLastAddedAt,
  });
  const statusLabel = statusInfo ? (de ? statusInfo.de : statusInfo.ru) : status;
  const statusSetLine =
    status !== "draft" && statusUpdatedAt
      ? [
          tx("Статус установил", "Status gesetzt von"),
          statusUpdatedByName || tx("сотрудник", "Mitarbeiter"),
        ].join(" ")
      : null;

  const documentHref = planDocument
    ? `/documents?order_id=${encodeURIComponent(orderId)}&document=${encodeURIComponent(planDocument.id)}`
    : null;

  return (
    <section data-testid="order-plan-agreement" className="overflow-hidden rounded-xl border border-border bg-card">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-3 py-2.5">
        <h3><SectionHeading icon={CalendarCheck2}>{tx("План для пациента", "Plan für den Patienten")}</SectionHeading></h3>
        <StatusBadge tone={statusInfo?.tone ?? "neutral"} className="h-auto whitespace-normal">{statusLabel}</StatusBadge>
      </header>

      <div className="space-y-3 p-3">
        {statusSetLine ? (
          <p data-testid="order-plan-status-set" className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
            <span>{statusSetLine}</span>{" "}
            <PortalDateChip>{formatAppDateTime(statusUpdatedAt!) || statusUpdatedAt}</PortalDateChip>
          </p>
        ) : null}
        {error ? <Banner tone="error">{error}</Banner> : null}
        {pdfStale || statusStale ? (
          <div
            data-testid="order-plan-changed"
            className="rounded-md border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-800"
          >
            {statusStale
              ? tx(
                  `После статуса «${statusLabel}» в план добавлены приёмы.`,
                  `Nach dem Status „${statusLabel}“ kamen Termine zum Plan hinzu.`,
                )
              : null}
            {statusStale && pdfStale ? " " : null}
            {pdfStale
              ? tx(
                  "PDF плана сформирован до последних приёмов: обновите PDF.",
                  "Das Plan-PDF ist älter als die neuesten Termine: PDF aktualisieren.",
                )
              : null}
          </div>
        ) : null}

        {patientId ? (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/70 px-3 py-2 text-sm">
            <div className="flex min-w-0 items-center gap-2">
              <PdfFileIcon className="size-5 shrink-0" />
              {documentHref ? (
                <>
                  <StaffLink to={documentHref} className="min-w-0 break-words font-medium text-foreground hover:underline">
                    {tx("PDF программы обследований", "Untersuchungsplan (PDF)")}
                  </StaffLink>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    className="size-7 rounded-full text-muted-foreground hover:text-foreground"
                    data-testid="order-plan-preview-open"
                    disabled={previewLoading}
                    onClick={() => void openPlanPreview()}
                    aria-label={tx("Просмотр", "Vorschau")}
                    title={tx("Просмотр", "Vorschau")}
                  >
                    {previewLoading ? <LoaderCircle className="size-3.5 animate-spin" /> : <Eye className="size-3.5" />}
                  </Button>
                </>
              ) : (
                <span className="text-muted-foreground">
                  {tx("PDF плана ещё не сформирован", "Noch kein Untersuchungsplan als PDF")}
                </span>
              )}
            </div>
            {canEdit ? (
              <Button
                type="button"
                data-testid="order-plan-pdf"
                disabled={busy !== null || noVisits}
                title={noVisits ? noVisitsText : undefined}
                onClick={() => void generatePdf()}
                variant="outline"
                size="sm"
                className="gap-1.5"
              >
                {busy === "pdf" ? <LoaderCircle className="size-3.5 animate-spin" /> : <RefreshCw aria-hidden="true" className="size-3.5" />}
                {planDocument
                  ? tx("Обновить PDF", "PDF aktualisieren")
                  : tx("Сформировать PDF", "PDF erstellen")}
              </Button>
            ) : null}
          </div>
        ) : null}

        {canEdit ? (
          <div className="flex flex-wrap items-end gap-2">
            <div className="min-w-0 basis-72 grow space-y-1.5">
              <label htmlFor={noteId} className="block text-xs font-medium text-muted-foreground">
                {tx("Заметка к согласованию", "Notiz zur Abstimmung")}
              </label>
              <input
                id={noteId}
                type="text"
                data-testid="order-plan-note"
                value={noteDraft}
                onChange={(event) =>
                  setNoteDraftState({ orderId, serverNote, value: event.target.value })
                }
                className="h-9 w-full rounded-lg border border-input bg-field px-3 text-base outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/25 pointer-coarse:text-base lg:text-sm"
                placeholder={tx(
                  "Ответ пациента или необходимые изменения",
                  "Antwort des Patienten oder nötige Änderungen",
                )}
              />
            </div>
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              {noteDirty ? (
                <Button
                  type="button"
                  data-testid="order-plan-save-note"
                  disabled={busy !== null}
                  onClick={() => void saveNote()}
                  variant="outline"
                  size="sm"
                  className="h-auto min-h-8 max-w-full gap-1.5 whitespace-normal py-1.5 text-left"
                >
                  {busy === "note" ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
                  {tx("Сохранить заметку", "Notiz speichern")}
                </Button>
              ) : null}
              <PlanAgreementSteps
                status={status}
                lang={lang}
                busy={busy !== null}
                onStep={handleStep}
              />
              {busy === "step" ? <LoaderCircle className="size-3.5 animate-spin text-muted-foreground" /> : null}
            </div>
          </div>
        ) : note ? (
          <p className="text-sm text-muted-foreground">{note}</p>
        ) : null}
      </div>

      {confirmRevertFinalized ? (
        <DirtyDismissConfirmDialog
          open
          title={tx("Снять финализацию плана?", "Plan-Finalisierung zurücksetzen?")}
          message={tx(
            "Статус плана изменится с «Финализировано» на «Запрошена корректировка». Заказ снова потребует согласования плана.",
            "Der Planstatus ändert sich von „Finalisiert“ auf „Korrektur angefragt“. Der Plan muss danach erneut abgestimmt werden.",
          )}
          cancelLabel={tx("Отмена", "Abbrechen")}
          confirmLabel={tx("Запросить корректировку", "Korrektur anfragen")}
          confirmDisabled={busy !== null}
          onCancel={() => setConfirmRevertFinalized(false)}
          onConfirm={() => {
            setConfirmRevertFinalized(false);
            void recordStep("correction_requested");
          }}
        />
      ) : null}

      {planPreview ? (
        <Dialog open onOpenChange={(nextOpen) => !nextOpen && closePlanPreview()}>
          <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1.5rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem)] max-w-none flex-col overflow-hidden rounded-xl p-0 duration-0 data-closed:animate-none data-open:animate-none sm:w-[min(92vw,1500px)] sm:max-w-[1500px]">
            <DialogHeader className="shrink-0 border-b border-border/70 px-5 py-4 pr-14">
              <DialogTitle className="truncate text-base">
                <SectionHeading icon={FileSearch}>{planTitle}</SectionHeading>
              </DialogTitle>
              <DialogDescription className="sr-only">{planTitle}</DialogDescription>
              {planDocument ? (
                <div className="flex flex-wrap items-center gap-2 pt-2">
                  <Suspense fallback={null}>
                    <DetachDocumentButton
                      className="size-9 rounded-lg pointer-coarse:size-11 lg:pointer-fine:size-8"
                      documentId={planDocument.id}
                      title={planTitle}
                      onDetached={closePlanPreview}
                    />
                  </Suspense>
                </div>
              ) : null}
            </DialogHeader>
            <div className="min-h-0 flex-1 overflow-auto overscroll-contain [-webkit-overflow-scrolling:touch] bg-muted p-3 pb-[max(0.75rem,var(--safe-area-bottom))]" data-testid="order-plan-preview">
              <Suspense
                fallback={
                  <div className="flex h-full items-center justify-center gap-2 text-sm text-muted-foreground">
                    <LoaderCircle className="size-4 animate-spin" />
                    {tx("Загружаем предпросмотр…", "Vorschau wird geladen…")}
                  </div>
                }
              >
                <DocumentPreviewSurface preview={planPreview} title={planTitle} className="h-full min-h-0 w-full" />
              </Suspense>
            </div>
          </DialogContent>
        </Dialog>
      ) : null}
    </section>
  );
}
