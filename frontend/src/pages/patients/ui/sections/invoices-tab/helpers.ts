import type { ReactNode } from "react";

import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import { downloadApiFile } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import type { useLang } from "@/lib/i18n";

import type {
  InvoiceItem,
  OrderItem,
  PatientAccountMovement,
  PatientAccountStatement,
  PatientAccountStatementItem,
  PatientBalanceAdjustment,
  PatientFinancialLedger,
  PatientFinancialSummary,
  PatientServicePackageItem,
} from "../../../model/detail-tab-types";
import type { PatientAssignment } from "../../../model/list-model";

export type LocalizeFn = (key: string) => string;
export type StatusLabelFn = (status: string) => string;
export type DateFormatter = (value?: string | null, fallback?: string) => string;
export type DateTimeFormatter = (value?: string | null, fallback?: string) => string;
export type MoneyFormatter = (value?: string | null, currency?: string) => string;

export type PackageCatalogItem = {
  id: string;
  name: string;
  package_key: string;
  is_active: boolean;
  items?: Array<{
    id: string;
    service_key?: string | null;
    agency_service_name?: string | null;
    description: string;
    included_quantity: string;
    unit_label: string;
  }>;
};

export type AssignPackageForm = {
  packageId: string;
  orderId: string;
  startsOn: string;
  endsOn: string;
  payerName: string;
  payerRelationship: string;
  notes: string;
};

export type ConsumptionForm = {
  packageItemId: string;
  orderId: string;
  quantity: string;
  notes: string;
};

export type BalanceAdjustmentForm = {
  requestId: string;
  direction: "debit" | "credit";
  category: PatientBalanceAdjustment["category"];
  amount: string;
  currency: string;
  effectiveOn: string;
  orderId: string;
  reason: string;
  note: string;
  portalVisible: boolean;
};

export type PortalAccountActivationForm = {
  email: string;
  password: string;
  passwordConfirm: string;
};

export type PortalAccountActivationResponse = {
  reused?: boolean;
  password_changed?: boolean;
  user_id: string;
  email: string;
  name: string;
  role: "patient";
  is_active: boolean;
  created: boolean;
};

export const PATIENT_CHAT_STAFF_ROLES = new Set([
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
]);

export type FinanceFilters = {
  from: string;
  to: string;
  orderId: string;
  packageId: string;
};

export type PatientInvoicesFinanceState = {
  financeFilters: FinanceFilters;
  refreshedFinancialSummary: PatientFinancialSummary | null;
  refreshedFinancialLedger: PatientFinancialLedger | null;
  refreshedAccountStatement: PatientAccountStatement | null;
  refreshedServicePackages: PatientServicePackageItem[] | null;
  packageCatalog: PackageCatalogItem[];
  patientOrders: OrderItem[];
  financeBusy: boolean;
  financeError: string;
  assignOpen: boolean;
  assignForm: AssignPackageForm;
  assignBusy: boolean;
  assignError: string;
  consumeTargetId: string;
  consumeForm: ConsumptionForm;
  consumeBusy: boolean;
  consumeError: string;
  approvalBusyKey: string;
};

export type PatientInvoicesFinancePatch =
  | Partial<PatientInvoicesFinanceState>
  | ((current: PatientInvoicesFinanceState) => Partial<PatientInvoicesFinanceState>);

export const BLANK_ASSIGN_PACKAGE_FORM: AssignPackageForm = {
  packageId: "",
  orderId: "",
  startsOn: "",
  endsOn: "",
  payerName: "",
  payerRelationship: "",
  notes: "",
};

export const BLANK_CONSUMPTION_FORM: ConsumptionForm = {
  packageItemId: "",
  orderId: "",
  quantity: "1",
  notes: "",
};

export function generateTemporaryPortalPassword() {
  return `Gm!${crypto.randomUUID().replaceAll("-", "").slice(0, 14)}`;
}

export function createPortalAccountForm(email = ""): PortalAccountActivationForm {
  const password = generateTemporaryPortalPassword();
  return {
    email,
    password,
    passwordConfirm: password,
  };
}

export function createBlankBalanceAdjustmentForm(currency = "EUR"): BalanceAdjustmentForm {
  return {
    requestId: crypto.randomUUID(),
    direction: "debit",
    category: "correction",
    amount: "",
    currency,
    effectiveOn: appDateKey(),
    orderId: "",
    reason: "",
    note: "",
    portalVisible: true,
  };
}

export const BLANK_FINANCE_FILTERS: FinanceFilters = {
  from: "",
  to: "",
  orderId: "",
  packageId: "",
};

