type Tx = (ru: string, de: string) => string;

export const LEAD_FAILURE_REASONS = [
  { code: "not_our_lead", ru: "Запрос не соответствует нашему профилю", de: "Anfrage passt nicht zu unserem Angebot" },
  { code: "no_response", ru: "Пациент не отвечает", de: "Keine Rückmeldung" },
  { code: "patient_declined", ru: "Пациент отказался", de: "Patient hat abgesagt" },
  { code: "other_provider", ru: "Выбрал другого поставщика", de: "Anderer Anbieter gewählt" },
  { code: "costs", ru: "Не устраивает стоимость", de: "Kosten passen nicht" },
  { code: "duplicate", ru: "Дубликат", de: "Dublette" },
] as const;

export type LeadFailureReasonCode = (typeof LEAD_FAILURE_REASONS)[number]["code"];

export const LEAD_FAILURE_REASON_OTHER = "other";

export const LEAD_FAILURE_REASON_MAX_LENGTH = 500;

export type LeadFailureReasonDraft = {
  choice: LeadFailureReasonCode | typeof LEAD_FAILURE_REASON_OTHER | "";
  text: string;
};

export function isLeadFailureReasonCode(value: string | null | undefined): value is LeadFailureReasonCode {
  return LEAD_FAILURE_REASONS.some((reason) => reason.code === value);
}

export function leadFailureReasonOtherLabel(tx: Tx): string {
  return tx("Другое", "Andere");
}

export function leadFailureReasonLabel(reason: string | null | undefined, tx: Tx): string | null {
  const value = reason?.trim() ?? "";
  if (!value || value === LEAD_FAILURE_REASON_OTHER) return null;
  const known = LEAD_FAILURE_REASONS.find((item) => item.code === value)
    ?? LEGACY_FAILURE_REASONS.find((item) => item.code === value);
  if (known) return tx(known.ru, known.de);
  return /^[a-z0-9]+(?:_[a-z0-9]+)+$/.test(value) ? tx("Другая причина", "Anderer Grund") : value;
}

const LEGACY_FAILURE_REASONS = [
  { code: "insurance_gap", ru: "Страховка не покрывает услуги", de: "Versicherung deckt die Leistungen nicht" },
  { code: "budget", ru: "Не устраивает стоимость", de: "Kosten passen nicht" },
] as const;

const REASON_TRANSITIONS = new Set(["status_change", "archived", "deleted"]);

export function leadLifecycleNoteLabel(
  transitionKind: string,
  note: string | null | undefined,
  tx: Tx,
): string | null {
  const value = note?.trim() ?? "";
  if (!value) return null;
  if (value === "Lead converted to patient") return tx("Создан пациент", "Patient angelegt");
  if (!REASON_TRANSITIONS.has(transitionKind)) return value;
  if (value === LEAD_FAILURE_REASON_OTHER) return leadFailureReasonOtherLabel(tx);
  return leadFailureReasonLabel(value, tx);
}

export function leadFailureReasonDraft(reason: string | null | undefined): LeadFailureReasonDraft {
  const value = reason?.trim() ?? "";
  if (!value) return { choice: "", text: "" };
  if (isLeadFailureReasonCode(value)) return { choice: value, text: "" };
  if (value === LEAD_FAILURE_REASON_OTHER) return { choice: LEAD_FAILURE_REASON_OTHER, text: "" };
  return { choice: LEAD_FAILURE_REASON_OTHER, text: value };
}

export function leadFailureReasonError(draft: LeadFailureReasonDraft, tx: Tx): string | null {
  if (!draft.choice) return tx("Выберите причину", "Grund auswählen");
  if (draft.choice !== LEAD_FAILURE_REASON_OTHER) return null;
  const text = draft.text.trim();
  if (!text) return tx("Опишите причину", "Grund beschreiben");
  if (text.length > LEAD_FAILURE_REASON_MAX_LENGTH) {
    return tx(
      `Не более ${LEAD_FAILURE_REASON_MAX_LENGTH} символов`,
      `Höchstens ${LEAD_FAILURE_REASON_MAX_LENGTH} Zeichen`,
    );
  }
  return null;
}

export function leadFailureReasonValue(draft: LeadFailureReasonDraft): string | null {
  if (!draft.choice) return null;
  if (draft.choice !== LEAD_FAILURE_REASON_OTHER) return draft.choice;
  const text = draft.text.trim();
  return text && text.length <= LEAD_FAILURE_REASON_MAX_LENGTH ? text : null;
}
