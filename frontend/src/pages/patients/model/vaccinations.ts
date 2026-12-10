import { doctorNameWithTitle } from "@/lib/doctor-name";
import type {
  PatientVaccination,
  VaccinationDoseType,
  VaccinationInput,
  VaccinationSource,
  VaccinationStatus,
  VaccinationOverviewRow,
} from "@/pages/patients/data/patient-vaccinations";

type Lang = "ru" | "de" | string;
type Label = { ru: string; de: string };

function pick(label: Label, lang: Lang) {
  return lang === "de" ? label.de : label.ru;
}

/** Target diseases in the server's order (`patient_vaccinations::DISEASES`), with common vaccines. */
export const VACCINATION_DISEASES: { value: string; ru: string; de: string; en: string; es: string; vaccines: string[] }[] = [
  { value: "tetanus", ru: "Столбняк", de: "Tetanus", en: "Tetanus", es: "Tétanos", vaccines: ["Boostrix", "Boostrix Polio", "Repevax", "Covaxis", "Td-pur", "Tetanol pur"] },
  { value: "diphtheria", ru: "Дифтерия", de: "Diphtherie", en: "Diphtheria", es: "Difteria", vaccines: ["Boostrix", "Boostrix Polio", "Repevax", "Covaxis", "Td-pur"] },
  { value: "pertussis", ru: "Коклюш", de: "Pertussis", en: "Pertussis (whooping cough)", es: "Tos ferina", vaccines: ["Boostrix", "Boostrix Polio", "Repevax", "Covaxis"] },
  { value: "polio", ru: "Полиомиелит", de: "Poliomyelitis", en: "Polio", es: "Poliomielitis", vaccines: ["IPV Merieux", "Boostrix Polio", "Repevax"] },
  { value: "hib", ru: "Гемофильная инфекция (Hib)", de: "Haemophilus influenzae Typ b (Hib)", en: "Haemophilus influenzae type b (Hib)", es: "Haemophilus influenzae tipo b (Hib)", vaccines: ["Act-HIB", "Infanrix hexa", "Hexyon", "Vaxelis"] },
  { value: "hepatitis_a", ru: "Гепатит A", de: "Hepatitis A", en: "Hepatitis A", es: "Hepatitis A", vaccines: ["Havrix", "Vaqta", "Twinrix"] },
  { value: "hepatitis_b", ru: "Гепатит B", de: "Hepatitis B", en: "Hepatitis B", es: "Hepatitis B", vaccines: ["Engerix-B", "HBVaxPro", "Heplisav B", "Twinrix"] },
  { value: "measles", ru: "Корь", de: "Masern", en: "Measles", es: "Sarampión", vaccines: ["M-M-RvaxPro", "Priorix", "Priorix-Tetra", "ProQuad"] },
  { value: "mumps", ru: "Эпидемический паротит", de: "Mumps", en: "Mumps", es: "Paperas", vaccines: ["M-M-RvaxPro", "Priorix", "Priorix-Tetra", "ProQuad"] },
  { value: "rubella", ru: "Краснуха", de: "Röteln", en: "Rubella", es: "Rubéola", vaccines: ["M-M-RvaxPro", "Priorix", "Priorix-Tetra", "ProQuad"] },
  { value: "varicella", ru: "Ветряная оспа", de: "Varizellen", en: "Chickenpox (varicella)", es: "Varicela", vaccines: ["Varivax", "Varilrix", "Priorix-Tetra", "ProQuad"] },
  { value: "herpes_zoster", ru: "Опоясывающий лишай", de: "Herpes zoster", en: "Shingles (herpes zoster)", es: "Herpes zóster", vaccines: ["Shingrix"] },
  { value: "hpv", ru: "ВПЧ", de: "HPV", en: "HPV", es: "VPH", vaccines: ["Gardasil 9", "Cervarix"] },
  { value: "influenza", ru: "Грипп", de: "Influenza", en: "Influenza", es: "Gripe", vaccines: ["Vaxigrip Tetra", "Influsplit Tetra", "Fluad Tetra", "Efluelda"] },
  { value: "influenza_h5", ru: "Зоонотический грипп A(H5)", de: "Influenza, zoonotisch A(H5)", en: "Zoonotic influenza A(H5)", es: "Gripe zoonótica A(H5)", vaccines: ["Zoonotic Influenza Vaccine Seqirus", "Celldemic", "Incellipan"] },
  { value: "covid19", ru: "COVID-19", de: "COVID-19", en: "COVID-19", es: "COVID-19", vaccines: ["Comirnaty", "Spikevax", "Nuvaxovid"] },
  { value: "pneumococcus", ru: "Пневмококковая инфекция", de: "Pneumokokken", en: "Pneumococcal disease", es: "Neumococo", vaccines: ["Prevenar 20", "Vaxneuvance", "Pneumovax 23"] },
  { value: "meningococcus_acwy", ru: "Менингококк ACWY", de: "Meningokokken ACWY", en: "Meningococcal ACWY", es: "Meningococo ACWY", vaccines: ["Nimenrix", "Menveo", "MenQuadfi"] },
  { value: "meningococcus_b", ru: "Менингококк B", de: "Meningokokken B", en: "Meningococcal B", es: "Meningococo B", vaccines: ["Bexsero", "Trumenba"] },
  { value: "tbe", ru: "Клещевой энцефалит", de: "FSME", en: "Tick-borne encephalitis (TBE)", es: "Encefalitis transmitida por garrapatas", vaccines: ["FSME-Immun", "Encepur"] },
  { value: "rabies", ru: "Бешенство", de: "Tollwut", en: "Rabies", es: "Rabia", vaccines: ["Rabipur", "Verorab"] },
  { value: "typhoid", ru: "Брюшной тиф", de: "Typhus", en: "Typhoid fever", es: "Fiebre tifoidea", vaccines: ["Typhim Vi", "Vivotif"] },
  { value: "yellow_fever", ru: "Жёлтая лихорадка", de: "Gelbfieber", en: "Yellow fever", es: "Fiebre amarilla", vaccines: ["Stamaril"] },
  { value: "cholera", ru: "Холера", de: "Cholera", en: "Cholera", es: "Cólera", vaccines: ["Dukoral"] },
  { value: "chikungunya", ru: "Чикунгунья", de: "Chikungunya", en: "Chikungunya", es: "Chikungunya", vaccines: ["Ixchiq", "Vimkunya"] },
  { value: "japanese_encephalitis", ru: "Японский энцефалит", de: "Japanische Enzephalitis", en: "Japanese encephalitis", es: "Encefalitis japonesa", vaccines: ["Ixiaro"] },
  { value: "rotavirus", ru: "Ротавирус", de: "Rotaviren", en: "Rotavirus", es: "Rotavirus", vaccines: ["Rotarix", "RotaTeq"] },
  { value: "rsv", ru: "РСВ", de: "RSV", en: "RSV", es: "VRS", vaccines: ["Abrysvo", "Arexvy"] },
  { value: "mpox", ru: "Оспа обезьян (Mpox)", de: "Mpox", en: "Mpox", es: "Mpox", vaccines: ["Imvanex"] },
  { value: "dengue", ru: "Лихорадка денге", de: "Dengue", en: "Dengue", es: "Dengue", vaccines: ["Qdenga"] },
  { value: "tuberculosis", ru: "Туберкулёз (БЦЖ)", de: "Tuberkulose (BCG)", en: "Tuberculosis (BCG)", es: "Tuberculosis (BCG)", vaccines: ["BCG"] },
  { value: "other", ru: "Другое", de: "Andere", en: "Other", es: "Otra", vaccines: [] },
];

