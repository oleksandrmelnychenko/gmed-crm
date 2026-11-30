/**
 * The points-based risk assessment of a lead (trigger flow, owner spec
 * "Trigger-Ablauf im Detail" of 2026-10-07): the server scores triggers T1–T16
 * into points and a level, names the follow-up blocks A–L and keeps the
 * history; staff decide (release / request more / reject, a reason each, two
 * different reviewers at level 3). The engine never decides by itself.
 * Server: `crates/server/src/routes/lead_risk.rs`, `crates/server/src/risk/*`.
 *
 * Staff only: nothing of this reaches the lead's cabinet or the payer link.
 */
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

/** Triggers that put the lead on level 3 at once (K.o.), whatever the points. */
export const RISK_KNOCKOUT_TRIGGERS: readonly string[] = ["T14", "T15", "T16"];

/** Triggers whose points depend on the country list (list 1 / list 2). */
export const RISK_LIST_TRIGGERS: readonly string[] = ["T1", "T2", "T6"];

/** The follow-up blocks staff may request (A–L). */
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

/** The minimum length of a decision's reason (server: `length(trim(reason)) >= 10`). */
export const RISK_REASON_MIN_CHARS = 10;

export type RiskLevel = 1 | 2 | 3;

export type RiskTrigger = {
  key: string;
  /** `patient` or `payer`: whose score the points add to. */
  subject: string;
  /**
   * `list_1` / `list_2` for the country triggers; `recipient` for T16 of the payer's side when only
   * the third-party invoice recipient has a confirmed hit (QA 2026-10-12, round 3); else null.
   */
  variant: "list_1" | "list_2" | "recipient" | null;
  /**
   * Of a `representative` trigger: the trusted-contact id of the representative it fired on and
   * that person's name (QA 2026-10-24, B-6); null for the other subjects and for a trigger a server
   * stored before the id existed.
   */
  representative_id: string | null;
  representative_name: string | null;
  points: number;
  /** Still true in the latest live evaluation| "list_2" | "recipient" | null;
  points: number;
  /** Still true in the latest live evaluation; a fired trigger stays (sticky) either way. */
  active: boolean;
  first_fired_at: string | null;
  /** When it stopped firing (the data changed, e.g. a PEP "yes" corrected to "no"); null while active or unknown. */
  inactive_since: string | null;
  /** The follow-up blocks this trigger asks for. */
  blocks: string[];
  /** K.o. (T14–T16): level 3 whatever the points. */
  knockout: boolean;
};

/** One scoring: points per subject, the higher one counts, level 1–3. */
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
  /** Who answers it: the lead's cabinet or the payer's own link. */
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
  /** `decision`, `proposal`, `confirmation` or `withdrawal`; null on a server that does not say. */
  kind: string | null;
  /** Of a proposal: `pending`, `confirmed` or `withdrawn`. */
  proposal_state: string | null;
};

