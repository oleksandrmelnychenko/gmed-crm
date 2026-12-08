import { HeadingMarker, SectionHeading } from "@/components/ui/section-heading";
import { useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { FileCheck2, FileSearch, FileText, LoaderCircle, PenTool, ScanText } from "lucide-react";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { OverlayDirtyContext } from "@/components/ui/dismissal-guard";
import { apiFetch, clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import type { DocumentItem } from "../model/types";
import { DocumentSignaturePanel, type PackagePreviewSelection } from "./document-signature-panel";
import { SignatureDocumentPreview, type SignaturePreviewSource } from "./signature-document-preview";
import { refreshSignatureSummaries, useSignatureSummary } from "../data/use-signature-summary";
import type { SignatureRequest, SignatureState } from "../data/document-signature-api";
import { isClientSignableDocument, OutdatedSignatureDocuments, signaturePresentation } from "./signature-status";

type DocumentScope = { patientId?: string | null; orderId?: string | null; leadId?: string | null };

/** A document's name in the picker with its dates as DD.MM.YYYY (the stored name carries "2026-10-10"). */
function signatureOptionName(name: string | null | undefined): string {
  return (name ?? "").replace(/\b(\d{4})-(\d{2})-(\d{2})\b/g, "$3.$2.$1");
}
// Sending needs document access as CEO or Patient Manager on the server. IT
// administrators configure the provider in the admin area instead.
export const SIGNING_ROLES: string[] = ["ceo", "patient_manager"];
type Props = {
  title: string;
  showRequestDetails?: boolean;
  iconOnly?: boolean;
  disabled?: boolean;
  signed?: boolean;
  onDone?: () => void;
  /** Controlled dialog: opened by the caller, e.g. right after a new version was made. */
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  /** Only the dialog, without its own button (the caller opens it). */
  hideTrigger?: boolean;
  /** The outdated version this one replaces: its last request's recipients are the suggested signers. */
  prefillSignersFrom?: string;
  /** More actions in the dialog header, e.g. «Передать клиенту» for a new version. */
  headerExtra?: ReactNode;
} & ({ documentId: string; scope?: never } | { documentId?: never; scope: DocumentScope });

// Opening a dialog is read-only. The existing signing API remains the authority
// for document ACLs, PDF eligibility and permission to send invitations.
export function DocumentSignatureAction({ documentId, scope, title, showRequestDetails, iconOnly, disabled, signed = false, onDone, open: controlledOpen, onOpenChange, hideTrigger = false, prefillSignersFrom, headerExtra }: Props) {
  const { user } = useAuth();
  const { lang } = useLang();
  const [uncontrolledOpen, setUncontrolledOpen] = useState(false);
  const open = controlledOpen ?? uncontrolledOpen;
  const setOpen = (nextOpen: boolean) => { setUncontrolledOpen(nextOpen); onOpenChange?.(nextOpen); };
  const [dirty, setDirty] = useState(false);
  const changed = useRef(false);
  const summary = useSignatureSummary(user && SIGNING_ROLES.includes(user.role) ? user.id : undefined, documentId);
  const outdated = useContext(OutdatedSignatureDocuments).includes(documentId ?? "");
  const presentation = signaturePresentation(summary, lang, signed, outdated);
  if (!user || !SIGNING_ROLES.includes(user.role)) return null;
  if (!documentId && !scope?.patientId && !scope?.orderId && !scope?.leadId) return null;
  const label = lang === "de" ? "Elektronische Unterschrift" : "Электронная подпись";
  const requestAction = lang === "de" ? "Anfrage öffnen" : "Открыть запрос";
  const TriggerIcon = showRequestDetails ? FileSearch : presentation.Icon;

  function changeOpen(nextOpen: boolean) {
    setOpen(nextOpen);
    if (!nextOpen) {
      setDirty(false);
      if (changed.current) {
        changed.current = false;
        onDone?.();
      }
    }
  }

  function finishSend(testMode: boolean) {
    changed.current = true;
    changeOpen(false);
    const message = lang === "de" ? "Skribble hat die Signaturanfrage angenommen." : "Skribble принял запрос на подпись.";
    toast.success(testMode ? `DEMO · ${message}` : message);
  }

  return <>
    {hideTrigger ? null : <Button
      type="button" variant={iconOnly ? "ghost" : "default"} size={iconOnly ? "icon-sm" : "sm"}
      title={presentation.label} aria-label={`${showRequestDetails ? requestAction : label}: ${title}`} disabled={disabled}
      aria-description={summary ? presentation.label : undefined}
      className={iconOnly ? `${presentation.className ?? ""} min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0`.trim() : "min-h-10 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"} data-signature-status={outdated ? "document-outdated" : signed ? "document-signed" : summary?.status ?? "none"}
      data-document-signature-id={documentId}
      onClick={event => { event.stopPropagation(); setOpen(true); }}
      onKeyDown={event => event.stopPropagation()}
    >
      <TriggerIcon aria-hidden="true" className="size-4" />{!iconOnly && (showRequestDetails ? requestAction : presentation.label)}
    </Button>}
    <Dialog open={open} onOpenChange={changeOpen} dirty={dirty}>
      <DialogContent className="grid h-[min(940px,calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom)))] max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-auto max-w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] grid-cols-1 grid-rows-[auto_minmax(0,1fr)] gap-0 overflow-hidden rounded-xl p-0 sm:pb-0 sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),940px)] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:w-[min(96vw,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))] sm:max-w-[1480px]" onClick={event => event.stopPropagation()} onDoubleClick={event => event.stopPropagation()} onKeyDown={event => {
        if (["Enter", " ", "ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) event.stopPropagation();
      }}>
        <DialogHeader className="border-b border-border/70 px-5 py-4 pr-14">
          <DialogTitle><SectionHeading icon={PenTool}>{label}</SectionHeading></DialogTitle>
          <DialogDescription className="wrap-anywhere text-xs">{title}</DialogDescription>
          {headerExtra ? <div className="flex flex-wrap items-center gap-2 pt-1">{headerExtra}</div> : null}
        </DialogHeader>
          {open ? <SignatureWorkspace key={documentId ?? `${scope?.patientId}:${scope?.orderId}:${scope?.leadId}`} documentId={documentId} scope={scope} title={title} prefillSignersFrom={prefillSignersFrom} onDirtyChange={setDirty} onSent={finishSend} onDone={() => { changed.current = true; }} /> : null}
      </DialogContent>
    </Dialog>
  </>;
}

function SignatureWorkspace({ documentId, scope, title, prefillSignersFrom, onDone, onDirtyChange, onSent }: {
  documentId?: string; scope?: DocumentScope; title: string; prefillSignersFrom?: string; onDone?: () => void; onDirtyChange: (dirty: boolean) => void; onSent: (testMode: boolean) => void;
}) {
  const { lang } = useLang();
  const overlay = useContext(OverlayDirtyContext);
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;
  const [documents, setDocuments] = useState<DocumentItem[]>([]);
  // The card holds PDFs, but all of them are informational attachments.
  const [informationalOnly, setInformationalOnly] = useState(false);
  const [selectedId, setSelectedId] = useState(documentId ?? "");
  const [loading, setLoading] = useState(!documentId);
  const [error, setError] = useState(false);
  const [relatedPreview, setRelatedPreview] = useState<{ id: string; kind: "signing" | "review" } | null>(null);
  const [previewedDocuments, setPreviewedDocuments] = useState<string[]>([]);
  const [packageSelection, setPackageSelection] = useState<PackagePreviewSelection>({ documents: [], attachments: [] });
  const handlePreviewReady = useCallback((id: string) => {
    if (id) setPreviewedDocuments(current => current.includes(id) ? current : [...current, id]);
  }, []);
  const [signatureState, setSignatureState] = useState<SignatureState | null>(null);
  const [resultPreview, setResultPreview] = useState<SignatureRequest | null>(null);
  const [showOriginal, setShowOriginal] = useState(false);
  const [composingNew, setComposingNew] = useState(false);
  const lastResult = useRef<string | null>(null);
  const receiveState = useCallback((next: SignatureState) => {
    const resultId = next.requests[0]?.result_document_id ?? null;
    if (resultId && resultId !== lastResult.current) { setResultPreview(null); setShowOriginal(false); setComposingNew(false); }
    lastResult.current = resultId;
    setSignatureState(next);
  }, []);
  const latestResult = signatureState?.requests[0]?.result_document_id ? signatureState.requests[0] : null;
  const availableResult = resultPreview ?? latestResult;
  const displayedResult = showOriginal ? null : availableResult;
  const originalId = composingNew ? selectedId : availableResult?.source_document_id ?? selectedId;
  const previewId = relatedPreview?.id ?? displayedResult?.result_document_id ?? (showOriginal ? originalId : selectedId);
  const patientId = scope?.patientId;
  const orderId = scope?.orderId;
  const leadId = scope?.leadId;

  useEffect(() => {
    if (documentId) return;
    let cancelled = false;
    const params = new URLSearchParams();
    if (patientId) params.set("patient_id", patientId);
    if (orderId) params.set("order_id", orderId);
    if (leadId) params.set("lead_id", leadId);
    void apiFetch<DocumentItem[]>(`/documents?${params}`, { forceFresh: true })
      .then(rows => {
        if (cancelled) return;
        const pdfs = rows.filter(row => row.has_stored_file && row.mime_type?.split(";", 1)[0]?.trim().toLowerCase() === "application/pdf");
        // An informational document is never the subject of a request: offering
        // it here led to a composer that could not send anything.
        // Nor are medical uploads, identity scans, uploaded proofs, the staff's GwG sheet and
        // the internal § 15 form a document for the client's signature (QA 2026-10-10).
        const signable = pdfs.filter(isClientSignableDocument);
        setDocuments(signable);
        setInformationalOnly(pdfs.length > 0 && signable.length === 0);
      })
      .catch(() => { if (!cancelled) setError(true); })
      .finally(() => { if (!cancelled) setLoading(false); });
    return () => { cancelled = true; };
  }, [documentId, patientId, orderId, leadId]);

  const selectedTitle = documentId ? title : documents.find(row => row.id === selectedId)?.auto_name ?? title;
  // While a request is being composed, the preview shows every PDF that will be
  // sent, in sending order, so nothing leaves without having been on screen.
  const signingMembers = packageSelection.documents.filter(row => row.id !== selectedId).map(row => ({ id: row.id, title: row.title, kind: "signing" as const }));
  const reviewAttachments = packageSelection.attachments.map(row => ({ id: row.id, title: row.title, kind: "review" as const }));
  const packageDocuments: SignaturePreviewSource[] = !relatedPreview && previewId === selectedId && (!availableResult || composingNew) && (signingMembers.length > 0 || reviewAttachments.length > 0)
    ? [{ id: selectedId, title: selectedTitle, kind: "signing" }, ...signingMembers, ...reviewAttachments]
    : [];
  const hasPackage = signingMembers.length > 0 || reviewAttachments.length > 0;
  return <div className="grid min-h-0 grid-cols-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] lg:grid-cols-[minmax(0,1.1fr)_minmax(26rem,0.9fr)] lg:overflow-hidden">
    <section aria-label={tx("Документ для подписи", "Dokument zur Unterschrift")} className="flex min-h-[16rem] min-w-0 flex-col border-b border-border/70 bg-muted/15 sm:min-h-[20rem] lg:min-h-0 lg:border-r lg:border-b-0">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-border/60 bg-card px-4 py-3">
        <AdminSectionTitle icon={ScanText}>{relatedPreview?.kind === "review" ? tx("Приложение для ознакомления", "Anlage zur Kenntnisnahme") : relatedPreview?.kind === "signing" ? tx("Документ пакета на подпись", "Dokument des Signaturpakets") : displayedResult ? `${displayedResult.test_mode ? "TEST · " : ""}${tx("Подписанный PDF", "Signiertes PDF")}` : packageDocuments.length > 1 ? `${tx("Пакет на подпись", "Signaturpaket")} · ${packageDocuments.length} PDF` : tx("Документ для подписи", "Dokument zur Unterschrift")}</AdminSectionTitle>
        {relatedPreview ? <Button type="button" size="sm" variant="outline" onClick={() => setRelatedPreview(null)}>{hasPackage ? tx("Ко всему пакету", "Zum gesamten Paket") : tx("К основному документу", "Zum Hauptdokument")}</Button> : null}
        {availableResult && !relatedPreview ? <div className="flex w-fit max-w-full flex-wrap gap-1 rounded-xl border border-border/60 bg-card p-1" role="group" aria-label={tx("Версия PDF", "PDF-Version")}>
          <Button type="button" size="sm" variant="ghost" data-workspace-tab aria-pressed={!displayedResult} onClick={() => setShowOriginal(true)}>
            <FileText aria-hidden="true" />{tx("Исходный PDF", "Original-PDF")}{!displayedResult && <HeadingMarker />}
          </Button>
          <Button type="button" size="sm" variant="ghost" data-workspace-tab aria-pressed={!!displayedResult} onClick={() => setShowOriginal(false)}>
            <FileCheck2 aria-hidden="true" />{availableResult.test_mode ? "TEST · " : ""}{tx("Подписанный PDF", "Signiertes PDF")}{displayedResult && <HeadingMarker />}
          </Button>
        </div> : null}
      </div>
      {!documentId || error ? <div className="space-y-3 p-4">
        {!documentId ? <>
          {loading ? <p role="status" className="text-sm"><LoaderCircle className="mr-2 inline size-4 animate-spin" />{tx("Загрузка…", "Wird geladen…")}</p> : null}
          {!loading && !error && documents.length === 0 ? <p className="text-sm" data-testid="signature-no-documents">{informationalOnly
            ? tx("Здесь пока есть только информационные документы — их не подписывают. Создайте договор, заказ или согласие: информационные документы уйдут вместе с ними как приложение для ознакомления.", "Hier gibt es bisher nur Informationsdokumente – sie werden nicht unterschrieben. Erstellen Sie Vertrag, Auftrag oder Einwilligung: Die Informationsdokumente gehen als Anlage zur Kenntnisnahme mit.")
            : tx("В этой карточке пока нет сохранённых PDF. Сначала создайте или загрузите документ.", "In dieser Karte gibt es noch keine gespeicherten PDFs. Erstellen oder laden Sie zuerst ein Dokument hoch.")}</p> : null}
          {documents.length > 0 ? <label className="grid gap-1.5 text-xs font-medium text-muted-foreground">{tx("Выберите PDF", "PDF auswählen")}
            <NativeComboboxSelect className="h-10 bg-field text-base font-normal text-foreground lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base" value={selectedId} onChange={event => {
              const nextId = event.target.value;
              if (nextId === selectedId) return;
              const selectDocument = () => { onDirtyChange(false); setRelatedPreview(null); setPreviewedDocuments([]); setPackageSelection({ documents: [], attachments: [] }); setSignatureState(null); setResultPreview(null); setShowOriginal(false); setComposingNew(false); setSelectedId(nextId); };
              if (!overlay || overlay.confirmDismiss(selectDocument)) selectDocument();
            }}>
              <option value="">{tx("Выберите документ", "Dokument auswählen")}</option>
              {documents.map(row => <option key={row.id} value={row.id}>{signatureOptionName(row.auto_name || row.original_filename)} · v{row.version_number}{row.is_latest_version ? "" : tx(" · предыдущая версия", " · frühere Version")}</option>)}
            </NativeComboboxSelect>
          </label> : null}
        </> : null}
        {error ? <p role="alert" className="rounded-lg border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs leading-5 text-destructive">{tx("Не удалось загрузить документ. Повторите открытие окна.", "Dokument konnte nicht geladen werden. Öffnen Sie das Fenster erneut.")}</p> : null}
      </div> : null}
      {previewId ? <SignatureDocumentPreview key={previewId} documentId={previewId} packageDocuments={packageDocuments} onReady={handlePreviewReady} /> : null}
    </section>
    <section aria-label={tx("Подписание документа", "Dokument unterzeichnen")} className="min-w-0 space-y-4 bg-muted/10 p-3.5 pb-[max(1rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] lg:overflow-y-auto lg:overscroll-y-contain lg:[-webkit-overflow-scrolling:touch]">
    {selectedId ? <DocumentSignaturePanel key={selectedId} documentId={selectedId} prefillSignersFrom={selectedId === documentId ? prefillSignersFrom : undefined} onSent={onSent} previewReady={previewedDocuments.includes(selectedId)} previewedDocumentIds={previewedDocuments} onPreviewRelated={(id, kind) => setRelatedPreview({ id, kind })} onPackageSelectionChange={setPackageSelection} expanded onDirtyChange={onDirtyChange} onStateChange={receiveState} onPreviewResult={request => { setRelatedPreview(null); setResultPreview(request); setShowOriginal(false); }} onComposeNew={() => { setRelatedPreview(null); setComposingNew(true); setShowOriginal(true); setResultPreview(null); }} onDone={() => {
      clearApiCache("/documents");
      refreshSignatureSummaries();
      onDone?.();
    }} /> : null}
    </section>
  </div>;
}
