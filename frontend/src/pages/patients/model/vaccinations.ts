import type {
  PatientVaccination,
  VaccinationDoseType,
  VaccinationInput,
  VaccinationSource,
  VaccinationStatus,
} from "@/pages/patients/data/patient-vaccinations";

type Lang = "ru" | "de" | string;
type Label = { ru: string; de: string };

function pick(label: Label, lang: Lang) {
  return lang === "de" ? label.de : label.ru;
}

/** Target diseases in the server's order (`patient_vaccinations::DISEASES`), with common vaccines. */
export const VACCINATION_DISEASES: { value: string; ru: string; de: string; vaccines: string[] }[] = [
  { value: "tetanus", ru: "Столбняк", de: "Tetanus", vaccines: ["Boostrix", "Boostrix Polio", "Repevax", "Covaxis", "Td-pur", "Tetanol pur"] },
  { value: "diphtheria", ru: "Дифтерия", de: "Diphtherie", vaccines: ["Boostrix", "Boostrix Polio", "Repevax", "Covaxis", "Td-pur"] },
  { value: "pertussis", ru: "Коклюш", de: "Pertussis", vaccines: ["Boostrix", "Boostrix Polio", "Repevax", "Covaxis"] },
  { value: "polio", ru: "Полиомиелит", de: "Poliomyelitis", vaccines: ["IPV Merieux", "Boostrix Polio", "Repevax"] },
  { value: "hib", ru: "Гемофильная инфекция (Hib)", de: "Haemophilus influenzae Typ b (Hib)", vaccines: ["Act-HIB", "Infanrix hexa", "Hexyon", "Vaxelis"] },
  { value: "hepatitis_a", ru: "Гепатит A", de: "Hepatitis A", vaccines: ["Havrix", "Vaqta", "Twinrix"] },
  { value: "hepatitis_b", ru: "Гепатит B", de: "Hepatitis B", vaccines: ["Engerix-B", "HBVaxPro", "Heplisav B", "Twinrix"] },
  { value: "measles", ru: "Корь", de: "Masern", vaccines: ["M-M-RvaxPro", "Priorix", "Priorix-Tetra", "ProQuad"] },
  { value: "mumps", ru: "Эпидемический паротит", de: "Mumps", vaccines: ["M-M-RvaxPro", "Priorix", "Priorix-Tetra", "ProQuad"] },
  { value: "rubella", ru: "Краснуха", de: "Röteln", vaccines: ["M-M-RvaxPro", "Priorix", "Priorix-Tetra", "ProQuad"] },
  { value: "varicella", ru: "Ветряная оспа", de: "Varizellen", vaccines: ["Varivax", "Varilrix", "Priorix-Tetra", "ProQuad"] },
  { value: "herpes_zoster", ru: "Опоясывающий лишай", de: "Herpes zoster", vaccines: ["Shingrix"] },
  { value: "hpv", ru: "ВПЧ", de: "HPV", vaccines: ["Gardasil 9", "Cervarix"] },
  { value: "influenza", ru: "Грипп", de: "Influenza", vaccines: ["Vaxigrip Tetra", "Influsplit Tetra", "Fluad Tetra", "Efluelda"] },
  { value: "covid19", ru: "COVID-19", de: "COVID-19", vaccines: ["Comirnaty", "Spikevax", "Nuvaxovid"] },
  { value: "pneumococcus", ru: "Пневмококковая инфекция", de: "Pneumokokken", vaccines: ["Prevenar 20", "Vaxneuvance", "Pneumovax 23"] },
  { value: "meningococcus_acwy", ru: "Менингококк ACWY", de: "Meningokokken ACWY", vaccines: ["Nimenrix", "Menveo", "MenQuadfi"] },
  { value: "meningococcus_b", ru: "Менингококк B", de: "Meningokokken B", vaccines: ["Bexsero", "Trumenba"] },
  { value: "tbe", ru: "Клещевой энцефалит", de: "FSME", vaccines: ["FSME-Immun", "Encepur"] },
  { value: "rabies", ru: "Бешенство", de: "Tollwut", vaccines: ["Rabipur", "Verorab"] },
  { value: "typhoid", ru: "Брюшной тиф", de: "Typhus", vaccines: ["Typhim Vi", "Vivotif"] },
  { value: "yellow_fever", ru: "Жёлтая лихорадка", de: "Gelbfieber", vaccines: ["Stamaril"] },
  { value: "cholera", ru: "Холера", de: "Cholera", vaccines: ["Dukoral"] },
  { value: "japanese_encephalitis", ru: "Японский энцефалит", de: "Japanische Enzephalitis", vaccines: ["Ixiaro"] },
  { value: "rotavirus", ru: "Ротавирус", de: "Rotaviren", vaccines: ["Rotarix", "RotaTeq"] },
  { value: "rsv", ru: "РСВ", de: "RSV", vaccines: ["Abrysvo", "Arexvy"] },
  { value: "mpox", ru: "Оспа обезьян (Mpox)", de: "Mpox", vaccines: ["Imvanex"] },
  { value: "dengue", ru: "Лихорадка денге", de: "Dengue", vaccines: ["Qdenga"] },
  { value: "tuberculosis", ru: "Туберкулёз (БЦЖ)", de: "Tuberkulose (BCG)", vaccines: ["BCG"] },
  { value: "other", ru: "Другое", de: "Andere", vaccines: [] },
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
    administered_by: null,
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
    administered_by: item.administered_by,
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
    administered_by: text(input.administered_by),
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