export function patientInvoicesFinanceReducer(
  state: PatientInvoicesFinanceState,
  patch: PatientInvoicesFinancePatch,
): PatientInvoicesFinanceState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function createPatientInvoicesFinanceState(): PatientInvoicesFinanceState {
  return {
    financeFilters: BLANK_FINANCE_FILTERS,
    refreshedFinancialSummary: null,
    refreshedFinancialLedger: null,
    refreshedAccountStatement: null,
    refreshedServicePackages: null,
    packageCatalog: [],
    patientOrders: [],
    financeBusy: false,
    financeError: "",
    assignOpen: false,
    assignForm: BLANK_ASSIGN_PACKAGE_FORM,
    assignBusy: false,
    assignError: "",
    consumeTargetId: "",
    consumeForm: BLANK_CONSUMPTION_FORM,
    consumeBusy: false,
    consumeError: "",
    approvalBusyKey: "",
  };
}

export type PatientInvoicesTabProps = {
  l: LocalizeFn;
  commonNotSet: string;
  tabLoading: boolean;
  invoices: InvoiceItem[];
  invoiceOpenCount: number;
  invoiceOverdueCount: number;
  invoiceOutstandingAmount: number;
  invoicePaidAmountTotal: number;
  financialSummary: PatientFinancialSummary | null;
  financialLedger: PatientFinancialLedger | null;
  servicePackages: PatientServicePackageItem[];
  patientId: string;
  patientName: string;
  patientEmail?: string | null;
  assignments: PatientAssignment[];
  canManageInvoices: boolean;
  onBalanceChanged?: () => void;
  onReload?: () => void;
  onOpenInvoice: (invoiceId: string) => void;
  onManageInvoice: (invoice: InvoiceItem) => void;
  statusColors: Record<string, string>;
  statusLabel: StatusLabelFn;
  formatDate: DateFormatter;
  formatDateTime: DateTimeFormatter;
  formatMoney: MoneyFormatter;
  moneyValueNumber: (value?: string | null) => number;
  invoiceTypeLabel: (value: string) => string;
};

const PACKAGE_ERROR_TEXTS: Record<string, [string, string]> = {
  "The date is outside the package period": [
    "Сегодня вне периода этого пакета: расход не записан.",
    "Heute liegt außerhalb des Paketzeitraums: Verbrauch nicht erfasst.",
  ],
  "Choose the package item that was used": [
    "Выберите позицию пакета.",
    "Bitte die Paketposition wählen.",
  ],
  "Overage needs an order to be billed on": [
    "Превышение записывается только с заказом: иначе его нечем выставить. Выберите заказ.",
    "Mehrverbrauch braucht einen Auftrag, sonst lässt er sich nicht berechnen. Bitte Auftrag wählen.",
  ],
  "Package is not active for consumption": [
    "Пакет не активен: расход не записан.",
    "Das Paket ist nicht aktiv: Verbrauch nicht erfasst.",
  ],
  "A completed or cancelled order cannot receive new services": [
    "Заказ завершён или отменён: по нему расход не записывается.",
    "Der Auftrag ist abgeschlossen oder storniert: Darauf wird kein Verbrauch erfasst.",
  ],
  "Overage needs a price on the package item": [
    "У этой позиции нет цены превышения, поэтому его нельзя будет выставить. Сначала укажите цену в пакете.",
    "Diese Position hat keinen Preis für Mehrverbrauch, er ließe sich nicht berechnen. Bitte zuerst den Preis im Paket angeben.",
  ],
  "Declining an approved overage needs a reason": [
    "Укажите причину.",
    "Bitte eine Begründung angeben.",
  ],
  "No approved overage of this item is left to decline": [
    "Нет подтверждённого невыставленного превышения: оно уже в счёте или отклонено.",
    "Kein offener genehmigter Mehrverbrauch: Er ist bereits abgerechnet oder abgelehnt.",
  ],
  "No overage of this item awaits a decision": [
    "По этой позиции решение уже принято. Обновите страницу.",
    "Über diese Position ist bereits entschieden. Bitte die Seite aktualisieren.",
  ],
  "ends_on must not be before starts_on": [
    "Дата окончания раньше даты начала.",
    "Das Enddatum liegt vor dem Startdatum.",
  ],
};

export function packageErrorMessage(error: unknown, lang: string, fallback: string) {
  if (!(error instanceof Error)) return fallback;
  const text = PACKAGE_ERROR_TEXTS[error.message];
  return text ? text[lang === "de" ? 1 : 0] : error.message;
}

export type PackageGroupEntry = {
  packageName: string;
  status: string;
  orderNumber: string | null;
  startsOn: string | null;
  endsOn: string | null;
  payerName: string | null;
  payerRelationship: string | null;
  notes: string | null;
  items: PatientServicePackageItem[];
};

export function buildPackageGroups(servicePackages: PatientServicePackageItem[]) {
  const packageGroups = new Map<string, PackageGroupEntry>();

  for (const item of servicePackages) {
    const current = packageGroups.get(item.patient_service_package_id) ?? {
      packageName: item.package_name,
      status: item.status,
      orderNumber: item.order_number ?? null,
      startsOn: item.starts_on ?? null,
      endsOn: item.ends_on ?? null,
      payerName: item.payer_contact_name ?? null,
      payerRelationship: item.payer_contact_relationship ?? null,
      notes: item.notes ?? null,
      items: [],
    };
    current.items.push(item);
    packageGroups.set(item.patient_service_package_id, current);
  }

  return Array.from(packageGroups.entries());
}

