import { localizeBlockedAppointmentTitle } from "@/lib/blocked-appointment";
import type { AppointmentAdditionalDoctor } from "@/pages/appointments/model/types";

import type { OrderSectionKey } from "../sections";

export type OrderPipelineStageKey =
  | "medical"
  | "care_team"
  | "appointments"
  | "execution"
  | "closure";

export type OrderPipelineStageState = "not_required" | "pending" | "active" | "done";

export type OrderPipelineStage = {
  key: OrderPipelineStageKey;
  state: OrderPipelineStageState;
  missing: string[];
};

export type OrderPipelineEstimateService = {
  id: string;
  description: string;
  quantity: number;
  status: string;
  provider_id: string;
  provider_name: string;
  doctor_id: string | null;
  doctor_name: string | null;
  doctor_specialty?: string | null;
  source_medical_appointment_id?: string | null;
};

export type OrderPipelineMedical =
  | { visible: false; required: boolean }
  | {
      visible: true;
      required: boolean;
      patient_id: string | null;
      case_id: string | null;
      case_code: string | null;
      case_status: string | null;
      anamnesis_recorded: boolean;
      treatment_plan_status: string;
      conditions: number;
      allergies: number;
      medications: number;
      operations: number;
      work_types: Array<{
        id: string;
        status: string;
        name_de: string;
        name_ru: string;
        duration_hours?: number | null;
        specialization_code?: string | null;
        specialization_de: string;
        specialization_ru: string;
      }>;
      estimate_services?: OrderPipelineEstimateService[];
    };

export type OrderPipelineCareTeamMember = {
  provider_id: string;
  provider_name: string;
  provider_type: string;
  doctor_id: string | null;
  doctor_name: string | null;
  doctor_title: string | null;
  doctor_specialty: string | null;
  services: number;
  appointments: number;
};

export type OrderPipelineAppointment = {
  id: string;
  title: string;
  appointment_type: string;
  date: string;
  /**
   * The day the visit ends when that is later than `date` (an overnight
   * operation, a hospital stay); null or absent for a visit of one day. The
   * end time may then lie before the start time.
   */
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  status: string;
  location: string | null;
  provider_name: string | null;
  primary_doctor_name?: string | null;
  doctor_name: string | null;
  additional_doctors?: AppointmentAdditionalDoctor[];
  /** Ids to plan the next visit with the same doctor; older servers leave them out. */
  provider_id?: string | null;
  doctor_id?: string | null;
  /** Booked interpreter; older servers leave it out. */
  interpreter_id?: string | null;
  interpreter_name: string | null;
  interpreter_response: string | null;
  /** The interpreter's question or reason for declining; older servers leave it out. */
  interpreter_response_comment?: string | null;
  /** Null while the plan is not shown to the patient yet; absent from older servers. */
  portal_released_at?: string | null;
  /** Medical visit whose doctor/provider has no line in the order's accepted quote. */
  outside_signed_quote?: boolean;
  /**
   * Medical visit shown to a role without the clinical view (Billing): only
   * date, time and status; title is the fixed blocked-slot placeholder.
   */
  is_blocked?: boolean;
  /** The visit's own «interpreter needed» mark; null leaves it to the order's planning. */
  interpreter_needed?: boolean | null;
  /** The interpreter's latest report (plan stage 7): hours and its review state. */
  report_hours?: number | null;
  report_status?: "pending" | "approved" | "rejected" | null;
};

/** Shows the blocked-slot placeholder titles of a pipeline in the UI language. */
export function localizePipelineAppointments<T extends { appointments: OrderPipelineAppointment[] }>(pipeline: T): T {
  return {
    ...pipeline,
    appointments: (pipeline.appointments ?? []).map((appointment) => localizeBlockedAppointmentTitle(appointment)),
  };
}

export const ORDER_APPOINTMENT_STATUS: Record<string, { de: string; ru: string; tone: "neutral" | "info" | "warning" | "success" }> = {
  planned: { de: "Geplant", ru: "Запланирован", tone: "warning" },
  confirmed: { de: "Bestätigt", ru: "Подтверждён", tone: "info" },
  in_progress: { de: "Läuft", ru: "Идёт", tone: "info" },
  completed: { de: "Abgeschlossen", ru: "Завершён", tone: "success" },
  cancelled: { de: "Abgesagt", ru: "Отменён", tone: "neutral" },
};

