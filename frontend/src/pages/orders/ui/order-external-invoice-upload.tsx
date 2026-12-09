import { useRef, useState } from "react";
import {
  AlertTriangle,
  Building2,
  CheckCircle2,
  FileText,
  FileUp,
  LoaderCircle,
  RotateCcw,
  Sparkles,
  X,
} from "lucide-react";

import { Banner } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  importFieldsFromPreview,
  importFieldsWithDefaultCurrency,
  invoiceSourceCanSave,
  isInvoiceXml,
  normalizeInvoiceFile,
  type InvoiceImportFields,
  type InvoiceImportPreview,
} from "@/pages/invoices/model/import-model";

import type { ExternalInvoiceFormState } from "../model/types";

export const ORDER_INVOICE_ACCEPTED_TYPES =
  "application/pdf,image/png,image/jpeg,application/xml,text/xml,.xml";

const ALLOWED_NON_XML_MIME_TYPES = new Set([
  "application/pdf",
  "image/png",
  "image/jpeg",
]);

const RECOGNIZABLE_FIELD_KEYS: ReadonlyArray<keyof InvoiceImportFields> = [
  "supplier_name",
  "external_invoice_number",
  "invoice_date",
  "due_date",
  "amount_net",
  "amount_vat",
  "amount_gross",
  "currency",
];

export type OrderInvoiceProviderCandidate = {
  id: string;
  name: string;
};

export type OrderInvoiceFileValidation =
  | { ok: true; file: File }
  | { ok: false; reason: "type" | "size"; maxMb: number };

function normalizeProviderLookup(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replace(/\s+/g, " ");
}

export function validateOrderInvoiceFile(rawFile: File): OrderInvoiceFileValidation {
  const file = normalizeInvoiceFile(rawFile);
  const xml = isInvoiceXml(file);
  const maxMb = xml ? 5 : 25;
  if (!ALLOWED_NON_XML_MIME_TYPES.has(file.type) && !xml) {
    return { ok: false, reason: "type", maxMb };
  }
  if (file.size <= 0 || file.size > maxMb * 1024 * 1024) {
    return { ok: false, reason: "size", maxMb };
  }
  return { ok: true, file };
}

export function matchProviderBySupplierName<T extends OrderInvoiceProviderCandidate>(
  providers: readonly T[],
  supplierName: string | null | undefined,
): T | null {
  const normalizedTarget = normalizeProviderLookup(supplierName ?? "");
  if (!normalizedTarget) return null;

  const exact = providers.find(
    (provider) => normalizeProviderLookup(provider.name) === normalizedTarget,
  );
  if (exact) return exact;

  if (normalizedTarget.length < 4) return null;
  const partialMatches = providers.filter((provider) => {
    const normalizedName = normalizeProviderLookup(provider.name);
    return (
      normalizedName.length >= 4 &&
      (normalizedName.includes(normalizedTarget) ||
        normalizedTarget.includes(normalizedName))
    );
  });
  return partialMatches.length === 1 ? partialMatches[0] : null;
}

export function applyRecognizedInvoiceToOrderForm<
  TProvider extends OrderInvoiceProviderCandidate,
>(
  current: ExternalInvoiceFormState,
  preview: InvoiceImportPreview,
  providers: readonly TProvider[],
): {
  form: ExternalInvoiceFormState;
  matchedProvider: TProvider | null;
  supplierName: string;
  recognizedCount: number;
} {
  const extractedRaw = importFieldsFromPreview(preview);
  const extracted = importFieldsWithDefaultCurrency(extractedRaw);
  const supplierName = extracted.supplier_name.trim();
  const matchedProvider = matchProviderBySupplierName(providers, supplierName);
  const recognizedCount = RECOGNIZABLE_FIELD_KEYS.reduce(
    (count, key) => count + (extractedRaw[key].trim() ? 1 : 0),
    0,
  );

  const nextCurrency = extractedRaw.currency.trim()
    ? extractedRaw.currency.trim().toUpperCase()
    : current.currency.trim() || extracted.currency;

  const form: ExternalInvoiceFormState = {
    ...current,
    providerId: matchedProvider ? matchedProvider.id : current.providerId,
    externalInvoiceNumber:
      extracted.external_invoice_number.trim() || current.externalInvoiceNumber,
    invoiceDate: extracted.invoice_date.trim() || current.invoiceDate,
    dueDate: extracted.due_date.trim() || current.dueDate,
    amountNet: extracted.amount_net.trim() || current.amountNet,
    amountVat: extracted.amount_vat.trim() || current.amountVat,
    amountGross: extracted.amount_gross.trim() || current.amountGross,
    currency: nextCurrency,
  };

  return {
    form,
    matchedProvider,
    supplierName,
    recognizedCount,
  };
}

