import {
  formatEnumLabelFromKeys,
  formatUnknownValue,
  type Lang,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";
import { moneyInputText, parseMoneyInput } from "@/lib/money";
import { seedTaxProfileNameByText, seedTaxProfileText } from "@/lib/tax-profile-labels";
import { blankCreateForm } from "./invoice-model";
import type { InvoiceRefundDraft } from "./invoice-detail-drafts";
import type {
  AccountingLedgerPayload,
  CreateForm,
  DunningEvent,
  DunningForm,
  InvoiceCreditNoteTransaction,
  InvoiceItem,
  InvoicePaymentTransaction,
  InvoiceRefundTransaction,
  InvoiceType,
  OrderOption,
  PayerForm,
  PatientOption,
  QuoteOption,
  StatusForm,
  VisibilityForm,
} from "./types";

export type StatePatch<T> = T | ((current: T) => T);

export const MOLLIE_PAY_LINK_NOTE = "Online-Zahlung über Mollie (Zahlungslink ohne Anmeldung)";
export const INVOICE_DEFAULT_FROZEN_COLUMNS = ["invoice_number", "patient_name"];
export const INVOICE_AMOUNT_CELL_CLASS = "min-w-0";
export const INVOICE_DEFAULT_HIDDEN_COLUMNS = ["patient_pid", "quote_number"];
export const INVOICE_MAX_FROZEN_COLUMNS = 3;
export const ACCOUNTING_DEFAULT_FROZEN_COLUMNS = ["entry_date", "description"];
export const ACCOUNTING_MAX_FROZEN_COLUMNS = 3;
export const INVOICE_CREDIT_NOTE_SECTION_ID = "invoice-credit-note-section";

export const INVOICE_PAYMENT_METHOD_OPTIONS = [
  "bank_transfer",
  "card",
  "cash",
  "direct_debit",
  "cheque",
  "other",
] as const;

export const INVOICE_REFUND_METHOD_OPTIONS = [
  "bank_transfer",
  "card",
  "cash",
  "direct_debit",
  "cheque",
  "mollie",
  "other",
] as const;

export const INVOICE_STATUS_LABEL_KEYS = {
  draft: "revenue_invoice_status_draft",
  sent: "revenue_invoice_status_sent",
  partially_paid: "revenue_invoice_status_partially_paid",
  paid: "revenue_invoice_status_paid",
  overdue: "revenue_invoice_status_overdue",
  cancelled: "revenue_invoice_status_cancelled",
  credited: "revenue_invoice_status_credited",
  advance_covered: "revenue_invoice_status_advance_covered",
  advance_set_off: "revenue_invoice_status_advance_set_off",
} satisfies Partial<Record<string, TranslationKey>>;

export const INVOICE_TYPE_LABEL_KEYS = {
  advance: "revenue_invoice_type_advance",
  interim: "revenue_invoice_type_interim",
  final: "revenue_invoice_type_final",
} satisfies Partial<Record<string, TranslationKey>>;

export const DUNNING_LEVEL_LABEL_KEYS = {
  first: "revenue_dunning_level_first",
  second: "revenue_dunning_level_second",
  collections: "revenue_dunning_level_collections",
} satisfies Partial<Record<string, TranslationKey>>;

export const ACCOUNTING_DIRECTION_LABEL_KEYS = {
  income: "revenue_accounting_direction_income",
  expense: "revenue_accounting_direction_expense",
} satisfies Partial<Record<string, TranslationKey>>;

export const ACCOUNTING_CATEGORY_LABEL_KEYS = {
  service_revenue: "revenue_accounting_category_service_revenue",
  cost_passthrough_revenue: "revenue_accounting_category_cost_passthrough_revenue",
  patient_credit: "finance_accounting_category_patient_credit",
  provider_expense: "revenue_accounting_category_provider_expense",
} satisfies Partial<Record<string, TranslationKey>>;

export const REDACTION_REASON_LABEL_KEYS = {
  invoice_hidden_from_patient: "revenue_invoices_redaction_invoice_hidden",
  amounts_hidden_from_patient: "revenue_invoices_redaction_amounts_hidden",
  line_items_hidden_from_patient: "revenue_invoices_redaction_line_items_hidden",
} satisfies Partial<Record<string, TranslationKey>>;

export const VAT_SOURCE_LABEL_KEYS = {
  catalog: "finance_catalog_vat_source_catalog",
  tax_profile: "finance_catalog_vat_source_tax_profile",
  manual: "finance_catalog_vat_source_manual",
  legacy: "finance_catalog_vat_source_legacy",
  pass_through: "finance_catalog_vat_source_pass_through",
} satisfies Partial<Record<string, TranslationKey>>;

export const STAFF_INVOICE_REALTIME_EVENTS = [
  "invoice.created",
  "invoice.status_changed",
  "invoice.payment_recorded",
  "invoice.payment_reversed",
  "invoice.refund_recorded",
  "invoice.refund_reversed",
  "invoice.credit_note_created",
  "invoice.credit_note_reversed",
  "invoice.dunning_created",
  "invoice.overdue_marked",
  "document.payment_proof_uploaded",
  "provider_payment.recorded",
  "provider_payment.reversed",
] as const;

export const MOLLIE_ISSUE_PROBLEM_LABELS: Record<string, [string, string]> = {
  invoice_closed: [
    "Rechnung wurde storniert, Zahlung bei Mollie eingegangen",
    "Счёт отменён, но оплата прошла в Mollie",
  ],
  currency_mismatch: [
    "Währung der Mollie-Zahlung weicht von der Rechnung ab",
    "Валюта платежа Mollie не совпадает со счётом",
  ],
  test_on_production: [
    "Test-Zahlung im Produktivsystem nicht verbucht",
    "Тестовый платёж на PROD не зачислен",
  ],
  unverified: [
    "Zahlung konnte mit dem aktuellen API-Schlüssel nicht geprüft werden",
    "Не удалось проверить платёж текущим API-ключом",
  ],
  authorized_capture_required: [
    "Zahlung autorisiert — manueller Einzug (Capture) in Mollie erforderlich",
    "Платёж авторизован — требуется подтверждение списания (Capture) в Mollie",
  ],
};

export type StatusConfirmationState = {
  field: string;
  message: string;
  confirmed: Record<string, boolean>;
};

export type InvoiceWorkspaceState = {
  invoices: InvoiceItem[];
  invoicePage: number;
  invoiceTotal: number;
  invoiceTotalPages: number;
  patients: PatientOption[];
  orders: OrderOption[];
  quotes: QuoteOption[];
  listBusy: boolean;
  listError: string | null;
  optionsError: string | null;
  optionsBusy: boolean;
  selectedInvoiceId: string;
  detail: InvoiceItem | null;
  dunningEvents: DunningEvent[];
  paymentTransactions: InvoicePaymentTransaction[];
  creditNoteTransactions: InvoiceCreditNoteTransaction[];
  refundTransactions: InvoiceRefundTransaction[];
  detailBusy: boolean;
  detailError: string | null;
  reloadToken: number;
  accountingYear: string;
  accountingLedger: AccountingLedgerPayload | null;
  accountingBusy: boolean;
  accountingError: string | null;
};

export type InvoiceWorkspacePatch =
  | Partial<InvoiceWorkspaceState>
  | ((current: InvoiceWorkspaceState) => Partial<InvoiceWorkspaceState>);

export function invoiceWorkspaceReducer(
  state: InvoiceWorkspaceState,
  patch: InvoiceWorkspacePatch,
): InvoiceWorkspaceState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export type InvoiceUiState = {
  createOpen: boolean;
  createForm: CreateForm;
  createBusy: boolean;
  createError: string | null;
  statusForm: StatusForm;
  statusBusy: boolean;
  statusError: string | null;
  statusDialogOpen: boolean;
  visibilityForm: VisibilityForm;
  visibilityBusy: boolean;
  visibilityError: string | null;
  visibilityDialogOpen: boolean;
  payerForm: PayerForm;
  payerBusy: boolean;
  payerError: string | null;
  payerDialogOpen: boolean;
  dunningBusy: boolean;
  dunningError: string | null;
  dunningForm: DunningForm;
  dunningDialogOpen: boolean;
};

export type InvoiceUiAction =
  | { type: "patch"; value: Partial<InvoiceUiState> }
  | { type: "update"; updater: (state: InvoiceUiState) => InvoiceUiState };

export type InvoiceCreateSeed = {
  quoteId: string;
  invoiceType: InvoiceType;
  open: boolean;
};

export function createInvoiceUiState(seed: InvoiceCreateSeed): InvoiceUiState {
  return {
    createOpen: seed.open,
    createForm: { ...blankCreateForm(seed.quoteId), invoiceType: seed.invoiceType },
    createBusy: false,
    createError: null,
    statusForm: { status: "draft", dueDate: "", notes: "", reason: "" },
    statusBusy: false,
    statusError: null,
    statusDialogOpen: false,
    visibilityForm: {
      portalVisible: true,
      hideAmountsFromPatient: false,
      lineItemsVisibleToPatient: true,
      pdfVisibleToPatient: true,
      visibilityNote: "",
    },
    visibilityBusy: false,
    visibilityError: null,
    visibilityDialogOpen: false,
    payerForm: {
      payerPatientRelationId: "",
      payerPatientPid: "",
      payerRole: "",
      contactName: "",
      isOrganisation: false,
      organisationTouched: false,
      contactEmail: "",
      contactPhone: "",
      contactRelationship: "",
      addressSupplement: "",
      addressStreet: "",
      addressZip: "",
      addressCity: "",
      addressCountry: "",
      notes: "",
    },
    payerBusy: false,
    payerError: null,
    payerDialogOpen: false,
    dunningBusy: false,
    dunningError: null,
    dunningForm: { note: "" },
    dunningDialogOpen: false,
  };
}

export function invoiceUiReducer(state: InvoiceUiState, action: InvoiceUiAction): InvoiceUiState {
  switch (action.type) {
    case "patch":
      return { ...state, ...action.value };
    case "update":
      return action.updater(state);
    default:
      return state;
  }
}

export function createInvoiceUiFieldAction<K extends keyof InvoiceUiState>(
  field: K,
  value: StatePatch<InvoiceUiState[K]>,
): InvoiceUiAction {
  return {
    type: "update",
    updater: (state) => {
      const currentValue = state[field];
      const nextValue =
        typeof value === "function"
          ? (value as (current: InvoiceUiState[K]) => InvoiceUiState[K])(currentValue)
          : value;

      if (Object.is(currentValue, nextValue)) return state;
      return { ...state, [field]: nextValue };
    },
  };
}

export function quoteOptionLabel(quote: QuoteOption) {
  return [
    quote.quote_number,
    quote.patient_name,
    quote.order_number,
    quote.patient_pid,
  ]
    .filter((value) => value.trim().length > 0)
    .join(" | ");
}

export function cappedPrepaymentAmount(available: unknown, balanceDue: unknown) {
  const availableAmount = Number(available ?? 0);
  const balanceAmount = Number(balanceDue ?? 0);
  if (!Number.isFinite(availableAmount) || !Number.isFinite(balanceAmount)) return "";
  return moneyInputText(Math.max(0, Math.min(availableAmount, balanceAmount)));
}

export function buildInvoicesPageText(t: Translations, lang: Lang) {
  return {
    accessDenied: t.invoices_workspace_access_denied,
    workspaceKicker: t.invoices_workspace_kicker,
    refresh: t.invoices_workspace_refresh,
    newInvoice: t.invoices_workspace_new_invoice,
    grossTotal: t.invoices_workspace_gross_total,
    grossTotalDescription: t.invoices_workspace_gross_total_description,
    openBalance: t.invoices_workspace_open_balance,
    openBalanceDescription: t.invoices_workspace_open_balance_description,
    quotesReady: t.invoices_workspace_quotes_ready,
    quotesReadyDescription: t.invoices_workspace_quotes_ready_description,
    accountingTitle: t.invoices_workspace_accounting_title,
    refreshLedger: t.invoices_workspace_refresh_ledger,
    exportCsv: t.invoices_workspace_export_csv,
    cashIncome: t.invoices_workspace_cash_income,
    cashExpense: t.invoices_workspace_cash_expense,
    euerSurplus: t.invoices_workspace_euer_surplus,
    costPassthroughRevenue: t.invoices_workspace_cost_passthrough_revenue,
    noAccountingEntries: t.invoices_workspace_no_accounting_entries,
    noAccountingEntriesDescription: t.invoices_workspace_no_accounting_entries_description,
    noOrder: t.invoices_workspace_no_order,
    noPatient: t.invoices_workspace_no_patient,
    net: t.invoices_workspace_net,
    gross: t.invoices_workspace_gross,
    monthlyEuer: t.invoices_workspace_monthly_euer,
    noCashMovement: t.invoices_workspace_no_cash_movement,
    income: t.invoices_workspace_income,
    expense: t.invoices_workspace_expense,
    surplus: t.invoices_workspace_surplus,
    searchPlaceholder: t.invoices_workspace_search_placeholder,
    allOrders: t.invoices_workspace_all_orders,
    allQuotes: t.invoices_workspace_all_quotes,
    emptyInvoicesDescription: t.invoices_workspace_empty_invoices_description,
    balance: t.invoices_workspace_balance,
    pageLabel: t.invoices_workspace_page_label,
    invoiceCount: t.invoices_workspace_invoice_count,
    previous: t.invoices_workspace_previous,
    next: t.invoices_workspace_next,
    createQuoteSection: t.revenue_invoices_section_quote,
    invoiceSettingsSection: t.revenue_invoices_section_invoice_settings,
    selectedQuoteSnapshot: t.invoices_workspace_selected_quote_snapshot,
    chooseQuote: t.invoices_workspace_choose_quote,
    notes: t.invoices_workspace_notes,
    billingNotePlaceholder: t.invoices_workspace_billing_note_placeholder,
    detailSheetDescription: t.invoices_workspace_detail_sheet_description,
    noInvoiceSelected: t.invoices_workspace_no_invoice_selected,
    noInvoiceSelectedDescription: t.invoices_workspace_no_invoice_selected_description,
    invoiceOverview: t.invoices_workspace_invoice_overview,
    invoiceOverviewDescription: t.invoices_workspace_invoice_overview_description,
    previewPdf: t.invoices_workspace_preview_pdf,
    downloadPdf: t.invoices_workspace_download_pdf,
    balanceDue: t.invoices_workspace_balance_due,
    linkedContextDescription: t.invoices_workspace_linked_context_description,
    quotes: t.invoices_workspace_quotes,
    documents: t.invoices_workspace_documents,
    saveInvoice: t.invoices_workspace_save_invoice,
    dunningTitle: t.invoices_workspace_dunning_title,
    dunningDescription: t.invoices_workspace_dunning_description,
    dunningHistory: t.invoices_workspace_dunning_history,
    dunningAction: t.invoices_workspace_dunning_action,
    dunningSentAt: t.invoices_workspace_dunning_sent_at,
    dunningResponsible: t.invoices_workspace_dunning_responsible,
    dunningBalanceDue: t.invoices_workspace_dunning_balance_due,
    createDunning: t.invoices_workspace_create_dunning,
    noDunningEvents: t.invoices_workspace_no_dunning_events,
    noDunningEventsDescription: t.invoices_workspace_no_dunning_events_description,
    nextEscalation: t.invoices_workspace_next_escalation,
    completed: t.invoices_workspace_completed,
    balancePrefix: t.invoices_workspace_balance_prefix,
    dunningNote: t.invoices_workspace_dunning_note,
    dunningPlaceholder: t.invoices_workspace_dunning_placeholder,
    noFurtherEscalation: t.invoices_workspace_no_further_escalation,
    lineItems: t.invoices_workspace_line_items,
    lineItemsDescription: t.invoices_workspace_line_items_description,
    noLineItems: t.invoices_workspace_no_line_items,
    noLineItemsDescription: t.invoices_workspace_no_line_items_description,
    quantity: t.invoices_workspace_quantity,
    unit: t.invoices_workspace_unit,
    supportingDocuments: t.invoices_workspace_supporting_documents,
    supportingDocumentsDescription: t.invoices_workspace_supporting_documents_description,
    noSupportingDocuments: t.invoices_workspace_no_supporting_documents,
    noSupportingDocumentsDescription: t.invoices_workspace_no_supporting_documents_description,
    linkedOrderDocument: t.invoices_workspace_linked_order_document,
    openDocuments: t.invoices_workspace_open_documents,
    pdfOpenError: t.invoices_workspace_pdf_open_error,
    pdfDownloadError: t.invoices_workspace_pdf_download_error,
    system: t.invoices_workspace_system,
    statsSentWord: t.invoices_workspace_stats_sent_word,
    statsPaidWord: t.invoices_workspace_stats_paid_word,
    pageOf: t.invoices_workspace_page_of,
    linkedOrder: t.invoices_workspace_linked_order,
    originalDocument: lang === "de" ? "Original" : "Оригинал",
    ledgerDate: t.revenue_invoices_ledger_date,
    ledgerDirection: t.revenue_invoices_ledger_direction,
    ledgerEntry: t.revenue_invoices_ledger_entry,
    ledgerCategory: t.revenue_invoices_ledger_category,
    ledgerPeriod: t.revenue_invoices_ledger_period,
    vatSource: t.revenue_invoices_vat_source,
    invoiceLines: lang === "de" ? "Rechnungspositionen" : "Позиции счета",
    invoiceLinesDescription:
      lang === "de"
        ? "Positionen und Mengen für diese Rechnung auswählen. Preise, Beschreibung und USt. bleiben als Snapshot erhalten."
        : "Выберите позиции и количество для этого счёта. Цена, описание и НДС сохраняются как снимок.",
    selectionNet: lang === "de" ? "Netto" : "Нетто",
    selectionVat: lang === "de" ? "Umsatzsteuer" : "НДС",
    selectionGross: lang === "de" ? "Zahlbetrag brutto" : "К оплате брутто",
    advanceVatTitle:
      lang === "de" ? "Vorauszahlung inklusive Umsatzsteuer" : "Предоплата с учетом НДС",
    advanceVatDescription:
      lang === "de"
        ? "Der Patient zahlt den Bruttobetrag: ausgewählter Nettowert plus Umsatzsteuer. Dieser Bruttobetrag steht später zur Anrechnung auf Rechnungen bereit."
        : "Пациент оплачивает сумму брутто: выбранная сумма нетто плюс НДС. Именно сумма брутто затем доступна для зачета в последующих счетах.",
    selectAllLines: lang === "de" ? "Alle Positionen" : "Все позиции",
    prepayment: lang === "de" ? "Vorauszahlung" : "Предоплата",
    prepaymentApplied:
      lang === "de" ? "Angerechnete Vorauszahlung" : "Зачтенная предоплата",
    applyPrepayment:
      lang === "de" ? "Vorauszahlung anrechnen" : "Зачесть предоплату",
    availableAdvance:
      lang === "de" ? "Verfügbare Vorauszahlung" : "Доступная предоплата",
    amountToApply: lang === "de" ? "Anzurechnender Bruttobetrag" : "Сумма зачета брутто",
    payments: lang === "de" ? "Zahlungseingänge" : "Поступления по счёту",
    recordPayment: lang === "de" ? "Zahlung erfassen" : "Записать платёж",
    draftHiddenFromPortal:
      lang === "de" ? "Erst nach dem Ausstellen sichtbar" : "Появится после выпуска счёта",
    payerLockedAfterRelease:
      lang === "de"
        ? "Der Zahler steht auf der ausgestellten Rechnung. Für einen anderen Zahler die Rechnung stornieren und neu ausstellen."
        : "Плательщик указан в выпущенном счёте. Чтобы сменить плательщика, отмените счёт и выпустите новый.",
    recipientLockedAfterRelease:
      lang === "de"
        ? "Der Rechnungsempfänger steht auf der ausgestellten Rechnung. Für einen anderen Empfänger die Rechnung stornieren und neu ausstellen."
        : "Получатель указан в выпущенном счёте. Чтобы сменить получателя, отмените счёт и выпустите новый.",
    payerRole: lang === "de" ? "Rechnungsempfänger" : "Получатель счёта",
    recipientAddress: lang === "de" ? "Rechnungsanschrift" : "Адрес в счёте",
    recipientNotes: lang === "de" ? "Notizen zum Rechnungsempfänger" : "Примечания по получателю счёта",
    saveRecipient: lang === "de" ? "Empfänger speichern" : "Сохранить получателя",
    payerRoleContractingParty:
      lang === "de" ? "Rechnungsempfänger ist Vertragspartner" : "Получатель счёта — сторона договора",
    payerRoleRecipientOnly:
      lang === "de" ? "Nur Rechnungsempfänger, es zahlt {name}" : "Только получатель счёта, платит {name}",
    payerRoleCostBearer:
      lang === "de"
        ? "Abweichender Rechnungsempfänger (Zahler/in)"
        : "Другой получатель счёта (сторонний плательщик)",
    payerRoleInvoiceAddress:
      lang === "de"
        ? "Rechnungsanschrift (keine Kostenübernahme)"
        : "Адрес для счёта (без принятия расходов)",
    payerRoleUnset: lang === "de" ? "Bei Ausstellung prüfen" : "Проверить при выпуске",
    payerRoleInvoiceAddressHint:
      lang === "de"
        ? "„Rechnungsanschrift“ ist der Vertragspartner selbst ({party}) unter einer anderen Anschrift. Steht dort ein anderer Name, verlangt die Ausstellung dieselben Unterlagen wie für eine zahlende dritte Person: die unterschriebene Kostenübernahmeerklärung und den Ausweis (bei einer Organisation den Registerauszug)."
        : "«Адрес для счёта» — это сама сторона договора ({party}) по другому адресу. Если указано другое имя, для выпуска счёта потребуются те же документы, что и для стороннего плательщика: подписанная Kostenübernahmeerklärung и удостоверение личности (для организации — выписка из реестра).",
    payerNameRequired:
      lang === "de"
        ? "Bitte angeben, wer die Rechnung erhält: einen Angehörigen, einen Patienten (Patientennummer) oder einen Namen. Soll der Patient selbst die Rechnung erhalten, die Auswahl „Rechnungsempfänger“ auf „Bei Ausstellung prüfen“ zurücksetzen."
        : "Укажите, кто получает счёт: родственника, пациента (номер пациента) или имя. Если счёт получает сам пациент, верните в поле «Получатель счёта» значение «Проверить при выпуске».",
    recipientEmail: lang === "de" ? "E-Mail für Rechnungen" : "E-mail для счетов",
    recipientVatId: lang === "de" ? "USt-IdNr." : "USt-IdNr. (ИНН НДС)",
    recipientTaxNumber: lang === "de" ? "Steuernummer" : "Steuernummer (налоговый номер)",
    payerPatientPid: lang === "de" ? "Zahler ist Patient (Patientennummer)" : "Плательщик — пациент (номер пациента)",
    payerPatient: lang === "de" ? "Zahler (Patient)" : "Плательщик (пациент)",
    serviceRecipient: lang === "de" ? "Leistungsempfänger" : "Получатель услуг",
    releaseChecks: lang === "de" ? "Vor der Ausstellung prüfen" : "Проверить перед выпуском",
    confirmAndRelease: lang === "de" ? "Bestätigen und fortfahren" : "Подтвердить и продолжить",
    paymentEntry: lang === "de" ? "Zahlungseingang" : "Поступление",
    paymentAmount: lang === "de" ? "Eingang brutto" : "Сумма брутто",
    paymentMethod: lang === "de" ? "Zahlungsart" : "Способ оплаты",
    paymentReference: lang === "de" ? "Referenz" : "Референс",
    paymentDate: lang === "de" ? "Eingangsdatum" : "Дата поступления",
    paymentNote: lang === "de" ? "Interner Vermerk zur Zahlung" : "Комментарий к оплате (для сотрудников)",
    importedOpeningPaymentNote:
      lang === "de"
        ? "Übernommener Anfangsbestand der Zahlungen"
        : "Перенесённый начальный остаток оплаты",
    noPayments: lang === "de" ? "Noch keine Zahlungen erfasst." : "Платежей ещё нет.",
    reversal: lang === "de" ? "Stornierung" : "Сторнирование",
    reversePayment: lang === "de" ? "Zahlung stornieren" : "Сторнировать платёж",
    reversalReason: lang === "de" ? "Stornogrund" : "Причина сторнирования",
    reversed: lang === "de" ? "Storniert" : "Сторнирован",
    correctionNotePrefix: lang === "de" ? "Korrektur: " : "Исправление: ",
    refunds: lang === "de" ? "Rückzahlungen" : "Возвраты",
    recordRefund: lang === "de" ? "Rückzahlung erfassen" : "Записать возврат",
    refundEntry: lang === "de" ? "Rückzahlung" : "Возврат",
    refundAmount: lang === "de" ? "Rückzahlung brutto" : "Сумма возврата брутто",
    refundDate: lang === "de" ? "Auszahlungsdatum" : "Дата возврата",
    refundReason: lang === "de" ? "Grund der Rückzahlung" : "Причина возврата",
    refundNote: lang === "de" ? "Interner Vermerk zur Rückzahlung" : "Комментарий к возврату (для сотрудников)",
    noRefunds: lang === "de" ? "Noch keine Rückzahlungen." : "Возвратов пока нет.",
    reverseRefund: lang === "de" ? "Rückzahlung stornieren" : "Сторнировать возврат",
    paymentMethods: {
      bank_transfer: lang === "de" ? "Überweisung" : "Банковский перевод",
      card: lang === "de" ? "Karte" : "Карта",
      cash: lang === "de" ? "Bar" : "Наличные",
      direct_debit: lang === "de" ? "Lastschrift" : "Прямое списание",
      cheque: lang === "de" ? "Scheck" : "Чек",
      other: lang === "de" ? "Sonstige" : "Другое",
      legacy_import: lang === "de" ? "Übernommener Bestand" : "Перенесённый остаток",
      credit_transfer: t.finance_payment_method_credit_transfer,
      mollie: lang === "de" ? "Online" : "Онлайн",
    } as Record<string, string>,
    sendDunning: (level: string) => t.invoices_workspace_send_dunning.replace("{level}", level),
  };
}

export type InvoicesPageText = ReturnType<typeof buildInvoicesPageText>;

export function buildInvoiceColumnGroups(t: Translations) {
  return {
    identity: t.revenue_table_group_identity,
    context: t.revenue_table_group_context,
    status: t.revenue_table_group_status,
    finance: t.revenue_table_group_finance,
    audit: t.revenue_table_group_audit,
  };
}

export function buildAccountingColumnGroups(t: Translations) {
  return {
    accounting: t.revenue_table_group_accounting,
    context: t.revenue_table_group_context,
    finance: t.revenue_table_group_finance,
    audit: t.revenue_table_group_audit,
  };
}

export function getInvoiceStatusLabel(status: string, t: Translations) {
  return formatEnumLabelFromKeys(status, INVOICE_STATUS_LABEL_KEYS, t);
}

export function getInvoiceTypeLabel(invoiceType: string, t: Translations) {
  return formatEnumLabelFromKeys(invoiceType, INVOICE_TYPE_LABEL_KEYS, t);
}

export function getDunningLevelLabel(level: string, t: Translations) {
  return formatEnumLabelFromKeys(level, DUNNING_LEVEL_LABEL_KEYS, t);
}

export function getAccountingDirectionLabel(direction: string, t: Translations) {
  return formatEnumLabelFromKeys(direction, ACCOUNTING_DIRECTION_LABEL_KEYS, t);
}

export function getAccountingCategoryLabel(category: string, t: Translations) {
  return formatEnumLabelFromKeys(category, ACCOUNTING_CATEGORY_LABEL_KEYS, t);
}

export function getRedactionReasonLabel(reason: string | null | undefined, t: Translations) {
  return formatEnumLabelFromKeys(reason, REDACTION_REASON_LABEL_KEYS, t);
}

export function getVatSourceLabel(source: string | null | undefined, t: Translations, lang: Lang) {
  return source === "quote"
    ? lang === "de" ? "Angebot" : "Предложение"
    : formatEnumLabelFromKeys(source, VAT_SOURCE_LABEL_KEYS, t);
}

export function getTaxProfileLabel(
  name: string | null | undefined,
  key: string | null | undefined,
  source: string | null | undefined,
  t: Translations,
  lang: Lang,
  fallbackVatSourceLabel: string,
) {
  const trimmedName = name?.trim();
  if (trimmedName) {
    return seedTaxProfileText(key, trimmedName, "name", lang)
      ?? seedTaxProfileNameByText(trimmedName, lang)
      ?? trimmedName;
  }
  if (source === "pass_through") return getVatSourceLabel(source, t, lang);
  if (key?.trim()) return formatUnknownValue(key, t);
  if (source === "quote") return lang === "de" ? "Angebot" : "Предложение";
  if (source?.trim()) return getVatSourceLabel(source, t, lang);
  return fallbackVatSourceLabel;
}

export function computeRefundProblem(
  detail: InvoiceItem | null,
  refundForm: InvoiceRefundDraft,
  lang: Lang,
  formatMoney: (value: unknown, currency?: string) => string,
): string | null {
  if (!detail || refundForm.amountGross.trim() === "") return null;
  const amount = parseMoneyInput(refundForm.amountGross);
  const available = Number(detail.refundable_cash_amount ?? 0);
  if (!(amount > 0)) {
    return lang === "de"
      ? "Der Erstattungsbetrag muss größer als null sein."
      : "Сумма возврата должна быть больше нуля.";
  }
  if (amount > available) {
    return lang === "de"
      ? `Der Betrag übersteigt das erstattbare Guthaben (${formatMoney(available, detail.currency)}).`
      : `Сумма больше доступной к возврату переплаты (${formatMoney(available, detail.currency)}).`;
  }
  if (!refundForm.reason.trim()) {
    return lang === "de" ? "Bitte den Grund der Erstattung angeben." : "Укажите причину возврата.";
  }
  return null;
}

export function formatMollieIssueReasons(
  issue: NonNullable<InvoiceItem["mollie_issues"]>[number],
  lang: Lang,
  formatMoney: (value: unknown, currency?: string) => string,
): string[] {
  const reasons: string[] = [];
  if (issue.booking_problem) {
    const pair = MOLLIE_ISSUE_PROBLEM_LABELS[issue.booking_problem];
    reasons.push(pair ? (lang === "de" ? pair[0] : pair[1]) : issue.booking_problem);
  }
  if (Number(issue.amount_charged_back) > 0) {
    reasons.push(
      lang === "de"
        ? `Rückbuchung (Chargeback): ${formatMoney(issue.amount_charged_back, issue.currency)}`
        : `Чарджбек (Chargeback): ${formatMoney(issue.amount_charged_back, issue.currency)}`,
    );
  }
  if (Number(issue.amount_refunded) > 0) {
    reasons.push(
      lang === "de"
        ? `In Mollie erstattet: ${formatMoney(issue.amount_refunded, issue.currency)}`
        : `Возврат в Mollie: ${formatMoney(issue.amount_refunded, issue.currency)}`,
    );
  }
  return reasons;
}
