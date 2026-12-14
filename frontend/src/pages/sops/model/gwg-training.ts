import { addMonthsToDateKey } from "@/lib/app-time-zone";

export const GWG_INSTRUCTION_CODES = [
  "identify_partner",
  "identify_acting_person",
  "beneficial_owner",
  "enhanced_due_diligence",
  "suspicious_activity_report",
  "record_keeping",
] as const;

export type GwgInstructionCode = (typeof GWG_INSTRUCTION_CODES)[number];
export type GwgTrainingStatus = "none" | "unsigned" | "signed";
export type GwgReliability = "long_standing" | "new_employee";

export const GWG_DUE_AFTER_MONTHS = 12;

export type GwgTrainingRecord = {
  id: string;
  employee_id: string;
  template_id: string;
  instructed_on: string;
  position: string;
  department: string;
  delivered_by: "internal" | "other";
  delivered_by_other: string | null;
  form_oral: boolean;
  form_material: boolean;
  form_other: boolean;
  form_other_text: string | null;
  instructions: string[];
  reliability: GwgReliability;
  reliability_interview: boolean;
  reliability_certificate: boolean;
  reliability_other: boolean;
  reliability_other_text: string | null;
  management_name: string;
  status: Exclude<GwgTrainingStatus, "none">;
  document_id: string;
  document_file_name: string;
  document_mime_type: string;
  signed_document_id: string | null;
  signed_file_name: string | null;
  signed_mime_type: string | null;
  signed_at: string | null;
  signed_by_name: string | null;
  created_by_name: string | null;
  created_at: string;
};

export type GwgTrainingSummary = {
  status: GwgTrainingStatus;
  last_instructed_on: string | null;
  next_due_on: string | null;
  due: boolean;
  records: GwgTrainingRecord[];
};

export type GwgTrainingEmployee = GwgTrainingSummary & {
  employee_id: string;
  first_name: string;
  last_name: string;
  display_name: string;
  employment_start: string | null;
  user_role: string | null;
  default_position: string;
  default_department: string;
};

export type GwgTrainingOverview = {
  today: string;
  due_after_months: number;
  management_name: string;
  instructions: string[];
  employees: GwgTrainingEmployee[];
};

export type GwgOwnTrainings = GwgTrainingSummary & { employee_id: string | null };

export type GwgTrainingForm = {
  employeeId: string;
  instructedOn: string;
  position: string;
  department: string;
  deliveredBy: "internal" | "other";
  deliveredByOther: string;
  formOral: boolean;
  formMaterial: boolean;
  formOther: boolean;
  formOtherText: string;
  instructions: GwgInstructionCode[];
  reliability: GwgReliability;
  reliabilityInterview: boolean;
  reliabilityCertificate: boolean;
  reliabilityOther: boolean;
  reliabilityOtherText: string;
};

export type GwgTrainingFormError =
  | "date"
  | "delivered_by_other"
  | "form"
  | "form_other"
  | "instructions"
  | "reliability"
  | "reliability_other";

export function isLongStanding(employmentStart: string | null, today: string): boolean {
  if (!employmentStart) return false;
  return addMonthsToDateKey(employmentStart, GWG_DUE_AFTER_MONTHS) <= today;
}

export function defaultTrainingForm(employee: GwgTrainingEmployee, today: string): GwgTrainingForm {
  const last = employee.records[0];
  const longStanding = isLongStanding(employee.employment_start, today);
  return {
    employeeId: employee.employee_id,
    instructedOn: today,
    position: last?.position || employee.default_position,
    department: last?.department || employee.default_department,
    deliveredBy: "internal",
    deliveredByOther: "",
    formOral: true,
    formMaterial: true,
    formOther: false,
    formOtherText: "",
    instructions: [...GWG_INSTRUCTION_CODES],
    reliability: longStanding ? "long_standing" : "new_employee",
    reliabilityInterview: !longStanding,
    reliabilityCertificate: false,
    reliabilityOther: false,
    reliabilityOtherText: "",
  };
}

export function trainingFormErrors(form: GwgTrainingForm, today: string): GwgTrainingFormError[] {
  const errors: GwgTrainingFormError[] = [];
  if (!/^\d{4}-\d{2}-\d{2}$/.test(form.instructedOn) || form.instructedOn > today) errors.push("date");
  if (form.deliveredBy === "other" && !form.deliveredByOther.trim()) errors.push("delivered_by_other");
  if (!form.formOral && !form.formMaterial && !form.formOther) errors.push("form");
  if (form.formOther && !form.formOtherText.trim()) errors.push("form_other");
  if (form.instructions.length === 0) errors.push("instructions");
  if (form.reliability === "new_employee") {
    if (!form.reliabilityInterview && !form.reliabilityCertificate && !form.reliabilityOther) {
      errors.push("reliability");
    }
    if (form.reliabilityOther && !form.reliabilityOtherText.trim()) errors.push("reliability_other");
  }
  return errors;
}

export function trainingPayload(form: GwgTrainingForm): Record<string, unknown> {
  const newEmployee = form.reliability === "new_employee";
  return {
    employee_id: form.employeeId,
    instructed_on: form.instructedOn,
    position: form.position.trim(),
    department: form.department.trim(),
    delivered_by: form.deliveredBy,
    delivered_by_other: form.deliveredBy === "other" ? form.deliveredByOther.trim() : null,
    form_oral: form.formOral,
    form_material: form.formMaterial,
    form_other: form.formOther,
    form_other_text: form.formOther ? form.formOtherText.trim() : null,
    instructions: GWG_INSTRUCTION_CODES.filter((code) => form.instructions.includes(code)),
    reliability: form.reliability,
    reliability_interview: newEmployee && form.reliabilityInterview,
    reliability_certificate: newEmployee && form.reliabilityCertificate,
    reliability_other: newEmployee && form.reliabilityOther,
    reliability_other_text: newEmployee && form.reliabilityOther ? form.reliabilityOtherText.trim() : null,
  };
}

export function gwgStatusTone(status: GwgTrainingStatus): string {
  if (status === "signed") return "bg-emerald-100 text-emerald-700 hover:bg-emerald-100";
  if (status === "unsigned") return "bg-amber-100 text-amber-700 hover:bg-amber-100";
  return "bg-slate-100 text-slate-700 hover:bg-slate-100";
}

export function sortForAttention(employees: GwgTrainingEmployee[]): GwgTrainingEmployee[] {
  return [...employees].sort(
    (left, right) =>
      Number(right.due) - Number(left.due) ||
      left.last_name.localeCompare(right.last_name, "de") ||
      left.first_name.localeCompare(right.first_name, "de"),
  );
}
