import { ApiRequestError } from "@/lib/api";
import type { RepresentativeCountryQuestions } from "@/pages/patient-lead/lead-request-api";
import { REPRESENTATIVE_COUNTRY_FIELDS } from "@/pages/patient-lead/lead-request-representative-questions-model";

import type { Tx } from "./lead-payer";
import {
  gwgPayerSheetHint,
  gwgPayerSheetMissingLabels,
  gwgPersonPayerSheetHint,
  gwgPersonPayerSheetMissingLabels,
  PAYER_PERSON_SCOPE,
} from "./gwg-identification";

export const RISK_TRIGGER_KEYS = [
  "T1",
  "T2",
  "T3",
  "T4",
  "T5",
  "T6",
  "T7",
  "T8",
  "T9",
  "T10",
  "T11",
  "T12",
  "T13",
  "T14",
  "T15",
  "T16",
] as const;

export type RiskTriggerKey = (typeof RISK_TRIGGER_KEYS)[number];

export const RISK_KNOCKOUT_TRIGGERS: readonly string[] = ["T14", "T15", "T16"];

export const RISK_LIST_TRIGGERS: readonly string[] = ["T1", "T2", "T6"];

export const RISK_BLOCK_KEYS = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "R"] as const;

export type RiskBlockKey = (typeof RISK_BLOCK_KEYS)[number];

export const RISK_STATUSES = [
  "clear",
  "awaiting_answers",
  "review_required",
  "proposed",
  "released",
  "rejected",
  "grandfathered",
] as const;

export type RiskStatus = (typeof RISK_STATUSES)[number];

export const RISK_DECISIONS = ["release", "request_more", "reject"] as const;

export type RiskDecisionKind = (typeof RISK_DECISIONS)[number];

export const RISK_REASON_MIN_CHARS = 10;

export type RiskLevel = 1 | 2 | 3;

export type RiskTrigger = {
  key: string;
  subject: string;
  variant: "list_1" | "list_2" | "recipient" | null;
  representative_id: string | null;
  representative_name: string | null;
  points: number;
  active: boolean;
  first_fired_at: string | null;
  inactive_since: string | null;
  blocks: string[];
  knockout: boolean;
};

export type RiskScore = {
  level: RiskLevel;
  points: number;
  patient_points: number;
  payer_points: number;
  knockout: boolean;
  triggers: RiskTrigger[];
};

export type RiskBlockState = {
  key: string;
  open: boolean;
  party: "cabinet" | "payer_link";
  answered: boolean;
  missing: string[];
};

export type RiskDecision = {
  id: string;
  decision: RiskDecisionKind;
  reason: string;
  blocks: string[];
  level: number | null;
  decided_by: string | null;
  decided_by_name: string | null;
  decided_at: string | null;
  confirms_decision_id: string | null;
  withdraws_decision_id: string | null;
  kind: string | null;
  proposal_state: string | null;
};

export type RiskHistoryEvent = {
  id: string;
  at: string | null;
  kind: string;
  level: number | null;
  points: number | null;
  cause: string | null;
  actor_name: string | null;
  actor_staff?: boolean;
  status: string | null;
};

export type RiskProposal = {
  id: string;
  decision: RiskDecisionKind;
  reason: string;
  blocks: string[];
  decided_by: string | null;
  decided_by_name: string | null;
  decided_at: string | null;
};

export type UncountedParentNotice = {
  representative_id: string;
  name: string;
  countries: string[];
  acknowledged_at: string | null;
  acknowledged_by_name: string | null;
  can_acknowledge: boolean;
};

export type LeadRiskAssessment = RiskScore & {
  uncounted_parents: UncountedParentNotice[];
  representatives?: RepresentativeCountryQuestions[];
  started_at: string | null;
  status: RiskStatus | null;
  blocks: RiskBlockState[];
  requested_blocks: string[];
  follow_up_answered_at: string | null;
  follow_up_answered_by_staff?: boolean;
  follow_up_requested_at: string | null;
  review_notice: boolean;
  preview: RiskScore | null;
  before_submit: boolean;
  decisions: RiskDecision[];
  history: RiskHistoryEvent[];
  pending_proposal: RiskProposal | null;
  config_version: number | null;
  can_decide: boolean;
  can_confirm: boolean;
  can_withdraw: boolean | null;
  can_restart: boolean | null;
  four_eyes_required: boolean;
  reviewers_available: number;
  sanctions_confirmed: boolean;
};

const record = (value: unknown): Record<string, unknown> | null =>
  value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
const text = (value: unknown): string | null => (typeof value === "string" && value.trim() ? value.trim() : null);
const count = (value: unknown, fallback = 0): number =>
  typeof value === "number" && Number.isFinite(value) ? value : fallback;
const numberOrNull = (value: unknown): number | null =>
  typeof value === "number" && Number.isFinite(value) ? value : null;
const strings = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === "string" && item.trim() !== "") : [];

function level(value: unknown, knockout: boolean): RiskLevel {
  if (knockout) return 3;
  const raw = typeof value === "number" ? Math.round(value) : Number.NaN;
  return raw >= 3 ? 3 : raw === 2 ? 2 : 1;
}

function decisionKind(value: unknown): RiskDecisionKind | null {
  return typeof value === "string" && (RISK_DECISIONS as readonly string[]).includes(value)
    ? (value as RiskDecisionKind)
    : null;
}

function letters(value: unknown): string[] {
  return strings(value)
    .map((item) => item.trim().toUpperCase())
    .filter((item, index, all) => (RISK_BLOCK_KEYS as readonly string[]).includes(item) && all.indexOf(item) === index)
    .sort();
}

