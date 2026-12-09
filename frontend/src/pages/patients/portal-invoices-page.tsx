import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { PortalInfoRow as InfoRow, PortalListItem as ListItem, PortalStatCard as StatCard, PortalSection as Section, PortalDateChip } from "./ui/portal-page-layout";
import { startTransition, useEffect, useMemo, useReducer, useState, type FormEvent, type ReactNode } from "react";
import {
  Bell,
  ChevronDown,
  ChevronRight,
  CreditCard,
  Download,
  FileCheck,
  FileMinus,
  History,
  ListOrdered,
  LoaderCircle,
  ReceiptText,
  RefreshCw,
  Undo2,
  Upload,
  Wallet,
  X,
} from "lucide-react";

import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { StaffLink } from "@/components/staff-link";
import { Button, buttonVariants } from "@/components/ui/button";
import { FilePicker } from "@/components/ui/file-picker";
import { Dialog } from "@/components/ui/dialog";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Banner,
  CountBadge,
  EmptyCell,
  Field,
  inputClass,
  PageHeader,
  StatusBadge,
  SuccessBanner,
  TabLoader,
  textareaClass,
  tokens,
  type StatusTone,
} from "@/components/ui-shell";
import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import { clearApiCache } from "@/lib/api";
import { MollieMark, PaymentMethodWithMark } from "@/components/mollie-mark";
import { useLang } from "@/lib/i18n";
import { normalizePortalLang, portalText, usePortalLang, type PortalLang } from "@/lib/portal-i18n";
import { invoiceDisplayQuoteNumber } from "@/pages/invoices/model/invoice-model";
import type { InvoiceItem } from "@/pages/invoices/model/types";
import { useRealtimeSubscription } from "@/lib/realtime";
import {
  fetchPortalAccountStatement,
  fetchPortalInvoiceDetail,
  fetchPortalInvoiceCreditNotes,
  fetchPortalInvoicePayments,
  fetchPortalInvoiceRefunds,
  fetchPortalInvoiceDunningLetters,
  fetchPortalInvoices,
  fetchPortalMolliePaymentStatus,
  startPortalMolliePayment,
  uploadPortalPaymentProof,
} from "@/pages/patients/data/portal-api";
import {
  downloadPortalCreditNotePdf,
  downloadPortalStornoPdf,
  downloadPortalInvoicePdf,
  downloadPortalDunningLetter,
  openPortalInvoicePdf,
  portalInvoiceHasStornoDocument,
  portalInvoiceIsThirdParty,
  portalInvoiceLineFigures,
  portalInvoiceNeedsNoPaymentProof,
  portalInvoiceNeedsPaymentProof,
  portalInvoiceNothingToPay,
  portalInvoiceShownStatus,
  portalInvoicePaidByRepresentative,
  portalMollieReturnNotice,
  portalThirdPartyPayerLabel,
  portalOwnOpenBalances,
  portalStatementAvailableCredit,
  portalStatementOpenAmount,
  portalStatementSettled,
  portalStatementSplit,
  usePortalLabels,
} from "@/pages/patients/model/portal-shared";
import type {
  PortalAccountStatement,
  PortalDunningLetter,
  PortalInvoiceItem,
  PortalInvoiceCreditNoteTransaction,
  PortalInvoiceLineItem,
  PortalInvoicePaymentTransaction,
  PortalInvoiceRefundTransaction,
  PortalMollieStatus,
} from "@/pages/patients/model/portal-shared";
import { cn } from "@/lib/utils";
import {
  PORTAL_UPLOAD_ACCEPT,
  portalUploadProblem,
  type PortalUploadProblem,
} from "./model/portal-upload-types";

function invoiceAmountsVisible(invoice: PortalInvoiceItem) {
  return invoice.portal_visibility?.amounts_visible_to_patient ?? true;
}

function invoicePdfVisible(invoice: PortalInvoiceItem) {
  return invoice.portal_visibility?.pdf_visible_to_patient ?? true;
}

function invoiceTypeBadgeTone(invoiceType: string): StatusTone {
  if (invoiceType === "advance") return "brand";
  if (invoiceType === "interim") return "info";
  if (invoiceType === "final") return "success";
  return "neutral";
}

export function portalPaymentMethodLabel(method: string, lang: PortalLang | string) {
  const normalized = normalizePortalLang(lang, "ru");
  const labels: Record<string, Record<PortalLang, string>> = {
    mollie: { de: "Online", ru: "Онлайн", en: "Online", es: "En línea" },
    bank_transfer: { de: "Überweisung", ru: "Банковский перевод", en: "Bank transfer", es: "Transferencia bancaria" },
    card: { de: "Karte", ru: "Карта", en: "Card", es: "Tarjeta" },
    cash: { de: "Bar", ru: "Наличные", en: "Cash", es: "Efectivo" },
    direct_debit: { de: "Lastschrift", ru: "Прямое списание", en: "Direct debit", es: "Domiciliación bancaria" },
    cheque: { de: "Scheck", ru: "Чек", en: "Cheque", es: "Cheque" },
    other: { de: "Sonstige", ru: "Другое", en: "Other", es: "Otro" },
    legacy_import: { de: "Übernommener Bestand", ru: "Перенесённый остаток", en: "Carried-over balance", es: "Saldo transferido" },
    // Credit moved between two invoices of the patient (QA 2026-11-10, D-10).
    credit_transfer: {
      de: "Guthabenumbuchung zwischen Rechnungen",
      ru: "Перенос переплаты между счетами",
      en: "Credit transfer between invoices",
      es: "Transferencia de saldo a favor entre facturas",
    },
  };
  const label = labels[method];
  return label ? label[normalized] : method;
}

/** The credit note behind a lower total: the statement above shows the invoice's full amount (QA 2026-11-01 E10). */
export function portalInvoiceCreditLine(
  invoice: { total_gross?: unknown; credited_amount?: unknown; currency?: string | null },
  lang: PortalLang | string,
  formatAmount: (value: unknown, currency?: string) => string,
) {
  const credited = Number(invoice.credited_amount ?? 0);
  if (credited <= 0) return "";
  const gross = formatAmount(Number(invoice.total_gross ?? 0), invoice.currency ?? undefined);
  const credit = formatAmount(credited, invoice.currency ?? undefined);
  return portalText(lang, {
    de: `${gross} abzgl. Gutschrift ${credit}`,
    ru: `${gross} минус кредит-нота ${credit}`,
    en: `${gross} less credit note ${credit}`,
    es: `${gross} menos nota de abono ${credit}`,
  });
}

/** The list's total after credit notes, as staff see it (doc 8.1): a credited invoice is not 1.000 € open to read. */
function portalInvoiceNetTotal(invoice: { total_gross?: unknown; credited_amount?: unknown }) {
  return Number(invoice.total_gross ?? 0) - Number(invoice.credited_amount ?? 0);
}

export function portalAccountStateLabel(state: string, lang: PortalLang | string) {
  const normalized = normalizePortalLang(lang, "ru");
  const labels: Record<string, Record<PortalLang, string>> = {
    paid: { de: "Bezahlt", ru: "Оплачено", en: "Paid", es: "Pagado" },
    credited: { de: "Gutgeschrieben", ru: "Закрыт кредит-нотой", en: "Credited", es: "Abonado" },
    partially_paid: { de: "Teilweise bezahlt", ru: "Частично оплачено", en: "Partially paid", es: "Pagado parcialmente" },
    unpaid: { de: "Nicht bezahlt", ru: "Не оплачено", en: "Unpaid", es: "Sin pagar" },
    amount_hidden: {
      de: "Betrag nicht freigegeben",
      ru: "Сумма не открыта для просмотра",
      en: "Amount hidden",
      es: "Importe oculto",
    },
    invoice_adjustment: {
      de: "Rechnung korrigiert",
      ru: "Счёт скорректирован",
      en: "Invoice adjusted",
      es: "Factura ajustada",
    },
  };
  const label = labels[state];
  return label ? label[normalized] : state;
}

function portalUploadProblemMessage(problem: PortalUploadProblem, lang: PortalLang): string {
  switch (problem) {
    case "type":
      return portalText(lang, {
        de: "Dieses Dateiformat wird nicht unterstützt.",
        ru: "Этот формат файла не поддерживается.",
        en: "This file format is not supported.",
        es: "Este formato de archivo no es compatible.",
      });
    case "empty":
      return portalText(lang, {
        de: "Die ausgewählte Datei ist leer.",
        ru: "Выбранный файл пуст.",
        en: "The selected file is empty.",
        es: "El archivo seleccionado está vacío.",
      });
    case "size":
      return portalText(lang, {
        de: "Die Datei ist zu groß (max. 25 MB).",
        ru: "Файл слишком большой (макс. 25 МБ).",
        en: "The file is too large (max. 25 MB).",
        es: "El archivo es demasiado grande (máx. 25 MB).",
      });
  }
}