export function packageItemLabel(item: PatientServicePackageItem, t: ReturnType<typeof useLang>["t"]) {
  return agencyServiceNameLabel(
    item.service_key,
    item.agency_service_name ?? item.description,
    t,
  );
}

export function moneyNumeric(value?: string | null) {
  const parsed = Number(value ?? 0);
  return Number.isFinite(parsed) ? parsed : 0;
}

export type RowActionsMenuItem = {
  key: string;
  label: ReactNode;
  icon?: ReactNode;
  className?: string;
  disabled?: boolean;
  onSelect: () => void;
};

const PACKAGE_CHIP_TONES = [
  "border-sky-200 bg-sky-50 text-sky-700",
  "border-emerald-200 bg-emerald-50 text-emerald-700",
  "border-amber-200 bg-amber-50 text-amber-700",
  "border-violet-200 bg-violet-50 text-violet-700",
  "border-rose-200 bg-rose-50 text-rose-700",
  "border-teal-200 bg-teal-50 text-teal-700",
  "border-indigo-200 bg-indigo-50 text-indigo-700",
  "border-orange-200 bg-orange-50 text-orange-700",
] as const;

export function packageChipTone(text: string) {
  let hash = 0;
  for (let index = 0; index < text.length; index += 1) {
    hash = (hash * 31 + text.charCodeAt(index)) | 0;
  }
  return PACKAGE_CHIP_TONES[Math.abs(hash) % PACKAGE_CHIP_TONES.length];
}

export function ledgerCategoryChipClass(category?: string | null) {
  switch (category) {
    case "service_revenue":
      return "border-violet-200 bg-violet-50 text-violet-700";
    case "cost_passthrough_revenue":
      return "border-sky-200 bg-sky-50 text-sky-700";
    case "provider_expense":
      return "border-amber-200 bg-amber-50 text-amber-700";
    default:
      return "border-border/60 bg-muted/25 text-foreground";
  }
}

export function invoiceAccentClass(status: string) {
  if (status === "paid") return "bg-emerald-500";
  if (status === "overdue" || status === "cancelled") return "bg-rose-500";
  if (status === "partially_paid") return "bg-amber-500";
  if (status === "draft" || status === "credited") return "bg-slate-400";
  return "bg-sky-500";
}

export function accountStatementPayerLabel(paidBy: PatientAccountStatementItem["paid_by"], lang: string) {
  if (paidBy === "patient") return lang === "de" ? "Patient" : "Пациент";
  if (paidBy === "agency") return "GMED";
  if (paidBy === "unpaid") return lang === "de" ? "Noch niemand" : "Ещё никто";
  return "—";
}

export function accountMovementDirectionLabel(
  direction: PatientAccountMovement["direction"],
  lang: string,
) {
  if (direction === "debit") return lang === "de" ? "Belastung" : "Начисление";
  return lang === "de" ? "Zahlung oder Gutschrift" : "Оплата или уменьшение долга";
}

export function accountBalanceLabel(
  value: string | null | undefined,
  currency: string,
  formatMoney: MoneyFormatter,
  lang: string,
  provisional?: string | null,
) {
  if (value == null) {
    const label = lang === "de" ? "Abstimmung erforderlich" : "Требуется сверка";
    return provisional != null ? `${formatMoney(provisional, currency)} · ${label}` : label;
  }
  const amount = moneyNumeric(value);
  if (amount > 0) {
    return `${formatMoney(String(Math.abs(amount)), currency)} ${lang === "de" ? "offener Betrag" : "долг"}`;
  }
  if (amount < 0) {
    return `${formatMoney(String(Math.abs(amount)), currency)} ${lang === "de" ? "Guthaben" : "переплата"}`;
  }
  return formatMoney("0", currency);
}

export function balanceAdjustmentCategoryLabel(
  category: PatientBalanceAdjustment["category"],
  lang: string,
) {
  const labels = lang === "de"
    ? {
        opening_balance: "Übertragener Anfangssaldo",
        fee: "Gebühr",
        goodwill: "Kulanz",
        correction: "Korrektur",
        other: "Sonstiges",
      }
    : {
        opening_balance: "Перенесённый остаток",
        fee: "Комиссия",
        goodwill: "Компенсация",
        correction: "Корректировка",
        other: "Другое",
      };
  return labels[category];
}

export async function downloadPatientLedgerExport(patientId: string, query: URLSearchParams) {
  await downloadApiFile(
    `/patients/${patientId}/financial-ledger/export?${query.toString()}`,
    `patient-profitability-${patientId}.csv`,
  );
}