function normalizeTrigger(value: unknown): RiskTrigger | null {
  const raw = record(value);
  const key = text(raw?.key);
  if (!raw || !key) return null;
  const variant =
    raw.variant === "list_1" || raw.variant === "list_2" || raw.variant === "recipient" ? raw.variant : null;
  return {
    key: key.toUpperCase(),
    subject: text(raw.subject) ?? "patient",
    variant,
    representative_id: text(raw.representative_id),
    representative_name: text(raw.representative_name),
    points: count(raw.points),
    active: raw.active !== false,
    first_fired_at: text(raw.first_fired_at),
    inactive_since: raw.active === false ? text(raw.inactive_since) : null,
    blocks: letters(raw.blocks),
    knockout: raw.knockout === true || RISK_KNOCKOUT_TRIGGERS.includes(key.toUpperCase()),
  };
}

export function normalizeRiskScore(value: unknown): RiskScore | null {
  const raw = record(value);
  if (!raw) return null;
  const triggers = Array.isArray(raw.triggers)
    ? raw.triggers.map(normalizeTrigger).filter((item): item is RiskTrigger => item !== null)
    : [];
  const knockout =
    raw.knockout === true || triggers.some((trigger) => trigger.knockout);
  const patientPoints = count(raw.patient_points);
  const payerPoints = count(raw.payer_points);
  return {
    level: level(raw.level, knockout),
    points: count(raw.points, Math.max(patientPoints, payerPoints)),
    patient_points: patientPoints,
    payer_points: payerPoints,
    knockout,
    triggers,
  };
}

function normalizeBlocks(value: unknown): RiskBlockState[] {
  const raw = record(value);
  if (!raw) return [];
  return RISK_BLOCK_KEYS.flatMap((key) => {
    const block = record(raw[key]);
    if (!block) return [];
    return [
      {
        key,
        open: block.open === true,
        party: block.party === "payer_link" ? "payer_link" : "cabinet",
        answered: block.answered === true,
        missing: strings(block.missing),
      } satisfies RiskBlockState,
    ];
  });
}

function normalizeDecision(value: unknown): RiskDecision | null {
  const raw = record(value);
  const id = text(raw?.id);
  const decision = decisionKind(raw?.decision);
  if (!raw || !id || !decision) return null;
  return {
    id,
    decision,
    reason: text(raw.reason) ?? "",
    blocks: letters(raw.blocks),
    level: numberOrNull(raw.level),
    decided_by: text(raw.decided_by),
    decided_by_name: text(raw.decided_by_name),
    decided_at: text(raw.decided_at),
    confirms_decision_id: text(raw.confirms_decision_id),
    withdraws_decision_id: text(raw.withdraws_decision_id),
    kind: text(raw.kind),
    proposal_state: text(raw.proposal_state),
  };
}

function normalizeEvent(value: unknown, index: number): RiskHistoryEvent | null {
  const raw = record(value);
  const kind = text(raw?.kind);
  if (!raw || !kind) return null;
  return {
    id: text(raw.id) ?? `${kind}-${index}`,
    at: text(raw.at),
    kind,
    level: numberOrNull(raw.level),
    points: numberOrNull(raw.points),
    cause: text(raw.cause),
    actor_name: text(raw.actor_name),
    actor_staff: raw.actor_staff === true,
    status: text(raw.status),
  };
}

function normalizeProposal(value: unknown): RiskProposal | null {
  const raw = record(value);
  const id = text(raw?.id);
  const decision = decisionKind(raw?.decision);
  if (!raw || !id || !decision) return null;
  return {
    id,
    decision,
    reason: text(raw.reason) ?? "",
    blocks: letters(raw.blocks),
    decided_by: text(raw.decided_by),
    decided_by_name: text(raw.decided_by_name),
    decided_at: text(raw.decided_at),
  };
}

function normalizeUncountedParents(value: unknown): UncountedParentNotice[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    const raw = record(item);
    const id = raw ? text(raw.representative_id) : null;
    if (!raw || !id) return [];
    return [{
      representative_id: id,
      name: text(raw.name) ?? "",
      countries: Array.isArray(raw.countries) ? raw.countries.filter((code): code is string => typeof code === "string") : [],
      acknowledged_at: text(raw.acknowledged_at),
      acknowledged_by_name: text(raw.acknowledged_by_name),
      can_acknowledge: raw.can_acknowledge === true,
    }];
  });
}

export function normalizeLeadRiskAssessment(value: unknown): LeadRiskAssessment | null {
  const raw = record(value);
  if (!raw) return null;
  const status =
    typeof raw.status === "string" && (RISK_STATUSES as readonly string[]).includes(raw.status)
      ? (raw.status as RiskStatus)
      : null;
  const startedAt = text(raw.started_at);
  const preview = normalizeRiskScore(raw.preview);
  if (!status && !preview && !startedAt) return null;
  const score = normalizeRiskScore(raw) ?? {
    level: 1 as RiskLevel,
    points: 0,
    patient_points: 0,
    payer_points: 0,
    knockout: false,
    triggers: [],
  };
  return {
    ...score,
    representatives: normalizeRepresentativeQuestions(raw.representatives),
    started_at: startedAt,
    status,
    blocks: normalizeBlocks(raw.blocks),
    requested_blocks: letters(raw.requested_blocks),
    follow_up_answered_at: text(raw.follow_up_answered_at),
    follow_up_answered_by_staff: raw.follow_up_answered_by_staff === true,
    follow_up_requested_at: text(raw.follow_up_requested_at),
    review_notice: raw.review_notice === true,
    uncounted_parents: normalizeUncountedParents(raw.uncounted_parents),
    preview,
    before_submit: raw.before_submit === true,
    decisions: Array.isArray(raw.decisions)
      ? raw.decisions.map(normalizeDecision).filter((item): item is RiskDecision => item !== null)
      : [],
    history: Array.isArray(raw.history)
      ? raw.history.map(normalizeEvent).filter((item): item is RiskHistoryEvent => item !== null)
      : [],
    pending_proposal: normalizeProposal(raw.pending_proposal),
    config_version: numberOrNull(raw.config_version),
    can_decide: raw.can_decide === true,
    can_confirm: raw.can_confirm === true,
    can_withdraw: typeof raw.can_withdraw === "boolean" ? raw.can_withdraw : null,
    can_restart: typeof raw.can_restart === "boolean" ? raw.can_restart : null,
    four_eyes_required: raw.four_eyes_required === true,
    reviewers_available: count(raw.reviewers_available),
    sanctions_confirmed: raw.sanctions_confirmed === true,
  };
}