export function portalInvoicesText(lang: PortalLang) {
  return {
    myInvoices: portalText(lang, { de: "Meine Rechnungen", ru: "Мои счета", en: "My invoices", es: "Mis facturas" }),
    openDocuments: portalText(lang, { de: "Dokumente öffnen", ru: "Открыть документы", en: "Open documents", es: "Abrir documentos" }),
    refresh: portalText(lang, { de: "Aktualisieren", ru: "Обновить", en: "Refresh", es: "Actualizar" }),
    visibleInvoices: portalText(lang, { de: "Sichtbare Rechnungen", ru: "Доступные счета", en: "Visible invoices", es: "Facturas visibles" }),
    outstandingBalance: portalText(lang, { de: "Offener Saldo", ru: "Открытый баланс", en: "Outstanding balance", es: "Saldo pendiente" }),
    partlyHidden: portalText(lang, { de: "Teilweise ausgeblendet", ru: "Часть данных скрыта", en: "Partially hidden", es: "Parcialmente oculto" }),
    missingPaymentProof: portalText(lang, { de: "Ohne Zahlungsnachweis", ru: "Без подтверждения оплаты", en: "Missing payment proof", es: "Sin comprobante de pago" }),
    overdueCount: portalText(lang, { de: "{count} überfällig", ru: "Просрочено: {count}", en: "{count} overdue", es: "{count} vencidas" }),
    noInvoicesReleasedYet: portalText(lang, { de: "Noch keine Rechnungen freigegeben", ru: "Счета пока не открыты", en: "No invoices released yet", es: "Aún no hay facturas publicadas" }),
    billingSnapshotsHint: portalText(lang, {
      de: "Rechnungen erscheinen hier, sobald sie für das Patientenportal freigegeben wurden.",
      ru: "Счета появятся здесь сразу после публикации для личного кабинета.",
      en: "Invoices will appear here once they have been released to your patient portal.",
      es: "Las facturas aparecerán aquí en cuanto se publiquen en su portal del paciente.",
    }),
    invoiceOrderCol: portalText(lang, { de: "Rechnung / Auftrag", ru: "Счёт / заказ", en: "Invoice / Order", es: "Factura / Pedido" }),
    issued: portalText(lang, { de: "Ausgestellt", ru: "Выставлен", en: "Issued", es: "Emitida" }),
    status: portalText(lang, { de: "Status", ru: "Статус", en: "Status", es: "Estado" }),
    type: portalText(lang, { de: "Typ", ru: "Тип", en: "Type", es: "Tipo" }),
    total: portalText(lang, { de: "Gesamt", ru: "Всего", en: "Total", es: "Total" }),
    open: portalText(lang, { de: "Offen", ru: "Открыто", en: "Open", es: "Pendiente" }),
    paymentProof: portalText(lang, { de: "Zahlungsnachweis", ru: "Подтверждение оплаты", en: "Payment proof", es: "Comprobante de pago" }),
    hidden: portalText(lang, { de: "Ausgeblendet", ru: "Скрыто", en: "Hidden", es: "Oculto" }),
    uploaded: portalText(lang, { de: "Hochgeladen", ru: "Загружено", en: "Uploaded", es: "Subido" }),
    notUploaded: portalText(lang, { de: "Nicht hochgeladen", ru: "Не загружено", en: "Not uploaded", es: "No subido" }),
    notSet: portalText(lang, { de: "Nicht angegeben", ru: "Не указано", en: "Not set", es: "Sin especificar" }),
    invoiceDetail: portalText(lang, { de: "Rechnungsdetails", ru: "Детали счёта", en: "Invoice details", es: "Detalles de la factura" }),
    loadingInvoiceDetail: portalText(lang, { de: "Rechnungsdetails werden geladen…", ru: "Загружаем детали счёта…", en: "Loading invoice details…", es: "Cargando detalles de la factura…" }),
    chooseInvoiceCard: portalText(lang, { de: "Wählen Sie eine Rechnung aus, um Details zu sehen.", ru: "Выберите счёт, чтобы открыть детали.", en: "Select an invoice to view details.", es: "Seleccione una factura para ver los detalles." }),
    close: portalText(lang, { de: "Schließen", ru: "Закрыть", en: "Close", es: "Cerrar" }),
    invoiceOverview: portalText(lang, { de: "Rechnungsübersicht", ru: "Обзор счёта", en: "Invoice overview", es: "Resumen de la factura" }),
    previewPdf: portalText(lang, { de: "PDF ansehen", ru: "Открыть PDF", en: "View PDF", es: "Ver PDF" }),
    downloadPdf: portalText(lang, { de: "PDF herunterladen", ru: "Скачать PDF", en: "Download PDF", es: "Descargar PDF" }),
    stornoPdf: portalText(lang, { de: "Stornorechnung PDF", ru: "Сторно PDF", en: "Cancellation PDF", es: "PDF de anulación" }),
    issuedAt: portalText(lang, { de: "Ausstellungsdatum", ru: "Дата выставления", en: "Issue date", es: "Fecha de emisión" }),
    dueDate: portalText(lang, { de: "Fällig am", ru: "Срок оплаты", en: "Due date", es: "Fecha de vencimiento" }),
    order: portalText(lang, { de: "Auftrag", ru: "Заказ", en: "Order", es: "Pedido" }),
    quote: portalText(lang, { de: "Kostenvoranschlag", ru: "Смета", en: "Cost estimate", es: "Presupuesto" }),
    totalGross: portalText(lang, { de: "Gesamtbetrag", ru: "Итого брутто", en: "Total gross", es: "Importe total" }),
    openBalance: portalText(lang, { de: "Offener Betrag", ru: "Остаток к оплате", en: "Open balance", es: "Importe pendiente" }),
    amountToPay: portalText(lang, { de: "Noch zu zahlen", ru: "К оплате", en: "Amount to pay", es: "Importe a pagar" }),
    creditNotesTitle: portalText(lang, { de: "Gutschriften", ru: "Кредит-ноты", en: "Credit notes", es: "Notas de abono" }),
    creditNotePdf: portalText(lang, { de: "Korrektur PDF", ru: "PDF корректировки", en: "Credit note PDF", es: "PDF de abono" }),
    creditNotePdfError: portalText(lang, { de: "Korrektur-PDF konnte nicht geladen werden.", ru: "Не удалось скачать PDF корректировки.", en: "Failed to download credit note PDF.", es: "No se pudo descargar el PDF de la nota de abono." }),
    paymentHistory: portalText(lang, { de: "Zahlungshistorie", ru: "История оплат", en: "Payment history", es: "Historial de pagos" }),
    noPayments: portalText(lang, { de: "Noch keine Zahlungen verbucht.", ru: "Оплаты пока не зарегистрированы.", en: "No payments recorded yet.", es: "Aún no hay pagos registrados." }),
    paymentReceived: portalText(lang, { de: "Zahlung eingegangen", ru: "Оплата получена", en: "Payment received", es: "Pago recibido" }),
    paymentReversal: portalText(lang, { de: "Zahlung storniert", ru: "Отмена оплаты", en: "Payment reversal", es: "Anulación de pago" }),
    paymentReversed: portalText(lang, { de: "Storniert", ru: "Отменено", en: "Reversed", es: "Anulado" }),
    paymentReference: portalText(lang, { de: "Referenz", ru: "Назначение / референс", en: "Reference", es: "Referencia" }),
    uploadProofHint: portalText(lang, {
      de: "Laden Sie einen Überweisungsbeleg oder eine Zahlungsbestätigung hoch, sobald Sie gezahlt haben.",
      ru: "Загрузите квитанцию о переводе или подтверждение оплаты после перечисления средств.",
      en: "Upload a bank transfer receipt or payment confirmation once you have sent the payment.",
      es: "Suba un justificante de transferencia o confirmación de pago una vez realizada la transferencia.",
    }),
    uploadPaymentProof: portalText(lang, { de: "Zahlungsnachweis hochladen", ru: "Загрузить подтверждение оплаты", en: "Upload payment proof", es: "Subir comprobante de pago" }),
    uploadedProofs: portalText(lang, { de: "Hochgeladene Nachweise", ru: "Загружено подтверждений", en: "Uploaded proofs", es: "Comprobantes subidos" }),
    latestUpload: portalText(lang, { de: "Letzter Upload", ru: "Последняя загрузка", en: "Latest upload", es: "Última subida" }),
    lineItems: portalText(lang, { de: "Rechnungspositionen", ru: "Позиции счёта", en: "Line items", es: "Conceptos de la factura" }),
    noLineItems: portalText(lang, { de: "Keine Rechnungspositionen verfügbar.", ru: "Позиции счёта недоступны.", en: "No line items available.", es: "No hay conceptos disponibles." }),
    cancel: portalText(lang, { de: "Abbrechen", ru: "Отмена", en: "Cancel", es: "Cancelar" }),
    sendProof: portalText(lang, { de: "Nachweis senden", ru: "Отправить подтверждение", en: "Send proof", es: "Enviar comprobante" }),
    file: portalText(lang, { de: "Datei", ru: "Файл", en: "File", es: "Archivo" }),
    note: portalText(lang, { de: "Notiz", ru: "Комментарий", en: "Note", es: "Nota" }),
    notePlaceholder: portalText(lang, {
      de: "Optional: Verwendungszweck, Zahlungsdatum oder Hinweis",
      ru: "Необязательно: назначение платежа, дата перевода или пояснение",
      en: "Optional: transfer reference, payment date, or note",
      es: "Opcional: concepto de transferencia, fecha de pago o aclaración",
    }),
    chooseFileFirst: portalText(lang, { de: "Bitte zuerst eine Datei auswählen.", ru: "Сначала выберите файл.", en: "Please choose a file first.", es: "Seleccione primero un archivo." }),
    proofUploadedNotice: portalText(lang, {
      de: "Zahlungsnachweis wurde für das Abrechnungsteam hochgeladen.",
      ru: "Подтверждение оплаты загружено для отдела биллинга.",
      en: "Payment proof has been uploaded for the billing team.",
      es: "El comprobante de pago se ha subido para el equipo de facturación.",
    }),
    failedToLoadInvoices: portalText(lang, { de: "Rechnungen konnten nicht geladen werden.", ru: "Не удалось загрузить счета.", en: "Failed to load invoices.", es: "No se pudieron cargar las facturas." }),
    failedToLoadDetail: portalText(lang, { de: "Rechnungsdetails konnten nicht geladen werden.", ru: "Не удалось загрузить детали счёта.", en: "Failed to load invoice details.", es: "No se pudieron cargar los detalles de la factura." }),
    failedToOpenPdf: portalText(lang, { de: "Rechnungs-PDF konnte nicht geöffnet werden.", ru: "Не удалось открыть PDF счёта.", en: "Failed to open invoice PDF.", es: "No se pudo abrir el PDF de la factura." }),
    failedToDownloadPdf: portalText(lang, { de: "Rechnungs-PDF konnte nicht heruntergeladen werden.", ru: "Не удалось скачать PDF счёта.", en: "Failed to download invoice PDF.", es: "No se pudo descargar el PDF de la factura." }),
    failedToUploadProof: portalText(lang, { de: "Zahlungsnachweis konnte nicht hochgeladen werden.", ru: "Не удалось загрузить подтверждение оплаты.", en: "Failed to upload payment proof.", es: "No se pudo subir el comprobante de pago." }),
    payOnline: portalText(lang, { de: "Online bezahlen", ru: "Оплатить онлайн", en: "Pay online", es: "Pagar en línea" }),
    qty: portalText(lang, { de: "Menge", ru: "Кол-во", en: "Qty", es: "Cant." }),
    unit: portalText(lang, { de: "Einzelpreis", ru: "Цена", en: "Unit price", es: "Precio unit." }),
    discount: portalText(lang, { de: "Rabatt", ru: "Скидка", en: "Discount", es: "Descuento" }),
    net: portalText(lang, { de: "netto", ru: "нетто", en: "net", es: "neto" }),
    vat: portalText(lang, { de: "MwSt.", ru: "НДС", en: "VAT", es: "IVA" }),
  };
}

const PORTAL_INVOICE_REALTIME_EVENTS = [
  "invoice.created",
  "invoice.status_changed",
  "invoice.payment_recorded",
  "invoice.payment_reversed",
  "invoice.credit_note_created",
  "invoice.credit_note_reversed",
  "invoice.refund_recorded",
  "invoice.refund_reversed",
  "invoice.dunning_created",
  "invoice.overdue_marked",
  "document.payment_proof_uploaded",
] as const;

function formatPortalCountLabel(template: string, count: number) {
  return template.replace("{count}", String(count));
}

interface PatientInvoicesState {
  invoices: PortalInvoiceItem[];
  accountStatement: PortalAccountStatement | null;
  loading: boolean;
  refreshing: boolean;
  error: string;
  notice: string;
  version: number;
  selectedInvoiceId: string;
  detail: PortalInvoiceItem | null;
  detailPayments: PortalInvoicePaymentTransaction[];
  detailCreditNotes: PortalInvoiceCreditNoteTransaction[];
  detailRefunds: PortalInvoiceRefundTransaction[];
  detailDunningLetters: PortalDunningLetter[];
  detailBusy: boolean;
  detailError: string;
  detailActionError: string;
  uploadOpen: boolean;
  uploadBusy: boolean;
  uploadError: string;
  uploadNote: string;
  uploadFile: File | null;
}

type PatientInvoicesAction =
  | Partial<PatientInvoicesState>
  | ((current: PatientInvoicesState) => Partial<PatientInvoicesState>);

const INITIAL_PATIENT_INVOICES_STATE: PatientInvoicesState = {
  invoices: [],
  accountStatement: null,
  loading: true,
  refreshing: false,
  error: "",
  notice: "",
  version: 0,
  selectedInvoiceId: "",
  detail: null,
  detailPayments: [],
  detailCreditNotes: [],
  detailRefunds: [],
  detailDunningLetters: [],
  detailBusy: false,
  detailError: "",
  detailActionError: "",
  uploadOpen: false,
  uploadBusy: false,
  uploadError: "",
  uploadNote: "",
  uploadFile: null,
};

function patientInvoicesReducer(
  current: PatientInvoicesState,
  action: PatientInvoicesAction,
): PatientInvoicesState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

