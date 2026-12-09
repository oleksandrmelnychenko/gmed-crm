import { isLocalizedApiError } from "@/lib/api";
import {
  appDateKey,
  formatAppDate,
  formatAppDateTime,
  isoToBerlinLocalInput,
  parseDateKey,
} from "@/lib/app-time-zone";
import { serviceDescriptionItems } from "@/lib/service-description";
import { hasFormChanges } from "@/lib/form-changes";
import { hasCapability, type Actor } from "@/lib/permissions";
import type {
  AgencyServiceFilters,
  AgencyServiceFormState,
  AgencyServiceItem,
  AgencyServicePriceVersion,
  ContractFilters,
  ContractFormState,
  ContractItem,
  ContractStatus,
  ContractStatusFormState,
  ContractsPermissions,
  OrderOption,
  PatientOption,
  QuoteFilters,
  QuoteFormState,
  QuoteItem,
  QuoteStatus,
  QuoteStatusFormState,
  QuoteSystemStatus,
} from "./types";
import { formatEnumLabel, type Translations } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";

type EnumLabelTranslations = Pick<
  Translations,
  "common_not_set" | "common_unknown" | "common_unknown_value"
>;

export function hasAgencyServiceFormChanges(current: AgencyServiceFormState, initial: AgencyServiceFormState) {
  const comparable = ({ description, ...form }: AgencyServiceFormState) => ({
    ...form,
    descriptionItems: serviceDescriptionItems(form.descriptionItems, description),
  });
  return hasFormChanges(comparable(current), comparable(initial));
}

/**
 * Every status a framework contract row can carry (filters and labels). A
 * framework contract has a start date but no end date, so there is no "expired" status (retired
 * 2026-09-28; former rows are terminated).
 */
export const CONTRACT_STATUSES: ContractStatus[] = [
  "draft",
  "sent",
  "signed",
  "terminated",
];

/** Statuses staff may set by hand. Termination has its own action. */
export const CONTRACT_MANUAL_STATUSES: ContractStatus[] = ["draft", "sent", "signed"];
/**
 * A new contract starts as draft or sent: it becomes signed only through its
 * signed document, a QES or the scan of the paper copy (owner decision
 * 2026-10-11; the server refuses "signed" on create).
 */
export const CONTRACT_CREATE_STATUSES: ContractStatus[] = ["draft", "sent"];

/** Only signed or sent contracts can be terminated. */
export function canTerminateContractStatus(status: string) {
  return status === "signed" || status === "sent";
}

/** Only unsigned draft framework contracts can be deleted (T6-05). */
export function canDeleteContractStatus(
  contract: { status: string; signed_at?: string | null } | null | undefined,
) {
  return Boolean(contract && contract.status === "draft" && !contract.signed_at);
}

/** Terminated contracts are read-only. */
export function isContractClosed(status: string) {
  return status === "terminated";
}

export const TERMINATION_REASON_MIN = 3;
export const TERMINATION_REASON_MAX = 1000;

export function isValidTerminationReason(reason: string) {
  const length = reason.trim().length;
  return length >= TERMINATION_REASON_MIN && length <= TERMINATION_REASON_MAX;
}

/** Statuses staff may set on a quote. */
export const QUOTE_STATUSES: QuoteStatus[] = [
  "draft",
  "sent",
  "accepted",
  "rejected",
  "expired",
];

/**
 * A quote is valid through its "valid until" day (Europe/Berlin date key
 * `YYYY-MM-DD`); from the next day on it has expired and the server expires
 * it automatically.
 */
export function quoteValidityPassed(validUntil: string | null | undefined, todayKey: string) {
  const day = validUntil?.slice(0, 10);
  return Boolean(day) && (day as string) < todayKey;
}

/**
 * Statuses staff may choose for a quote: an expired quote, or one whose
 * validity date has passed, is no offer any more and cannot be accepted or
 * reopened; a new quote is created instead.
 *
 * «Принято» is never chosen by hand (owner decision 2026-11-11): a quote is
 * accepted by the client's signature on the estimate document — electronic,
 * or on paper with the scan — and the server sets the status itself. An
 * accepted quote keeps showing its status.
 */