function normalizeRepresentativeQuestions(value: unknown): RepresentativeCountryQuestions[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((entry) => {
    const raw = record(entry);
    const id = text(raw?.id);
    if (!raw || !id) return [];
    const fields = record(raw.fields);
    return [{
      id,
      name: text(raw.name) ?? "",
      country_questions: raw.country_questions === true,
      missing: strings(raw.missing),
      fields: Object.fromEntries(REPRESENTATIVE_COUNTRY_FIELDS.map((key) => {
        const value = fields?.[key];
        return [key, typeof value === "boolean" ? value : text(value)];
      })),
    }];
  });
}

export function riskAssessmentStarted(assessment: LeadRiskAssessment): boolean {
  return assessment.status !== "grandfathered" && Boolean(assessment.started_at);
}

export function riskShowsPreview(assessment: LeadRiskAssessment): boolean {
  return !riskAssessmentStarted(assessment) && assessment.preview !== null;
}

export function riskDisplayedScore(assessment: LeadRiskAssessment): RiskScore {
  return riskShowsPreview(assessment) && assessment.preview ? assessment.preview : assessment;
}

export function riskCanRestart(assessment: LeadRiskAssessment): boolean {
  if (riskAssessmentStarted(assessment)) return false;
  return assessment.can_restart ?? assessment.can_decide;
}

export function riskCanWithdraw(assessment: LeadRiskAssessment): boolean {
  if (!assessment.pending_proposal) return false;
  return assessment.can_withdraw ?? assessment.can_decide;
}

export function riskAvailableDecisions(assessment: LeadRiskAssessment): RiskDecisionKind[] {
  if (!assessment.can_decide || assessment.pending_proposal || !riskAssessmentStarted(assessment)) return [];
  return RISK_DECISIONS.filter((decision) => {
    if (decision === "release") {
      if (assessment.sanctions_confirmed) return false;
      return (assessment.level > 1 || assessment.status === "rejected") && assessment.status !== "released";
    }
    if (decision === "reject") return assessment.status !== "rejected";
    return true;
  });
}

export function riskReasonValid(reason: string): boolean {
  return reason.trim().length >= RISK_REASON_MIN_CHARS;
}

export function riskLevelTone(value: number): "success" | "warning" | "error" {
  return value >= 3 ? "error" : value === 2 ? "warning" : "success";
}

export function riskLevelLabel(value: number, tx: Tx): string {
  return tx(`Уровень ${value}`, `Stufe ${value}`);
}

export function riskTriggerLabel(key: string, tx: Tx, subject = "patient"): string {
  switch (key) {
    case "T1":
      if (subject === "representative") return tx("Гражданство представителя в списке стран", "Staatsangehörigkeit des Vertreters auf der Länderliste");
      return tx("Гражданство пациента в списке стран", "Staatsangehörigkeit des Patienten auf der Länderliste");
    case "T2":
      if (subject === "representative") return tx("Проживание представителя в стране из списка", "Wohnsitz des Vertreters in einem Land der Liste");
      return tx("Проживание пациента в стране из списка", "Wohnsitz des Patienten in einem Land der Liste");
    case "T3":
      return tx("Несколько гражданств, одно из списка", "Mehrere Staatsangehörigkeiten, eine davon gelistet");
    case "T4":
      return tx("Платит третье лицо", "Zahlung durch Dritte");
    case "T5":
      return tx("Плательщик не супруг(а), родитель или ребёнок", "Zahler nicht Ehepartner, Elternteil oder Kind");
    case "T6":
      return tx("Гражданство или страна плательщика в списке", "Staatsangehörigkeit oder Sitz des Zahlers gelistet");
    case "T7":
      return tx("Платит организация или страховая", "Zahler ist Unternehmen, Organisation oder Versicherung");
    case "T8":
      return tx("Больше одного плательщика", "Mehr als ein Zahler");
    case "T9":
      return tx("Оплата наличными (или криптовалютой — прежний ответ)", "Barzahlung (oder Kryptowährung – frühere Angabe)");
    case "T10":
      return tx("Сумма обращения выше порога 1 (отменён)", "Wert der Anfrage über Schwelle 1 (entfallen)");
    case "T11":
      return tx("Сумма плательщика за 12 месяцев выше порога 2 (отменён)", "12-Monats-Summe desselben Zahlers über Schwelle 2 (entfallen)");
    case "T12":
      return tx(
        "Документ личности: нет, нечитаем или просрочен",
        "Ausweis fehlt, ist unleserlich oder abgelaufen",
      );
    case "T13":
      return tx(
        "Представлен не родителями или под опекой",
        "Vertreten durch andere als die Eltern oder unter Betreuung",
      );
    case "T14":
      return tx("PEP: ответ «да»", "PEP: Antwort „ja“");
    case "T15":
      return tx("Связи с санкционными лицами: ответ «да»", "Verbindung zu sanktionierten Personen: „ja“");
    case "T16":
      return tx("Подтверждённое совпадение с санкционным списком", "Bestätigter Sanktionstreffer");
    default:
      return key;
  }
}