export function resolveExternalInvoiceSupplierName(
  form: Pick<ExternalInvoiceFormState, "providerId">,
  recognizedSupplierName: string,
): string | null {
  if (form.providerId.trim()) return null;
  const trimmed = recognizedSupplierName.trim();
  return trimmed ? trimmed : null;
}

export function buildOrderExternalInvoiceUploadFields(
  form: ExternalInvoiceFormState,
  providers: readonly OrderInvoiceProviderCandidate[],
  recognizedSupplierName: string,
): InvoiceImportFields {
  const selectedProvider = providers.find((provider) => provider.id === form.providerId);
  return {
    supplier_name: selectedProvider?.name.trim() || recognizedSupplierName.trim(),
    external_invoice_number: form.externalInvoiceNumber.trim(),
    invoice_date: form.invoiceDate.trim(),
    due_date: form.dueDate.trim(),
    amount_net: form.amountNet.trim(),
    amount_vat: form.amountVat.trim(),
    amount_gross: form.amountGross.trim(),
    currency: form.currency.trim().toUpperCase() || "EUR",
  };
}

export function formatOrderInvoiceFileSize(bytes: number, lang: Lang): string {
  const kbUnit = lang === "de" ? "KB" : "КБ";
  const mbUnit = lang === "de" ? "MB" : "МБ";
  if (bytes < 1024 * 1024) {
    return `${Math.max(1, Math.round(bytes / 1024))} ${kbUnit}`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1).replace(".", ",")} ${mbUnit}`;
}

export type OrderExternalInvoiceUploadProps = {
  lang: Lang;
  file: File | null;
  parsing: boolean;
  preview: InvoiceImportPreview | null;
  parseError: string | null;
  fileError: string | null;
  recognizedCount: number;
  recognizedSupplierName: string;
  matchedProviderName: string | null;
  disabled?: boolean;
  onSelectFile: (file: File) => void;
  onRetryParse: () => void;
  onClearFile: () => void;
};

export function OrderExternalInvoiceUpload({
  lang,
  file,
  parsing,
  preview,
  parseError,
  fileError,
  recognizedCount,
  recognizedSupplierName,
  matchedProviderName,
  disabled = false,
  onSelectFile,
  onRetryParse,
  onClearFile,
}: OrderExternalInvoiceUploadProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const inputRef = useRef<HTMLInputElement>(null);
  const [dragActive, setDragActive] = useState(false);

  const xmlInvalid = Boolean(
    file && !parsing && (preview?.structured?.import_allowed === false || (isInvoiceXml(file) && !invoiceSourceCanSave(file, preview))),
  );
  const noReadableText = Boolean(preview?.warnings.includes("no_readable_text"));
  const lowConfidence = Boolean(preview?.warnings.includes("low_ocr_confidence"));
  const partialExtraction = Boolean(preview && !preview.extraction_complete);

  const documentKindWarning =
    preview?.document_kind && preview.document_kind !== "invoice"
      ? ({
          receipt: tx(
            "Распознан чек или кассовый документ — проверьте реквизиты.",
            "Beleg oder Kassendokument erkannt – Angaben bitte prüfen.",
          ),
          cost_estimate: tx(
            "Распознана предварительная смета, а не финальный счёт.",
            "Kostenvoranschlag statt Schlussrechnung erkannt.",
          ),
          fee_agreement: tx(
            "Распознано соглашение о гонораре, а не финальный счёт.",
            "Honorarvereinbarung statt Schlussrechnung erkannt.",
          ),
          booking_confirmation: tx(
            "Распознано подтверждение бронирования, а не финальный счёт.",
            "Buchungsbestätigung statt Schlussrechnung erkannt.",
          ),
        } as const)[preview.document_kind]
      : null;

  const openPicker = () => {
    if (disabled || !inputRef.current) return;
    inputRef.current.value = "";
    inputRef.current.click();
  };

  return (
    <section
      data-testid="order-external-invoice-upload"
      className="rounded-lg border border-border/70 bg-card p-5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-foreground">
          <SectionHeading icon={FileUp}>
            {tx("Файл счёта и авто-распознавание", "Rechnungsdatei & automatische Erkennung")}
          </SectionHeading>
        </h2>
        <span className="text-xs text-muted-foreground">
          {tx("необязательно", "optional")}
        </span>
      </div>

      <input
        ref={inputRef}
        type="file"
        data-testid="order-external-invoice-file-input"
        aria-label={tx("Файл внешнего счёта", "Datei der externen Rechnung")}
        accept={ORDER_INVOICE_ACCEPTED_TYPES}
        disabled={disabled}
        className="sr-only"
        onChange={(event) => {
          const picked = event.target.files?.[0];
          if (picked) onSelectFile(picked);
          event.target.value = "";
        }}
      />

      <div className="mt-3 space-y-3">
        {!file ? (
          <button
            type="button"
            disabled={disabled}
            data-testid="order-external-invoice-dropzone"
            onClick={openPicker}
            onDragOver={(event) => {
              event.preventDefault();
              if (!disabled) setDragActive(true);
            }}
            onDragLeave={() => setDragActive(false)}
            onDrop={(event) => {
              event.preventDefault();
              setDragActive(false);
              if (disabled) return;
              const dropped = event.dataTransfer.files?.[0];
              if (dropped) onSelectFile(dropped);
            }}
            className={cn(
              "flex w-full flex-col items-center justify-center gap-1.5 rounded-lg border-2 border-dashed px-4 py-5 text-center transition-colors",
              dragActive
                ? "border-primary bg-primary/5"
                : "border-border/80 bg-muted/20 hover:bg-muted/40",
              disabled && "cursor-not-allowed opacity-60",
            )}
          >
            <FileUp aria-hidden="true" className="size-6 text-muted-foreground" />
            <span className="text-sm font-medium text-foreground">
              {tx(
                "Перетащите счёт сюда или выберите файл",
                "Rechnung hier ablegen oder Datei wählen",
              )}
            </span>
            <span className="text-xs text-muted-foreground">
              {tx(
                "PDF, PNG, JPG до 25 МБ · XML UBL/CII до 5 МБ — поля заполнятся автоматически",
                "PDF, PNG, JPG bis 25 MB · XML UBL/CII bis 5 MB – Felder werden automatisch ausgefüllt",
              )}
            </span>
          </button>
        ) : (
          <div className="space-y-2.5 rounded-lg border border-border bg-muted/15 p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-2.5">
                <FileText
                  aria-hidden="true"
                  className="size-4 shrink-0 text-muted-foreground"
                />
                <div className="min-w-0">
                  <p className="truncate text-sm font-medium text-foreground">
                    {file.name}
                  </p>
                  <p className="text-xs text-muted-foreground">
                    {formatOrderInvoiceFileSize(file.size, lang)}
                  </p>
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={disabled}
                  onClick={openPicker}
                >
                  <FileUp className="size-3.5" />
                  {tx("Заменить", "Ersetzen")}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="order-external-invoice-clear-file"
                  disabled={disabled}
                  onClick={onClearFile}
                  aria-label={tx("Убрать файл", "Datei entfernen")}
                >
                  <X className="size-3.5" />
                  {tx("Убрать", "Entfernen")}
                </Button>
              </div>
            </div>

            {parsing ? (
              <div
                data-testid="order-external-invoice-parsing"
                className="flex items-center gap-2 rounded-md border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs font-medium text-sky-900 dark:border-sky-900 dark:bg-sky-950/30 dark:text-sky-200"
              >
                <LoaderCircle aria-hidden="true" className="size-3.5 shrink-0 animate-spin" />
                <span>{tx("Распознаём счёт…", "Rechnung wird erkannt…")}</span>
              </div>
            ) : null}

            {!parsing && parseError ? (
              <div
                data-testid="order-external-invoice-parse-error"
                className={cn(
                  "flex flex-wrap items-start justify-between gap-2 rounded-md border px-3 py-2 text-xs",
                  xmlInvalid
                    ? "border-destructive/40 bg-destructive/10 text-destructive"
                    : "border-amber-200 bg-amber-50/80 text-amber-900 dark:border-amber-900 dark:bg-amber-950/30 dark:text-amber-200",
                )}
              >
                <div className="flex min-w-0 items-start gap-2">
                  <AlertTriangle aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                  <span className="min-w-0 leading-5">{parseError}</span>
                </div>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={disabled}
                  onClick={onRetryParse}
                  className="h-7 shrink-0 bg-background text-xs"
                >
                  <RotateCcw className="size-3" />
                  {tx("Повторить", "Erneut prüfen")}
                </Button>
              </div>
            ) : null}

            {!parsing && !parseError && preview ? (
              <div
                data-testid="order-external-invoice-recognized"
                className="space-y-2"
              >
                {preview.structured?.import_allowed === false ? (
                  <Banner tone="error" withIcon>
                    {tx(
                      "Этот XML-файл не прошёл проверку и не может быть сохранён. Выберите другой файл.",
                      "Diese XML-Datei hat die Prüfung nicht bestanden und kann nicht gespeichert werden. Bitte eine andere Datei wählen.",
                    )}
                  </Banner>
                ) : (
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Badge
                      variant="outline"
                      className={cn(
                        "gap-1 rounded-full text-xs",
                        recognizedCount > 0 && !noReadableText && !lowConfidence && !partialExtraction
                          ? "border-emerald-200 bg-emerald-50 text-emerald-800 dark:border-emerald-900 dark:bg-emerald-950/40 dark:text-emerald-200"
                          : "border-amber-200 bg-amber-50 text-amber-900 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200",
                      )}
                    >
                      {recognizedCount > 0 && !noReadableText && !lowConfidence && !partialExtraction ? (
                        <CheckCircle2 aria-hidden="true" className="size-3" />
                      ) : (
                        <Sparkles aria-hidden="true" className="size-3" />
                      )}
                      {noReadableText || recognizedCount === 0
                        ? tx(
                            "Текст не распознан — заполните поля вручную",
                            "Text nicht erkannt – Angaben manuell eintragen",
                          )
                        : tx(
                            `Распознано полей: ${recognizedCount} — проверьте данные`,
                            `${recognizedCount} Felder erkannt – Angaben prüfen`,
                          )}
                    </Badge>

                    {matchedProviderName ? (
                      <Badge
                        variant="outline"
                        className="gap-1 rounded-full border-emerald-200 bg-emerald-50/70 text-xs text-emerald-800 dark:border-emerald-900 dark:bg-emerald-950/30 dark:text-emerald-200"
                      >
                        <Building2 aria-hidden="true" className="size-3" />
                        {tx(
                          `Клиника: ${matchedProviderName}`,
                          `Klinik: ${matchedProviderName}`,
                        )}
                      </Badge>
                    ) : recognizedSupplierName.trim() ? (
                      <Badge
                        variant="outline"
                        className="gap-1 rounded-full border-border bg-background text-xs text-muted-foreground"
                      >
                        <Building2 aria-hidden="true" className="size-3" />
                        {tx(
                          `Поставщик из файла: ${recognizedSupplierName.trim()}`,
                          `Lieferant aus Datei: ${recognizedSupplierName.trim()}`,
                        )}
                      </Badge>
                    ) : null}
                  </div>
                )}

                {documentKindWarning ? (
                  <p className="text-xs text-amber-800 dark:text-amber-300">
                    {documentKindWarning}
                  </p>
                ) : null}
                {lowConfidence || partialExtraction ? (
                  <p className="text-xs text-amber-800 dark:text-amber-300">
                    {partialExtraction
                      ? tx(
                          "Не весь документ удалось прочитать — сверьте суммы и даты с оригиналом.",
                          "Das Dokument konnte nicht vollständig gelesen werden – Beträge und Daten mit dem Original abgleichen.",
                        )
                      : tx(
                          "Часть текста распознана с низкой уверенностью — проверьте суммы и даты.",
                          "Ein Teil des Textes wurde unsicher erkannt – Beträge und Daten bitte prüfen.",
                        )}
                  </p>
                ) : null}
              </div>
            ) : null}
          </div>
        )}

        {fileError ? (
          <Banner tone="error" withIcon>
            {fileError}
          </Banner>
        ) : null}
      </div>
    </section>
  );
}