export const VACCINATION_DOSE_TYPES: { value: VaccinationDoseType; ru: string; de: string }[] = [
  { value: "primary_1", ru: "Базовая иммунизация 1", de: "Grundimmunisierung 1" },
  { value: "primary_2", ru: "Базовая иммунизация 2", de: "Grundimmunisierung 2" },
  { value: "primary_3", ru: "Базовая иммунизация 3", de: "Grundimmunisierung 3" },
  { value: "booster", ru: "Ревакцинация", de: "Auffrischung" },
];

export const VACCINATION_SOURCES: { value: VaccinationSource; ru: string; de: string }[] = [
  { value: "vaccination_card", ru: "Прививочный паспорт", de: "Impfpass" },
  { value: "medical_certificate", ru: "Справка врача", de: "Ärztliche Bescheinigung" },
  { value: "patient_statement", ru: "Со слов пациента", de: "Mündliche Patientenangabe" },
];

export const VACCINATION_STATUSES: { value: VaccinationStatus; ru: string; de: string }[] = [
  { value: "vaccinated", ru: "Привит", de: "Geimpft" },
  { value: "incomplete", ru: "Неполная", de: "Unvollständig" },
  { value: "not_vaccinated", ru: "Не привит", de: "Nicht geimpft" },
  { value: "unknown", ru: "Неизвестно", de: "Unbekannt" },
];

