// One set of laboratory categories for the patient card and the patient's cabinet.
//
// Order: owner, 2026-12-13. The category follows the analyte itself, because the same
// analyte stands under another heading on every sheet, or under none; only what is not
// known here keeps the heading of its document.

export type LabCategoryLang = "de" | "ru" | "en" | "es";

export interface LabCategory {
  key: string;
  rank: number;
  /** `null`: neither the analyte nor the document names one. */
  label: string | null;
  /** The label is ours, in the language asked for; otherwise it is the document's. */
  own: boolean;
}

type Names = Record<LabCategoryLang, string>;
const names = (de: string, ru: string, en: string, es: string): Names => ({ de, ru, en, es });

const CATEGORIES = {
  blood: { rank: 0, names: names("Blutbild", "Общий анализ крови", "Blood count", "Hemograma") },
  diffRelative: { rank: 1, names: names("Differenzialblutbild relativ", "Лейкоформула, относительная", "Differential, relative", "Fórmula leucocitaria, relativa") },
  diffAbsolute: { rank: 2, names: names("Differenzialblutbild absolut", "Лейкоформула, абсолютная", "Differential, absolute", "Fórmula leucocitaria, absoluta") },
  clotting: { rank: 3, names: names("Gerinnung", "Свёртываемость", "Coagulation", "Coagulación") },
  electrolytes: { rank: 4, names: names("Elektrolyte und Spurenelemente", "Электролиты и микроэлементы", "Electrolytes and trace elements", "Electrolitos y oligoelementos") },
  kidney: { rank: 5, names: names("Nierenwerte", "Почки", "Kidney", "Riñón") },
  diabetes: { rank: 6, names: names("Diabetologie", "Углеводный обмен", "Diabetes", "Diabetes") },
  lipids: { rank: 7, names: names("Lipide", "Липиды", "Lipids", "Lípidos") },
  liver: { rank: 8, names: names("Leberwerte", "Печень", "Liver", "Hígado") },
  protein: { rank: 8.5, names: names("Eiweiße", "Белки", "Proteins", "Proteínas") },
  pancreas: { rank: 9, names: names("Pankreas", "Поджелудочная железа", "Pancreas", "Páncreas") },
  thyroid: { rank: 10, names: names("Schilddrüse", "Щитовидная железа", "Thyroid", "Tiroides") },
  iron: { rank: 11, names: names("Eisenstoffwechsel", "Обмен железа", "Iron", "Hierro") },
  tumour: { rank: 12, names: names("Tumormarker", "Онкомаркеры", "Tumour markers", "Marcadores tumorales") },
  hormones: { rank: 13, names: names("Hormone", "Гормоны", "Hormones", "Hormonas") },
  inflammation: { rank: 14, names: names("Entzündungsparameter", "Маркеры воспаления", "Inflammation", "Inflamación") },
  vitamins: { rank: 15, names: names("Vitamine", "Витамины", "Vitamins", "Vitaminas") },
  heart: { rank: 16, names: names("Herzparameter", "Сердце", "Heart", "Corazón") },
  antibodies: { rank: 17, names: names("Antikörper", "Антитела", "Antibodies", "Anticuerpos") },
  allergy: { rank: 17.5, names: names("Allergie", "Аллергены", "Allergy", "Alergia") },
  infection: { rank: 18, names: names("Infektion", "Инфекции", "Infection", "Infección") },
  urine: { rank: 19, names: names("Urin", "Моча", "Urine", "Orina") },
} as const;

export type LabCategoryId = keyof typeof CATEGORIES;
type CategoryId = LabCategoryId;

/** In the order they are shown. */
export const LAB_CATEGORY_IDS = (Object.keys(CATEGORIES) as LabCategoryId[]).sort((a, b) => CATEGORIES[a].rank - CATEGORIES[b].rank);

export function labCategoryName(id: LabCategoryId, lang: LabCategoryLang): string {
  return CATEGORIES[id].names[lang];
}

