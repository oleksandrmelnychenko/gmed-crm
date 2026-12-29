import { doctorNameWithTitle } from "@/lib/doctor-name";
import type { ExaminationTypeItem } from "@/pages/patients/data/examination-types-store";
import type { ClinicalExamination } from "@/pages/patients/data/patient-clinical";

type Lang = "ru" | "de";
type Named = readonly [id: string, ru: string, de: string, pattern: RegExp];

/** How it was examined. The first match counts: "Echokardiographie" before "Sonographie". */
const TYPES: readonly Named[] = [
  ["mri", "МРТ", "MRT", /\bc?mrt\b|\bmri\b|magnetresonanz|kernspin|мрт|магнитно-резонанс/i],
  ["ct", "КТ", "CT", /\bpet[- ]?ct\b|\bc?ct\b|computertomogra|(?<![а-яё])кт(?![а-яё])|компьютерн\S* томогра/i],
  ["echo", "ЭхоКГ", "Echokardiographie", /echokardio|\becho\b|herzultraschall|\bt[te]e\b|эхокг|эхокардио/i],
  ["sonography", "УЗИ", "Sonographie", /sonogra|sonografie|donographie|ultraschall|duplex|doppler|ultrasound|узи|ультразвук/i],
  ["ecg", "ЭКГ", "EKG", /\b(?:langzeit-?)?ekg\b|\becg\b|elektrokardio|экг|холтер/i],
  ["endoscopy", "Эндоскопия", "Endoskopie", /gastroskop|koloskop|colonoscop|endoskop|bronchoskop|zystoskop|гастроскоп|колоноскоп|эндоскоп|фгдс/i],
  ["histology", "Гистология", "Histologie", /histolog|biops|zytolog|гистолог|биопс|цитолог/i],
  ["microbiology", "Микробиология", "Mikrobiologie", /mikrobiolog|abstrich|kultur\b|микробиолог|посев/i],
  ["radiology", "Рентген", "Röntgen", /r(?:ö|oe)ntgen|mammogra|x-?ray|dxa|knochendichte|рентген|маммогра|денситометр/i],
  ["lab", "Лаборатория", "Labor", /labor(?!atorium)|blutbild|анализ крови|лаборатор/i],
  ["exam", "Осмотр", "Untersuchung", /untersuchung|beratung|konsultation|vorstellung|visite|осмотр|консультац|при[её]м/i],
];
const OTHER_TYPE = ["other", "Другое", "Sonstige"] as const;

/** What was examined. */
const ORGANS: readonly Named[] = [
  ["thyroid", "Щитовидная железа", "Schilddrüse", /schilddr(?:ü|ue)s|thyr[eo]oid|щитовидн/i],
  ["lymph", "Лимфоузлы", "Lymphknoten", /lymphknot|lymph node|лимфоуз|лимфатич/i],
  ["breast", "Молочная железа", "Brust", /mamma|brust(?!korb|bein)|breast|молочн/i],
  ["prostate", "Простата", "Prostata", /prostat|простат|предстательн/i],
  ["heart", "Сердце", "Herz", /\bherz|kardio|\bekg\b|\becho\b|cardi|сердц|кардио|экг/i],
  ["vessels", "Сосуды", "Gefäße", /gef(?:ä|ae)(?:ß|ss)|carotis|karotis|angiogra|duplex|venen|arteri|сосуд|(?<![а-яё])вен(?![а-яё])|артери/i],
  ["head", "Голова", "Kopf", /\bkopf|sch(?:ä|ae)del|\bcmrt\b|\bcct\b|gehirn|zerebr|голов|мозг/i],
  ["lung", "Лёгкие и грудная клетка", "Lunge und Thorax", /lunge|thorax|pulmo|bronch|л[её]гк|грудн\S* клетк/i],
  ["liver", "Печень", "Leber", /leber|hepat|печен/i],
  ["kidney", "Почки и мочевой пузырь", "Nieren und Blase", /niere|renal|harnblase|urogenital|почк|мочев\S* пузыр/i],
  ["abdomen", "Брюшная полость", "Abdomen", /abdom|bauch|брюшн|живот/i],
  ["bowel", "Желудок и кишечник", "Magen und Darm", /gastroskop|koloskop|colonoscop|magen|darm|желуд|кишеч|фгдс|колоноскоп/i],
  ["spine", "Позвоночник", "Wirbelsäule", /wirbels(?:ä|ae)ule|\b[hbl]ws\b|spine|позвоночн/i],
  ["joints", "Суставы и кости", "Gelenke und Knochen", /\bknie|h(?:ü|ue)ft|schulter|gelenk|knochen|\bfu(?:ß|ss)|колен|сустав|кост/i],
  ["skin", "Кожа", "Haut", /\bhaut|dermato|melanom|кож|дермат/i],
  ["gynecology", "Женские органы", "Weibliche Organe", /gyn(?:ä|ae)kolog|uterus|ovar|zervix|гинеколог|матк|яичник/i],
];

const nameOf = (entry: readonly [string, string, string, ...unknown[]], lang: Lang) => (lang === "de" ? entry[2] : entry[1]);

type TypeDirectory = readonly Pick<ExaminationTypeItem, "id" | "name_de" | "name_ru" | "words">[];

