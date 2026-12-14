import type { Lang } from "@/lib/i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { actorRole, hasCapability, type Actor } from "@/lib/permissions";
import { appointmentEndPoint } from "@/pages/appointments/model/appointment-span";

import type { FeedbackFormState, PatientOption } from "./types";

export const FEEDBACK_COUNT_WORDS: PluralWords = {
  ru: ["отзыв", "отзыва", "отзывов"],
  de: ["Rückmeldung", "Rückmeldungen"],
};

export const RATING_COUNT_WORDS: PluralWords = {
  ru: ["оценка", "оценки", "оценок"],
  de: ["Bewertung", "Bewertungen"],
};

export function formatFeedbackCount(lang: Lang, count: number): string {
  return formatCount(lang, count, FEEDBACK_COUNT_WORDS);
}

export function formatRatingCount(lang: Lang, count: number): string {
  return formatCount(lang, count, RATING_COUNT_WORDS);
}

export const NO_BREAK_SPACE = String.fromCharCode(0xa0);

const FEEDBACK_DECIMAL: Record<Lang, Intl.NumberFormat> = {
  de: new Intl.NumberFormat("de-DE", { minimumFractionDigits: 1, maximumFractionDigits: 1 }),
  ru: new Intl.NumberFormat("ru-RU", { minimumFractionDigits: 1, maximumFractionDigits: 1 }),
};

export function formatFeedbackDecimal(value: number | null | undefined, lang: Lang, emptyLabel: string): string {
  if (typeof value !== "number" || !Number.isFinite(value)) return emptyLabel;
  return FEEDBACK_DECIMAL[lang].format(value);
}

export function formatFeedbackPercent(value: number | null | undefined, lang: Lang, emptyLabel: string): string {
  if (typeof value !== "number" || !Number.isFinite(value)) return emptyLabel;
  return [FEEDBACK_DECIMAL[lang].format(value), "%"].join(NO_BREAK_SPACE);
}

export const scoreOptions = ["1", "2", "3", "4", "5"];
export const npsOptions = Array.from({ length: 11 }, (_, index) => String(index));

/**
 * Nothing is rated until the person chooses: an untouched scale is stored as
 * empty, not as the best score (global QA 2026-11-10).
 */
export function blankFeedbackForm(): FeedbackFormState {
  return {
    appointmentId: "",
    overallScore: "",
    patientManagerScore: "",
    interpreterScore: "",
    conciergeScore: "",
    treatmentScore: "",
    doctorScore: "",
    organizationScore: "",
    serviceScore: "",
    infrastructureScore: "",
    priceValueScore: "",
    treatmentSuccess: "",
    complicationReported: false,
    npsScore: "",
    comments: "",
    improvementNotes: "",
    internalNote: "",
  };
}

export function feedbackScoreValue(value: string): number | null {
  if (value.trim() === "") return null;
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : null;
}

export function missingRequiredFeedbackScore(
  form: Pick<FeedbackFormState, "overallScore" | "npsScore">,
): "overall" | "nps" | null {
  if (feedbackScoreValue(form.overallScore) === null) return "overall";
  if (feedbackScoreValue(form.npsScore) === null) return "nps";
  return null;
}

export function feedbackScoresPayload(form: FeedbackFormState, options: { withInterpreter: boolean }) {
  return {
    overall_score: feedbackScoreValue(form.overallScore),
    patient_manager_score: feedbackScoreValue(form.patientManagerScore),
    interpreter_score: options.withInterpreter ? feedbackScoreValue(form.interpreterScore) : null,
    concierge_score: feedbackScoreValue(form.conciergeScore),
    treatment_score: feedbackScoreValue(form.treatmentScore),
    doctor_score: feedbackScoreValue(form.doctorScore),
    organization_score: feedbackScoreValue(form.organizationScore),
    service_score: feedbackScoreValue(form.serviceScore),
    infrastructure_score: feedbackScoreValue(form.infrastructureScore),
    price_value_score: feedbackScoreValue(form.priceValueScore),
    treatment_success: form.treatmentSuccess || null,
    nps_score: feedbackScoreValue(form.npsScore),
  };
}

export function portalSurveyAsksInterpreter(visit: { has_interpreter?: boolean } | null | undefined): boolean {
  return Boolean(visit) && visit?.has_interpreter !== false;
}

type RateableVisit = {
  status: string;
  date: string;
  end_date?: string | null;
  time_start?: string | null;
  time_end?: string | null;
};

export function isRateableVisit(visit: RateableVisit, now: string): boolean {
  if (visit.status === "cancelled") return false;
  if (visit.status === "completed") return true;
  if (!visit.date) return false;
  const { day, time } = appointmentEndPoint(visit);
  if (time) return `${day}T${time}` <= now.slice(0, 16);
  return day < now.slice(0, 10);
}

export function roleCanCaptureFeedback(actor?: Actor) {
  return hasCapability(actor, "feedback.capture");
}

export function canViewStaffFeedback(actor?: Actor) {
  return hasCapability(actor, "feedback.view");
}

export function canReviewStaffFeedback(actor?: Actor) {
  return canViewStaffFeedback(actor) && actorRole(actor) !== "ceo_assistant";
}

export function feedbackReviewNeedsEdit(
  item: { status: string } | null | undefined,
  reviewStatus: string,
) {
  return !item || item.status === reviewStatus;
}

export function patientLabel(item: PatientOption) {
  return `${item.patient_id} - ${[item.first_name, item.last_name].filter(Boolean).join(" ")}`.trim();
}
