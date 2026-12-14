type SearchablePatient = {
  patient_id: string;
  title?: string | null;
  first_name: string;
  last_name: string;
};

export function normalizePatientSearch(value: string): string {
  return value
    .toLocaleLowerCase("de-DE")
    .replace(/ä/g, "ae")
    .replace(/ö/g, "oe")
    .replace(/ü/g, "ue")
    .replace(/ß/g, "ss")
    .replace(/\s+/g, " ")
    .trim();
}

export function patientSearchText(patient: SearchablePatient): string {
  const parts = (values: Array<string | null | undefined>) =>
    values.map((value) => value?.trim()).filter(Boolean).join(" ");
  const forward = parts([patient.patient_id, patient.title, patient.first_name, patient.last_name]);
  const backward = parts([patient.last_name, patient.first_name, patient.patient_id]);
  const raw = `${forward} ${backward}`.toLocaleLowerCase("de-DE");
  return `${raw} ${normalizePatientSearch(raw)}`;
}

export function matchesPatientSearch(patient: SearchablePatient, query: string): boolean {
  const words = normalizePatientSearch(query).split(" ").filter(Boolean);
  if (words.length === 0) return true;
  const haystack = normalizePatientSearch(patientSearchText(patient));
  return words.every((word) => haystack.includes(word));
}

export function filterPatientsBySearch<T extends SearchablePatient>(patients: readonly T[], query: string): T[] {
  return patients.filter((patient) => matchesPatientSearch(patient, query));
}