export type OrderPipeline = {
  order_id: string;
  phase: string;
  status: string;
  stages: OrderPipelineStage[];
  medical: OrderPipelineMedical;
  care_team: OrderPipelineCareTeamMember[];
  appointments: OrderPipelineAppointment[];
  /** `total` counts the live lines only; cancelled lines are reported apart. */
  services: {
    total: number;
    planned: number;
    delivered: number;
    approved: number;
    invoiced: number;
    cancelled?: number;
  };
  invoices: { total: number; open: number };
};

type Localized = { de: string; ru: string };

const STAGE_LABELS: Record<OrderPipelineStageKey, Localized> = {
  medical: { de: "Medizinische Akte", ru: "Медицинская часть" },
  care_team: { de: "Anbieter und Ärzte", ru: "Провайдеры и врачи" },
  appointments: { de: "Termine", ru: "Приёмы" },
  execution: { de: "Durchführung", ru: "Выполнение" },
  closure: { de: "Abschluss", ru: "Закрытие" },
};

const STATE_LABELS: Record<OrderPipelineStageState, Localized> = {
  not_required: { de: "Nicht erforderlich", ru: "Не требуется" },
  pending: { de: "Offen", ru: "Не начато" },
  active: { de: "In Arbeit", ru: "В работе" },
  done: { de: "Erledigt", ru: "Готово" },
};

const MISSING_LABELS: Record<string, Localized> = {
  case_not_linked: { de: "Medizinischer Fall ist nicht verknüpft", ru: "Медицинский кейс не привязан к заказу" },
  anamnesis_missing: { de: "Anamnese ist nicht erfasst", ru: "Анамнез не заполнен" },
  treatment_plan_not_finalized: { de: "Untersuchungsplan ist nicht finalisiert", ru: "Программа обследований не финализирована" },
  provider_missing: { de: "Kein Anbieter ausgewählt", ru: "Провайдер не выбран" },
  doctor_missing: { de: "Kein Arzt ausgewählt", ru: "Врач не выбран" },
  appointment_missing: { de: "Noch kein Termin angelegt", ru: "Приёмы ещё не созданы" },
  appointment_unconfirmed: { de: "Die Klinik hat Termine noch nicht bestätigt", ru: "Клиника ещё не подтвердила приёмы" },
  nothing_to_execute: { de: "Keine Termine oder Leistungen vorhanden", ru: "Нет приёмов и услуг для выполнения" },
  appointment_not_completed: { de: "Nicht alle Termine sind abgeschlossen", ru: "Не все приёмы завершены" },
  service_not_delivered: { de: "Nicht alle Leistungen sind erbracht", ru: "Не все услуги оказаны" },
  service_not_invoiced: { de: "Nicht alle Leistungen sind abgerechnet", ru: "Не все услуги выставлены в счёт" },
  invoice_unpaid: { de: "Es gibt offene Rechnungen", ru: "Есть неоплаченные счета" },
  order_not_completed: { de: "Auftrag ist noch nicht abgeschlossen", ru: "Заказ ещё не завершён" },
};

const pick = (value: Localized, lang: string) => (lang === "de" ? value.de : value.ru);

export const pipelineStageLabel = (key: OrderPipelineStageKey, lang: string) =>
  pick(STAGE_LABELS[key], lang);

export const pipelineStateLabel = (state: OrderPipelineStageState, lang: string) =>
  pick(STATE_LABELS[state], lang);

export const pipelineMissingLabel = (reason: string, lang: string) =>
  MISSING_LABELS[reason] ? pick(MISSING_LABELS[reason], lang) : reason;

/** The stage the team should work on now: the first one that is neither done nor skipped. */
export function currentPipelineStage(stages: OrderPipelineStage[]): OrderPipelineStageKey | null {
  return stages.find((stage) => stage.state === "pending" || stage.state === "active")?.key ?? null;
}

/** Order section where the work of a pipeline stage is actually done. */
export function pipelineStageSection(key: OrderPipelineStageKey): OrderSectionKey {
  switch (key) {
    case "medical":
    case "appointments":
      return "planning";
    case "care_team":
      return "commercial";
    case "execution":
      return "execution";
    case "closure":
      return "commercial";
  }
}