/** What the office decided for an analyte; it holds for every patient. */
export interface LabCategoryDecision {
  analyte_key: string;
  kind: LabAnalyteKind;
  category: string;
}
/** The same name in %, as an amount and in urine is three different measurements. */
export type LabAnalyteKind = "share" | "amount" | "urine";
export type LabCategoryDecisions = ReadonlyMap<string, LabCategoryId>;

export function labAnalyteKey(name: string): string {
  return name.trim().replace(/\s+/g, " ").toLowerCase();
}

/** The same name whatever way it is printed: "Hb A1c", "HbA1c", "HbA1c:". Mirrors SQL `lab_analyte_loose_key`. */
export function labLooseKey(name: string): string {
  return name.toLowerCase().replace(/[\s.,;:()[\]{}"'`´_/\\*|=<>+√✓✔→–—-]+/g, "");
}

export function labCategoryDecisions(list: readonly LabCategoryDecision[] | null | undefined): LabCategoryDecisions {
  return new Map((list ?? [])
    .filter((entry) => Object.hasOwn(CATEGORIES, entry.category))
    .map((entry) => [`${entry.kind}|${entry.analyte_key}`, entry.category as LabCategoryId]));
}

const NO_DECISIONS: LabCategoryDecisions = new Map();

/** What a heading in a document means. The first match counts. */
const PANELS: readonly [CategoryId | "chemistry", RegExp][] = [
  ["diffRelative", /\bdiff(?:eren[tz]ial)?[\s.-]*blutbild\b.*\brel|дифференц.*относ|лейкоцитарн.*формул.*относ|\bdifferential\b.*\brelative\b/i],
  ["diffAbsolute", /\bdiff(?:eren[tz]ial)?[\s.-]*blutbild\b.*\babs|дифференц.*абсол|лейкоцитарн.*формул.*абсол|\bdifferential\b.*\babsolute\b/i],
  ["blood", /\bblutbild\b|\bh[aä]matologie\b|(?:общий|клинический)\s+анализ\s+крови|гематолог|\bblood\s*count\b|\bcbc\b|\bhematology\b|\bhemograma\b/i],
  ["clotting", /\bgerinnung|\bh[aä]mostase|коагулограмм|св[её]ртываем|гемостаз|\bcoagulation\b|\bcoagulaci[oó]n\b/i],
  ["electrolytes", /\belektrolyt|\bspurenelement|электролит|микроэлемент|\belectrolyte|\belectrolito/i],
  ["chemistry", /биохим|\bbiochem|\bklinische\s+chemie\b|^stoffwechsel$|\bbioqu[ií]mica\b/i],
  ["kidney", /\bniere|\bharntrakt\b|почк|почечн|\bkidney\b|\brenal\b/i],
  ["diabetes", /\bdiabet|\bglu[ck]ose|\bblutzucker|диабет|углеводн/i],
  ["lipids", /\blipid|\bfettstoffwechsel\b|\bfettwerte\b|липид|холестерин|\bl[ií]pido/i],
  ["liver", /\bleber|\bgalle\b|\benzyme\b|печен|печ[её]ноч|\bliver\b|\bhep[aá]tic/i],
  ["pancreas", /\bpan[kc]reas\b|\bp[aá]ncreas\b|панкреас|поджелудоч/i],
  ["thyroid", /\bschilddr[uü]se|щитовидн|\bthyroid\b|\btiroides\b/i],
  ["iron", /\beisen|желез|ферритин|\biron\b|\bhierro\b/i],
  ["tumour", /\btumou?r|онкомаркер|опухол/i],
  ["hormones", /\bhormon|гормон|эндокрин/i],
  ["inflammation", /\bentz[uü]ndung|воспален|\binflamm|\binflamac/i],
  ["vitamins", /\bvitamin|витамин/i],
  ["heart", /\bherz|\bkardio|\bcardiac|\bcard[ií]ac|сердц|кардиомаркер|кардиолог/i],
  ["allergy", /allerg|аллерг|\balergi/i],
  ["antibodies", /\b(?:auto)?antik[oö]rper|\bimmun|антител|иммунолог|\bantibod|\banticuerpo/i],
  ["protein", /\beiwei(?:ß|ss)|\bproteine?\b|белк/i],
  ["infection", /\binfekt|\bserolog|\bimpftiter|инфекц|серолог|\binfect|\binfecc/i],
  ["urine", /\burin|моч[аиуе]|\borina\b/i],
];

/** What an analyte belongs to. More particular names stand before the general ones. */
const ANALYTES: readonly [CategoryId, RegExp][] = [
  ["infection", /\b(?:ebv|cmv|hiv|hcv|hbv|hbs|hbc|anti-?h[bc]|hepatitis|borreli|treponema|tpha|toxoplasm|chlamyd|r[oö]teln|masern|varizell|sars|covid|helicobacter)|гепатит|боррели/i],
  ["thyroid", /\btsh\b|\bf?t[34]\b|\bfree t[34]\b|thyr(?!osin)|\btpo\b|\btrak\b|\bmak\b|\btak\b|тирео|тироксин|трийодтиронин|\bттг\b/i],
  ["allergy", /\big\s?e\b|\bimmunglobulin e\b|\brast\b/i],
  ["antibodies", /antik[oö]rper|\bak\b|antibod|\bana\b|\banca\b|gliadin|transglutaminase|immun[o]?globulin|\big\s?[agm]\b|антител|иммуноглобулин/i],
  ["diabetes", /hba1c|hb a1c|glu[ck]ose|blutzucker|insulin|c-peptid|\bhoma\b|глюкоз|инсулин|гликирован/i],
  ["lipids", /cholest|\b(?:v?ldl|hdl)\b|lipoprot|triglycer|\blp\s?\(a\)|холестерин|триглицерид/i],
  ["tumour", /\b[fqt]?psa\b|\bcea\b|\bca\s?\d{2,3}|\bafp\b|\bnse\b|\bcyfra/i],
  ["clotting", /\bquick\b|prothrombin|\binr\b|\ba?ptt\b|thromboplastin|thrombinzeit|fibrinogen|d-dimer|antithrombin|протромбин|фибриноген|д-димер|\bачтв\b|\bмно\b/i],
  ["heart", /\bck\b|\bck-mb\b|creatin\w* ?kin[ae]se|kreatin\w* ?kinase|troponin|myoglobin|\b(?:nt-?pro)?-?bnp\b|homocyste?in|тропонин|миоглобин|гомоцистеин|креатинкиназ/i],
  ["kidney", /k?creatinin|kreatinin|\be?gfr\b|harnstoff|\burea\b|harns[aä]ure|uric acid|cystatin|креатинин|мочевин|мочевая кислота|\bскф\b/i],
  ["liver", /\b(?:got|gpt|asat|alat|ast|alt|ggt|alp|ap|che|ldh|gldh)\b|gamma-?gt\b|gamma-?glutamyl|alkal\w* (?:ph|f)os|aminotransfer|bilirubin|cholinesterase|lactat-?dehydro|билирубин|\b(?:алт|аст|ггт|лдг)\b|щелочная фосфатаза/i],
  ["pancreas", /lipase|amylase|elastase|липаза|амилаза/i],
  ["iron", /ferritin|transferr?in|\beisen\b|\biron\b|ферритин|трансферрин|железо/i],
  ["vitamins", /vitamin|\bb12\b|fols[aä]ure|folic|folat|biotin|holotrans|витамин|фолиев/i],
  ["electrolytes", /natrium|sodium|kalium|potassium|[ck]alcium|magnesium|chlorid|phosph[ao]t|\bzin[kc]\b|selen|kupfer|copper|\bjod\b|натрий|калий|кальций|магний|хлор|фосфор|цинк|селен|медь/i],
  ["hormones", /testost|\bshbg\b|\bfai\b|androgen|[oö]?estradiol|östradiol|\blh\b|luteini|\bfsh\b|prola[ck]tin|[ck]ortisol|\bdhea|progester|parathormon|\bpth\b|serotonin|melatonin|\bigf\b|тестостерон|эстрадиол|пролактин|кортизол|прогестерон|паратгормон/i],
  ["inflammation", /\bcrp\b|c-rea[ck]tive|interleukin|\bbsg\b|\besr\b|процитонин|интерлейкин|\bсрб\b|\bсоэ\b|с-реактивн/i],
  ["blood", /leu[ck]ozyt|leukocyt|erythroz|erythrocyt|h[aäe]{1,2}mo?globin|\bhb\b|\bhgb\b|h[aäe]{1,2}mat[ok]+[rc]*rit|corpuscular|\bmc(?:v|h|hc)\b|thrombozyt|platelet|red cell|\brdw|retikulo|reticulo|\bmpv\b|\bpdw\b|лейкоцит|эритроцит|гемоглобин|гематокрит|тромбоцит|ретикулоцит/i],
  ["protein", /eiwei(?:ß|ss)|total protein|albumin|globulin|общий белок|альбумин|глобулин/i],
];

const DIFFERENTIAL_RE = /granulozyt|neutro|lympho[cz]yt|monozyt|monocyt|eosino|baso|нейтрофил|лимфоцит|моноцит|эозинофил|базофил/i;
const GENERIC_PANEL_RE = /^(?:labor|sonstiges|sonstige|other|others|otros|другое|прочее|общее)$/i;
const URINE_RE = /\burin|моч[аеи](?![а-яё])|\bi\.?\s?u\.$/i;
// Word borders in a pattern know Latin letters only, so these are read in their Latin form.
const RUSSIAN_SHORT: Record<string, string> = { алт: "alt", аст: "ast", ггт: "ggt", лдг: "ldh", ттг: "tsh", ачтв: "aptt", мно: "inr", срб: "crp", соэ: "bsg", скф: "gfr", пса: "psa", лпнп: "ldl", лпвп: "hdl" };
const RUSSIAN_SHORT_RE = /(?<![а-яё])(?:алт|аст|ггт|лдг|ттг|ачтв|мно|срб|соэ|скф|пса|лпнп|лпвп)(?![а-яё])/gi;
/** Rank of a broad chemistry panel, after the electrolytes. */
const CHEMISTRY_RANK = 4.5;
const FOREIGN_RANK = 100;
export const UNNAMED_CATEGORY_RANK = 200;

export function normalizeLabCategoryKey(panel: string | null | undefined): string {
  return (panel ?? "").trim().replace(/\s+/g, " ").toLocaleLowerCase();
}

function panelCategory(panel: string): CategoryId | "chemistry" | null {
  return PANELS.find(([, pattern]) => pattern.test(panel))?.[0] ?? null;
}

function analyteCategory(name: string, unit: string): CategoryId | null {
  const analyte = name.replace(RUSSIAN_SHORT_RE, (short) => RUSSIAN_SHORT[short.toLowerCase()]);
  const share = unit.trim() === "%";
  // "Procalcitonin (PCT)" in % is the plateletcrit of a blood count.
  if (/procalcitonin|прокальцитонин/i.test(analyte)) return share ? "blood" : "inflammation";
  const known = ANALYTES.find(([, pattern]) => pattern.test(analyte))?.[0];
  if (known) return known;
  if (DIFFERENTIAL_RE.test(analyte)) return share ? "diffRelative" : "diffAbsolute";
  return null;
}

/** The rank of a heading alone. */
export function labCategoryRank(panel: string | null | undefined): number {
  const text = normalizeLabCategoryKey(panel);
  if (!text || GENERIC_PANEL_RE.test(text)) return UNNAMED_CATEGORY_RANK;
  const id = panelCategory(text);
  return id === null ? FOREIGN_RANK : id === "chemistry" ? CHEMISTRY_RANK : CATEGORIES[id].rank;
}

type LabItem = { analyte_name: string; panel?: string | null; unit?: string | null };

export function labAnalyteKind(item: LabItem): LabAnalyteKind {
  const panel = normalizeLabCategoryKey(item.panel);
  // Leukocytes, protein and glucose in urine are no blood values.
  if (URINE_RE.test(item.analyte_name) || (panel && panelCategory(panel) === "urine")) return "urine";
  return (item.unit ?? "").trim() === "%" ? "share" : "amount";
}

export function labCategoryOf(
  item: LabItem,
  lang: LabCategoryLang,
  decisions: LabCategoryDecisions = NO_DECISIONS,
): LabCategory {
  const panel = item.panel?.trim() ?? "";
  const text = normalizeLabCategoryKey(panel);
  const named = Boolean(text) && !GENERIC_PANEL_RE.test(text);
  const kind = labAnalyteKind(item);
  const heading = named ? panelCategory(text) : null;
  const id = decisions.get(`${kind}|${labAnalyteKey(item.analyte_name)}`)
    ?? (kind === "urine" ? "urine" : analyteCategory(item.analyte_name, item.unit ?? ""))
    ?? (heading === "chemistry" ? null : heading);
  if (id) return { key: id, rank: CATEGORIES[id].rank, label: CATEGORIES[id].names[lang], own: true };
  if (!named) return { key: "", rank: UNNAMED_CATEGORY_RANK, label: null, own: true };
  return { key: `panel:${text}`, rank: labCategoryRank(panel), label: panel, own: false };
}

const CYRILLIC_UNITS: readonly [RegExp, string][] = [
  [/мкмоль/g, "µmol"], [/ммоль/g, "mmol"], [/мкг/g, "µg"], [/мкл/g, "µl"], [/мм/g, "mm"], [/мг/g, "mg"], [/нг/g, "ng"], [/мл/g, "ml"], [/дл/g, "dl"],
  [/ед/g, "u"], [/г/g, "g"], [/л/g, "l"], [/ч/g, "h"],
];

/** Units of the same size under another name (owner 2026-12-27): the number is the same, nothing is converted. */
const SAME_SIZE: Record<string, string> = Object.fromEntries([
  ["109/l", "tsd/µl", "103/µl", "k/µl", "/nl", "1/nl"],
  ["1012/l", "mio/µl", "106/µl", "/pl", "1/pl"],
  ["µg/l", "ng/ml"],
  ["ng/l", "pg/ml"],
  ["mg/l", "µg/ml"],
  ["g/l", "mg/ml"],
  ["nmol/l", "pmol/ml"],
  ["µmol/l", "nmol/ml"],
  ["miu/l", "µiu/ml", "mu/l", "µu/ml"],
  ["u/l", "iu/l", "miu/ml", "mu/ml"],
  ["pg", "pg/ery"],
  ["mmol/mol", "mmol/molhb"],
].flatMap(([key, ...others]) => others.map((other) => [other, key])));

/** One unit whatever way it is written: spaces, dots, capitals, alphabet and the signs for micro do not count. */
export function labUnitKey(unit: string | null | undefined): string {
  let key = (unit ?? "").replace(/[\s.,×^*]/g, "").toLowerCase().replace(/\u03bc/g, "\u00b5").replace(/¹/g, "1").replace(/²/g, "2").replace(/³/g, "3").replace(/⁶/g, "6").replace(/⁹/g, "9");
  for (const [pattern, latin] of CYRILLIC_UNITS) key = key.replace(pattern, latin);
  // Scans read the litre as a capital I, a one or a bar: "U/I" is "U/l".
  key = key.replace(/\/[i1|]$/, "/l").replace(/^tsnd\//, "tsd/");
  key = key.replace(/^u(?=g|mol|l|ui|iu)/, "\u00b5").replace(/ui\//, "iu/").replace(/\/ul$/, "/\u00b5l");
  return SAME_SIZE[key] ?? key;
}