export function selectableQuoteStatuses(
  current: string,
  validUntil: string | null | undefined,
  todayKey: string,
): QuoteStatus[] {
  if (current === "accepted") {
    return ["accepted"];
  }
  const byHand = QUOTE_STATUSES.filter((status) => status !== "accepted" || status === current);
  if (current === "expired" || quoteValidityPassed(validUntil, todayKey)) {
    return byHand.filter(
      (status) => status === current || status === "rejected" || status === "expired",
    );
  }
  return byHand;
}

/** Every status a quote row can carry (filters and labels). */
export const QUOTE_FILTER_STATUSES: Array<QuoteStatus | QuoteSystemStatus> = [
  ...QUOTE_STATUSES,
  "superseded",
];

/**
 * A newer quote of the same order closed this one: its status is final and
 * nothing more can be invoiced from it.
 */
export function isQuoteSuperseded(status: string | null | undefined) {
  return status === "superseded";
}

export const DEFAULT_CONTRACT_FILTERS: ContractFilters = {
  search: "",
  patientId: "",
  status: "",
};

export const DEFAULT_QUOTE_FILTERS: QuoteFilters = {
  search: "",
  patientId: "",
  orderId: "",
  status: "",
};

export const DEFAULT_AGENCY_SERVICE_FILTERS: AgencyServiceFilters = {
  search: "",
  activeOnly: "true",
};

export function contractsPermissions(actor?: Actor): ContractsPermissions {
  const canManage = hasCapability(actor, "contracts.edit");
  const canLifecycle = hasCapability(actor, "contracts.terminate");
  return {
    canViewPage: hasCapability(actor, "contracts.view"),
    canCreateContract: canManage,
    canManageContract: canManage,
    canCreateQuote: canManage,
    canManageQuote: canManage,
    canManageCatalog: canManage,
    canTerminateContract: canLifecycle,
    canDeleteContract: canLifecycle,
  };
}

export function buildContractsPath(filters: ContractFilters) {
  const params = new URLSearchParams();
  if (filters.search.trim()) params.set("search", filters.search.trim());
  if (filters.patientId) params.set("patient_id", filters.patientId);
  if (filters.status) params.set("status", filters.status);
  return params.size ? `/framework-contracts?${params.toString()}` : "/framework-contracts";
}

export function buildQuotesPath(filters: QuoteFilters) {
  const params = new URLSearchParams();
  if (filters.search.trim()) params.set("search", filters.search.trim());
  if (filters.patientId) params.set("patient_id", filters.patientId);
  if (filters.orderId) params.set("order_id", filters.orderId);
  if (filters.status) params.set("status", filters.status);
  return params.size ? `/quotes?${params.toString()}` : "/quotes";
}

export function buildAgencyServicesPath(filters: AgencyServiceFilters) {
  const params = new URLSearchParams();
  if (filters.search.trim()) params.set("search", filters.search.trim());
  if (filters.activeOnly === "true") params.set("active_only", "true");
  if (filters.activeOnly === "false") params.set("active_only", "false");
  return params.size ? `/agency-services?${params.toString()}` : "/agency-services";
}

function localTodayInputDate() {
  return appDateKey();
}

export function resolveAgencyServicePrice(
  service: AgencyServiceItem,
  effectiveOn = localTodayInputDate(),
): AgencyServicePriceVersion | null {
  const version = [...(service.price_versions ?? [])]
    .filter(
      (candidate) =>
        candidate.valid_from <= effectiveOn &&
        (!candidate.valid_to || candidate.valid_to >= effectiveOn),
    )
    .sort((left, right) => {
      const byStart = right.valid_from.localeCompare(left.valid_from);
      if (byStart !== 0) return byStart;
      return (right.created_at ?? "").localeCompare(left.created_at ?? "");
    })[0];
  if (version) return version;

  if (
    service.valid_from &&
    service.valid_from <= effectiveOn &&
    (!service.valid_to || service.valid_to >= effectiveOn)
  ) {
    return {
      id: "",
      name: null,
      unit_price: service.unit_price,
      currency: service.currency,
      vat_rate: service.vat_rate,
      valid_from: service.valid_from,
      valid_to: service.valid_to,
      created_at: service.created_at,
    };
  }

  return null;
}