const ANSWER_TRIGGERS: readonly string[] = ["T14", "T15"];

export function riskTriggerStateLabel(
  trigger: Pick<RiskTrigger, "key" | "active" | "inactive_since"> & Partial<Pick<RiskTrigger, "subject">>,
  tx: Tx,
  formatDate: (value: string) => string,
): string {
  if (trigger.active) return tx("действует", "aktiv");
  const date = trigger.inactive_since ? formatDate(trigger.inactive_since) : "";
  if (ANSWER_TRIGGERS.includes(trigger.key) && trigger.subject !== "representative") {
    const changed = tx("ответ изменён на «Нет»", "Antwort auf „Nein“ geändert");
    const kept = tx("триггер сохраняется", "Auslöser bleibt bestehen");
    return date ? `${changed} ${date} · ${kept}` : `${changed} · ${kept}`;
  }
  const fixed = tx("зафиксирован (данные изменились)", "festgehalten (Daten geändert)");
  const label = date ? `${fixed} ${date}` : fixed;
  return ANSWER_TRIGGERS.includes(trigger.key) ? `${label} · ${tx("триггер сохраняется", "Auslöser bleibt bestehen")}` : label;
}

export function riskSubjectLabel(
  subject: string,
  tx: Tx,
  variant: RiskTrigger["variant"] = null,
  representatives: readonly Pick<RepresentativeCountryQuestions, "id" | "name">[] = [],
  person: Pick<RiskTrigger, "representative_id" | "representative_name"> | null = null,
): string {
  if (subject === "payer" && variant === "recipient") return tx("получатель счёта", "Rechnungsempfänger");
  if (subject === "patient") return tx("пациент", "Patient");
  if (subject === "payer") return tx("плательщик", "Zahler/in");
  if (subject === "representative") {
    const label = tx("представитель", "Vertreter");
    const name = person?.representative_id
      ? representatives.find((candidate) => candidate.id === person.representative_id)?.name.trim()
        || person.representative_name?.trim()
      : representatives.length === 1 ? representatives[0]?.name.trim() : "";
    return name ? `${label}: ${name}` : label;
  }
  return subject;
}

export function riskVariantLabel(variant: RiskTrigger["variant"], tx: Tx): string {
  if (variant === "list_1") return tx("список 1", "Liste 1");
  if (variant === "list_2") return tx("список 2", "Liste 2");
  return "";
}

export function riskBlockLabel(key: string, tx: Tx): string {
  switch (key) {
    case "A":
      return tx("Источник средств", "Herkunft der Mittel");
    case "B":
      return tx("Отношение к плательщику", "Beziehung zum Zahler");
    case "C":
      return tx("Способ и путь оплаты", "Zahlungsweg");
    case "D":
      return tx("Анкета плательщика по ссылке", "Angaben des Zahlers (Link)");
    case "E":
      return tx("Организация-плательщик", "Zahlende Organisation");
    case "F":
      return tx("Проживание и гражданства", "Aufenthalt und Staatsangehörigkeiten");
    case "G":
      return tx("Представители", "Vertretung");
    case "H":
      return tx("PEP: подробности", "PEP: Einzelheiten");
    case "I":
      return tx("Документ личности", "Ausweisdokument");
    case "J":
      return tx("Связи с санкциями: подробности", "Sanktionsbezug: Einzelheiten");
    case "K":
      return tx("Данные о рождении", "Geburtsangaben");
    case "L":
      return tx("Вопросы о PEP и санкциях", "Fragen zu PEP und Sanktionen");
    case "R":
      return tx("Дополнительные сведения представителей", "Ergänzende Angaben der Vertreter");
    default:
      return key;
  }
}