export function vaccinationDiseaseLabel(disease: string, diseaseOther: string | null | undefined, lang: Lang) {
  if (disease === "other" && diseaseOther?.trim()) return diseaseOther.trim();
  const known = VACCINATION_DISEASES.find((item) => item.value === disease);
  return known ? pick(known, lang) : disease;
}

export function vaccinationDoseLabel(dose: string, lang: Lang) {
  const known = VACCINATION_DOSE_TYPES.find((item) => item.value === dose);
  return known ? pick(known, lang) : dose;
}

export function vaccinationSourceLabel(source: string | null | undefined, lang: Lang) {
  if (!source) return null;
  const known = VACCINATION_SOURCES.find((item) => item.value === source);
  return known ? pick(known, lang) : source;
}

export function vaccinationStatusLabel(status: string, lang: Lang) {
  const known = VACCINATION_STATUSES.find((item) => item.value === status);
  return known ? pick(known, lang) : status;
}

/** Who vaccinated, as one line: the directory's doctor and provider, or the free texts. */
export function vaccinationSiteLabel(item: {
  provider_name?: string | null;
  doctor_name?: string | null;
  doctor_title?: string | null;
  administered_by?: string | null;
  administered_doctor?: string | null;
}) {
  const doctor = doctorNameWithTitle(item.doctor_title, item.doctor_name).trim();
  const parts = item.provider_name
    ? [doctor || null, item.provider_name]
    : [item.administered_doctor ?? null, item.administered_by ?? null];
  return parts.filter(Boolean).join(", ") || null;
}

/** Basic-immunisation progress of a disease («2/3»), or «yearly» for seasonal vaccines. */
export function vaccinationDoseProgress(
  row: Pick<VaccinationOverviewRow, "primary_done" | "required_doses" | "seasonal">,
  lang: Lang,
) {
  if (row.seasonal) return VACCINATION_YEARLY[lang as keyof typeof VACCINATION_YEARLY] ?? VACCINATION_YEARLY.ru;
  if (!row.required_doses) return "—";
  return `${row.primary_done}/${row.required_doses}`;
}

const VACCINATION_YEARLY = { ru: "Ежегодно", de: "Jährlich", en: "Yearly", es: "Anual" };

/** A disease name in one of the portal languages. */
export function vaccinationDiseaseName(disease: string, diseaseOther: string | null | undefined, lang: "ru" | "de" | "en" | "es") {
  if (disease === "other" && diseaseOther?.trim()) return diseaseOther.trim();
  const known = VACCINATION_DISEASES.find((item) => item.value === disease);
  return known ? known[lang] : disease;
}

/** A vaccination status in one of the portal languages. */
export function vaccinationStatusName(status: string, lang: "ru" | "de" | "en" | "es") {
  const names: Record<string, Record<"ru" | "de" | "en" | "es", string>> = {
    vaccinated: { ru: "Привит", de: "Geimpft", en: "Vaccinated", es: "Vacunado" },
    incomplete: { ru: "Неполная", de: "Unvollständig", en: "Incomplete", es: "Incompleta" },
    not_vaccinated: { ru: "Не привит", de: "Nicht geimpft", en: "Not vaccinated", es: "No vacunado" },
    unknown: { ru: "Неизвестно", de: "Unbekannt", en: "Unknown", es: "Desconocido" },
  };
  return names[status]?.[lang] ?? status;
}