export type AgencyServicePriceChoice = AgencyServicePriceVersion & {
  is_effective: boolean;
  is_catalog_fallback: boolean;
};

/** Returns every selectable catalog price and marks the automatic price. */
export function listAgencyServicePriceChoices(
  service: AgencyServiceItem,
  effectiveOn = localTodayInputDate(),
): AgencyServicePriceChoice[] {
  const effectivePrice = resolveAgencyServicePrice(service, effectiveOn);
  const versions = [...(service.price_versions ?? [])]
    .sort((left, right) => {
      const byStart = right.valid_from.localeCompare(left.valid_from);
      if (byStart !== 0) return byStart;
      return (right.created_at ?? "").localeCompare(left.created_at ?? "");
    });
  const catalogFallback: AgencyServicePriceVersion & { is_catalog_fallback: boolean } = {
    id: "",
    name: null,
    unit_price: service.unit_price,
    currency: service.currency,
    vat_rate: service.vat_rate,
    valid_from: service.valid_from ?? effectiveOn,
    valid_to: service.valid_to,
    created_at: service.created_at,
    is_catalog_fallback: true,
  };
  const candidates: Array<AgencyServicePriceVersion & { is_catalog_fallback: boolean }> =
    versions.map((version) => ({ ...version, is_catalog_fallback: false }));
  if (effectivePrice !== null && !effectivePrice.id) {
    candidates.push(catalogFallback);
  }

  return candidates.map((candidate) => ({
    ...candidate,
    is_effective: effectivePrice !== null && (
      candidate.id ? candidate.id === effectivePrice.id : !effectivePrice.id
    ),
  }));
}

export function blankContractForm(patientId = ""): ContractFormState {
  return {
    patientId,
    status: "draft",
    validFrom: appDateKey(),
    signedAt: "",
    conditionsText: "",
  };
}

export type ContractFormValidationMessages = {
  invalidConditionsJson: string;
  invalidDate: string;
  invalidDateTime: string;
  invalidPatient: string;
  invalidStatus: string;
  patientRequired: string;
  requiredFields: string;
  sessionExpired: string;
};

function errorStatus(error: unknown) {
  if (!error || typeof error !== "object" || !("status" in error)) return null;
  const status = (error as { status?: unknown }).status;
  return typeof status === "number" ? status : null;
}

function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : "";
}

function hasAnyNeedle(message: string, needles: string[]) {
  const normalized = message.toLowerCase();
  return needles.some((needle) => normalized.includes(needle));
}

function errorCode(error: unknown) {
  if (!error || typeof error !== "object") return "";
  if ("code" in error && typeof (error as { code?: unknown }).code === "string") {
    return (error as { code: string }).code;
  }
  if ("body" in error) {
    const body = (error as { body?: unknown }).body;
    if (body && typeof body === "object" && "error" in body) {
      const code = (body as { error?: unknown }).error;
      if (typeof code === "string") return code;
    }
  }
  return "";
}

/** Localized RU/DE error copy when `DELETE /framework-contracts/{id}` is refused (T6-05). */
export function deleteContractErrorMessage(
  error: unknown,
  lang: "de" | "ru",
  fallback: string,
) {
  const de = lang === "de";
  const code = errorCode(error);
  const message = errorMessage(error);
  const normalized = message.toLowerCase();

  if (
    code === "framework_contract_delete_status_blocked"
    || normalized.includes("only unsigned draft framework contracts")
  ) {
    return de
      ? "Nur nicht unterschriebene Entwürfe von Rahmenverträgen können gelöscht werden."
      : "Удалить можно только неподписанный черновик рамочного договора.";
  }
  if (
    code === "framework_contract_has_linked_orders"
    || normalized.includes("linked to orders")
    || normalized.includes("linked to termination settlements")
  ) {
    return de
      ? "Der Rahmenvertrag kann nicht gelöscht werden, da bereits Aufträge damit verknüpft sind."
      : "Рамочный договор нельзя удалить: с ним уже связаны заказы.";
  }
  if (
    code === "framework_contract_has_signed_document"
    || normalized.includes("signed or pending signature document")
  ) {
    return de
      ? "Der Rahmenvertrag kann nicht gelöscht werden, da bereits ein unterschriebenes Dokument oder eine aktive Signaturanfrage vorliegt."
      : "Рамочный договор нельзя удалить: по нему уже есть подписанный документ или активный запрос на подпись.";
  }
  if (errorStatus(error) === 404 || normalized.includes("framework contract not found")) {
    return de
      ? "Der Rahmenvertrag wurde nicht gefunden."
      : "Рамочный договор не найден.";
  }
  if (errorStatus(error) === 403 || normalized.includes("insufficient permissions")) {
    return de
      ? "Keine Berechtigung zum Löschen dieses Rahmenvertrags."
      : "Недостаточно прав для удаления этого рамочного договора.";
  }
  if (isLocalizedApiError(error) && message.trim()) return message.trim();
  return fallback;
}