const RISK_MISSING_LABELS: Record<string, [ru: string, de: string]> = {
  follow_up_submit: ["пациент ещё не отправил ответ", "Patient hat noch nicht gesendet"],
  funds_source: ["источник средств", "Herkunft der Mittel"],
  funds_description: ["описание источника средств", "Beschreibung der Herkunft"],
  payer_funds_source: ["источник средств плательщика", "Herkunft der Mittel des Zahlers"],
  payer_funds_description: ["описание средств плательщика", "Beschreibung der Mittel des Zahlers"],
  occupation: ["профессия", "Beruf"],
  sector: ["отрасль", "Branche"],
  funds_proof_upload: ["подтверждение средств (файл)", "Nachweis der Mittel (Datei)"],
  payment_background: ["почему платит третье лицо", "Grund der Kostenübernahme"],
  relationship_since: ["с какого времени отношения", "Beziehung seit"],
  relationship_proof_upload: ["подтверждение отношений (файл)", "Nachweis der Beziehung (Datei)"],
  payment_method: ["способ оплаты", "Zahlungsart"],
  payment_method_details: ["подробности способа оплаты", "Einzelheiten der Zahlungsart"],
  account_country: ["страна счёта", "Land des Kontos"],
  account_holder: ["владелец счёта", "Kontoinhaber"],
  bank_name: ["банк", "Bank"],
  via_third_party: ["оплата через третье лицо", "Zahlung über Dritte"],
  via_third_party_details: ["подробности третьего лица", "Einzelheiten zu Dritten"],
  via_third_party_kind: ["вид третьего лица", "Art des Dritten"],
  expected_total_eur: ["ожидаемая сумма", "erwarteter Gesamtbetrag"],
  payer_link_submit: ["плательщик ещё не отправил анкету", "Zahler hat noch nicht gesendet"],
  legal_form: ["правовая форма", "Rechtsform"],
  payment_reason: ["причина оплаты организацией", "Grund der Zahlung"],
  residence_since: ["с какого времени проживает", "Wohnsitz seit"],
  stay_reason: ["причина проживания", "Grund des Aufenthalts"],
  stay_reason_details: ["подробности причины", "Einzelheiten zum Aufenthalt"],
  pep_office: ["должность PEP", "Amt (PEP)"],
  pep_country: ["страна PEP", "Land (PEP)"],
  pep_period: ["период PEP", "Zeitraum (PEP)"],
  pep_relationship: ["связь с PEP", "Beziehung (PEP)"],
  pep_wealth_origin: ["происхождение состояния PEP", "Vermögensherkunft (PEP)"],
  id_document_upload: ["актуальная копия документа личности (файл)", "aktuelle Kopie des Ausweisdokuments (Datei)"],
  sanctions_link_name: ["имя связанного лица", "Name der Person"],
  sanctions_link_kind: ["вид связи", "Art der Verbindung"],
  sanctions_link_since_extent: ["с какого времени и объём связи", "Seit wann und Umfang"],
  birth_place: ["место рождения", "Geburtsort"],
  pep_self: ["PEP: сам клиент", "PEP: selbst"],
  pep_related: ["PEP: близкие", "PEP: Angehörige"],
  sanctions_links: ["связи с санкционными лицами", "Sanktionsbezug"],
  birth_country: ["страна рождения", "Geburtsland"],
  payer_own_account: ["действует в собственных интересах", "Handeln auf eigene Rechnung"],
  payer_beneficial_owner: ["выгодоприобретатель", "wirtschaftlich Berechtigter"],
};

export function riskMissingLabel(key: string, tx: Tx, representatives: readonly RepresentativeCountryQuestions[] = []): string {
  if (key.startsWith("representative:")) {
    const [, id, field] = key.split(":");
    const name = representatives.find((person) => person.id === id)?.name || tx("Представитель", "Vertreter");
    return `${name}: ${riskMissingLabel(field ?? "", tx)}`;
  }
  const label = RISK_MISSING_LABELS[key];
  return label ? tx(label[0], label[1]) : key;
}

export function riskPartyLabel(party: RiskBlockState["party"], tx: Tx): string {
  return party === "payer_link" ? tx("ссылка плательщика", "Zahler-Link") : tx("кабинет пациента", "Patientenportal");
}

export function riskStatusLabel(status: RiskStatus | null, tx: Tx): string {
  switch (status) {
    case "clear":
      return tx("Решение не требуется", "Keine Entscheidung nötig");
    case "awaiting_answers":
      return tx("Ждём ответы", "Warten auf Angaben");
    case "review_required":
      return tx("Нужно решение", "Entscheidung erforderlich");
    case "proposed":
      return tx("Ждёт подтверждения (старое предложение)", "Wartet auf Bestätigung (alter Vorschlag)");
    case "released":
      return tx("Разрешено", "Freigegeben");
    case "rejected":
      return tx("Отклонено", "Abgelehnt");
    case "grandfathered":
      return tx("До введения оценки", "Bestand vor Einführung");
    default:
      return tx("Не начата", "Nicht gestartet");
  }
}

export function riskStatusTone(status: RiskStatus | null): "success" | "warning" | "error" | "info" | "neutral" {
  switch (status) {
    case "released":
    case "clear":
      return "success";
    case "review_required":
    case "proposed":
      return "warning";
    case "rejected":
      return "error";
    case "awaiting_answers":
      return "info";
    default:
      return "neutral";
  }
}

export function riskDecisionLabel(decision: RiskDecisionKind, tx: Tx): string {
  switch (decision) {
    case "release":
      return tx("Разрешить", "Freigeben");
    case "request_more":
      return tx("Запросить сведения", "Weitere Angaben anfordern");
    case "reject":
      return tx("Отклонить", "Ablehnen");
  }
}

export function riskEventLabel(event: RiskHistoryEvent, tx: Tx): string {
  switch (event.kind) {
    case "started":
      return tx("Оценка начата", "Bewertung gestartet");
    case "raised":
      return tx("Риск повышен", "Risiko erhöht");
    case "follow_up_answered":
      return event.actor_staff
        ? tx("Сотрудник отправил доп. сведения за клиента", "Ergänzende Angaben für den Kunden gesendet")
        : tx("Пациент отправил доп. сведения", "Ergänzende Angaben gesendet");
    case "trigger_withdrawn":
      return event.cause === "hit_decision"
        ? tx("Триггер снят (ложное совпадение)", "Auslöser zurückgenommen (falsch positiv)")
        : tx("Триггер снят (условие больше не выполняется)", "Auslöser zurückgenommen (Voraussetzung entfallen)");
    case "status":
      return event.status
        ? `${tx("Статус", "Status")}: ${riskStatusLabel(event.status as RiskStatus, tx)}`
        : tx("Статус изменён", "Status geändert");
    default:
      return event.kind;
  }
}

