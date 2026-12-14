import type { StatusTone } from "@/components/ui-shell";
import { normalizePortalLang, portalText, type PortalLang } from "@/lib/portal-i18n";
import type {
  PortalAccountStatement,
  PortalDunningLetter,
  PortalInvoiceCreditNoteTransaction,
  PortalInvoiceItem,
  PortalInvoicePaymentTransaction,
  PortalInvoiceRefundTransaction,
} from "@/pages/patients/model/portal-shared";

import type { PortalUploadProblem } from "./portal-upload-types";

export const PORTAL_INVOICE_REALTIME_EVENTS = [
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

export type MollieReturnBanner = {
  tone: "success" | "info" | "error";
  text: string;
  retryable?: boolean;
};

export interface PatientInvoicesState {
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

export type PatientInvoicesAction =
  | Partial<PatientInvoicesState>
  | ((current: PatientInvoicesState) => Partial<PatientInvoicesState>);

export const INITIAL_PATIENT_INVOICES_STATE: PatientInvoicesState = {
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

export function patientInvoicesReducer(
  current: PatientInvoicesState,
  action: PatientInvoicesAction,
): PatientInvoicesState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

export function invoiceAmountsVisible(invoice: PortalInvoiceItem) {
  return invoice.portal_visibility?.amounts_visible_to_patient ?? true;
}

export function invoicePdfVisible(invoice: PortalInvoiceItem) {
  return invoice.portal_visibility?.pdf_visible_to_patient ?? true;
}

export function invoiceTypeBadgeTone(invoiceType: string): StatusTone {
  if (invoiceType === "advance") return "brand";
  if (invoiceType === "interim") return "info";
  if (invoiceType === "final") return "success";
  return "neutral";
}

export function isSettledInvoiceStatus(invoice: PortalInvoiceItem) {
  return (
    ["paid", "cancelled", "credited"].includes(invoice.display_status ?? invoice.status) ||
    ["paid", "cancelled"].includes(invoice.status)
  );
}

export function portalPaymentMethodLabel(method: string, lang: PortalLang | string) {
  const normalized = normalizePortalLang(lang, "ru");
  const labels: Record<string, Record<PortalLang, string>> = {
    mollie: { de: "Online", ru: "Онлайн", en: "Online", es: "En línea" },
    bank_transfer: {
      de: "Überweisung",
      ru: "Банковский перевод",
      en: "Bank transfer",
      es: "Transferencia bancaria",
    },
    card: { de: "Karte", ru: "Карта", en: "Card", es: "Tarjeta" },
    cash: { de: "Bar", ru: "Наличные", en: "Cash", es: "Efectivo" },
    direct_debit: {
      de: "Lastschrift",
      ru: "Прямое списание",
      en: "Direct debit",
      es: "Domiciliación bancaria",
    },
    cheque: { de: "Scheck", ru: "Чек", en: "Cheque", es: "Cheque" },
    other: { de: "Sonstige", ru: "Другое", en: "Other", es: "Otro" },
    legacy_import: {
      de: "Übernommener Bestand",
      ru: "Перенесённый остаток",
      en: "Carried-over balance",
      es: "Saldo transferido",
    },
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

export function portalInvoiceNetTotal(invoice: {
  total_gross?: unknown;
  credited_amount?: unknown;
}) {
  return Number(invoice.total_gross ?? 0) - Number(invoice.credited_amount ?? 0);
}

export function portalAccountStateLabel(state: string, lang: PortalLang | string) {
  const normalized = normalizePortalLang(lang, "ru");
  const labels: Record<string, Record<PortalLang, string>> = {
    paid: { de: "Bezahlt", ru: "Оплачено", en: "Paid", es: "Pagado" },
    credited: { de: "Gutgeschrieben", ru: "Закрыт кредит-нотой", en: "Credited", es: "Abonado" },
    partially_paid: {
      de: "Teilweise bezahlt",
      ru: "Частично оплачено",
      en: "Partially paid",
      es: "Pagado parcialmente",
    },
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

export function portalUploadProblemMessage(problem: PortalUploadProblem, lang: PortalLang): string {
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

export function formatPortalCountLabel(template: string, count: number) {
  return template.replace("{count}", String(count));
}

export function portalInvoicesText(lang: PortalLang) {
  return {
    myInvoices: portalText(lang, {
      de: "Meine Rechnungen",
      ru: "Мои счета",
      en: "My invoices",
      es: "Mis facturas",
    }),
    openDocuments: portalText(lang, {
      de: "Dokumente öffnen",
      ru: "Открыть документы",
      en: "Open documents",
      es: "Abrir documentos",
    }),
    refresh: portalText(lang, {
      de: "Aktualisieren",
      ru: "Обновить",
      en: "Refresh",
      es: "Actualizar",
    }),
    visibleInvoices: portalText(lang, {
      de: "Sichtbare Rechnungen",
      ru: "Доступные счета",
      en: "Visible invoices",
      es: "Facturas visibles",
    }),
    outstandingBalance: portalText(lang, {
      de: "Offener Saldo",
      ru: "Открытый баланс",
      en: "Outstanding balance",
      es: "Saldo pendiente",
    }),
    partlyHidden: portalText(lang, {
      de: "Teilweise ausgeblendet",
      ru: "Часть данных скрыта",
      en: "Partially hidden",
      es: "Parcialmente oculto",
    }),
    missingPaymentProof: portalText(lang, {
      de: "Ohne Zahlungsnachweis",
      ru: "Без подтверждения оплаты",
      en: "Missing payment proof",
      es: "Sin comprobante de pago",
    }),
    overdueCount: portalText(lang, {
      de: "{count} überfällig",
      ru: "Просрочено: {count}",
      en: "{count} overdue",
      es: "{count} vencidas",
    }),
    noInvoicesReleasedYet: portalText(lang, {
      de: "Noch keine Rechnungen freigegeben",
      ru: "Счета пока не открыты",
      en: "No invoices released yet",
      es: "Aún no hay facturas publicadas",
    }),
    billingSnapshotsHint: portalText(lang, {
      de: "Rechnungen erscheinen hier, sobald sie für das Patientenportal freigegeben wurden.",
      ru: "Счета появятся здесь сразу после публикации для личного кабинета.",
      en: "Invoices will appear here once they have been released to your patient portal.",
      es: "Las facturas aparecerán aquí en cuanto se publiquen en su portal del paciente.",
    }),
    invoiceOrderCol: portalText(lang, {
      de: "Rechnung / Auftrag",
      ru: "Счёт / заказ",
      en: "Invoice / Order",
      es: "Factura / Pedido",
    }),
    issued: portalText(lang, {
      de: "Ausgestellt",
      ru: "Выставлен",
      en: "Issued",
      es: "Emitida",
    }),
    status: portalText(lang, { de: "Status", ru: "Статус", en: "Status", es: "Estado" }),
    type: portalText(lang, { de: "Typ", ru: "Тип", en: "Type", es: "Tipo" }),
    total: portalText(lang, { de: "Gesamt", ru: "Всего", en: "Total", es: "Total" }),
    open: portalText(lang, { de: "Offen", ru: "Открыто", en: "Open", es: "Pendiente" }),
    paymentProof: portalText(lang, {
      de: "Zahlungsnachweis",
      ru: "Подтверждение оплаты",
      en: "Payment proof",
      es: "Comprobante de pago",
    }),
    hidden: portalText(lang, { de: "Ausgeblendet", ru: "Скрыто", en: "Hidden", es: "Oculto" }),
    uploaded: portalText(lang, { de: "Hochgeladen", ru: "Загружено", en: "Uploaded", es: "Subido" }),
    notUploaded: portalText(lang, {
      de: "Nicht hochgeladen",
      ru: "Не загружено",
      en: "Not uploaded",
      es: "No subido",
    }),
    notSet: portalText(lang, {
      de: "Nicht angegeben",
      ru: "Не указано",
      en: "Not set",
      es: "Sin especificar",
    }),
    invoiceDetail: portalText(lang, {
      de: "Rechnungsdetails",
      ru: "Детали счёта",
      en: "Invoice details",
      es: "Detalles de la factura",
    }),
    loadingInvoiceDetail: portalText(lang, {
      de: "Rechnungsdetails werden geladen…",
      ru: "Загружаем детали счёта…",
      en: "Loading invoice details…",
      es: "Cargando detalles de la factura…",
    }),
    chooseInvoiceCard: portalText(lang, {
      de: "Wählen Sie eine Rechnung aus, um Details zu sehen.",
      ru: "Выберите счёт, чтобы открыть детали.",
      en: "Select an invoice to view details.",
      es: "Seleccione una factura para ver los detalles.",
    }),
    close: portalText(lang, { de: "Schließen", ru: "Закрыть", en: "Close", es: "Cerrar" }),
    invoiceOverview: portalText(lang, {
      de: "Rechnungsübersicht",
      ru: "Обзор счёта",
      en: "Invoice overview",
      es: "Resumen de la factura",
    }),
    previewPdf: portalText(lang, {
      de: "PDF ansehen",
      ru: "Открыть PDF",
      en: "View PDF",
      es: "Ver PDF",
    }),
    downloadPdf: portalText(lang, {
      de: "PDF herunterladen",
      ru: "Скачать PDF",
      en: "Download PDF",
      es: "Descargar PDF",
    }),
    stornoPdf: portalText(lang, {
      de: "Stornorechnung PDF",
      ru: "Сторно PDF",
      en: "Cancellation PDF",
      es: "PDF de anulación",
    }),
    issuedAt: portalText(lang, {
      de: "Ausstellungsdatum",
      ru: "Дата выставления",
      en: "Issue date",
      es: "Fecha de emisión",
    }),
    dueDate: portalText(lang, {
      de: "Fällig am",
      ru: "Срок оплаты",
      en: "Due date",
      es: "Fecha de vencimiento",
    }),
    order: portalText(lang, { de: "Auftrag", ru: "Заказ", en: "Order", es: "Pedido" }),
    quote: portalText(lang, {
      de: "Kostenvoranschlag",
      ru: "Смета",
      en: "Cost estimate",
      es: "Presupuesto",
    }),
    totalGross: portalText(lang, {
      de: "Gesamtbetrag",
      ru: "Итого брутто",
      en: "Total gross",
      es: "Importe total",
    }),
    openBalance: portalText(lang, {
      de: "Offener Betrag",
      ru: "Остаток к оплате",
      en: "Open balance",
      es: "Importe pendiente",
    }),
    amountToPay: portalText(lang, {
      de: "Noch zu zahlen",
      ru: "К оплате",
      en: "Amount to pay",
      es: "Importe a pagar",
    }),
    creditNotesTitle: portalText(lang, {
      de: "Gutschriften",
      ru: "Кредит-ноты",
      en: "Credit notes",
      es: "Notas de abono",
    }),
    creditNotePdf: portalText(lang, {
      de: "Korrektur PDF",
      ru: "PDF корректировки",
      en: "Credit note PDF",
      es: "PDF de abono",
    }),
    creditNotePdfError: portalText(lang, {
      de: "Korrektur-PDF konnte nicht geladen werden.",
      ru: "Не удалось скачать PDF корректировки.",
      en: "Failed to download credit note PDF.",
      es: "No se pudo descargar el PDF de la nota de abono.",
    }),
    paymentHistory: portalText(lang, {
      de: "Zahlungshistorie",
      ru: "История оплат",
      en: "Payment history",
      es: "Historial de pagos",
    }),
    noPayments: portalText(lang, {
      de: "Noch keine Zahlungen verbucht.",
      ru: "Оплаты пока не зарегистрированы.",
      en: "No payments recorded yet.",
      es: "Aún no hay pagos registrados.",
    }),
    paymentReceived: portalText(lang, {
      de: "Zahlung eingegangen",
      ru: "Оплата получена",
      en: "Payment received",
      es: "Pago recibido",
    }),
    paymentReversal: portalText(lang, {
      de: "Zahlung storniert",
      ru: "Отмена оплаты",
      en: "Payment reversal",
      es: "Anulación de pago",
    }),
    paymentReversed: portalText(lang, {
      de: "Storniert",
      ru: "Отменено",
      en: "Reversed",
      es: "Anulado",
    }),
    paymentReference: portalText(lang, {
      de: "Referenz",
      ru: "Назначение / референс",
      en: "Reference",
      es: "Referencia",
    }),
    uploadProofHint: portalText(lang, {
      de: "Laden Sie einen Überweisungsbeleg oder eine Zahlungsbestätigung hoch, sobald Sie gezahlt haben.",
      ru: "Загрузите квитанцию о переводе или подтверждение оплаты после перечисления средств.",
      en: "Upload a bank transfer receipt or payment confirmation once you have sent the payment.",
      es: "Suba un justificante de transferencia o confirmación de pago una vez realizada la transferencia.",
    }),
    uploadPaymentProof: portalText(lang, {
      de: "Zahlungsnachweis hochladen",
      ru: "Загрузить подтверждение оплаты",
      en: "Upload payment proof",
      es: "Subir comprobante de pago",
    }),
    uploadedProofs: portalText(lang, {
      de: "Hochgeladene Nachweise",
      ru: "Загружено подтверждений",
      en: "Uploaded proofs",
      es: "Comprobantes subidos",
    }),
    latestUpload: portalText(lang, {
      de: "Letzter Upload",
      ru: "Последняя загрузка",
      en: "Latest upload",
      es: "Última subida",
    }),
    lineItems: portalText(lang, {
      de: "Rechnungspositionen",
      ru: "Позиции счёта",
      en: "Line items",
      es: "Conceptos de la factura",
    }),
    noLineItems: portalText(lang, {
      de: "Keine Rechnungspositionen verfügbar.",
      ru: "Позиции счёта недоступны.",
      en: "No line items available.",
      es: "No hay conceptos disponibles.",
    }),
    cancel: portalText(lang, { de: "Abbrechen", ru: "Отмена", en: "Cancel", es: "Cancelar" }),
    sendProof: portalText(lang, {
      de: "Nachweis senden",
      ru: "Отправить подтверждение",
      en: "Send proof",
      es: "Enviar comprobante",
    }),
    file: portalText(lang, { de: "Datei", ru: "Файл", en: "File", es: "Archivo" }),
    note: portalText(lang, { de: "Notiz", ru: "Комментарий", en: "Note", es: "Nota" }),
    notePlaceholder: portalText(lang, {
      de: "Optional: Verwendungszweck, Zahlungsdatum oder Hinweis",
      ru: "Необязательно: назначение платежа, дата перевода или пояснение",
      en: "Optional: transfer reference, payment date, or note",
      es: "Opcional: concepto de transferencia, fecha de pago o aclaración",
    }),
    chooseFileFirst: portalText(lang, {
      de: "Bitte zuerst eine Datei auswählen.",
      ru: "Сначала выберите файл.",
      en: "Please choose a file first.",
      es: "Seleccione primero un archivo.",
    }),
    proofUploadedNotice: portalText(lang, {
      de: "Zahlungsnachweis wurde für das Abrechnungsteam hochgeladen.",
      ru: "Подтверждение оплаты загружено для отдела биллинга.",
      en: "Payment proof has been uploaded for the billing team.",
      es: "El comprobante de pago se ha subido para el equipo de facturación.",
    }),
    failedToLoadInvoices: portalText(lang, {
      de: "Rechnungen konnten nicht geladen werden.",
      ru: "Не удалось загрузить счета.",
      en: "Failed to load invoices.",
      es: "No se pudieron cargar las facturas.",
    }),
    failedToLoadDetail: portalText(lang, {
      de: "Rechnungsdetails konnten nicht geladen werden.",
      ru: "Не удалось загрузить детали счёта.",
      en: "Failed to load invoice details.",
      es: "No se pudieron cargar los detalles de la factura.",
    }),
    failedToOpenPdf: portalText(lang, {
      de: "Rechnungs-PDF konnte nicht geöffnet werden.",
      ru: "Не удалось открыть PDF счёта.",
      en: "Failed to open invoice PDF.",
      es: "No se pudo abrir el PDF de la factura.",
    }),
    failedToDownloadPdf: portalText(lang, {
      de: "Rechnungs-PDF konnte nicht heruntergeladen werden.",
      ru: "Не удалось скачать PDF счёта.",
      en: "Failed to download invoice PDF.",
      es: "No se pudo descargar el PDF de la factura.",
    }),
    failedToUploadProof: portalText(lang, {
      de: "Zahlungsnachweis konnte nicht hochgeladen werden.",
      ru: "Не удалось загрузить подтверждение оплаты.",
      en: "Failed to upload payment proof.",
      es: "No se pudo subir el comprobante de pago.",
    }),
    payOnline: portalText(lang, {
      de: "Online bezahlen",
      ru: "Оплатить онлайн",
      en: "Pay online",
      es: "Pagar en línea",
    }),
    qty: portalText(lang, { de: "Menge", ru: "Кол-во", en: "Qty", es: "Cant." }),
    unit: portalText(lang, {
      de: "Einzelpreis",
      ru: "Цена",
      en: "Unit price",
      es: "Precio unit.",
    }),
    discount: portalText(lang, { de: "Rabatt", ru: "Скидка", en: "Discount", es: "Descuento" }),
    net: portalText(lang, { de: "netto", ru: "нетто", en: "net", es: "neto" }),
    vat: portalText(lang, { de: "MwSt.", ru: "НДС", en: "VAT", es: "IVA" }),
  };
}

export type PortalInvoicesCopy = ReturnType<typeof portalInvoicesText>;