export function contractActionErrorMessage(
  error: unknown,
  messages: ContractFormValidationMessages,
  fallback: string,
) {
  if (isLocalizedApiError(error) && error.message.trim()) return error.message.trim();
  const message = errorMessage(error);
  if (message.includes("Invalid or expired token")) {
    return messages.sessionExpired || fallback;
  }

  if (errorStatus(error) === 422) {
    if (
      hasAnyNeedle(message, [
        "patient is required",
        "missing field `patient_id`",
        "missing field \"patient_id\"",
      ])
    ) {
      return messages.patientRequired;
    }
    if (hasAnyNeedle(message, ["invalid patient", "patient_id", "uuid"])) {
      return messages.invalidPatient;
    }
    if (hasAnyNeedle(message, ["invalid status", "status"])) {
      return messages.invalidStatus;
    }
    if (hasAnyNeedle(message, ["invalid datetime", "rfc3339", "signed_at"])) {
      return messages.invalidDateTime;
    }
    if (hasAnyNeedle(message, ["invalid date"])) {
      return messages.invalidDate;
    }
    return messages.requiredFields;
  }

  // Never surface a bare HTTP status (e.g. "422") or an empty message — show
  // readable text. A server-side error code maps to the contract field hint;
  // network/unknown failures use the caller's fallback.
  const trimmed = message.trim();
  if (!trimmed || /^\d{3}\b/.test(trimmed)) {
    return errorStatus(error) !== null ? messages.requiredFields : fallback;
  }
  return trimmed;
}

/**
 * The «Заметки» of a contract as stored in `conditions` (screens QA
 * 2026-11-12, E F15: plain text was refused as invalid JSON). A JSON object
 * is kept as typed; any other text is stored as `{ "notes": "<text>" }`.
 */
export function parseContractConditionsText(raw: string): Record<string, unknown> | undefined {
  const text = raw.trim();
  if (!text) return undefined;
  if (text.startsWith("{")) {
    try {
      const parsed: unknown = JSON.parse(text);
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        return parsed as Record<string, unknown>;
      }
    } catch {
      // Not JSON: plain text.
    }
  }
  return { notes: text };
}

/** The form text of stored conditions: the plain note, or the JSON of other terms. */
export function contractConditionsText(conditions: Record<string, unknown> | null | undefined): string {
  if (!conditions || Object.keys(conditions).length === 0) return "";
  const keys = Object.keys(conditions);
  if (keys.length === 1 && typeof conditions.notes === "string") return conditions.notes;
  return JSON.stringify(conditions, null, 2);
}

export function validateCreateContractForm(
  form: ContractFormState,
  messages: ContractFormValidationMessages,
) {
  if (!form.patientId) return messages.patientRequired;
  if (!parseDateKey(form.validFrom)) return messages.invalidDate;
  return "";
}

/** Notes are free text now; nothing in the status form can be refused locally. */
export function validateContractStatusForm(
  form: Pick<ContractStatusFormState, "conditionsText">,
  messages: ContractFormValidationMessages,
) {
  void form;
  void messages;
  return "";
}

export function blankQuoteForm(orderId = ""): QuoteFormState {
  return {
    orderId,
    validUntil: "",
    notes: "",
    internalNote: "",
  };
}