export function riskCauseLabel(cause: string | null, tx: Tx, actorStaff = false): string {
  switch (cause) {
    case "cabinet":
      return actorStaff
        ? tx("сотрудник за клиента", "Mitarbeiter für den Kunden")
        : tx("кабинет пациента", "Patientenportal");
    case "staff":
      return tx("сотрудник", "Mitarbeiter");
    case "payer_link":
      return tx("ссылка плательщика", "Zahler-Link");
    case "screening":
      return tx("санкционная проверка", "Sanktionsprüfung");
    case "hit_decision":
      return tx("решение по совпадению", "Entscheidung zum Treffer");
    case "gate":
      return tx("действие с документами", "Dokumentenaktion");
    case "read":
      return tx("пересчёт", "Neuberechnung");
    case "config":
      return tx("настройки", "Einstellungen");
    default:
      return cause ?? "";
  }
}

export function riskPointsLine(score: RiskScore, tx: Tx): string {
  const patientSide = score.triggers.some((trigger) => trigger.subject === "representative")
    ? tx("пациент и представители", "Patient und Vertreter") : tx("пациент", "Patient");
  return `${score.points} (${tx("большее из", "höherer Wert von")}: ${patientSide} ${score.patient_points} · ${tx("плательщик", "Zahler/in")} ${score.payer_points})`;
}

export function riskOpenBlocks(assessment: LeadRiskAssessment): RiskBlockState[] {
  return assessment.blocks.filter((block) => block.open);
}

export function riskSuggestedBlocks(assessment: LeadRiskAssessment): string[] {
  const requested = new Set(assessment.requested_blocks);
  const answered = new Set(assessment.blocks.filter((block) => block.answered).map((block) => block.key));
  const suggested = new Set<string>();
  for (const trigger of riskDisplayedScore(assessment).triggers) {
    for (const block of trigger.blocks) if (!requested.has(block) && !answered.has(block)) suggested.add(block);
  }
  return RISK_BLOCK_KEYS.filter((key) => suggested.has(key));
}

export function riskDecisionErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  const code = error.body?.code ?? error.body?.error ?? error.code;
  switch (code) {
    case "reason_required":
      return tx("Укажите причину (минимум 10 символов).", "Bitte eine Begründung angeben (mindestens 10 Zeichen).");
    case "blocks_required":
      return tx("Выберите хотя бы один блок.", "Bitte mindestens einen Block auswählen.");
    case "assessment_changed":
      return tx(
        "Оценка изменилась после предложения: проверьте данные и примите решение заново.",
        "Die Bewertung hat sich seit dem Vorschlag geändert: bitte prüfen und neu entscheiden.",
      );
    case "risk_review_required":
      return riskGateErrorText(error, tx);
    case "proposal_pending":
      return tx(
        "Есть старое предложение — подтвердите или отзовите его.",
        "Es gibt einen alten Vorschlag – bitte bestätigen oder zurücknehmen.",
      );
    case "proposal_not_pending":
      return tx("Это предложение уже подтверждено или отозвано.", "Dieser Vorschlag ist bereits bestätigt oder zurückgenommen.");
    case "assessment_not_started":
      return tx("Оценка риска ещё не начата.", "Die Risikobewertung hat noch nicht begonnen.");
    case "sanctions_confirmed":
      return tx(
        "Подтверждено совпадение с санкционным списком: разрешение невозможно. Обновите страницу.",
        "Bestätigter Sanktionstreffer: keine Freigabe möglich. Bitte die Seite aktualisieren.",
      );
    default:
      if (error.status === 403) {
        return tx(
          "Решения принимают CEO и назначенные заместители.",
          "Entscheidungen treffen der CEO und benannte Vertreter.",
        );
      }
      return null;
  }
}

const REPRESENTATIVE_SLOT_LABELS: Record<string, [string, string]> = {
  patient: ["пациент", "Patient/in"],
  rep1: ["первый родитель / представитель", "erster Elternteil / Vertreter"],
  rep2: ["второй родитель", "zweiter Elternteil"],
  agent: ["представитель", "Bevollmächtigte Person"],
  guardian: ["опекун (Betreuer)", "Betreuer/in"],
};

const REPRESENTATIVE_FIELD_LABELS: Record<string, [string, string]> = {
  first_name: ["имя", "Vorname"],
  last_name: ["фамилия", "Nachname"],
  name_latin: ["имя латиницей", "Name in lateinischer Schrift"],
  date_of_birth: ["дата рождения", "Geburtsdatum"],
  birth_place: ["место рождения", "Geburtsort"],
  birth_country: ["страна рождения", "Geburtsland"],
  citizenships: ["гражданство", "Staatsangehörigkeit"],
  street: ["улица и дом", "Straße und Hausnummer"],
  zip: ["индекс", "PLZ"],
  city: ["город", "Ort"],
  country: ["страна", "Land"],
  email: ["e-mail", "E-Mail"],
  phone: ["телефон", "Telefon"],
  id_upload: ["скан документа", "Ausweiskopie"],
  id_document_type: ["вид документа", "Ausweisart"],
  id_document_number: ["номер документа", "Ausweisnummer"],
  id_issuing_authority: ["кем выдан документ", "ausstellende Behörde"],
  id_issuing_country: ["страна выдачи документа", "Ausstellungsland"],
  id_valid_until: ["срок действия документа", "gültig bis"],
  id_document_expired: ["документ просрочен — нужен действующий", "Ausweis abgelaufen – ein gültiger ist nötig"],
  id_document_unreadable: ["документ нечитаем — нужен новый скан", "Ausweis unleserlich – neuer Scan nötig"],
  id_document_number_invalid: ["номер документа в неверном формате", "Ausweisnummer im falschen Format"],
  id_issuing_country_invalid: ["страна выдачи не из списка", "Ausstellungsland nicht aus der Liste"],
  id_dates_invalid: ["даты документа не сходятся", "Ausweisdaten passen nicht zusammen"],
  authority_upload: ["подтверждение полномочий", "Vollmachtsnachweis"],
  pep_self: ["ответ: является ли PEP", "Angabe: selbst PEP"],
  pep_related: ["ответ: родственник / близкое лицо PEP", "Angabe: Angehörige/r einer PEP"],
  sanctions_links: ["ответ о связях с санкционными лицами", "Angabe zu Sanktionsverbindungen"],
  pep_office: ["PEP: должность", "PEP: Amt"],
  pep_country: ["PEP: страна", "PEP: Land"],
  pep_period: ["PEP: период", "PEP: Zeitraum"],
  pep_relationship: ["PEP: отношение к лицу", "PEP: Beziehung"],
  pep_wealth_origin: ["PEP: происхождение средств", "PEP: Herkunft des Vermögens"],
  sanctions_link_name: ["санкции: имя лица", "Sanktionen: Name"],
  sanctions_link_kind: ["санкции: вид связи", "Sanktionen: Art der Verbindung"],
  sanctions_link_since_extent: ["санкции: с какого времени и в каком объёме", "Sanktionen: seit wann und in welchem Umfang"],
};

