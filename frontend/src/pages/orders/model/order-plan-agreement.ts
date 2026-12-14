import type { TreatmentPlanStatus } from "./types";

export type PlanAgreementStep = {
  status: TreatmentPlanStatus;
  ru: string;
  de: string;
  primary: boolean;
};

const SENT: PlanAgreementStep = {
  status: "sent",
  ru: "Отметить: отправлен пациенту",
  de: "Als an Patienten gesendet markieren",
  primary: true,
};
const AGREED: PlanAgreementStep = {
  status: "agreed",
  ru: "Пациент согласовал",
  de: "Patient hat zugestimmt",
  primary: true,
};
const CORRECTION: PlanAgreementStep = {
  status: "correction_requested",
  ru: "Нужна корректировка",
  de: "Korrektur nötig",
  primary: false,
};
const FINALIZED: PlanAgreementStep = {
  status: "finalized",
  ru: "Зафиксировать план",
  de: "Plan finalisieren",
  primary: true,
};

export function planAgreementSteps(status: string): PlanAgreementStep[] {
  switch (status) {
    case "draft":
    case "correction_requested":
      return [SENT];
    case "sent":
      return [AGREED, CORRECTION];
    case "agreed":
      return [FINALIZED, CORRECTION];
    case "finalized":
      return [CORRECTION];
    default:
      return [SENT];
  }
}

export const PLAN_AGREEMENT_STATUS: Record<
  TreatmentPlanStatus,
  { ru: string; de: string; tone: "neutral" | "info" | "warning" | "success" }
> = {
  draft: { ru: "Черновик", de: "Entwurf", tone: "neutral" },
  sent: { ru: "Отправлен пациенту", de: "An Patienten gesendet", tone: "info" },
  agreed: { ru: "Согласовано", de: "Abgestimmt", tone: "info" },
  correction_requested: { ru: "Запрошена корректировка", de: "Korrektur angefragt", tone: "warning" },
  finalized: { ru: "Финализировано", de: "Finalisiert", tone: "success" },
};

function time(value: string | null | undefined) {
  if (!value) return null;
  const ms = Date.parse(value);
  return Number.isNaN(ms) ? null : ms;
}

export function planChangedSince({
  status,
  statusUpdatedAt,
  pdfCreatedAt,
  appointmentsLastAddedAt,
}: {
  status: TreatmentPlanStatus;
  statusUpdatedAt: string | null | undefined;
  pdfCreatedAt: string | null | undefined;
  appointmentsLastAddedAt: string | null | undefined;
}) {
  const added = time(appointmentsLastAddedAt);
  if (added === null) return { pdfStale: false, statusStale: false };
  const pdf = time(pdfCreatedAt);
  const statusAt = time(statusUpdatedAt);
  return {
    pdfStale: pdf !== null && added > pdf,
    statusStale:
      (status === "sent" || status === "agreed" || status === "finalized") &&
      statusAt !== null &&
      added > statusAt,
  };
}

export function planNotePayload(draft: string, stored: string | null | undefined) {
  const next = draft.trim();
  return next === (stored ?? "").trim() ? undefined : next;
}