function usePatientInvoicesPageContent() {
  const { portalLang, ptx } = usePortalLang();
  const copy = portalInvoicesText(portalLang);
  const {
    formatPortalCurrency,
    formatPortalDate,
    invoiceTypeLabel,
    portalStatusLabel,
  } = usePortalLabels(portalLang);
  const [accountStatementCurrency, setAccountStatementCurrency] = useState("");
  const [invoicesState, dispatchInvoicesState] = useReducer(
    patientInvoicesReducer,
    INITIAL_PATIENT_INVOICES_STATE,
  );
  const {
    accountStatement,
    detail,
    detailPayments,
    detailCreditNotes,
    detailRefunds,
    detailDunningLetters,
    detailBusy,
    detailError,
    detailActionError,
    error,
    invoices,
    loading,
    notice,
    refreshing,
    selectedInvoiceId,
    uploadBusy,
    uploadError,
    uploadFile,
    uploadNote,
    uploadOpen,
    version,
  } = invoicesState;
  useRealtimeSubscription(PORTAL_INVOICE_REALTIME_EVENTS, (event) => {
    clearApiCache("/me/invoices");
    clearApiCache("/me/account-statement");
    if (event.entity_type === "invoice") {
      clearApiCache(`/me/invoices/${event.entity_id}`);
      clearApiCache(`/me/invoices/${event.entity_id}/payments`);
      clearApiCache(`/me/invoices/${event.entity_id}/credit-notes`);
      clearApiCache(`/me/invoices/${event.entity_id}/refunds`);
    }
    if (selectedInvoiceId) {
      clearApiCache(`/me/invoices/${selectedInvoiceId}`);
      clearApiCache(`/me/invoices/${selectedInvoiceId}/payments`);
      clearApiCache(`/me/invoices/${selectedInvoiceId}/credit-notes`);
      clearApiCache(`/me/invoices/${selectedInvoiceId}/refunds`);
    }
    dispatchInvoicesState((current) => ({ version: current.version + 1 }));
  });

  useEffect(() => {
    let cancelled = false;

    async function load() {
      dispatchInvoicesState((current) => ({
        refreshing: !current.loading,
        error: "",
      }));

      try {
        const [rows, statement] = await Promise.all([
          fetchPortalInvoices(),
          fetchPortalAccountStatement(accountStatementCurrency || undefined).catch(() => null),
        ]);
        if (cancelled) return;
        startTransition(() => {
          if (statement && !accountStatementCurrency) {
            setAccountStatementCurrency(statement.currency);
          }
          dispatchInvoicesState((current) => ({
            invoices: rows,
            accountStatement: statement,
            error: "",
            selectedInvoiceId:
              current.selectedInvoiceId &&
              rows.some((item) => item.id === current.selectedInvoiceId)
                ? current.selectedInvoiceId
                : "",
            loading: false,
            refreshing: false,
          }));
        });
      } catch (err) {
        if (cancelled) return;
        dispatchInvoicesState({
          error: err instanceof Error ? err.message : copy.failedToLoadInvoices,
          loading: false,
          refreshing: false,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [accountStatementCurrency, copy.failedToLoadInvoices, version]);

  useEffect(() => {
    if (!selectedInvoiceId) {
      dispatchInvoicesState({
        detail: null,
        detailPayments: [],
        detailCreditNotes: [],
        detailRefunds: [],
        detailDunningLetters: [],
        detailError: "",
        detailActionError: "",
      });
      return;
    }

    let cancelled = false;

    async function loadDetail() {
      dispatchInvoicesState({ detailBusy: true, detailActionError: "" });
      try {
        const invoice = await fetchPortalInvoiceDetail(selectedInvoiceId);
        const [payments, creditNotes, refunds, dunningLetters] = await Promise.all([
          invoiceAmountsVisible(invoice)
            ? fetchPortalInvoicePayments(selectedInvoiceId).then((response) => response.items)
            : Promise.resolve([]),
          fetchPortalInvoiceCreditNotes(selectedInvoiceId).then((response) => response.items),
          invoiceAmountsVisible(invoice)
            ? fetchPortalInvoiceRefunds(selectedInvoiceId).then((response) => response.items)
            : Promise.resolve([]),
          invoicePdfVisible(invoice)
            ? fetchPortalInvoiceDunningLetters(selectedInvoiceId)
                .then((response) => (Array.isArray(response?.items) ? response.items : []))
                .catch(() => [])
            : Promise.resolve([]),
        ]);
        if (cancelled) return;
        dispatchInvoicesState({
          detail: invoice,
          detailPayments: payments,
          detailCreditNotes: creditNotes,
          detailRefunds: refunds,
          detailDunningLetters: dunningLetters,
          detailError: "",
          detailActionError: "",
          detailBusy: false,
        });
      } catch (err) {
        if (cancelled) return;
        dispatchInvoicesState({
          detailError: err instanceof Error ? err.message : copy.failedToLoadDetail,
          detailBusy: false,
        });
      }
    }

    void loadDetail();
    return () => {
      cancelled = true;
    };
  }, [copy.failedToLoadDetail, selectedInvoiceId, version]);

  // The patient's own open total: an invoice a third party pays is not the
  // patient's debt (owner decision 2026-11-12).
  const totalBalance = useMemo(() => {
    const totals = portalOwnOpenBalances(invoices);
    return [...totals].sort(([a], [b]) => a.localeCompare(b))
      .map(([currency, amount]) => formatPortalCurrency(amount, currency)).join(" · ") || formatPortalCurrency(0);
  }, [formatPortalCurrency, invoices]);
  const statementSplit = useMemo(
    () => portalStatementSplit(accountStatement?.items ?? []),
    [accountStatement],
  );
  const hiddenAmountCount = useMemo(
    () => invoices.filter((item) => !portalInvoiceIsThirdParty(item) && !invoiceAmountsVisible(item)).length,
    [invoices],
  );
  const overdueCount = useMemo(
    () =>
      invoices.filter(
        (item) =>
          item.status === "overdue" &&
          !portalInvoiceIsThirdParty(item) &&
          !portalInvoiceNothingToPay(item),
      ).length,
    [invoices],
  );
  const proofPendingCount = useMemo(
    () => invoices.filter(portalInvoiceNeedsPaymentProof).length,
    [invoices],
  );
  // The detail payload has no payer flag; the list row of the same invoice has.
  const detailIsThirdParty = Boolean(
    detail &&
      (portalInvoiceIsThirdParty(detail) ||
        invoices.some((item) => item.id === detail.id && portalInvoiceIsThirdParty(item))),
  );
  // Owner decision 2026-11-13: the other parent pays it — no amount due here.
  const detailListItem = detail ? invoices.find((item) => item.id === detail.id) ?? null : null;
  const detailPaidByRepresentative = Boolean(detailListItem && portalInvoicePaidByRepresentative(detailListItem));

  // Online payment through Mollie (owner 2026-11-28): the button leaves for
  // Mollie's checkout; Mollie sends the patient back with `?mollie=`.
  const [payBusyId, setPayBusyId] = useState("");
  // Kept outside `invoicesState.error` so reloading the invoice list never
  // wipes the return banner (e.g. "Оплата не завершена.").
  const [mollieReturnBanner, setMollieReturnBanner] = useState<
    { tone: "success" | "info" | "error"; text: string; retryable?: boolean } | null
  >(null);
  const [molliePollNonce, setMolliePollNonce] = useState(0);
  async function payOnline(invoiceId: string) {
    if (payBusyId) return;
    setPayBusyId(invoiceId);
    setMollieReturnBanner(null);
    dispatchInvoicesState({ error: "", notice: "" });
    try {
      const started = await startPortalMolliePayment(invoiceId);
      window.location.assign(started.checkout_url);
    } catch (reason) {
      setPayBusyId("");
      const code = reason && typeof reason === "object" && "body" in reason
        ? (reason as { body?: { code?: unknown } }).body?.code
        : null;
      dispatchInvoicesState({
        error: code === "mollie_payment_in_progress"
          ? ptx({
              de: "Für diese Rechnung wird bereits eine Online-Zahlung bearbeitet.",
              ru: "По этому счёту онлайн-оплата уже обрабатывается.",
              en: "An online payment for this invoice is already in progress.",
              es: "Ya hay un pago en línea en curso para esta factura.",
            })
          : ptx({
              de: "Die Online-Zahlung ist gerade nicht möglich. Bitte später erneut versuchen.",
              ru: "Онлайн-оплата сейчас недоступна. Повторите попытку позже.",
              en: "Online payment is currently unavailable. Please try again later.",
              es: "El pago en línea no está disponible en este momento. Inténtelo de nuevo más tarde.",
            }),
      });
    }
  }
  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const paymentId = params.get("mollie");
    const invoiceId = params.get("invoice");
    if (!paymentId || !invoiceId) return;
    let cancelled = false;
    dispatchInvoicesState({ selectedInvoiceId: invoiceId });
    void (async () => {
      let status: PortalMollieStatus | string = "unknown";
      let bookingProblem: string | null = null;
      let anySucceeded = false;
      // Mollie may still be confirming the payment right after the return.
      for (let attempt = 0; attempt < 4 && !cancelled; attempt += 1) {
        try {
          const result = await fetchPortalMolliePaymentStatus(invoiceId, paymentId);
          anySucceeded = true;
          status = result.status;
          bookingProblem = result.booking_problem ?? null;
        } catch {
          status = anySucceeded ? "unknown" : "error";
          bookingProblem = null;
        }
        if (!["open", "pending", "authorized", "unknown", "error"].includes(status)) break;
        if (attempt < 3) {
          await new Promise((resolve) => window.setTimeout(resolve, 2000));
        }
      }
      // A cancelled run (React re-running the effect) leaves the
      // parameters for the next one.
      if (cancelled) return;
      if (status !== "error") {
        params.delete("mollie");
        params.delete("invoice");
        const rest = params.toString();
        window.history.replaceState(window.history.state, "", `${window.location.pathname}${rest ? `?${rest}` : ""}`);
      }
      setMollieReturnBanner({
        ...portalMollieReturnNotice(status, portalLang, bookingProblem),
        retryable: status === "error",
      });
      clearApiCache("/me/invoices");
      clearApiCache("/me/account-statement");
      clearApiCache(`/me/invoices/${invoiceId}`);
      dispatchInvoicesState((current) => ({
        version: current.version + 1,
      }));
    })();
    return () => {
      cancelled = true;
    };
    // Only on arrival from Mollie or explicit retry.
  }, [molliePollNonce]);
  const payOnlineLabel = copy.payOnline;
  const payOnlineButton = (invoice: PortalInvoiceItem, compact = false, extraClassName?: string) =>
    invoice.online_payment_available ? (
      <Button
        type="button"
        size="sm"
        className={cn(
          compact
            ? "h-7 gap-1.5 rounded-md px-2 text-xs pointer-coarse:h-auto pointer-coarse:min-h-10 pointer-coarse:py-1.5"
            : cn(tokens.control.primaryButton, "min-h-11 w-full justify-center sm:min-h-9 sm:w-auto pointer-coarse:min-h-11"),
          extraClassName,
        )}
        disabled={Boolean(payBusyId)}
        data-testid="portal-invoice-pay-online"
        onClick={(event) => {
          event.stopPropagation();
          void payOnline(invoice.id);
        }}
      >
        {payBusyId === invoice.id ? <LoaderCircle className="size-3.5 animate-spin" /> : <CreditCard className="size-3.5" />}
        {payOnlineLabel}
        <MollieMark className="h-4 bg-white px-1 text-[10px] text-black dark:bg-black dark:text-white" />
      </Button>
    ) : null;

  async function handlePaymentProofUpload(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!detail) return;
    if (!uploadFile) {
      dispatchInvoicesState({ uploadError: copy.chooseFileFirst });
      return;
    }
    const problem = portalUploadProblem(uploadFile);
    if (problem) {
      dispatchInvoicesState({ uploadError: portalUploadProblemMessage(problem, portalLang) });
      return;
    }

    dispatchInvoicesState({ uploadBusy: true, uploadError: "", notice: "" });

    try {
      const formData = new FormData();
      formData.set("file", uploadFile);
      if (detail.order_id) {
        formData.set("order_id", detail.order_id);
      }
      formData.set("invoice_id", detail.id);
      formData.set("upload_kind", "payment_proof");
      formData.set(
        "auto_name",
        `${copy.paymentProof} ${detail.invoice_number}`,
      );
      if (uploadNote.trim()) {
        formData.set("notes", uploadNote.trim());
      }

      await uploadPortalPaymentProof(formData);
      clearApiCache("/me/invoices");
      clearApiCache("/me/account-statement");
      clearApiCache(`/me/invoices/${detail.id}`);
      dispatchInvoicesState((current) => ({
        notice: copy.proofUploadedNotice,
        uploadOpen: false,
        uploadFile: null,
        uploadNote: "",
        uploadBusy: false,
        version: current.version + 1,
      }));
    } catch (err) {
      dispatchInvoicesState({
        uploadError: err instanceof Error ? err.message : copy.failedToUploadProof,
        uploadBusy: false,
      });
    }
  }

  if (loading) {
    return (
      <div className="min-h-[320px]">
        <TabLoader />
      </div>
    );
  }

  const partlyHiddenLabel = copy.partlyHidden;
  // One open total (QA 2026-11-11 L4): the sum of what the invoices ask for.
  // Credit Billing has not applied yet is named as available credit beside
  // it, never taken off an invoice before Billing applies it.
  const availableCredit = accountStatement ? portalStatementAvailableCredit(accountStatement.summary) : null;
  const availableCreditTotal = availableCredit ? availableCredit.advance + availableCredit.overpayment : 0;
  const formattedAvailableCredit = formatPortalCurrency(availableCreditTotal, accountStatement?.currency);
  const outstandingCreditNote = availableCreditTotal > 0.004
    ? ptx({
        de: `Guthaben ${formattedAvailableCredit} verfügbar – die Buchhaltung verrechnet es mit einer Rechnung`,
        ru: `Доступно ${formattedAvailableCredit} переплаты/предоплаты – бухгалтерия зачтёт её в счёт`,
        en: `${formattedAvailableCredit} credit/advance available – billing will apply it to an invoice`,
        es: `Saldo/anticipo disponible de ${formattedAvailableCredit}: contabilidad lo aplicará a una factura`,
      })
    : undefined;
  const thirdPartyPaidByText = (invoice: PortalInvoiceItem) => {
    const payer = portalThirdPartyPayerLabel(
      invoice.third_party_payer_name,
      invoice.status === "paid",
      portalLang,
    );
    return ptx({
      de: `${payer} – nicht in Ihrem offenen Saldo`,
      ru: `${payer} – не входит в ваш открытый баланс`,
      en: `${payer} – not included in your open balance`,
      es: `${payer} – no incluido en su saldo pendiente`,
    });
  };
  // A third party's invoice asks no payment proof of the patient (QA F-x6),
  // nor the other parent's of a parent who does not pay it (2026-11-13).
  const isSettledInvoiceStatus = (invoice: PortalInvoiceItem) =>
    ["paid", "cancelled", "credited"].includes(invoice.display_status ?? invoice.status) ||
    ["paid", "cancelled"].includes(invoice.status);
  const representativeProofText = (payer: string | null | undefined) => {
    const name = payer?.trim();
    return ptx({
      de: `Nicht nötig – ${name || "die andere gesetzliche Vertretung"} zahlt`,
      ru: `Не нужно – оплачивает ${name || "другой законный представитель"}`,
      en: `Not required – paid by ${name || "the other legal representative"}`,
      es: `No necesario – paga ${name || "el otro representante legal"}`,
    });
  };
  const paymentProofText = (invoice: PortalInvoiceItem) =>
    invoice.last_payment_proof_at
      ? <PortalDateChip title={copy.uploaded} timestamp={invoice.last_payment_proof_at} />
      : !isSettledInvoiceStatus(invoice) && portalInvoicePaidByRepresentative(invoice)
        ? representativeProofText(invoice.third_party_payer_name)
        : !isSettledInvoiceStatus(invoice) && portalInvoiceIsThirdParty(invoice)
          ? ptx({
              de: "Nicht nötig – der Zahler zahlt",
              ru: "Не нужно – оплачивает плательщик",
              en: "Not required – paid by the payer",
              es: "No necesario – paga el pagador",
            })
          : portalInvoiceNeedsNoPaymentProof(invoice)
            ? "—"
            : copy.notUploaded;
  // What the open-amount cell says: the other parent's invoice shows none.
  const openAmountText = (invoice: PortalInvoiceItem) =>
    portalInvoicePaidByRepresentative(invoice)
      ? "—"
      : invoiceAmountsVisible(invoice)
        ? formatPortalCurrency(Number(invoice.amount_to_pay ?? invoice.balance_due ?? 0), invoice.currency)
        : copy.hidden;
  const overpaymentText = (amount: number) => {
    const formatted = formatPortalCurrency(amount, accountStatement?.currency);
    return ptx({
      de: `Überzahlung ${formatted} als Guthaben`,
      ru: `Переплата ${formatted} – на балансе`,
      en: `Overpayment ${formatted} kept as credit`,
      es: `Sobrepago de ${formatted} guardado como saldo a favor`,
    });
  };

  return (
    <div className="w-full min-w-0 space-y-3">
      <PageHeader
        title={copy.myInvoices}
        actions={
          <>

            <StaffLink
              to="/documents"
              data-slot="button"
              data-variant="outline"
              className={cn(buttonVariants({ variant: "outline" }), tokens.control.primaryButton, "min-h-11 sm:min-h-9")}
            >
              <Upload className="size-4" />
              {copy.openDocuments}
            </StaffLink>
            <Button
              variant="outline"
              className={cn(tokens.control.primaryButton, "min-h-11 sm:min-h-9 pointer-coarse:min-h-11")}
              onClick={() => {
                setMollieReturnBanner(null);
                clearApiCache("/me/invoices");
                clearApiCache("/me/account-statement");
                if (selectedInvoiceId) {
                  clearApiCache(`/me/invoices/${selectedInvoiceId}`);
                  clearApiCache(`/me/invoices/${selectedInvoiceId}/payments`);
                  clearApiCache(`/me/invoices/${selectedInvoiceId}/credit-notes`);
                  clearApiCache(`/me/invoices/${selectedInvoiceId}/refunds`);
                }
                setMolliePollNonce((current) => current + 1);
                dispatchInvoicesState((current) => ({ version: current.version + 1 }));
              }}
            >
              {refreshing ? <LoaderCircle className="size-4 animate-spin" /> : <RefreshCw className="size-4" />}
              {copy.refresh}
            </Button>
          </>
        }
      />
      {mollieReturnBanner ? (
        mollieReturnBanner.tone === "success" ? (
          <SuccessBanner>{mollieReturnBanner.text}</SuccessBanner>
        ) : (
          <Banner tone={mollieReturnBanner.tone === "error" ? "error" : "warning"}>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span>{mollieReturnBanner.text}</span>
              {mollieReturnBanner.retryable ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="min-h-11 gap-1.5 rounded-md px-3 text-xs sm:h-7 sm:min-h-0 sm:px-2.5 pointer-coarse:min-h-11"
                  data-testid="portal-mollie-poll-retry"
                  onClick={() => {
                    setMollieReturnBanner(null);
                    clearApiCache("/me/invoices");
                    clearApiCache("/me/account-statement");
                    setMolliePollNonce((current) => current + 1);
                    dispatchInvoicesState((current) => ({ version: current.version + 1 }));
                  }}
                >
                  <RefreshCw className="size-3.5" />
                  {copy.refresh}
                </Button>
              ) : null}
            </div>
          </Banner>
        )
      ) : null}
      {notice ? <SuccessBanner>{notice}</SuccessBanner> : null}
      {error ? <Banner tone="error">{error}</Banner> : null}

      <section className="grid grid-cols-2 gap-2 md:grid-cols-3 md:gap-3">
        <StatCard label={copy.visibleInvoices} value={String(invoices.length)} />
        <StatCard
          className="order-first col-span-2 md:order-none md:col-span-1"
          label={copy.outstandingBalance}
          value={hiddenAmountCount > 0 ? copy.partlyHidden : <span className="money">{totalBalance}</span>}
          description={hiddenAmountCount > 0 ? undefined : outstandingCreditNote}
        />
        <StatCard label={copy.missingPaymentProof} value={String(proofPendingCount)} description={overdueCount > 0 ? formatPortalCountLabel(copy.overdueCount, overdueCount) : undefined} />
      </section>

      {accountStatement ? (
        <Section
          icon={Wallet}
          title={ptx({
            de: "Meine Zahlungen und offenen Beträge",
            ru: "Мои оплаты и суммы к доплате",
            en: "My payments and open amounts",
            es: "Mis pagos e importes pendientes",
          })}
          accessory={
            <div className="flex items-center gap-2">
              {accountStatement.available_currencies.length > 1 ? (
                <NativeComboboxSelect
                  aria-label={ptx({ de: "Währung", ru: "Валюта", en: "Currency", es: "Moneda" })}
                  className={cn(inputClass, "h-11 w-[88px] py-1 text-base md:h-8 md:text-xs pointer-coarse:h-11 pointer-coarse:text-base")}
                  value={accountStatement.currency}
                  onChange={(event) => setAccountStatementCurrency(event.target.value)}
                >
                  {accountStatement.available_currencies.map((currency) => (
                    <option key={currency} value={currency}>{currency}</option>
                  ))}
                </NativeComboboxSelect>
              ) : null}
              <CountBadge>{statementSplit.own.length}</CountBadge>
            </div>
          }
        >
          {accountStatement.summary.closing_balance == null && accountStatement.summary.reconciliation_required ? (
            <div className="mb-3">
              <Banner tone="warning">
                {ptx({
                  de: "Abstimmung erforderlich",
                  ru: "Требуется сверка",
                  en: "Reconciliation required",
                  es: "Se requiere conciliación",
                })}
              </Banner>
            </div>
          ) : null}
          {(() => {
            const summaryEntries = [
              { label: ptx({ de: "Rechnungen gesamt", ru: "Всего по счетам", en: "Total invoiced", es: "Total facturado" }), value: accountStatement.summary.invoiced_gross, hideWhenZero: false },
              { label: ptx({ de: "Bezahlt", ru: "Оплачено", en: "Paid", es: "Pagado" }), value: accountStatement.summary.cash_paid, hideWhenZero: false },
              { label: ptx({ de: "Vorauszahlung verrechnet", ru: "Зачтено предоплат", en: "Advance applied", es: "Anticipo aplicado" }), value: accountStatement.summary.prepayment_applied, hideWhenZero: true },
              // One open total (QA 2026-11-11 L4): what the invoices ask for,
              // the same figure as «Offener Saldo» above. Credit Billing has
              // not applied yet is shown as available, not taken off.
              { label: ptx({ de: "Offen laut Rechnungen", ru: "Открыто по счетам", en: "Open on invoices", es: "Pendiente en facturas" }), value: accountStatement.summary.invoice_due, hideWhenZero: false },
              { label: ptx({ de: "Vorauszahlung verfügbar (noch nicht verrechnet)", ru: "Доступно предоплаты (ещё не зачтено)", en: "Available advance (not yet applied)", es: "Anticipo disponible (aún no aplicado)" }), value: accountStatement.summary.available_prepayment, hideWhenZero: true },
              { label: ptx({ de: "Guthaben verfügbar (noch nicht verrechnet)", ru: "Переплата на балансе (ещё не зачтена)", en: "Available credit (not yet applied)", es: "Saldo a favor disponible (aún no aplicado)" }), value: accountStatement.summary.credit_balance ?? "0", hideWhenZero: true },
            ].filter((entry) => !entry.hideWhenZero || (entry.value != null && Number(entry.value) > 0.004));
            const formatEntry = (value: string | number | null | undefined) =>
              value == null || accountStatement.redaction.hidden_invoice_amount_count > 0
                ? partlyHiddenLabel
                : <span className="money">{formatPortalCurrency(value, accountStatement.currency)}</span>;
            return (
              <>
                <dl className="divide-y divide-border/50 rounded-xl border border-border/60 bg-muted/20 px-3 sm:hidden">
                  {summaryEntries.map(({ label, value }) => (
                    <div key={label} className="flex items-baseline justify-between gap-3 py-2 text-xs">
                      <dt className="min-w-0 text-muted-foreground">{label}</dt>
                      <dd className="shrink-0 font-mono font-semibold tabular-nums text-foreground">{formatEntry(value)}</dd>
                    </div>
                  ))}
                </dl>
                <div className="hidden gap-3 sm:grid sm:grid-cols-2 xl:grid-cols-3">
                  {summaryEntries.map(({ label, value }) => (
                    <InfoRow
                      key={label}
                      className={cn("rounded-lg px-3 py-2", tokens.surface.mutedCard)}
                      label={label}
                      value={formatEntry(value)}
                    />
                  ))}
                </div>
              </>
            );
          })()}
          {!accountStatement.amounts_complete ? (
            <div className="mt-4">
              <Banner tone="warning">
                {ptx({
                  de: "Die Summe ist nicht vollständig: ausgeblendete Rechnungsbeträge und interne Anbieterbelege werden hier nicht offengelegt. Verbindlich sind die für Sie freigegebenen Rechnungen.",
                  ru: "Итог может быть неполным: скрытые суммы счетов и внутренние документы поставщиков здесь не раскрываются. Обязательными являются доступные вам счета.",
                  en: "This total may be incomplete: hidden invoice amounts and internal provider documents are not disclosed here. Only the invoices released to you are binding.",
                  es: "El total puede estar incompleto: los importes ocultos y los documentos internos de proveedores no se muestran aquí. Solo son vinculantes las facturas publicadas para usted.",
                })}
              </Banner>
            </div>
          ) : null}
          {accountStatement.movements.some((movement) =>
            movement.kind === "balance_adjustment" ||
            movement.kind === "balance_adjustment_reversal"
          ) ? (
            <div className="mt-4 space-y-2">
              <div className={tokens.text.eyebrow}>
                {ptx({
                  de: "Weitere Kontokorrekturen",
                  ru: "Дополнительные корректировки",
                  en: "Additional account adjustments",
                  es: "Ajustes adicionales de cuenta",
                })}
              </div>
              {accountStatement.movements
                .filter((movement) =>
                  movement.kind === "balance_adjustment" ||
                  movement.kind === "balance_adjustment_reversal"
                )
                .map((movement) => (
                  <ListItem key={movement.id} className="flex flex-wrap items-start justify-between gap-3">
                    <div>
                      <div className="text-sm font-semibold text-foreground">
                        {movement.kind === "balance_adjustment_reversal"
                          ? ptx({ de: "Korrektur storniert", ru: "Сторно корректировки", en: "Adjustment reversed", es: "Ajuste anulado" })
                          : ptx({ de: "Kontokorrektur", ru: "Корректировка счёта", en: "Account adjustment", es: "Ajuste de cuenta" })}
                      </div>
                      <div className="mt-1 text-xs text-muted-foreground">
                        <PortalDateChip timestamp={movement.entry_date} /> · {movement.description}
                      </div>
                    </div>
                    <div className="font-mono text-sm font-semibold tabular-nums text-foreground">
                      {movement.direction === "debit" ? "+" : "−"}
                      {formatPortalCurrency(
                        movement.direction === "debit" ? movement.debit : movement.credit,
                        movement.currency,
                      )}
                    </div>
                  </ListItem>
                ))}
            </div>
          ) : null}
          {statementSplit.own.length > 0 || statementSplit.thirdParty.length > 0 ? (
            <details className="group mt-3 rounded-xl border border-border/70 bg-card">
              <summary className="flex min-h-11 cursor-pointer list-none items-center justify-between gap-2 px-3 py-2.5 text-sm font-medium text-foreground select-none hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
                <span className="flex items-center gap-2">
                  <ChevronDown aria-hidden="true" className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
                  {ptx({
                    de: "Einzelposten der Kontoübersicht",
                    ru: "Детализация по счёту",
                    en: "Account statement breakdown",
                    es: "Desglose del estado de cuenta",
                  })}
                </span>
                <CountBadge>
                  {statementSplit.own.length + statementSplit.thirdParty.reduce((sum, group) => sum + group.items.length, 0)}
                </CountBadge>
              </summary>
              {/* Table or cards by the room the section has, not by the window: beside the menu a
                  1024–1280 px window left the 860 px table scrolling sideways (QA 2026-12-08, T6-17). */}
              <div className="@container border-t border-border/60 p-3">
          <div className="hidden overflow-x-auto rounded-xl border border-border/70 @[54rem]:block">
            <table className="w-full min-w-[860px] border-collapse text-left text-sm">
              <thead className="bg-muted/45 text-[11px] font-semibold text-muted-foreground">
                <tr>
                  <th className="px-4 py-3">{ptx({ de: "Dokument", ru: "Документ", en: "Document", es: "Documento" })}</th>
                  <th className="px-4 py-3">{ptx({ de: "Datum", ru: "Дата", en: "Date", es: "Fecha" })}</th>
                  <th className="px-4 py-3">{copy.status}</th>
                  <th className="px-4 py-3 text-right">{copy.total}</th>
                  <th className="px-4 py-3 text-right">{ptx({ de: "Bezahlt / verrechnet", ru: "Оплачено / зачтено", en: "Paid / applied", es: "Pagado / aplicado" })}</th>
                  <th className="px-4 py-3 text-right">{ptx({ de: "Offen / verfügbar", ru: "Открыто / доступно", en: "Open / available", es: "Pendiente / disponible" })}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/60">
                {statementSplit.own.map((item) => {
                  const isCreditAdjustment = item.kind === "credit_note" || item.kind === "credit_note_reversal";
                  const kindLabel = isCreditAdjustment
                    ? item.kind === "credit_note"
                      ? ptx({ de: "Gutschrift", ru: "Кредит-нота", en: "Credit note", es: "Nota de abono" })
                      : ptx({ de: "Gutschrift storniert", ru: "Отмена кредит-ноты", en: "Credit note reversed", es: "Nota de abono anulada" })
                    : item.kind === "prepayment"
                      ? ptx({ de: "Vorauszahlung", ru: "Предоплата", en: "Advance payment", es: "Anticipo" })
                      : ptx({ de: "Rechnung", ru: "Счёт", en: "Invoice", es: "Factura" });
                  const hidden = copy.hidden;
                  const openAmount = portalStatementOpenAmount(item);
                  const settled = portalStatementSettled(item);
                  return (
                    <tr key={`table:${item.kind}:${item.id}`} className="bg-card transition-colors hover:bg-muted/25">
                      <td className="px-4 py-3">
                        <div className="font-semibold text-foreground">{item.document_number || kindLabel}</div>
                        <div className="mt-0.5 max-w-[260px] truncate text-xs text-muted-foreground">{item.order_number ?? item.description}</div>
                      </td>
                      <td className="whitespace-nowrap px-4 py-3 text-muted-foreground"><PortalDateChip timestamp={item.entry_date} /></td>
                      <td className="px-4 py-3">
                        <StatusBadge tone={item.payment_state === "paid" ? "success" : item.payment_state === "partially_paid" ? "warning" : "neutral"}>
                          {portalAccountStateLabel(item.payment_state, portalLang)}
                        </StatusBadge>
                      </td>
                      <td className="whitespace-nowrap px-4 py-3 text-right font-mono tabular-nums">
                        {item.amounts_visible && item.amount_gross != null ? formatPortalCurrency(item.amount_gross, accountStatement.currency) : hidden}
                      </td>
                      <td className="whitespace-nowrap px-4 py-3 text-right font-mono tabular-nums">
                        {isCreditAdjustment ? "—" : item.amounts_visible ? formatPortalCurrency(settled.settled, accountStatement.currency) : hidden}
                        {!isCreditAdjustment && item.amounts_visible && settled.overpayment > 0 ? (
                          <div className="mt-0.5 whitespace-normal font-sans text-[11px] font-normal leading-4 text-muted-foreground" data-testid="portal-statement-overpayment">
                            {overpaymentText(settled.overpayment)}
                          </div>
                        ) : null}
                      </td>
                      <td className="whitespace-nowrap px-4 py-3 text-right font-mono font-semibold tabular-nums text-foreground">
                        {isCreditAdjustment ? "—" : item.amounts_visible ? formatPortalCurrency(openAmount.amount, accountStatement.currency) : hidden}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
          <div className="space-y-2 @[54rem]:hidden">
            {statementSplit.own.map((item) => {
              const isCreditAdjustment = item.kind === "credit_note" || item.kind === "credit_note_reversal";
              const openAmount = portalStatementOpenAmount(item);
              const settled = portalStatementSettled(item);
              return (
              <ListItem key={`${item.kind}:${item.id}`} className="space-y-2.5">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <div className={tokens.text.eyebrow}>
                      {isCreditAdjustment
                        ? item.kind === "credit_note"
                          ? ptx({ de: "Gutschrift", ru: "Кредит-нота", en: "Credit note", es: "Nota de abono" })
                          : ptx({ de: "Gutschrift storniert", ru: "Отмена кредит-ноты", en: "Credit note reversed", es: "Nota de abono anulada" })
                        : item.kind === "prepayment"
                        ? ptx({ de: "Vorauszahlung", ru: "Предоплата", en: "Advance payment", es: "Anticipo" })
                        : ptx({ de: "Rechnung", ru: "Счёт", en: "Invoice", es: "Factura" })}
                      {item.document_number ? ` · ${item.document_number}` : ""}
                    </div>
                    <div className="mt-1 text-sm font-semibold text-foreground">
                      {item.order_number ?? item.description}
                    </div>
                    <div className="mt-1 text-xs text-muted-foreground">
                      <PortalDateChip timestamp={item.entry_date} />
                    </div>
                  </div>
                  <StatusBadge
                    tone={item.payment_state === "paid" ? "success" : item.payment_state === "partially_paid" ? "warning" : "neutral"}
                  >
                    {portalAccountStateLabel(item.payment_state, portalLang)}
                  </StatusBadge>
                </div>
                <div className={cn("grid gap-2", !isCreditAdjustment ? "grid-cols-2 sm:grid-cols-3" : "grid-cols-1")}>
                  <div className={cn("rounded-lg px-2.5 py-2", tokens.surface.mutedCard)}>
                    <div className="text-[11px] text-muted-foreground">{copy.total}</div>
                    <div className="mt-0.5 font-mono text-xs font-medium tabular-nums text-foreground">
                      {item.amounts_visible && item.amount_gross != null ? formatPortalCurrency(item.amount_gross, accountStatement.currency) : copy.hidden}
                    </div>
                  </div>
                  {!isCreditAdjustment ? (
                    <div className={cn("rounded-lg px-2.5 py-2", tokens.surface.mutedCard)}>
                      <div className="text-[11px] text-muted-foreground">{ptx({ de: "Bezahlt / verrechnet", ru: "Оплачено / зачтено", en: "Paid / applied", es: "Pagado / aplicado" })}</div>
                      <div className="mt-0.5 font-mono text-xs font-medium tabular-nums text-foreground">
                        {item.amounts_visible ? formatPortalCurrency(settled.settled, accountStatement.currency) : copy.hidden}
                      </div>
                    </div>
                  ) : null}
                  {!isCreditAdjustment ? (
                    <div className={cn("col-span-2 flex items-baseline justify-between gap-2 rounded-lg px-2.5 py-2 sm:col-span-1 sm:block", tokens.surface.mutedCard)}>
                      <div className="text-[11px] text-muted-foreground">
                        {openAmount.kind === "available"
                          ? ptx({ de: "Noch verfügbar", ru: "Ещё доступно", en: "Still available", es: "Aún disponible" })
                          : copy.open}
                      </div>
                      <div className="font-mono text-sm font-semibold tabular-nums text-foreground sm:mt-0.5">
                        {item.amounts_visible ? formatPortalCurrency(openAmount.amount, accountStatement.currency) : copy.hidden}
                      </div>
                    </div>
                  ) : null}
                </div>
                {!isCreditAdjustment && item.amounts_visible && settled.overpayment > 0 ? (
                  <div className="text-xs text-muted-foreground">{overpaymentText(settled.overpayment)}</div>
                ) : null}
              </ListItem>
              );
            })}
          </div>
          {[false, true].map((representative) => {
            const payerGroups = statementSplit.thirdParty.filter((group) => group.representative === representative);
            if (payerGroups.length === 0) return null;
            return (
            <div key={representative ? "representative" : "third-party"} className="mt-4 space-y-2" data-testid={representative ? "portal-statement-representative" : "portal-statement-third-party"}>
              <div className={tokens.text.eyebrow}>
                {representative
                  ? ptx({
                      de: "Rechnungen, die die andere gesetzliche Vertretung zahlt (nicht in Ihrem Saldo)",
                      ru: "Счета, которые оплачивает другой законный представитель (не входят в ваш баланс)",
                      en: "Invoices paid by the other legal representative (not in your balance)",
                      es: "Facturas pagadas por el otro representante legal (no incluidas en su saldo)",
                    })
                  : ptx({
                      de: "Rechnungen, die Dritte zahlen (nicht in Ihrem Saldo)",
                      ru: "Счета, которые оплачивает третье лицо (не входят в ваш баланс)",
                      en: "Invoices paid by third parties (not in your balance)",
                      es: "Facturas pagadas por terceros (no incluidas en su saldo)",
                    })}
              </div>
              {payerGroups.map((group) => (
                <ListItem key={`third-party:${representative ? "representative" : "payer"}:${group.payer}`} className="space-y-2">
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="text-sm font-semibold text-foreground">
                      {portalThirdPartyPayerLabel(group.payer, group.due <= 0.004, portalLang)}
                    </div>
                    {/* The other parent's open amount is that parent's (owner decision 2026-11-13). */}
                    {representative ? null : (
                      <div className="text-right text-xs text-muted-foreground">
                        {ptx({ de: "Offen beim Zahler", ru: "Открыто у плательщика", en: "Open with payer", es: "Pendiente con el pagador" })}{" "}
                        <span className="font-mono font-semibold tabular-nums text-foreground">{formatPortalCurrency(group.due, accountStatement.currency)}</span>
                      </div>
                    )}
                  </div>
                  <div className="space-y-1">
                    {group.items.map((item) => {
                      const isCreditAdjustment = item.kind === "credit_note" || item.kind === "credit_note_reversal";
                      return (
                        <div key={`third-party:${item.kind}:${item.id}`} className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
                          <span>
                            {item.document_number || item.description}
                            {item.order_number ? ` · ${item.order_number}` : ""}
                            {" · "}
                            <PortalDateChip timestamp={item.entry_date} />
                          </span>
                          <span className="font-mono tabular-nums">
                            {item.amounts_visible && item.amount_gross != null
                              ? formatPortalCurrency(item.amount_gross, accountStatement.currency)
                              : copy.hidden}
                            {!isCreditAdjustment && item.amounts_visible && !representative
                              ? ` · ${ptx({ de: "offen", ru: "открыто", en: "open", es: "pendiente" })} ${formatPortalCurrency(portalStatementOpenAmount(item).amount, accountStatement.currency)}`
                              : ""}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                </ListItem>
              ))}
            </div>
            );
          })}
              </div>
            </details>
          ) : null}
        </Section>
      ) : null}

      <Section icon={ReceiptText} title={copy.myInvoices} accessory={<CountBadge>{invoices.length}</CountBadge>}>
        {invoices.length === 0 ? (
          <EmptyCell>
            <p className="text-base font-semibold text-foreground">{copy.noInvoicesReleasedYet}</p>
            <p className="mt-2 text-sm text-muted-foreground">
              {copy.billingSnapshotsHint}
            </p>
          </EmptyCell>
        ) : (
          <div className="@container">
          <div className="hidden overflow-x-auto rounded-xl border border-border/70 @[61.5rem]:block">
            <table className="w-full min-w-[980px] border-collapse text-left text-sm">
              <thead className="bg-muted/45 text-[11px] font-semibold text-muted-foreground">
                <tr>
                  <th className="px-4 py-3">{copy.invoiceOrderCol}</th>
                  <th className="px-4 py-3">{copy.issued}</th>
                  <th className="px-4 py-3">{copy.status}</th>
                  <th className="px-4 py-3">{copy.type}</th>
                  <th className="px-4 py-3 text-right">{copy.total}</th>
                  <th className="px-4 py-3 text-right">{copy.open}</th>
                  <th className="px-4 py-3">{copy.paymentProof}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/60">
                {invoices.map((invoice) => {
                  const amountsVisible = invoiceAmountsVisible(invoice);
                  const openInvoice = () => dispatchInvoicesState({ selectedInvoiceId: invoice.id });
                  return (
                    <tr
                      key={`table:${invoice.id}`}
                      tabIndex={0}
                      onClick={openInvoice}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          openInvoice();
                        }
                      }}
                      className={cn(
                        "cursor-pointer bg-card outline-none transition-colors hover:bg-muted/25 focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-primary/40",
                        selectedInvoiceId === invoice.id && "bg-primary/5",
                      )}
                    >
                      <td className="px-4 py-3">
                        <button type="button" className="font-semibold text-foreground hover:underline" onClick={openInvoice}>
                          {invoice.invoice_number}
                        </button>
                        <div className="mt-0.5 text-xs text-muted-foreground">{invoice.order_number}</div>
                        {portalInvoiceIsThirdParty(invoice) ? (
                          <div className="mt-0.5 text-xs text-muted-foreground" data-testid="portal-invoice-third-party">{thirdPartyPaidByText(invoice)}</div>
                        ) : null}
                      </td>
                      <td className="whitespace-nowrap px-4 py-3 text-muted-foreground"><PortalDateChip timestamp={invoice.issued_at} /></td>
                      <td className="px-4 py-3"><StatusBadge status={portalInvoiceShownStatus(invoice)}>{portalStatusLabel(portalInvoiceShownStatus(invoice))}</StatusBadge></td>
                      <td className="px-4 py-3"><StatusBadge tone={invoiceTypeBadgeTone(invoice.invoice_type)}>{invoiceTypeLabel(invoice.invoice_type)}</StatusBadge></td>
                      <td className="whitespace-nowrap px-4 py-3 text-right font-mono tabular-nums">
                        {amountsVisible ? formatPortalCurrency(portalInvoiceNetTotal(invoice), invoice.currency) : copy.hidden}
                        {amountsVisible ? portalInvoiceCreditLine(invoice, portalLang, formatPortalCurrency) ? <div className="mt-0.5 text-xs font-sans text-muted-foreground">{portalInvoiceCreditLine(invoice, portalLang, formatPortalCurrency)}</div> : null : null}
                      </td>
                      <td className="px-4 py-3 text-right">
                        {/* The amount and, under it, the pay button: side by side they ran into each other. */}
                        <div className="flex flex-col items-end gap-1.5">
                          <span className="whitespace-nowrap font-mono font-semibold tabular-nums text-foreground">{openAmountText(invoice)}</span>
                          {payOnlineButton(invoice, true)}
                        </div>
                      </td>
                      <td className="px-4 py-3 text-xs text-muted-foreground">{paymentProofText(invoice)}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
          <div className="grid gap-3 @[61.5rem]:hidden">
            {invoices.map((invoice) => {
              const amountsVisible = invoiceAmountsVisible(invoice);
              const openInvoice = () => dispatchInvoicesState({ selectedInvoiceId: invoice.id });

              return (
                <article
                  key={invoice.id}
                  role="button"
                  tabIndex={0}
                  onClick={openInvoice}
                  onKeyDown={(event) => {
                    if (event.target !== event.currentTarget) return;
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      openInvoice();
                    }
                  }}
                  className={cn(
                    "portal-list-item min-w-0 cursor-pointer space-y-3 rounded-xl border border-border/60 bg-card p-3 shadow-none outline-none transition-colors hover:border-border hover:bg-muted/30 focus-visible:ring-2 focus-visible:ring-primary/40 [overflow-wrap:anywhere]",
                    selectedInvoiceId === invoice.id && "border-primary/60 bg-primary/5 ring-2 ring-primary/15",
                  )}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <div className={tokens.text.eyebrow}>{invoice.invoice_number}</div>
                      <h2 className="mt-1 text-base font-semibold text-foreground">{invoice.order_number}</h2>
                      <p className="mt-0.5 text-xs text-muted-foreground">
                        {copy.issued} <PortalDateChip timestamp={invoice.issued_at} />
                      </p>
                      {portalInvoiceIsThirdParty(invoice) ? (
                        <p className="mt-1 text-xs text-muted-foreground">{thirdPartyPaidByText(invoice)}</p>
                      ) : null}
                      {/* Under the number, not beside it: beside it the two badges left the order
                          number and the date a 78 px column on a phone (QA 2026-12-08, T9-08). */}
                      <div className="mt-2 flex flex-wrap gap-1.5">
                        <StatusBadge status={portalInvoiceShownStatus(invoice)}>
                          {portalStatusLabel(portalInvoiceShownStatus(invoice))}
                        </StatusBadge>
                        <StatusBadge tone={invoiceTypeBadgeTone(invoice.invoice_type)}>
                          {invoiceTypeLabel(invoice.invoice_type)}
                        </StatusBadge>
                      </div>
                    </div>
                    <ChevronRight aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground/70" />
                  </div>
                  <div className="space-y-2">
                    <div className="grid grid-cols-2 gap-2">
                      <div className={cn("rounded-lg px-2.5 py-2", tokens.surface.mutedCard)}>
                        <div className="text-[11px] text-muted-foreground">{copy.total}</div>
                        <div className="mt-0.5 font-mono text-xs font-medium tabular-nums text-foreground">
                          {amountsVisible ? formatPortalCurrency(portalInvoiceNetTotal(invoice), invoice.currency) : copy.hidden}
                        </div>
                        {amountsVisible && portalInvoiceCreditLine(invoice, portalLang, formatPortalCurrency) ? (
                          <div className="mt-0.5 text-[11px] leading-tight text-muted-foreground">
                            {portalInvoiceCreditLine(invoice, portalLang, formatPortalCurrency)}
                          </div>
                        ) : null}
                      </div>
                      <div className={cn("rounded-lg px-2.5 py-2", tokens.surface.mutedCard)}>
                        <div className="text-[11px] text-muted-foreground">{copy.open}</div>
                        <div className="mt-0.5 font-mono text-sm font-semibold tabular-nums text-foreground">
                          {openAmountText(invoice)}
                        </div>
                      </div>
                    </div>
                    <div className={cn("flex flex-wrap items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-xs", tokens.surface.mutedCard)}>
                      <span className="text-muted-foreground">{copy.paymentProof}</span>
                      <span className="font-medium text-foreground">{paymentProofText(invoice)}</span>
                    </div>
                  </div>
                  {payOnlineButton(invoice)}
                </article>
              );
            })}
          </div>
          </div>
        )}
      </Section>

      <Sheet open={Boolean(selectedInvoiceId)} onOpenChange={(open) => { if (!open) dispatchInvoicesState({ selectedInvoiceId: "", detailActionError: "" }); }}>
        <SheetContent side="right" className="portal-invoice-sheet w-full border-l border-border p-0 sm:w-[calc(100vw-2rem)] sm:max-w-3xl data-[side=right]:sm:max-w-[min(48rem,calc(100vw-2rem))]">
          <AdminSheetScaffold
            title={detail ? detail.invoice_number : copy.invoiceDetail}
            headerClassName="px-4 py-3"
            bodyClassName="min-h-0 overscroll-y-contain [-webkit-overflow-scrolling:touch] space-y-3 px-4 py-3 pb-[max(1rem,var(--safe-area-bottom,env(safe-area-inset-bottom)))]"
          >
            <div className="space-y-3">
            {detailBusy ? (
              <div className={cn("flex items-center gap-3 rounded-xl px-4 py-3 text-sm text-muted-foreground", tokens.surface.softCard)}>
                <LoaderCircle className="size-4 animate-spin" />
                {copy.loadingInvoiceDetail}
              </div>
            ) : detailError ? (
              <Banner tone="error">
                {detailError}
              </Banner>
            ) : !detail ? (
              <div className={cn("rounded-xl px-3 py-3 text-sm text-muted-foreground", tokens.surface.dashed)}>
                {copy.chooseInvoiceCard}
              </div>
            ) : (
              <>
                {detailActionError ? (
                  <Banner tone="error">
                    <div className="flex items-start justify-between gap-2">
                      <span>{detailActionError}</span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="size-11 shrink-0 px-0 text-xs sm:h-6 sm:w-auto sm:px-1.5 pointer-coarse:size-11"
                        aria-label={copy.close}
                        onClick={() => dispatchInvoicesState({ detailActionError: "" })}
                      >
                        <X className="size-3.5" />
                      </Button>
                    </div>
                  </Banner>
                ) : null}
                <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={ReceiptText}>{copy.invoiceOverview}</SectionHeading>
                    </h2>
                    <div className="flex flex-wrap items-center gap-1.5">
                      <StatusBadge status={portalInvoiceShownStatus(detail)}>
                        {portalStatusLabel(portalInvoiceShownStatus(detail))}
                      </StatusBadge>
                      <StatusBadge tone={invoiceTypeBadgeTone(detail.invoice_type)}>
                        {invoiceTypeLabel(detail.invoice_type)}
                      </StatusBadge>
                    </div>
                  </div>
                  {(detail.online_payment_available || invoicePdfVisible(detail)) ? (
                    <div className="mt-2.5 grid grid-cols-1 gap-2 min-[390px]:grid-cols-2 sm:flex sm:flex-wrap sm:items-center">
                      {payOnlineButton(detail, false, "min-[390px]:col-span-2 sm:col-span-1")}
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className={cn("h-auto min-h-11 w-full justify-center whitespace-normal py-2 text-center sm:min-h-8 sm:w-auto sm:py-1.5 pointer-coarse:min-h-11", !invoicePdfVisible(detail) && "hidden")}
                        onClick={() => {
                          dispatchInvoicesState({ detailActionError: "" });
                          void openPortalInvoicePdf(detail.id, `${detail.invoice_number}.pdf`).catch((err) => {
                            dispatchInvoicesState({
                              detailActionError: err instanceof Error ? err.message : copy.failedToOpenPdf,
                            });
                          });
                        }}
                      >
                        {copy.previewPdf}
                      </Button>
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className={cn("h-auto min-h-11 w-full justify-center whitespace-normal py-2 text-center sm:min-h-8 sm:w-auto sm:py-1.5 pointer-coarse:min-h-11", !invoicePdfVisible(detail) && "hidden")}
                        onClick={() => {
                          dispatchInvoicesState({ detailActionError: "" });
                          void downloadPortalInvoicePdf(detail.id, `${detail.invoice_number}.pdf`).catch((err) => {
                            dispatchInvoicesState({
                              detailActionError: err instanceof Error ? err.message : copy.failedToDownloadPdf,
                            });
                          });
                        }}
                      >
                        <Download className="size-4 shrink-0" />
                        {copy.downloadPdf}
                      </Button>
                      {portalInvoiceHasStornoDocument(detail) && invoicePdfVisible(detail) ? (
                        <Button
                          type="button"
                          variant="outline"
                          className={cn(tokens.control.primaryButton, "h-auto min-h-11 w-full justify-center whitespace-normal py-2 text-center min-[390px]:col-span-2 sm:col-span-1 sm:min-h-9 sm:w-auto sm:py-1.5 pointer-coarse:min-h-11")}
                          data-testid="portal-storno-download"
                          onClick={() => {
                            dispatchInvoicesState({ detailActionError: "" });
                            void downloadPortalStornoPdf(detail.id, detail.invoice_number).catch((err) => {
                              dispatchInvoicesState({
                                detailActionError: err instanceof Error ? err.message : copy.failedToDownloadPdf,
                              });
                            });
                          }}
                        >
                          <Download className="size-4" />
                          {copy.stornoPdf}
                        </Button>
                      ) : null}
                    </div>
                  ) : null}
                  {(() => {
                    const overviewRows: Array<{ label: string; value: ReactNode }> = [
                      { label: copy.issuedAt, value: <PortalDateChip timestamp={detail.issued_at} /> },
                      { label: copy.dueDate, value: <PortalDateChip>{formatPortalDate(detail.due_date)}</PortalDateChip> },
                      { label: copy.order, value: detail.order_number },
                      {
                        label: copy.quote,
                        value:
                          invoiceDisplayQuoteNumber({
                            invoice_type: detail.invoice_type,
                            quote_number: detail.quote_number,
                            line_items: (detail.line_items ?? []) as unknown as InvoiceItem["line_items"],
                          }) || copy.notSet,
                      },
                      { label: copy.totalGross, value: invoiceAmountsVisible(detail) ? <span className="money">{formatPortalCurrency(detail.total_gross, detail.currency)}</span> : copy.hidden },
                    ];
                    if (invoiceAmountsVisible(detail) && Number(detail.credited_amount ?? 0) > 0) {
                      overviewRows.push({ label: copy.creditNotesTitle, value: <span className="money">{`−${formatPortalCurrency(detail.credited_amount, detail.currency)}`}</span> });
                    }
                    // The open balance nets out credited advances; without this row the
                    // patient cannot tell why it is lower than the total.
                    if (invoiceAmountsVisible(detail) && Number(detail.prepayment_applied_amount ?? 0) > 0) {
                      overviewRows.push({ label: ptx({ de: "Angerechnete Vorauszahlung", ru: "Зачтённая предоплата", en: "Applied advance", es: "Anticipo aplicado" }), value: <span className="money">{`−${formatPortalCurrency(detail.prepayment_applied_amount, detail.currency)}`}</span> });
                    }
                    // Payments, including credit moved here from another invoice: without
                    // this row the lines above do not add up to the open balance (QA D-10).
                    // "Paid" is what was booked to this invoice; money above
                    // what it asks for is the credit row below, not "paid"
                    // on the invoice (QA 2026-11-11 L4).
                    if (invoiceAmountsVisible(detail) && Number(detail.paid_amount ?? 0) > 0) {
                      overviewRows.push({ label: ptx({ de: "Bezahlt", ru: "Оплачено", en: "Paid", es: "Pagado" }), value: <span className="money">{`−${formatPortalCurrency(Math.max(0, Number(detail.paid_amount ?? 0) - Math.max(0, Number(detail.credit_balance ?? 0))), detail.currency)}`}</span> });
                    }
                    // The other parent's invoice: who pays it, no amount due (owner decision 2026-11-13).
                    if (detailPaidByRepresentative) {
                      overviewRows.push({ label: ptx({ de: "Zahler", ru: "Плательщик", en: "Payer", es: "Pagador" }), value: portalThirdPartyPayerLabel(detailListItem?.third_party_payer_name, detail.status === "paid", portalLang) });
                    } else {
                      overviewRows.push({ label: copy.openBalance, value: invoiceAmountsVisible(detail) ? <span className="money">{formatPortalCurrency(detail.balance_due, detail.currency)}</span> : copy.hidden });
                    }
                    if (invoiceAmountsVisible(detail) && Number(detail.credit_balance ?? 0) > 0) {
                      overviewRows.push({ label: ptx({ de: "Überzahlung als Guthaben (noch nicht verrechnet)", ru: "Переплата на балансе (ещё не зачтена)", en: "Overpayment as credit (not yet applied)", es: "Saldo a favor por sobrepago (aún no aplicado)" }), value: <span className="money">{formatPortalCurrency(detail.credit_balance, detail.currency)}</span> });
                    }
                    if (invoiceAmountsVisible(detail) && !detailPaidByRepresentative && Number(detail.advance_credit_available ?? 0) > 0) {
                      overviewRows.push({ label: copy.amountToPay, value: <span className="money">{formatPortalCurrency(detail.amount_to_pay, detail.currency)}</span> });
                    }
                    return (
                      <>
                        <dl className="mt-3 divide-y divide-border/50 rounded-xl border border-border/60 bg-muted/20 px-3 sm:hidden">
                          {overviewRows.map((row) => (
                            <div key={row.label} className="flex items-baseline justify-between gap-3 py-2 text-xs">
                              <dt className="min-w-0 text-muted-foreground">{row.label}</dt>
                              <dd className="shrink-0 text-right font-medium text-foreground">{row.value}</dd>
                            </div>
                          ))}
                        </dl>
                        <div className="mt-3 hidden gap-2 sm:grid sm:grid-cols-2">
                          {overviewRows.map((row) => (
                            <InfoRow key={row.label} className={cn("rounded-lg px-3 py-2", tokens.surface.mutedCard)} label={row.label} value={row.value} />
                          ))}
                        </div>
                      </>
                    );
                  })()}
                  {detail.notes ? (
                    <div className={cn("mt-3 rounded-lg px-3 py-2 text-sm text-muted-foreground", tokens.surface.mutedCard)}>
                      {detail.notes}
                    </div>
                  ) : null}
                </section>

                {detailCreditNotes.length > 0 ? (
                  <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={FileMinus}>{copy.creditNotesTitle}</SectionHeading>
                    </h2>
                    <p className={cn("mt-1", tokens.text.muted)}>
                      {ptx({
                        de: "Hier sehen Sie freigegebene Gutschriften und Stornierungen.",
                        ru: "Здесь показаны доступные вам кредит-ноты и их отмены.",
                        en: "Here you can view released credit notes and reversals.",
                        es: "Aquí puede consultar las notas de abono publicadas y sus anulaciones.",
                      })}
                    </p>
                    <div className="mt-3 space-y-2">
                      {detailCreditNotes.map((credit) => {
                        const isReversal = credit.transaction_type === "reversal";
                        return (
                          <div key={credit.id} className={cn("flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border/70 bg-background/70 p-3", credit.is_reversed && "opacity-70")}>
                            <div className="min-w-0">
                              <div className="text-sm font-semibold text-foreground">{credit.document_number}</div>
                              <div className="mt-1 text-xs text-muted-foreground"><PortalDateChip timestamp={credit.issued_on} /> · {credit.reason}</div>
                              {(credit.line_items ?? []).map((line, index) => (
                                <div key={`${index}-${line.description}`} className="mt-1 text-xs text-muted-foreground">
                                  {line.description} · {line.vat_rate} % · <span className="money">{formatPortalCurrency(line.line_gross, detail.currency)}</span>
                                </div>
                              ))}
                            </div>
                            <div className="text-right">
                              <div className="font-mono font-semibold tabular-nums text-emerald-700 dark:text-emerald-400">
                                {credit.amounts_visible ? `${isReversal ? "+" : "−"}${formatPortalCurrency(credit.amount_gross, detail.currency)}` : copy.hidden}
                              </div>
                              {credit.pdf_available ? (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="sm"
                                  className="mt-1.5 min-h-10 px-3 text-xs sm:mt-1 sm:h-7 sm:min-h-0 sm:px-2"
                                  onClick={() => {
                                    dispatchInvoicesState({ detailActionError: "" });
                                    void downloadPortalCreditNotePdf(detail.id, credit.id, credit.document_number).catch(() => {
                                      dispatchInvoicesState({ detailActionError: copy.creditNotePdfError });
                                    });
                                  }}
                                >
                                  {copy.creditNotePdf}
                                </Button>
                              ) : null}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </section>
                ) : null}

                {invoiceAmountsVisible(detail) ? (
                  <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={History}>{copy.paymentHistory}</SectionHeading>
                    </h2>
                    <div className="mt-3 space-y-2">
                      {detailPayments.length === 0 ? (
                        <div className={cn("rounded-xl px-3 py-3 text-sm text-muted-foreground", tokens.surface.dashed)}>
                          {copy.noPayments}
                        </div>
                      ) : (
                        detailPayments.map((payment) => {
                          const isReversal = payment.transaction_type === "reversal";
                          return (
                            <div
                              key={payment.id}
                              className={cn(
                                "flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border/70 bg-background/70 p-3",
                                payment.is_reversed && "opacity-70",
                              )}
                            >
                              <div>
                                <div className="flex flex-wrap items-center gap-2 text-sm font-semibold text-foreground">
                                  <span>
                                    {isReversal
                                      ? copy.paymentReversal
                                      : payment.payment_method === "credit_transfer"
                                        ? ptx({
                                            de: "Guthaben einer anderen Rechnung angerechnet",
                                            ru: "Зачтена переплата с другого счёта",
                                            en: "Credit from another invoice applied",
                                            es: "Saldo a favor de otra factura aplicado",
                                          })
                                        : copy.paymentReceived}
                                  </span>
                                  {payment.is_reversed ? (
                                    <StatusBadge tone="neutral">
                                      {copy.paymentReversed}
                                    </StatusBadge>
                                  ) : null}
                                </div>
                                <div className="mt-1 text-xs text-muted-foreground">
                                  <PortalDateChip timestamp={payment.received_on} /> · <PaymentMethodWithMark method={payment.payment_method} label={portalPaymentMethodLabel(payment.payment_method, portalLang)} />
                                </div>
                                {payment.payment_reference ? (
                                  <div className="mt-1 text-xs text-muted-foreground">
                                    {copy.paymentReference}: {payment.payment_reference}
                                  </div>
                                ) : null}
                              </div>
                              <div
                                className={cn(
                                  "font-mono font-semibold tabular-nums",
                                  isReversal ? "text-rose-700 dark:text-rose-400" : "text-emerald-700 dark:text-emerald-400",
                                )}
                              >
                                {isReversal ? "−" : "+"}
                                {formatPortalCurrency(payment.amount_gross, detail.currency)}
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>
                  </section>
                ) : null}

                {invoiceAmountsVisible(detail) && detailRefunds.length > 0 ? (
                  <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={Undo2}>{ptx({ de: "Rückzahlungen", ru: "Возвраты", en: "Refunds", es: "Reembolsos" })}</SectionHeading>
                    </h2>
                    <p className={cn("mt-1", tokens.text.muted)}>
                      {ptx({
                        de: "Hier sehen Sie tatsächlich ausgezahlte Guthaben und eventuelle Stornierungen.",
                        ru: "Здесь показаны фактически возвращённые суммы и возможные сторнирования.",
                        en: "Here you can view paid-out refunds and any reversals.",
                        es: "Aquí puede consultar los reembolsos abonados y sus posibles anulaciones.",
                      })}
                    </p>
                    <div className="mt-3 space-y-2">
                      {detailRefunds.map((refund) => {
                        const isReversal = refund.transaction_type === "reversal";
                        return (
                          <div
                            key={refund.id}
                            className={cn(
                              "flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border/70 bg-background/70 p-3",
                              refund.is_reversed && "opacity-70",
                            )}
                          >
                            <div>
                              <div className="flex flex-wrap items-center gap-2 text-sm font-semibold text-foreground">
                                <span>
                                  {refund.payment_method === "credit_transfer"
                                    ? isReversal
                                      ? ptx({ de: "Umbuchung des Guthabens storniert", ru: "Перенос переплаты отменён", en: "Credit transfer reversed", es: "Transferencia de saldo anulada" })
                                      : ptx({ de: "Guthaben auf eine andere Rechnung umgebucht", ru: "Переплата перенесена на другой счёт", en: "Credit transferred to another invoice", es: "Saldo transferido a otra factura" })
                                    : isReversal
                                      ? ptx({ de: "Rückzahlungsstorno", ru: "Сторно возврата", en: "Refund reversal", es: "Anulación de reembolso" })
                                      : ptx({ de: "Rückzahlung ausgeführt", ru: "Возврат выполнен", en: "Refund issued", es: "Reembolso emitido" })}
                                </span>
                                {refund.is_reversed ? (
                                  <StatusBadge tone="neutral">
                                    {ptx({ de: "Storniert", ru: "Сторнирован", en: "Reversed", es: "Anulado" })}
                                  </StatusBadge>
                                ) : null}
                              </div>
                              <div className="mt-1 text-xs text-muted-foreground">
                                <PortalDateChip timestamp={refund.refunded_on} /> · {refund.reason}
                              </div>
                              <div className="mt-1 text-xs text-muted-foreground">
                                {portalPaymentMethodLabel(refund.payment_method, portalLang)}
                                {refund.payment_reference ? ` · ${refund.payment_reference}` : ""}
                              </div>
                            </div>
                            <div
                              className={cn(
                                "font-mono font-semibold tabular-nums",
                                isReversal ? "text-foreground" : "text-rose-700 dark:text-rose-400",
                              )}
                            >
                              {isReversal ? "+" : "−"}
                              {formatPortalCurrency(refund.amount_gross, detail.currency)}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </section>
                ) : null}

                {detailDunningLetters.length > 0 ? (
                  <section
                    className={cn("rounded-xl p-3", tokens.surface.card)}
                    data-testid="portal-dunning-letters"
                  >
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={Bell}>{ptx({ de: "Zahlungserinnerungen und Mahnungen", ru: "Напоминания и требования об оплате", en: "Payment reminders and dunning notices", es: "Recordatorios y requerimientos de pago" })}</SectionHeading>
                    </h2>
                    <div className="mt-3 space-y-2">
                      {detailDunningLetters.map((letter) => (
                        <div
                          key={letter.id}
                          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border/70 bg-background/70 p-3"
                        >
                          <div>
                            <div className="text-sm font-semibold text-foreground">{letter.title}</div>
                            <div className="mt-1 text-xs text-muted-foreground">
                              <PortalDateChip timestamp={letter.sent_at} />
                              {letter.payment_due_date
                                ? <> · {ptx({ de: "zahlbar bis", ru: "оплатить до", en: "payable by", es: "pagadero hasta" })} <PortalDateChip timestamp={letter.payment_due_date} /></>
                                : ""}
                              {" · "}<span className="money">{formatPortalCurrency(letter.balance_due, detail.currency)}</span>
                            </div>
                          </div>
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="min-h-10 gap-1.5 rounded-lg px-3 sm:h-8 sm:min-h-0"
                            onClick={() => {
                              dispatchInvoicesState({ detailActionError: "" });
                              void downloadPortalDunningLetter(detail.id, letter).catch((err) => {
                                dispatchInvoicesState({
                                  detailActionError:
                                    err instanceof Error ? err.message : copy.failedToDownloadPdf,
                                });
                              });
                            }}
                          >
                            <Download className="size-3.5" />
                            PDF
                          </Button>
                        </div>
                      ))}
                    </div>
                  </section>
                ) : null}

                {/* Nothing to pay and nothing uploaded (e.g. a final settled
                    by advances): no empty proof section (QA 2026-11-16 S3-4). */}
                {portalInvoiceNothingToPay(detail) && !(Number(detail.payment_proof_count ?? 0) > 0) ? null : (
                <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div>
                      <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                        <SectionHeading icon={FileCheck}>{copy.paymentProof}</SectionHeading>
                      </h2>
                      <p className={cn("mt-1", tokens.text.muted)}>
                        {detailPaidByRepresentative
                          ? ptx({
                              de: `Diese Rechnung zahlt ${detailListItem?.third_party_payer_name?.trim() || "die andere gesetzliche Vertretung"}; von Ihnen ist kein Zahlungsnachweis nötig.`,
                              ru: `Этот счёт оплачивает ${detailListItem?.third_party_payer_name?.trim() || "другой законный представитель"}; подтверждение оплаты от вас не нужно.`,
                              en: `This invoice is paid by ${detailListItem?.third_party_payer_name?.trim() || "the other legal representative"}; no payment proof is needed from you.`,
                              es: `Esta factura la paga ${detailListItem?.third_party_payer_name?.trim() || "el otro representante legal"}; no es necesario que suba un comprobante de pago.`,
                            })
                          : detailIsThirdParty
                          ? ptx({
                              de: "Diese Rechnung zahlt der Zahler; von Ihnen ist kein Zahlungsnachweis nötig.",
                              ru: "Этот счёт оплачивает плательщик; подтверждение оплаты от вас не нужно.",
                              en: "This invoice is paid by the payer; no payment proof is needed from you.",
                              es: "Esta factura la paga el pagador; no es necesario que suba un comprobante de pago.",
                            })
                          : portalInvoiceNothingToPay(detail)
                          ? null
                          : copy.uploadProofHint}
                      </p>
                    </div>
                    {detailIsThirdParty || portalInvoiceNothingToPay(detail) ? null : (
                      <Button
                        type="button"
                        variant={detail.online_payment_available ? "outline" : "default"}
                        className={cn(tokens.control.primaryButton, "min-h-11 w-full justify-center sm:min-h-9 sm:w-auto pointer-coarse:min-h-11")}
                        disabled={uploadBusy || ["paid", "cancelled"].includes(detail.status)}
                        onClick={() => {
                          dispatchInvoicesState({ uploadError: "", uploadOpen: true });
                        }}
                      >
                        <Upload className="size-4" />
                        {copy.uploadPaymentProof}
                      </Button>
                    )}
                  </div>
                  {detailIsThirdParty && !(Number(detail.payment_proof_count ?? 0) > 0) ? null : (
                    <div className="mt-3 grid grid-cols-1 gap-2 sm:grid-cols-2">
                      <InfoRow className={cn("rounded-lg px-3 py-2", tokens.surface.mutedCard)} label={copy.uploadedProofs} value={String(detail.payment_proof_count ?? 0)} />
                      <InfoRow className={cn("rounded-lg px-3 py-2", tokens.surface.mutedCard)}
                        label={copy.latestUpload}
                        value={detail.last_payment_proof_at ? <PortalDateChip timestamp={detail.last_payment_proof_at} /> : (detailIsThirdParty || portalInvoiceNeedsNoPaymentProof(detail)) ? "—" : copy.notUploaded}
                      />
                    </div>
                  )}
                </section>
                )}

                <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                  <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                    <SectionHeading icon={ListOrdered}>{copy.lineItems}</SectionHeading>
                  </h2>
                  <div className="mt-3 space-y-2">
                    {!detail.line_items || detail.line_items.length === 0 ? (
                      <div className={cn("rounded-xl px-3 py-3 text-sm text-muted-foreground", tokens.surface.dashed)}>
                        {copy.noLineItems}
                      </div>
                    ) : (
                      detail.line_items.map((line, index) => (
                        <InvoiceLineCard
                          key={`${[
                            detail.id,
                            line.description,
                            line.quantity,
                            line.unit_price,
                            line.line_gross,
                          ].join("|")}-${index}`}
                          line={line}
                          currency={detail.currency}
                        />
                      ))
                    )}
                  </div>
                </section>
              </>
            )}
            </div>
          </AdminSheetScaffold>
        </SheetContent>
      </Sheet>

      <Dialog
        open={uploadOpen}
        onOpenChange={(open) => {
          if (uploadBusy) return;
          dispatchInvoicesState(
            open
              ? { uploadOpen: true }
              : { uploadOpen: false, uploadFile: null, uploadNote: "", uploadError: "" },
          );
        }}
      >
        <AdminDialogScaffold
          title={copy.uploadPaymentProof}
          maxWidthClassName="sm:max-w-xl"
          bodyClassName="bg-card [&_label]:font-mono [&_label]:text-xs"
          onSubmit={(event) => void handlePaymentProofUpload(event)}
          footer={
            <div className="flex flex-col-reverse gap-2 px-4 py-3 sm:flex-row sm:flex-wrap sm:justify-end">
              <Button
                type="button"
                variant="outline"
                className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11"
                disabled={uploadBusy}
                onClick={() => dispatchInvoicesState({ uploadOpen: false, uploadFile: null, uploadNote: "", uploadError: "" })}
              >
                {copy.cancel}
              </Button>
              <Button type="submit" className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11" disabled={uploadBusy}>
                {uploadBusy ? <LoaderCircle className="size-4 animate-spin" /> : <Upload className="size-4" />}
                {copy.sendProof}
              </Button>
            </div>
          }
        >
            <Field label={copy.file} htmlFor="invoice-payment-proof">
              <FilePicker
                id="invoice-payment-proof"
                selected={uploadFile}
                accept={PORTAL_UPLOAD_ACCEPT}
                onChange={(event) => {
                  const file = event.target.files?.[0] ?? null;
                  const problem = file ? portalUploadProblem(file) : null;
                  dispatchInvoicesState({
                    uploadFile: file,
                    uploadError: problem ? portalUploadProblemMessage(problem, portalLang) : "",
                  });
                }}
              />
            </Field>
            <Field label={copy.note} htmlFor="invoice-payment-proof-note">
              <textarea
                id="invoice-payment-proof-note"
                className={cn(textareaClass, "min-h-24 text-base md:text-sm pointer-coarse:text-base")}
                placeholder={copy.notePlaceholder}
                value={uploadNote}
                onChange={(event) => dispatchInvoicesState({ uploadNote: event.target.value })}
              />
            </Field>
            {uploadError ? <Banner tone="error">{uploadError}</Banner> : null}
        </AdminDialogScaffold>
      </Dialog>
    </div>
  );
}

export function PatientInvoicesPage(...args: Parameters<typeof usePatientInvoicesPageContent>) {
  return usePatientInvoicesPageContent(...args);
}

function InvoiceLineCard({ line, currency }: { line: PortalInvoiceLineItem; currency?: string }) {
  const { portalLang } = usePortalLang();
  const copy = portalInvoicesText(portalLang);
  const { formatPortalCurrency } = usePortalLabels(portalLang);
  const { t } = useLang();
  const description = agencyServiceNameLabel(undefined, line.description, t);
  const figures = portalInvoiceLineFigures(
    line,
    {
      quantity: copy.qty,
      unitPrice: copy.unit,
      discount: copy.discount,
      net: copy.net,
      vat: copy.vat,
    },
    (value) => formatPortalCurrency(value, currency),
  );
  return (
    <article className={cn("rounded-xl px-3 py-3", tokens.surface.mutedCard)}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <p className="text-sm font-semibold text-foreground">{description}</p>
          {figures.length > 0 ? (
            <p className={cn("mt-1", tokens.text.muted)}>{figures.join(" · ")}</p>
          ) : null}
        </div>
        <CountBadge>{formatPortalCurrency(line.line_gross, currency)}</CountBadge>
      </div>
      {line.comment ? <p className="mt-3 break-words text-sm text-foreground">{line.comment}</p> : null}
      {line.notes ? <p className={cn("mt-3", tokens.text.muted)}>{line.notes}</p> : null}
    </article>
  );
}