export function representativeMissingText(missing: unknown, tx: Tx): string | null {
  if (!Array.isArray(missing)) return null;
  const groups = new Map<string, string[]>();
  for (const key of missing) {
    if (typeof key !== "string") continue;
    const slot = Object.keys(REPRESENTATIVE_SLOT_LABELS).find((candidate) => key.startsWith(`${candidate}_`));
    const field = slot ? key.slice(slot.length + 1) : key;
    const person = slot ? tx(...REPRESENTATIVE_SLOT_LABELS[slot]) : tx("представители", "Vertretung");
    const label = REPRESENTATIVE_FIELD_LABELS[field]
      ? tx(...REPRESENTATIVE_FIELD_LABELS[field])
      : field === "custody" ? tx("кто представляет ребёнка", "Sorgerecht") : field.replaceAll("_", " ");
    const list = groups.get(person) ?? [];
    if (!list.includes(label)) list.push(label);
    groups.set(person, list);
  }
  if (groups.size === 0) return null;
  const parts = [...groups].map(([person, fields]) => `${person} — ${fields.join(", ")}`);
  return `${tx("Не хватает:", "Es fehlt:")} ${parts.join("; ")}.`;
}

export function representativeDocumentFieldsMissing(missing: unknown): boolean {
  if (!Array.isArray(missing)) return false;
  return missing.some((key) => typeof key === "string" && /_(id_[a-z_]+|authority_upload)$/.test(key));
}

export function representativeDocumentFocus(error: unknown): "identity" | "authority" | null {
  if (!(error instanceof ApiRequestError)) return null;
  const code = error.body?.code ?? error.body?.error ?? error.code;
  if (code !== "representative_details_incomplete") return null;
  const missing: unknown = error.body?.missing;
  if (!Array.isArray(missing)) return null;
  const keys = missing.filter((key): key is string => typeof key === "string");
  if (keys.some((key) => /_id_[a-z_]+$/.test(key))) return "identity";
  if (keys.some((key) => key.endsWith("_authority_upload"))) return "authority";
  return null;
}

export function representativeDocumentSlot(error: unknown): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  const code = error.body?.code ?? error.body?.error ?? error.code;
  if (code !== "representative_details_incomplete") return null;
  const missing: unknown = error.body?.missing;
  if (!Array.isArray(missing)) return null;
  for (const key of missing) {
    if (typeof key !== "string" || !representativeDocumentFieldsMissing([key])) continue;
    const slot = Object.keys(REPRESENTATIVE_SLOT_LABELS).find((candidate) => key.startsWith(`${candidate}_`));
    if (slot) return slot;
  }
  return null;
}

export function gwgSheetSignatureNotice(details: unknown, tx: Tx): string | null {
  if (!details || typeof details !== "object") return null;
  const missing = (details as { missing?: unknown }).missing;
  if (!Array.isArray(missing) || missing.length === 0) return null;
  const base = tx(
    "Лист создан, но подпись на нём пока нельзя будет подтвердить.",
    "Der Bogen wurde erstellt, die Unterschrift kann aber noch nicht bestätigt werden.",
  );
  if ((details as { scope?: unknown }).scope === "payer") {
    const labels = gwgPayerSheetMissingLabels(missing, tx);
    return [
      base,
      `${tx("Не хватает данных организации-плательщика", "Es fehlen Angaben der zahlenden Organisation")}: ${labels.join(", ")}.`,
      gwgPayerSheetHint(tx),
    ].join(" ");
  }
  if ((details as { scope?: unknown }).scope === PAYER_PERSON_SCOPE) {
    const labels = gwgPersonPayerSheetMissingLabels(missing, tx);
    return [
      base,
      `${tx("Данные документа плательщика не внесены", "Ausweisdaten des Zahlers fehlen")}: ${labels.join(", ")}.`,
      gwgPersonPayerSheetHint(tx),
    ].join(" ");
  }
  return [base, representativeMissingText(missing, tx)].filter(Boolean).join(" ");
}