/** The chosen type; else what the title says, by the words of the office first. */
export function examinationType(item: ClinicalExamination, directory: TypeDirectory = []): string {
  if (item.kind && item.kind !== "other") return item.kind;
  const title = item.title.toLocaleLowerCase();
  const own = directory.find((type) => type.words.some((word) => title.includes(word)));
  return own?.id ?? TYPES.find(([, , , pattern]) => pattern.test(item.title))?.[0] ?? "other";
}

export function examinationOrgans(item: ClinicalExamination): string[] {
  return ORGANS.filter(([, , , pattern]) => pattern.test(item.title)).map(([id]) => id);
}

export function examinationTypeName(id: string, lang: Lang, directory: TypeDirectory = []): string {
  const own = directory.find((type) => type.id === id);
  if (own) return lang === "de" ? own.name_de : own.name_ru;
  return nameOf(TYPES.find((type) => type[0] === id) ?? OTHER_TYPE, lang);
}

export const organName = (id: string, lang: Lang) => nameOf(ORGANS.find((organ) => organ[0] === id) ?? [id, id, id], lang);

export type ExaminationOrder = "newest" | "oldest" | "type" | "specialization" | "doctor" | "provider";

export interface ExaminationFilter {
  search: string;
  type: string | null;
  organ: string | null;
}

export interface ExaminationView {
  items: ClinicalExamination[];
  /** Headings in the order they are shown; without them the list is one. */
  groups?: { key: string; label: string }[];
  groupOf?: (item: ClinicalExamination) => string;
}

const byDate = (direction: 1 | -1) => (a: ClinicalExamination, b: ClinicalExamination) => {
  // Without a date there is nothing to sort by: always last.
  if (!a.performed_on || !b.performed_on) return a.performed_on ? -1 : b.performed_on ? 1 : 0;
  return a.performed_on.localeCompare(b.performed_on) * direction;
};

/** A word is looked for in both languages: «щитовидная узи» finds "Schilddrüsensonographie". */
function matches(
  item: ClinicalExamination,
  search: string,
  specializationName: (item: ClinicalExamination) => string[],
  directory: TypeDirectory,
) {
  const words = search.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const type = examinationType(item, directory);
  const organs = examinationOrgans(item);
  const text = [
    item.title, item.result, item.doctor_name, item.provider_name, item.source_document_name,
    ...specializationName(item),
    ...(["ru", "de"] as const).flatMap((lang) => [examinationTypeName(type, lang, directory), ...organs.map((organ) => organName(organ, lang))]),
  ].filter(Boolean).join(" ").toLocaleLowerCase();
  return words.every((word) => text.includes(word) || (word.length >= 6 && text.includes(word.slice(0, -2))));
}

export function viewExaminations(
  items: readonly ClinicalExamination[],
  filter: ExaminationFilter,
  order: ExaminationOrder,
  lang: Lang,
  specializationNames: (item: ClinicalExamination) => string[],
  directory: TypeDirectory = [],
): ExaminationView {
  const shown = items
    .filter((item) =>
      (!filter.type || examinationType(item, directory) === filter.type)
      && (!filter.organ || examinationOrgans(item).includes(filter.organ))
      && matches(item, filter.search, specializationNames, directory))
    .sort(byDate(order === "oldest" ? 1 : -1));
  if (order === "newest" || order === "oldest") return { items: shown };
  const none = lang === "de" ? "Nicht angegeben" : "Не указано";
  const labelOf = (item: ClinicalExamination): string => {
    if (order === "type") {
      const organs = examinationOrgans(item).map((organ) => organName(organ, lang));
      return [examinationTypeName(examinationType(item, directory), lang, directory), ...organs].join(" · ");
    }
    if (order === "specialization") return [...specializationNames(item)].sort((a, b) => a.localeCompare(b, lang))[0] ?? "";
    if (order === "doctor") return doctorNameWithTitle(item.doctor_title, item.doctor_name).trim();
    return item.provider_name?.trim() ?? "";
  };
  const groups = [...new Set(shown.map(labelOf))]
    .sort((a, b) => (a && b ? a.localeCompare(b, lang) : a ? -1 : 1))
    .map((label) => ({ key: label, label: `${label || none} (${shown.filter((item) => labelOf(item) === label).length})` }));
  return { items: shown, groups, groupOf: labelOf };
}

/** What a list offers to narrow it down, the most frequent first. */
export function examinationChoices(items: readonly ClinicalExamination[], directory: TypeDirectory = []) {
  const count = (ids: string[]) => {
    const found = new Map<string, number>();
    for (const id of ids) found.set(id, (found.get(id) ?? 0) + 1);
    return [...found].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  };
  return { types: count(items.map((item) => examinationType(item, directory))), organs: count(items.flatMap(examinationOrgans)) };
}

/**
 * The stored order after a change in a sorted or narrowed list: only what was shown
 * changes, everything else stays where it is.
 */
export function keepStoredOrder<T>(all: readonly T[], shown: readonly T[], next: readonly T[]): T[] {
  const changed = new Map<T, T | null>();
  if (next.length >= shown.length) shown.forEach((item, index) => changed.set(item, next[index]));
  else {
    const kept = new Set(next);
    shown.forEach((item) => changed.set(item, kept.has(item) ? item : null));
  }
  return [
    ...all.flatMap((item) => {
      const now = changed.has(item) ? changed.get(item) : item;
      return now === null || now === undefined ? [] : [now];
    }),
    ...next.slice(shown.length),
  ];
}