export type RiskHistoryEvent = {
  id: string;
  at: string | null;
  /** `started`, `raised`, `follow_up_answered`, `trigger_withdrawn`, `status`. */
  kind: string;
  level: number | null;
  points: number | null;
  /** `cabinet`, `staff`, `payer_link`, `screening`, `hit_decision`, `gate`, `read`, `config`. */
  cause: string | null;
  actor_name: string | null;
  /** A staff member acted (a send for the client goes through the cabinet's route). */
  actor_staff?: boolean;
  /** The status after a `status` event, when the server sends it. */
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

/** `GET /leads/{id}/risk-assessment`. */
/** A minor's parent who neither pays nor receives the invoices, with a listed country: no trigger, CEO or Sales confirms being aware (owner 2026-11-10). */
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
  /** Null while the assessment has not started (no cabinet submit, no gated action yet). */
  started_at: string | null;
  status: RiskStatus | null;
  blocks: RiskBlockState[];
  requested_blocks: string[];
  follow_up_answered_at: string | null;
  /** Staff sent the last follow-up for the client («Отправить за клиента»). */
  follow_up_answered_by_staff?: boolean;
  /** When staff last requested cabinet blocks the lead has not sent again; null on an older server. */
  follow_up_requested_at: string | null;
  review_notice: boolean;
  /** The live scoring before the start; never stored. */
  preview: RiskScore | null;
  /** Country-triggered cabinet questions shown before submission; not a started assessment. */
  before_submit: boolean;
  decisions: RiskDecision[];
  history: RiskHistoryEvent[];
  pending_proposal: RiskProposal | null;
  config_version: number | null;
  /** The caller is a reviewer (CEO or a named deputy). */
  can_decide: boolean;
  /**
   * The caller may confirm the pending proposal. Proposals exist only from
   * before 2026-10-25 (four-eyes at level 3 was removed then); any reviewer
   * may confirm one, its author too.
   */
  can_confirm: boolean;
  /** The caller may withdraw the pending (old) proposal — any reviewer; null when the server does not say. */
  can_withdraw: boolean | null;
  /** The caller may start a grandfathered or not-started assessment; null when the server does not say. */
  can_restart: boolean | null;
  /** Always false since 2026-10-25 (owner decision): every decision is effective at once. Kept as the server sends it. */
  four_eyes_required: boolean;
  reviewers_available: number;
  /** The lead has a confirmed (final) sanctions match: no release is offered. */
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

/** A scoring (the stored one or the preview); null when the value is not one. */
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

/**
 * The server's answer with every key present; null for anything that is not
 * one (an older server without the route, a proxy page, a test mock).
 */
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
  // Neither a status nor a preview: not an assessment.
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

/**
 * Whether the assessment runs (stored scoring that staff decide on). Not yet
 * started, or grandfathered (a lead already qualified before the trigger
 * flow): only the live preview is shown.
 */
export function riskAssessmentStarted(assessment: LeadRiskAssessment): boolean {
  return assessment.status !== "grandfathered" && Boolean(assessment.started_at);
}

/** Whether the panel shows the live preview instead of the stored scoring. */
export function riskShowsPreview(assessment: LeadRiskAssessment): boolean {
  return !riskAssessmentStarted(assessment) && assessment.preview !== null;
}

/** The scoring to show: the stored one once started, else the live preview. */
export function riskDisplayedScore(assessment: LeadRiskAssessment): RiskScore {
  return riskShowsPreview(assessment) && assessment.preview ? assessment.preview : assessment;
}

/** Whether a reviewer may start it (a grandfathered or not-started assessment). */
export function riskCanRestart(assessment: LeadRiskAssessment): boolean {
  if (riskAssessmentStarted(assessment)) return false;
  // The server says it (a reviewer gets `can_decide` only once the assessment runs).
  return assessment.can_restart ?? assessment.can_decide;
}

/**
 * Whether the caller may withdraw the pending proposal (one recorded before
 * the four-eyes rule was removed on 2026-10-25): the server's answer, else any
 * reviewer.
 */
export function riskCanWithdraw(assessment: LeadRiskAssessment): boolean {
  if (!assessment.pending_proposal) return false;
  return assessment.can_withdraw ?? assessment.can_decide;
}

/** The decisions a reviewer may take now (none while a proposal waits). */
export function riskAvailableDecisions(assessment: LeadRiskAssessment): RiskDecisionKind[] {
  if (!assessment.can_decide || assessment.pending_proposal || !riskAssessmentStarted(assessment)) return [];
  return RISK_DECISIONS.filter((decision) => {
    // Level 1 needs no release, unless staff rejected it before (a release may follow a reject).
    if (decision === "release") {
      // A confirmed sanctions match blocks for good: a release would decide nothing (QA 2026-10-11 N-09).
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

/** Visual tone of a level: 1 green, 2 amber, 3 red. */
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
      // Retired 2026-10-12 (owner): kept for the history of older assessments.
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
        // Owner 2026-11-02: a minor represented by the parents alone does not fire T13.
        "Представлен не родителями или под опекой",
        "Vertreten durch andere als die Eltern oder unter Betreuung",
      );
    case "T14":
      return tx("PEP: ответ «да»", "PEP: Antwort „ja“");
    case "T15":
      return tx("Связи с санкционными лицами: ответ «да»", "Verbindung zu sanktionierten Personen: „ja“");
    case "T16":
      // Only a confirmed match (owner 2026-10-07); an open one holds through the sanctions gate only.
      return tx("Подтверждённое совпадение с санкционным списком", "Bestätigter Sanktionstreffer");
    default:
      return key;
  }
}

/** The answer triggers: a "yes" of the patient or the payer (PEP, links to sanctioned persons). */
const ANSWER_TRIGGERS: readonly string[] = ["T14", "T15"];

/**
 * The state of a trigger in the panel. A sticky trigger whose condition no
 * longer holds says since when; for an answer trigger (T14/T15) that the
 * answer was changed to "no" (owner 2026-10-11: T14 stays, QA A-51).
 */
export function riskTriggerStateLabel(
  trigger: Pick<RiskTrigger, "key" | "active" | "inactive_since"> & Partial<Pick<RiskTrigger, "subject">>,
  tx: Tx,
  formatDate: (value: string) => string,
): string {
  if (trigger.active) return tx("действует", "aktiv");
  const date = trigger.inactive_since ? formatDate(trigger.inactive_since) : "";
  // A representative’s answer also stops counting when the parent loses its billing role or is
  // removed, not only after a “No” (QA 2026-11-03, R-F4).
  if (ANSWER_TRIGGERS.includes(trigger.key) && trigger.subject !== "representative") {
    const changed = tx("ответ изменён на «Нет»", "Antwort auf „Nein“ geändert");
    const kept = tx("триггер сохраняется", "Auslöser bleibt bestehen");
    return date ? `${changed} ${date} · ${kept}` : `${changed} · ${kept}`;
  }
  const fixed = tx("зафиксирован (данные изменились)", "festgehalten (Daten geändert)");
  const label = date ? `${fixed} ${date}` : fixed;
  return ANSWER_TRIGGERS.includes(trigger.key) ? `${label} · ${tx("триггер сохраняется", "Auslöser bleibt bestehen")}` : label;
}

/**
 * Whom a trigger concerns. A confirmed hit of the third-party invoice recipient alone adds to the
 * payer's side but names the recipient (QA 2026-10-12, round 3: the T16 row said «плательщик»).
 */
export function riskSubjectLabel(
  subject: string,
  tx: Tx,
  variant: RiskTrigger["variant"] = null,
  /**
   * The persons who act for the lead, as the assessment lists them (those with
   * country questions): the representative a trigger names by id is looked up
   * here; without an id a trigger of the one representative on file is named
   * after that person (QA 2026-10-24, B-6), with several the row says
   * "представитель" only.
   */
  representatives: readonly Pick<RepresentativeCountryQuestions, "id" | "name">[] = [],
  /**
   * The representative the trigger names (`representative_id` /
   * `representative_name` of the trigger; a server stored the id only since
   * 2026-10-24). The name is the server's fallback for a representative the
   * assessment does not list (e.g. a PEP "yes" without a listed country).
   */
  person: Pick<RiskTrigger, "representative_id" | "representative_name"> | null = null,
): string {
  if (subject === "payer" && variant === "recipient") return tx("получатель счёта", "Rechnungsempfänger");
  if (subject === "patient") return tx("пациент", "Patient");
  if (subject === "payer") return tx("плательщик", "Zahler/in");
  if (subject === "representative") {
    const label = tx("представитель", "Vertreter");
    // With an id the row names that person or nobody: the one listed
    // representative may be another person (a PEP "yes" of a parent without a
    // listed country, say).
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
      // GMED asks them by its own rule, not "by law" (owner 2026-10-22).
      return tx("Вопросы о PEP и санкциях", "Fragen zu PEP und Sanktionen");
    case "R":
      return tx("Дополнительные сведения представителей", "Ergänzende Angaben der Vertreter");
    default:
      return key;
  }
}

/** What a follow-up block still misses, in words; an unknown key stays as the server names it. */
const RISK_MISSING_LABELS: Record<string, [ru: string, de: string]> = {
  // A requested cabinet block lists this until the lead sends the follow-up again.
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
  // Block I (T12): no identity document on file, an unreadable or an expired one. The lead
  // uploads a current copy; for a lead without any document "second" was wrong (QA 2026-10-12).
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
      // Only proposals recorded before 2026-10-25 (four-eyes removed) can still wait.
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
      // T16 after a false-positive decision (or set by an open hit before 2026-10-11); T12 once a valid
      // identity document is on file, T13 once nobody but the parents acts for the lead (owner 2026-10-10, 2026-11-02).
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
      // Staff's «Отправить за клиента» goes through the cabinet's route.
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

/** "5 (большее из: пациент 4 · плательщик 1)": the points that count and both subjects. */
export function riskPointsLine(score: RiskScore, tx: Tx): string {
  const patientSide = score.triggers.some((trigger) => trigger.subject === "representative")
    ? tx("пациент и представители", "Patient und Vertreter") : tx("пациент", "Patient");
  // The level follows the higher side, not the sum (`crate::risk`: max of
  // both): "4 (пациент 4 · плательщик 3)" read like a wrong sum (QA 2026-10-22).
  return `${score.points} (${tx("большее из", "höherer Wert von")}: ${patientSide} ${score.patient_points} · ${tx("плательщик", "Zahler/in")} ${score.payer_points})`;
}

/** The open blocks in letter order. */
export function riskOpenBlocks(assessment: LeadRiskAssessment): RiskBlockState[] {
  return assessment.blocks.filter((block) => block.open);
}

/**
 * The blocks pre-selected in the "request more" chooser: the blocks of the
 * triggers not yet requested and not answered yet, else none. An answered
 * block stays selectable, but asking it again re-opens it for the lead (QA
 * 2026-10-10: the dialog pre-ticked the answered A and B).
 */
export function riskSuggestedBlocks(assessment: LeadRiskAssessment): string[] {
  const requested = new Set(assessment.requested_blocks);
  const answered = new Set(assessment.blocks.filter((block) => block.answered).map((block) => block.key));
  const suggested = new Set<string>();
  for (const trigger of riskDisplayedScore(assessment).triggers) {
    for (const block of trigger.blocks) if (!requested.has(block) && !answered.has(block)) suggested.add(block);
  }
  return RISK_BLOCK_KEYS.filter((key) => suggested.has(key));
}

/** A decision error of the server in the user's language; null for other errors. */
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
      // A tab that still offered "release" after the CEO confirmed a match.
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
  // The patient's own GwG sheet (owner 2026-10-22): the patient's document.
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
  // Every legal representative answers PEP and sanctions for themselves (owner 2026-11-03).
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

/**
 * What the server listed as missing for a contract (`representative_details_incomplete`,
 * keys `<slot>_<field>`), grouped by person: "Не хватает: первый родитель — дата рождения, …".
 * Null when nothing usable was sent (staff report 2026-10-19: the message named no field).
 */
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

/**
 * Whether the missing keys name the identity document (data or scan) or the
 * proof of authority: staff enter those in the documents step, in the
 * person's card under the identity document — not under «Данные клиента»
 * (DEV 2026-10-22: the message sent staff to a step without these fields).
 */
export function representativeDocumentFieldsMissing(missing: unknown): boolean {
  if (!Array.isArray(missing)) return false;
  return missing.some((key) => typeof key === "string" && /_(id_[a-z_]+|authority_upload)$/.test(key));
}

/**
 * What in the person's card a refusal points at (DEV 2026-10-27, owner:
 * «навігації передивись»): the identity document (scan or data) first, the
 * proof of authority when only that is missing; `null` for other refusals.
 */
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

/**
 * The place (`rep1`, `rep2`, `agent`, `guardian`) of the first person whose
 * document data a refusal (`representative_details_incomplete`) names, so the
 * wizard can open that person's document form; `null` otherwise.
 */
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

/**
 * What a just generated GwG sheet still lacks before its signature can be
 * confirmed (`signature_details` of `POST /documents/generate`; DEV audit
 * 2026-10-23: sheets were generated and only the confirmation was refused).
 * Null when nothing is missing.
 */
export function gwgSheetSignatureNotice(details: unknown, tx: Tx): string | null {
  if (!details || typeof details !== "object") return null;
  const missing = (details as { missing?: unknown }).missing;
  if (!Array.isArray(missing) || missing.length === 0) return null;
  const base = tx(
    "Лист создан, но подпись на нём пока нельзя будет подтвердить.",
    "Der Bogen wurde erstellt, die Unterschrift kann aber noch nicht bestätigt werden.",
  );
  // A paying organisation's sheet: the same words as the refusal of its
  // signature (`payer_details_incomplete`), not the representatives' labels.
  if ((details as { scope?: unknown }).scope === "payer") {
    const labels = gwgPayerSheetMissingLabels(missing, tx);
    return [
      base,
      `${tx("Не хватает данных организации-плательщика", "Es fehlen Angaben der zahlenden Organisation")}: ${labels.join(", ")}.`,
      gwgPayerSheetHint(tx),
    ].join(" ");
  }
  // A person who pays: the document data staff enter from the copy (qa-fix-117).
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

/**
 * Where staff complete a person's missing data (walk-through 2026-10-24: the
 * refusal sent staff to «Данные клиента» without naming the parent's card): a
 * parent in the block «Родитель или законный представитель» of the client
 * step, an adult's representative or Betreuer in «Лица и учреждения»
 * of the documents step — the card's form «Адрес и данные для анкеты GwG».
 */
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
  // The representatives' PEP and sanctions answers live in the client's
  // questionnaire, not in the parent's card (release QA C S3-1).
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

/** 409 `risk_review_required` of the gated staff actions (qualify, convert, signatures …). */
export function riskGateErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  const code = error.body?.code ?? error.body?.error ?? error.code;
  if (code === "representative_details_incomplete") {
    // A per-person document (the GwG sheet of one parent) names only that person's data.
    const onlyDocument = Array.isArray(error.body?.missing)
      && (error.body.missing as unknown[]).length > 0
      && (error.body.missing as unknown[]).every((key) => representativeDocumentFieldsMissing([key]));
    const base = error.body?.scope === "person" && onlyDocument ? tx(
      "Подтвердить идентификацию нельзя: не хватает документов этого лица.",
      "Die Identifizierung kann nicht bestätigt werden: Unterlagen dieser Person fehlen.",
    ) : onlyDocument && error.body?.scope !== "person" ? tx(
      // Only document data or scans: the hint below names the one place; the
      // parent's card and the cabinet cannot take them (QA 2026-11-10, B F-3).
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
    // Where to act, by what is missing and whose it is (the button next to the text jumps there).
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

/**
 * Who may be named a reviewer (deputy) besides the CEO: a staff role with
 * `leads.view`, except sales, the CEO assistant and the interpreters
 * (contract 4.2). The server checks it again.
 */
const REVIEWER_EXCLUDED_ROLES = new Set(["sales", "ceo_assistant", "interpreter", "teamlead_interpreter", "patient"]);

export function riskReviewerRoleEligible(role: string, roleCanViewLeads: boolean): boolean {
  return roleCanViewLeads && !REVIEWER_EXCLUDED_ROLES.has(role);
}