export function vaccineSuggestions(disease: string): string[] {
  return VACCINATION_DISEASES.find((item) => item.value === disease)?.vaccines ?? [];
}

export function emptyVaccinationInput(): VaccinationInput {
  return {
    disease: "",
    disease_other: null,
    vaccine_name: null,
    vaccinated_on: "",
    dose_type: "",
    lot_number: null,
    from_directory: true,
    provider_id: null,
    provider_name: null,
    doctor_id: null,
    doctor_name: null,
    doctor_title: null,
    doctor_fachbereich: null,
    administered_by: null,
    administered_doctor: null,
    administered_country: null,
    source: null,
    proof_document_id: null,
    next_booster_due: null,
    note: null,
  };
}

export function vaccinationInputOf(item: PatientVaccination): VaccinationInput {
  return {
    disease: item.disease,
    disease_other: item.disease_other,
    vaccine_name: item.vaccine_name,
    vaccinated_on: item.vaccinated_on,
    dose_type: item.dose_type,
    lot_number: item.lot_number,
    // An older entry with only a free-text site stays «not from our directory».
    from_directory: Boolean(item.provider_id) || !(item.administered_by || item.administered_doctor),
    provider_id: item.provider_id ?? null,
    provider_name: item.provider_name ?? null,
    doctor_id: item.doctor_id ?? null,
    doctor_name: item.doctor_name ?? null,
    doctor_title: item.doctor_title ?? null,
    doctor_fachbereich: null,
    administered_by: item.administered_by,
    administered_doctor: item.administered_doctor ?? null,
    administered_country: item.administered_country,
    source: item.source,
    proof_document_id: item.proof_document_id,
    next_booster_due: item.next_booster_due,
    note: item.note,
  };
}

/** Trims every text and turns blanks into null; `other` keeps its name, every other disease drops it. */
export function cleanVaccinationInput(input: VaccinationInput): VaccinationInput {
  const text = (value: string | null) => {
    const trimmed = value?.trim() ?? "";
    return trimmed ? trimmed : null;
  };
  return {
    ...input,
    disease_other: input.disease === "other" ? text(input.disease_other) : null,
    vaccine_name: text(input.vaccine_name),
    lot_number: text(input.lot_number),
    provider_id: input.from_directory ? input.provider_id : null,
    provider_name: input.from_directory ? input.provider_name : null,
    doctor_id: input.from_directory ? input.doctor_id : null,
    doctor_name: input.from_directory ? input.doctor_name : null,
    doctor_title: input.from_directory ? input.doctor_title : null,
    doctor_fachbereich: input.from_directory ? input.doctor_fachbereich : null,
    administered_by: input.from_directory ? null : text(input.administered_by),
    administered_doctor: input.from_directory ? null : text(input.administered_doctor),
    administered_country: text(input.administered_country),
    next_booster_due: text(input.next_booster_due),
    note: text(input.note),
  };
}

export type VaccinationInputProblem = "disease" | "disease_other" | "date" | "future" | "dose" | "booster_before_date";

/** What blocks saving, in field order; empty when the entry can be saved. */
export function vaccinationInputProblems(input: VaccinationInput, today: string): VaccinationInputProblem[] {
  const clean = cleanVaccinationInput(input);
  const problems: VaccinationInputProblem[] = [];
  if (!clean.disease) problems.push("disease");
  if (clean.disease === "other" && !clean.disease_other) problems.push("disease_other");
  if (!clean.vaccinated_on) problems.push("date");
  else if (clean.vaccinated_on > today) problems.push("future");
  if (!clean.dose_type) problems.push("dose");
  if (clean.next_booster_due && clean.vaccinated_on && clean.next_booster_due < clean.vaccinated_on) {
    problems.push("booster_before_date");
  }
  return problems;
}

export function sameVaccinationInput(a: VaccinationInput, b: VaccinationInput) {
  return JSON.stringify(cleanVaccinationInput(a)) === JSON.stringify(cleanVaccinationInput(b));
}
