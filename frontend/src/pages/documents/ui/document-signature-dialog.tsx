import { useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { FileCheck2, FileText, LoaderCircle, PenTool, ScanText } from "lucide-react";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { OverlayDirtyContext } from "@/components/ui/dismissal-guard";
import { HeadingMarker, SectionHeading } from "@/components/ui/section-heading";
import { apiFetch, clearApiCache } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import type { DocumentItem } from "../model/types";
import { DocumentSignaturePanel, type PackagePreviewSelection } from "./document-signature-panel";
import { SignatureDocumentPreview, type SignaturePreviewSource } from "./signature-document-preview";
import { refreshSignatureSummaries } from "../data/use-signature-summary";
import type { SignatureRequest, SignatureState } from "../data/document-signature-api";
import { isClientSignableDocument } from "./signature-status";

export type DocumentSignatureScope = {
  patientId?: string | null;
  orderId?: string | null;
  leadId?: string | null;
};

function signatureOptionName(name: string | null | undefined): string {
  return (name ?? "").replace(/\b(\d{4})-(\d{2})-(\d{2})\b/g, "$3.$2.$1");
}

type DocumentSignatureDialogProps = {
  documentId?: string;
  scope?: DocumentSignatureScope;
  title: string;
  label: string;
  prefillSignersFrom?: string;
  headerExtra?: ReactNode;
  dirty: boolean;
  onDirtyChange: (dirty: boolean) => void;
  onOpenChange: (open: boolean) => void;
  onSent: (testMode: boolean) => void;
  onDone: () => void;
};

export function DocumentSignatureDialog({
  documentId,
  scope,
  title,
  label,
  prefillSignersFrom,
  headerExtra,
  dirty,
  onDirtyChange,
  onOpenChange,
  onSent,
  onDone,
}: DocumentSignatureDialogProps) {
  return (
    <Dialog open onOpenChange={onOpenChange} dirty={dirty}>
      <DialogContent
        className="grid h-[min(940px,calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom)))] max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-auto max-w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] grid-cols-1 grid-rows-[auto_minmax(0,1fr)] gap-0 overflow-hidden rounded-xl p-0 sm:pb-0 sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),940px)] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:w-[min(96vw,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))] sm:max-w-[1480px]"
        onClick={(event) => event.stopPropagation()}
        onDoubleClick={(event) => event.stopPropagation()}
        onKeyDown={(event) => {
          if (["Enter", " ", "ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
            event.stopPropagation();
          }
        }}
      >
        <DialogHeader className="border-b border-border/70 px-5 py-4 pr-14">
          <DialogTitle>
            <SectionHeading icon={PenTool}>{label}</SectionHeading>
          </DialogTitle>
          <DialogDescription className="wrap-anywhere text-xs">{title}</DialogDescription>
          {headerExtra ? (
            <div className="flex flex-wrap items-center gap-2 pt-1">{headerExtra}</div>
          ) : null}
        </DialogHeader>
        <SignatureWorkspace
          key={documentId ?? `${scope?.patientId}:${scope?.orderId}:${scope?.leadId}`}
          documentId={documentId}
          scope={scope}
          title={title}
          prefillSignersFrom={prefillSignersFrom}
          onDirtyChange={onDirtyChange}
          onSent={onSent}
          onDone={onDone}
        />
      </DialogContent>
    </Dialog>
  );
}

function SignatureWorkspace({
  documentId,
  scope,
  title,
  prefillSignersFrom,
  onDone,
  onDirtyChange,
  onSent,
}: {
  documentId?: string;
  scope?: DocumentSignatureScope;
  title: string;
  prefillSignersFrom?: string;
  onDone?: () => void;
  onDirtyChange: (dirty: boolean) => void;
  onSent: (testMode: boolean) => void;
}) {
  const { lang } = useLang();
  const overlay = useContext(OverlayDirtyContext);
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [documents, setDocuments] = useState<DocumentItem[]>([]);
  const [informationalOnly, setInformationalOnly] = useState(false);
  const [selectedId, setSelectedId] = useState(documentId ?? "");
  const [loading, setLoading] = useState(!documentId);
  const [error, setError] = useState(false);
  const [relatedPreview, setRelatedPreview] = useState<{
    id: string;
    kind: "signing" | "review";
  } | null>(null);
  const [previewedDocuments, setPreviewedDocuments] = useState<string[]>([]);
  const [packageSelection, setPackageSelection] = useState<PackagePreviewSelection>({
    documents: [],
    attachments: [],
  });
  const handlePreviewReady = useCallback((id: string) => {
    if (id) {
      setPreviewedDocuments((current) =>
        current.includes(id) ? current : [...current, id],
      );
    }
  }, []);
  const [signatureState, setSignatureState] = useState<SignatureState | null>(null);
  const [resultPreview, setResultPreview] = useState<SignatureRequest | null>(null);
  const [showOriginal, setShowOriginal] = useState(false);
  const [composingNew, setComposingNew] = useState(false);
  const lastResult = useRef<string | null>(null);
  const receiveState = useCallback((next: SignatureState) => {
    const resultId = next.requests[0]?.result_document_id ?? null;
    if (resultId && resultId !== lastResult.current) {
      setResultPreview(null);
      setShowOriginal(false);
      setComposingNew(false);
    }
    lastResult.current = resultId;
    setSignatureState(next);
  }, []);
  const latestResult = signatureState?.requests[0]?.result_document_id
    ? signatureState.requests[0]
    : null;
  const availableResult = resultPreview ?? latestResult;
  const displayedResult = showOriginal ? null : availableResult;
  const originalId = composingNew
    ? selectedId
    : availableResult?.source_document_id ?? selectedId;
  const previewId =
    relatedPreview?.id ??
    displayedResult?.result_document_id ??
    (showOriginal ? originalId : selectedId);
  const patientId = scope?.patientId;
  const orderId = scope?.orderId;
  const leadId = scope?.leadId;

  useEffect(() => {
    if (documentId) return;
    const controller = new AbortController();
    const { signal } = controller;
    const params = new URLSearchParams();
    if (patientId) params.set("patient_id", patientId);
    if (orderId) params.set("order_id", orderId);
    if (leadId) params.set("lead_id", leadId);
    void apiFetch<DocumentItem[]>(`/documents?${params}`, {
      forceFresh: true,
      signal,
    })
      .then((rows) => {
        if (signal.aborted) return;
        const pdfs = rows.filter(
          (row) =>
            row.has_stored_file &&
            row.mime_type?.split(";", 1)[0]?.trim().toLowerCase() === "application/pdf",
        );
        const signable = pdfs.filter(isClientSignableDocument);
        setDocuments(signable);
        setInformationalOnly(pdfs.length > 0 && signable.length === 0);
      })
      .catch(() => {
        if (!signal.aborted) setError(true);
      })
      .finally(() => {
        if (!signal.aborted) setLoading(false);
      });
    return () => {
      controller.abort();
    };
  }, [documentId, patientId, orderId, leadId]);

  const selectedTitle = documentId
    ? title
    : documents.find((row) => row.id === selectedId)?.auto_name ?? title;
  const signingMembers = packageSelection.documents
    .filter((row) => row.id !== selectedId)
    .map((row) => ({ id: row.id, title: row.title, kind: "signing" as const }));
  const reviewAttachments = packageSelection.attachments.map((row) => ({
    id: row.id,
    title: row.title,
    kind: "review" as const,
  }));
  const packageDocuments: SignaturePreviewSource[] =
    !relatedPreview &&
    previewId === selectedId &&
    (!availableResult || composingNew) &&
    (signingMembers.length > 0 || reviewAttachments.length > 0)
      ? [
          { id: selectedId, title: selectedTitle, kind: "signing" },
          ...signingMembers,
          ...reviewAttachments,
        ]
      : [];
  const hasPackage = signingMembers.length > 0 || reviewAttachments.length > 0;
  return (
    <div className="grid min-h-0 grid-cols-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] lg:grid-cols-[minmax(0,1.1fr)_minmax(26rem,0.9fr)] lg:overflow-hidden">
      <section
        aria-label={tx("Документ для подписи", "Dokument zur Unterschrift")}
        className="flex min-h-[16rem] min-w-0 flex-col border-b border-border/70 bg-muted/15 sm:min-h-[20rem] lg:min-h-0 lg:border-r lg:border-b-0"
      >
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-border/60 bg-card px-4 py-3">
          <AdminSectionTitle icon={ScanText}>
            {relatedPreview?.kind === "review"
              ? tx("Приложение для ознакомления", "Anlage zur Kenntnisnahme")
              : relatedPreview?.kind === "signing"
                ? tx("Документ пакета на подпись", "Dokument des Signaturpakets")
                : displayedResult
                  ? `${displayedResult.test_mode ? "TEST · " : ""}${tx("Подписанный PDF", "Signiertes PDF")}`
                  : packageDocuments.length > 1
                    ? `${tx("Пакет на подпись", "Signaturpaket")} · ${packageDocuments.length} PDF`
                    : tx("Документ для подписи", "Dokument zur Unterschrift")}
          </AdminSectionTitle>
          {relatedPreview ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() => setRelatedPreview(null)}
            >
              {hasPackage
                ? tx("Ко всему пакету", "Zum gesamten Paket")
                : tx("К основному документу", "Zum Hauptdokument")}
            </Button>
          ) : null}
          {availableResult && !relatedPreview ? (
            <div
              className="flex w-fit max-w-full flex-wrap gap-1 rounded-xl border border-border/60 bg-card p-1"
              role="group"
              aria-label={tx("Версия PDF", "PDF-Version")}
            >
              <Button
                type="button"
                size="sm"
                variant="ghost"
                data-workspace-tab
                aria-pressed={!displayedResult}
                onClick={() => setShowOriginal(true)}
              >
                <FileText aria-hidden="true" />
                {tx("Исходный PDF", "Original-PDF")}
                {!displayedResult && <HeadingMarker />}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="ghost"
                data-workspace-tab
                aria-pressed={!!displayedResult}
                onClick={() => setShowOriginal(false)}
              >
                <FileCheck2 aria-hidden="true" />
                {availableResult.test_mode ? "TEST · " : ""}
                {tx("Подписанный PDF", "Signiertes PDF")}
                {displayedResult && <HeadingMarker />}
              </Button>
            </div>
          ) : null}
        </div>
        {!documentId || error ? (
          <div className="space-y-3 p-4">
            {!documentId ? (
              <>
                {loading ? (
                  <p role="status" className="text-sm">
                    <LoaderCircle className="mr-2 inline size-4 animate-spin" />
                    {tx("Загрузка…", "Wird geladen…")}
                  </p>
                ) : null}
                {!loading && !error && documents.length === 0 ? (
                  <p className="text-sm" data-testid="signature-no-documents">
                    {informationalOnly
                      ? tx(
                          "Здесь пока есть только информационные документы — их не подписывают. Создайте договор, заказ или согласие: информационные документы уйдут вместе с ними как приложение для ознакомления.",
                          "Hier gibt es bisher nur Informationsdokumente – sie werden nicht unterschrieben. Erstellen Sie Vertrag, Auftrag oder Einwilligung: Die Informationsdokumente gehen als Anlage zur Kenntnisnahme mit.",
                        )
                      : tx(
                          "В этой карточке пока нет сохранённых PDF. Сначала создайте или загрузите документ.",
                          "In dieser Karte gibt es noch keine gespeicherten PDFs. Erstellen oder laden Sie zuerst ein Dokument hoch.",
                        )}
                  </p>
                ) : null}
                {documents.length > 0 ? (
                  <label className="grid gap-1.5 text-xs font-medium text-muted-foreground">
                    {tx("Выберите PDF", "PDF auswählen")}
                    <NativeComboboxSelect
                      className="h-10 bg-field text-base font-normal text-foreground lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
                      value={selectedId}
                      onChange={(event) => {
                        const nextId = event.target.value;
                        if (nextId === selectedId) return;
                        const selectDocument = () => {
                          onDirtyChange(false);
                          setRelatedPreview(null);
                          setPreviewedDocuments([]);
                          setPackageSelection({ documents: [], attachments: [] });
                          setSignatureState(null);
                          setResultPreview(null);
                          setShowOriginal(false);
                          setComposingNew(false);
                          setSelectedId(nextId);
                        };
                        if (!overlay || overlay.confirmDismiss(selectDocument)) {
                          selectDocument();
                        }
                      }}
                    >
                      <option value="">
                        {tx("Выберите документ", "Dokument auswählen")}
                      </option>
                      {documents.map((row) => (
                        <option key={row.id} value={row.id}>
                          {signatureOptionName(row.auto_name || row.original_filename)} · v
                          {row.version_number}
                          {row.is_latest_version
                            ? ""
                            : tx(" · предыдущая версия", " · frühere Version")}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </label>
                ) : null}
              </>
            ) : null}
            {error ? (
              <p
                role="alert"
                className="rounded-lg border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs leading-5 text-destructive"
              >
                {tx(
                  "Не удалось загрузить документ. Повторите открытие окна.",
                  "Dokument konnte nicht geladen werden. Öffnen Sie das Fenster erneut.",
                )}
              </p>
            ) : null}
          </div>
        ) : null}
        {previewId ? (
          <SignatureDocumentPreview
            key={previewId}
            documentId={previewId}
            packageDocuments={packageDocuments}
            onReady={handlePreviewReady}
          />
        ) : null}
      </section>
      <section
        aria-label={tx("Подписание документа", "Dokument unterzeichnen")}
        className="min-w-0 space-y-4 bg-muted/10 p-3.5 pb-[max(1rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] lg:overflow-y-auto lg:overscroll-y-contain lg:[-webkit-overflow-scrolling:touch]"
      >
        {selectedId ? (
          <DocumentSignaturePanel
            key={selectedId}
            documentId={selectedId}
            prefillSignersFrom={selectedId === documentId ? prefillSignersFrom : undefined}
            onSent={onSent}
            previewReady={previewedDocuments.includes(selectedId)}
            previewedDocumentIds={previewedDocuments}
            onPreviewRelated={(id, kind) => setRelatedPreview({ id, kind })}
            onPackageSelectionChange={setPackageSelection}
            expanded
            onDirtyChange={onDirtyChange}
            onStateChange={receiveState}
            onPreviewResult={(request) => {
              setRelatedPreview(null);
              setResultPreview(request);
              setShowOriginal(false);
            }}
            onComposeNew={() => {
              setRelatedPreview(null);
              setComposingNew(true);
              setShowOriginal(true);
              setResultPreview(null);
            }}
            onDone={() => {
              clearApiCache("/documents");
              refreshSignatureSummaries();
              onDone?.();
            }}
          />
        ) : null}
      </section>
    </div>
  );
}

export default DocumentSignatureDialog;
