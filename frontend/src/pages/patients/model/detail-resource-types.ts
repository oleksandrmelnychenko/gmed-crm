export type PatientVitalMeasurement = {
  id: string;
  measured_at: string;
  measured_at_precision?: "date" | "datetime";
  bp_systolic?: number | null;
  bp_diastolic?: number | null;
  heart_rate?: number | null;
  temperature_c?: number | null;
  oxygen_saturation?: number | null;
  respiratory_rate?: number | null;
  weight_kg?: number | null;
  height_cm?: number | null;
  bmi?: number | null;
  /** Stored in mmol/l, as the patient's own entry. */
  glucose_mmol?: number | null;
  steps?: number | null;
  sleep_hours?: number | null;
  waist_cm?: number | null;
  notes?: string | null;
  source_country?: string | null;
  source_document_id?: string | null;
  source_document_name?: string | null;
  source_import_id?: string | null;
  source_candidate_id?: string | null;
  source_page?: number | null;
  recorded_by?: string | null;
  recorded_by_name?: string | null;
  created_at: string;
};

export type PatientLabResult = {
  id: string;
  measured_at: string;
  measured_at_precision?: "date" | "datetime";
  panel?: string | null;
  laboratory_name?: string | null;
  analyte_name: string;
  /** What the document calls it, where the office joined that name with another. */
  document_analyte_name?: string;
  result_text: string;
  numeric_result?: number | null;
  comparator?: "<" | "<=" | "=" | ">=" | ">" | null;
  unit?: string | null;
  reference_text?: string | null;
  reference_low?: number | null;
  reference_high?: number | null;
  interpretation_note?: string | null;
  abnormal_flag: "normal" | "low" | "high" | "abnormal" | "unknown";
  source_country?: string | null;
  source_document_id?: string | null;
  source_document_name?: string | null;
  source_import_id?: string | null;
  source_candidate_id?: string | null;
  source_page?: number | null;
  recorded_by?: string | null;
  recorded_by_name?: string | null;
  corrected_at?: string | null;
  corrected_by?: string | null;
  corrected_by_name?: string | null;
  correction_note?: string | null;
  created_at: string;
};

export type PatientCardEntry = {
  id: string;
  entry_date: string;
  category: string;
  source?: string | null;
  content: string;
  author_id: string;
  author_name?: string | null;
  created_at: string;
  updated_at: string;
};

export type PatientMedicalOrder = {
  id: string;
  order_date: string;
  order_type: string;
  title: string;
  instructions: string;
  status: string;
  due_date?: string | null;
  source?: string | null;
  ordered_by: string;
  ordered_by_name?: string | null;
  created_at: string;
  updated_at: string;
};

export type PatientRiskScore = {
  id: string;
  computed_at: string;
  score_type: string;
  score_value: number;
  scale_max?: number | null;
  interpretation?: string | null;
  source?: string | null;
  inputs?: Record<string, unknown> | null;
  recorded_by: string;
  recorded_by_name?: string | null;
  created_at: string;
};