export function representativeCardPlace(missing: unknown, tx: Tx): string {
  const keys = Array.isArray(missing) ? missing.filter((key): key is string => typeof key === "string") : [];
  if (keys.some((key) => key.startsWith("agent_") || key.startsWith("guardian_"))) {
    return tx(
      "шаг «Документы», блок «Лица и учреждения» — кнопка ✎ у этого лица, раздел «Адрес и данные для анкеты GwG»",
      "Schritt „Unterlagen“, Block „Personen und Einrichtungen“ – Stift bei dieser Person, Abschnitt „Anschrift und Angaben für den GwG-Bogen“",
    );
  }
  if (keys.length > 0 && keys.every((key) => key.startsWith("patient_"))) {
    return tx("шаг «Данные клиента»", "Schritt „Personendaten“");
  }
  const answers = tx(
    "шаг «Документы», блок «Законные представители» — кнопка «Изменить» (форма «Анкета клиента»)",
    "Schritt „Unterlagen“, Block „Gesetzliche Vertreter“ – Schaltfläche „Bearbeiten“ (Formular des Kunden)",
  );
  const isAnswer = (key: string) => /_(pep_[a-z_]+|sanctions_links?(_[a-z_]+)?)$/.test(key);
  if (keys.length > 0 && keys.every(isAnswer)) return answers;
  const card = tx(
    "шаг «Данные клиента», блок «Родитель или законный представитель» — кнопка ✎ у родителя, раздел «Адрес и данные для анкеты GwG»",
    "Schritt „Personendaten“, Block „Elternteil oder gesetzlicher Vertreter“ – Stift beim Elternteil, Abschnitt „Anschrift und Angaben für den GwG-Bogen“",
  );
  return keys.some(isAnswer) ? `${card}; ${tx("ответы о PEP и санкциях", "Angaben zu PEP und Sanktionen")}: ${answers}` : card;
}

export function riskGateErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  const code = error.body?.code ?? error.body?.error ?? error.code;
  if (code === "representative_details_incomplete") {
    const onlyDocument = Array.isArray(error.body?.missing)
      && (error.body.missing as unknown[]).length > 0
      && (error.body.missing as unknown[]).every((key) => representativeDocumentFieldsMissing([key]));
    const base = error.body?.scope === "person" && onlyDocument ? tx(
      "Подтвердить идентификацию нельзя: не хватает документов этого лица.",
      "Die Identifizierung kann nicht bestätigt werden: Unterlagen dieser Person fehlen.",
    ) : onlyDocument && error.body?.scope !== "person" ? tx(
      "Перед договором и подписью не хватает документов родителей (законных представителей).",
      "Vor Vertrag und Unterschrift fehlen Unterlagen der Eltern bzw. gesetzlichen Vertreter.",
    ) : error.body?.scope === "person" ? tx(
      `Перед подтверждением подписи дополните данные этого лица в его карточке: ${representativeCardPlace(error.body?.missing, tx)}.`,
      `Bitte vervollständigen Sie vor der Bestätigung der Unterschrift die Daten dieser Person in ihrer Karte: ${representativeCardPlace(error.body?.missing, tx)}.`,
    ) : tx(
      `Перед договором и подписью дополните данные родителей (законных представителей) в их карточках: ${representativeCardPlace(error.body?.missing, tx)}. В кабинете можно запросить блок «Представители».`,
      `Bitte vervollständigen Sie vor Vertrag und Unterschrift die Daten der Eltern bzw. gesetzlichen Vertreter in ihren Karten: ${representativeCardPlace(error.body?.missing, tx)}. Im Portal können Sie den Block „Vertretung“ anfordern.`,
    );
    const missing = representativeMissingText(error.body?.missing, tx);
    const focus = representativeDocumentFocus(error);
    const slot = representativeDocumentSlot(error);
    const hint = !representativeDocumentFieldsMissing(error.body?.missing) ? ""
      : focus === "authority" ? tx(
        "Загрузите подтверждение полномочий (для опекуна — решение суда о назначении) в карточке этого лица: шаг «Документы», блок «Документы представителей».",
        "Laden Sie den Vertretungsnachweis (beim Vormund die Bestallungsurkunde) in der Karte dieser Person hoch: Schritt „Unterlagen“, Block „Ausweise der Vertreter“.",
      )
      : slot === "patient" ? tx(
        "Данные документа и сканы вносятся в шаге «Документы», блок «Документ, удостоверяющий личность» (сохраняются при выходе из формы).",
        "Ausweisdaten und Scans werden im Schritt „Unterlagen“, Block „Ausweisdokument“, erfasst (gespeichert beim Verlassen des Formulars).",
      )
      : tx(
        "Данные документа и сканы вносятся в шаге «Документы», блок «Документ, удостоверяющий личность», в карточке этого лица (сохраняются при выходе из формы).",
        "Ausweisdaten und Scans werden im Schritt „Unterlagen“, Block „Ausweisdokument“, in der Karte dieser Person erfasst (gespeichert beim Verlassen des Formulars).",
      );
    return [base, missing, hint].filter(Boolean).join(" ");
  }
  if (code !== "risk_review_required") return null;
  if (error.body?.rejected === true) {
    return tx(
      "Оценка риска отклонила лида: это действие недоступно.",
      "Die Risikobewertung hat den Lead abgelehnt: diese Aktion ist nicht möglich.",
    );
  }
  return tx(
    "Сначала нужно решение по оценке риска (раздел «Оценка риска» в документах).",
    "Zuerst ist eine Entscheidung zur Risikobewertung nötig (Abschnitt „Risikobewertung“ in den Unterlagen).",
  );
}

const REVIEWER_EXCLUDED_ROLES = new Set(["sales", "ceo_assistant", "interpreter", "teamlead_interpreter", "patient"]);

export function riskReviewerRoleEligible(role: string, roleCanViewLeads: boolean): boolean {
  return roleCanViewLeads && !REVIEWER_EXCLUDED_ROLES.has(role);
}