export function blankAgencyServiceForm(unitLabel = ""): AgencyServiceFormState {
  return {
    id: "",
    serviceKey: "",
    serviceName: "",
    description: "",
    descriptionItems: [],
    unitLabel,
    unitPrice: "",
    currency: "EUR",
    vatRate: "19",
    isActive: true,
    dueInFullOnTermination: false,
    validFrom: "",
    validTo: "",
    nameRu: "",
    descriptionRu: "",
  };
}

export function contractToStatusForm(contract: ContractItem): ContractStatusFormState {
  return {
    status: (contract.status as ContractStatus) ?? "draft",
    signedAt: contract.signed_at ? toDateTimeLocal(contract.signed_at) : "",
    conditionsText: contractConditionsText(contract.conditions),
  };
}

export function quoteToStatusForm(quote: QuoteItem): QuoteStatusFormState {
  return {
    status: (quote.status as QuoteStatus) ?? "draft",
    paidAmount: valueToInput(quote.paid_amount),
    notes: quote.notes ?? "",
  };
}

export function agencyServiceToForm(service: AgencyServiceItem): AgencyServiceFormState {
  return {
    id: service.id,
    serviceKey: service.service_key,
    serviceName: service.service_name,
    description: service.description ?? "",
    descriptionItems: serviceDescriptionItems(service.description_items, service.description),
    unitLabel: service.unit_label,
    unitPrice: valueToInput(service.unit_price),
    currency: service.currency,
    vatRate: valueToInput(service.vat_rate),
    isActive: service.is_active,
    dueInFullOnTermination: service.due_in_full_on_termination ?? false,
    validFrom: service.valid_from ?? "",
    validTo: service.valid_to ?? "",
    nameRu: service.name_ru ?? "",
    descriptionRu: service.description_ru ?? "",
  };
}

export function toOptional(value: string) {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}

export function valueToInput(value: unknown) {
  if (value === null || value === undefined) return "";
  return String(value);
}

function toDateTimeLocal(value: string) {
  return isoToBerlinLocalInput(value);
}

/** "DD.MM.YYYY HH:mm" Berlin time in every language. */
export function formatDateTime(
  value?: string | null,
  _locale = "de-DE",
  emptyLabel = "-",
) {
  void _locale;
  if (!value) return emptyLabel;
  return formatAppDateTime(value) || value;
}

/** "DD.MM.YYYY" in every language; calendar dates are never shifted. */
export function formatDate(
  value?: string | null,
  _locale = "de-DE",
  emptyLabel = "-",
) {
  void _locale;
  if (!value) return emptyLabel;
  return formatAppDate(value) || value;
}

export function enumLabel(
  value: string | null | undefined,
  labels: Partial<Record<string, string>>,
  translations: EnumLabelTranslations,
) {
  return formatEnumLabel(value, labels, translations);
}

export function formatCurrency(value: unknown, currency?: string | null) {
  const code = (currency ?? "").trim().toUpperCase();
  return formatMoneyAmount(value, /^[A-Z]{3}$/.test(code) ? code : "EUR");
}

/** A line quantity as written in German ("2,5"; up to four decimals). */
export function formatQuantity(value: unknown) {
  const numeric = typeof value === "number" ? value : Number(String(value ?? "").trim());
  if (!Number.isFinite(numeric)) return String(value ?? "");
  return numeric.toLocaleString("de-DE", { maximumFractionDigits: 4 });
}

export function patientOptionLabel(patient: PatientOption) {
  return `${patient.patient_id} · ${[patient.first_name, patient.last_name].filter(Boolean).join(" ")}`;
}

/** "A-… · P-… · Name"; a lead's order has no patient number yet (QA C2-05: "A-… · · Name"). */
export function orderOptionLabel(order: OrderOption) {
  return [order.order_number, order.patient_pid, order.patient_name]
    .map((part) => (typeof part === "string" ? part.trim() : ""))
    .filter(Boolean)
    .join(" · ");
}

export function buildSearchParams(
  current: URLSearchParams,
  patch: Record<string, string | null | undefined>,
) {
  const next = new URLSearchParams(current);
  for (const [key, value] of Object.entries(patch)) {
    if (value === null || value === undefined || value === "") next.delete(key);
    else next.set(key, value);
  }
  return next;
}
