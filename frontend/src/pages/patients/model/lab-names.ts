import { labAnalyteKey, labLooseKey, type LabCategoryLang } from "./lab-categories";

/** A name the office joined with another one, for all patients. */
export interface LabAlias {
  alias_key: string;
  alias_name: string;
  target_name: string;
  /** Known to the program, not joined by the office. */
  built_in?: boolean;
}

export type LabAliases = ReadonlyMap<string, LabAlias>;

export function labAliases(list: readonly LabAlias[] | null | undefined): LabAliases {
  return new Map((list ?? []).map((alias) => [alias.alias_key, alias]));
}

/** The name an analyte goes by, whatever the document calls it. */
export function labCanonicalName(name: string, aliases: LabAliases): string {
  const exact = aliases.get(labAnalyteKey(name));
  if (exact) return exact.target_name;
  // A tick beside the row is read as «V», the number of a remark as a digit.
  const keys = new Set([labLooseKey(name), labLooseKey(name.trim().replace(/^(?:\d|v)\s+/i, ""))]);
  const targets = new Map<string, string>();
  for (const alias of aliases.values()) {
    if (keys.has(labLooseKey(alias.alias_name)) || keys.has(labLooseKey(alias.target_name))) {
      targets.set(labAnalyteKey(alias.target_name), alias.target_name);
    }
  }
  return targets.size === 1 ? [...targets.values()][0] : name;
}

/**
 * Names of the same analyte in German, English, Russian and as an abbreviation, and
 * what the cabinet calls it in its four languages.
 * Only whole names: "Zink i.B." (whole blood), "Active B12" or "CRP hs" are other
 * measurements and must not be proposed.
 */
const SAME: readonly (readonly [RegExp, de: string, en: string, es: string, ru: string])[] = [
  [/^(?:erythro[cz]yten?|erythrocytes|red blood cells|эритроциты)(?: \(rbc\))?$/, "Erythrozyten", "Red blood cells", "Eritrocitos", "Эритроциты"],
  [/^(?:h(?:ä|ae)moglobin|hemoglobin|гемоглобин|hb)(?: \((?:hgb|hb)\))?$/, "Hämoglobin", "Hemoglobin", "Hemoglobina", "Гемоглобин"],
  [/^(?:h(?:ä|ae)mato[kc]rit|hematocrit|гематокрит)(?: \(hct\))?$/, "Hämatokrit", "Hematocrit", "Hematocrito", "Гематокрит"],
  [/^(?:leu[ck]ozyten|leukocytes|white blood cells|лейкоциты)(?: \(wbc\))?$/, "Leukozyten", "White blood cells", "Leucocitos", "Лейкоциты"],
  [/^(?:thrombozyten|platelets|тромбоциты)(?: \(plt\))?$/, "Thrombozyten", "Platelets", "Plaquetas", "Тромбоциты"],
  [/^(?:mcv|mean corpuscular volume(?: \(mcv\))?)$/, "MCV", "MCV", "VCM", "MCV"],
  [/^(?:mch(?: \(hbe\))?|hbe \(mch\)|mean corpuscular ha?emoglobin(?: \(mch\))?)$/, "MCH", "MCH", "HCM", "MCH"],
  [/^(?:mchc|mean corpuscular ha?emoglobin concentration(?: \(mchc\))?)$/, "MCHC", "MCHC", "CHCM", "MCHC"],
  [/^(?:erythrozytenverteilungsbreite|rdw(?:-cv| \(ery\))?|red cell distribution width(?: \(rdw-cv\))?)$/, "Erythrozytenverteilungsbreite (RDW)", "Red cell distribution width (RDW)", "Ancho de distribución eritrocitaria (RDW)", "Ширина распределения эритроцитов (RDW)"],
  [/^(?:neutrophile(?: granulozyten)?|neutrophils?(?: \(neu [#%]\))?|нейтрофилы)$/, "Neutrophile", "Neutrophils", "Neutrófilos", "Нейтрофилы"],
  [/^(?:eosinophile(?: granulozyten)?|eosinophils?(?: \(eos [#%]\))?|эозинофилы)$/, "Eosinophile", "Eosinophils", "Eosinófilos", "Эозинофилы"],
  [/^(?:basophile(?: granulozyten)?|basophils?(?: \(bas [#%]\))?|базофилы)$/, "Basophile", "Basophils", "Basófilos", "Базофилы"],
  [/^(?:lymphozyten|lymphocytes?(?: \(lym [#%]\))?|лимфоциты)$/, "Lymphozyten", "Lymphocytes", "Linfocitos", "Лимфоциты"],
  [/^(?:monozyten|monocytes?(?: \(mon [#%]\))?|моноциты)$/, "Monozyten", "Monocytes", "Monocitos", "Моноциты"],
  [/^(?:prothrombinzeit \(quick\)|quick|протромбин по квику)$/, "Prothrombinzeit (Quick)", "Prothrombin time (Quick)", "Tiempo de protrombina (Quick)", "Протромбин по Квику"],
  [/^(?:inr(?: \(internat\. normal\. ratio\))?|мно(?: \(inr\))?)$/, "INR", "INR", "INR", "МНО (INR)"],
  [/^(?:a?ptt(?: \(part\. thromboplastinzeit\))?|ачтв)$/, "Partielle Thromboplastinzeit (PTT)", "Partial thromboplastin time (PTT)", "Tiempo de tromboplastina parcial (TTP)", "АЧТВ"],
  [/^(?:d-dimere?|d-димер|д-димер)$/, "D-Dimere", "D-dimer", "Dímero D", "D-димер"],
  [/^(?:natrium|sodium|натрий)$/, "Natrium", "Sodium", "Sodio", "Натрий"],
  [/^(?:kalium|potassium|калий)$/, "Kalium", "Potassium", "Potasio", "Калий"],
  [/^(?:calcium|kalzium|кальций)$/, "Calcium", "Calcium", "Calcio", "Кальций"],
  [/^(?:magnesium|магний)$/, "Magnesium", "Magnesium", "Magnesio", "Магний"],
  [/^(?:chlorid|chloride|хлориды)$/, "Chlorid", "Chloride", "Cloruro", "Хлориды"],
  [/^(?:kreatinin(?: \(s\))?|creatinine|креатинин)$/, "Kreatinin", "Creatinine", "Creatinina", "Креатинин"],
  [/^(?:harnstoff|urea|мочевина)$/, "Harnstoff", "Urea", "Urea", "Мочевина"],
  [/^(?:harns(?:ä|ae)ure|uric acid|мочевая кислота)$/, "Harnsäure", "Uric acid", "Ácido úrico", "Мочевая кислота"],
  [/^(?:e?gfr(?: \(ckd[ -]epi(?:-formel| 2009)?\))?|скорость клубочковой фильтрации \(ckd-epi, расчётная\))$/, "Glomeruläre Filtrationsrate (eGFR)", "Glomerular filtration rate (eGFR)", "Filtrado glomerular (TFGe)", "Скорость клубочковой фильтрации (СКФ)"],
  [/^hb ?a1c(?: %| \((?:ifcc|ngsp|absolut)\))?$/, "HbA1c", "HbA1c", "HbA1c", "HbA1c"],
  [/^(?:glu[ck]ose(?: \(plasma\)| venös \(plasma\))?|blutzucker|глюкоза)$/, "Glukose", "Glucose", "Glucosa", "Глюкоза"],
  [/^(?:cholesterin,? gesamt|gesamtcholesterin|cholesterin|(?:total )?cholesterol|общий холестерин)$/, "Gesamtcholesterin", "Total cholesterol", "Colesterol total", "Общий холестерин"],
  [/^(?:ldl(?:-cholesterin)?|low density lipoproteins?|лпнп)$/, "LDL-Cholesterin", "LDL cholesterol", "Colesterol LDL", "Холестерин ЛПНП"],
  [/^(?:hdl(?:-cholesterin)?|high density lipoproteins?|лпвп)$/, "HDL-Cholesterin", "HDL cholesterol", "Colesterol HDL", "Холестерин ЛПВП"],
  [/^non[- ]hdl[- ]cholester(?:in|ol)(?: calculation)?$/, "Non-HDL-Cholesterin", "Non-HDL cholesterol", "Colesterol no HDL", "Холестерин не-ЛПВП"],
  [/^(?:triglyceride|triglycerides|триглицериды)$/, "Triglyceride", "Triglycerides", "Triglicéridos", "Триглицериды"],
  [/^(?:lp ?\(a\)|lipoprotein ?\(a\))$/, "Lipoprotein (a)", "Lipoprotein (a)", "Lipoproteína (a)", "Липопротеин (a)"],
  [/^(?:got(?: \(as(?:a)?t\))?|asat|ast(?: \(got\))?|aspartate aminotransferase ast|аст)$/, "GOT (ASAT)", "AST (GOT)", "AST (GOT)", "АСТ"],
  [/^(?:gpt(?: \(al(?:a)?t\))?|alat|alt(?: \(gpt\))?|alanine aminotransferase alt|алт)$/, "GPT (ALAT)", "ALT (GPT)", "ALT (GPT)", "АЛТ"],
  [/^(?:gamma-gt|ggt|gamma-glutamyltransferase ggt|ггт)$/, "Gamma-GT", "Gamma-GT", "Gamma-GT", "ГГТ"],
  [/^(?:ap(?: \(alkalische phosphatase\))?|alkalische phosphatase|alkaline phosphatase(?: alp)?|щелочная фосфатаза)$/, "Alkalische Phosphatase", "Alkaline phosphatase", "Fosfatasa alcalina", "Щелочная фосфатаза"],
  [/^(?:bilirubin(?: total|,? gesamt)?|билирубин общий)$/, "Bilirubin gesamt", "Total bilirubin", "Bilirrubina total", "Билирубин общий"],
  [/^(?:eiwei(?:ß|ss),? gesamt|gesamteiwei(?:ß|ss)|total protein|общий белок)$/, "Gesamteiweiß", "Total protein", "Proteínas totales", "Общий белок"],
  [/^(?:ck(?: \(creatinkinase\))?|(?:total )?creatine kinase ck)$/, "Creatinkinase (CK)", "Creatine kinase (CK)", "Creatina quinasa (CK)", "Креатинкиназа (КК)"],
  [/^(?:homocystein|homocysteine|гомоцистеин)$/, "Homocystein", "Homocysteine", "Homocisteína", "Гомоцистеин"],
  [/^(?:tsh(?: basal)?|ттг)$/, "TSH", "TSH", "TSH", "ТТГ"],
  [/^(?:ft3|free t3|freies t3|свободный т3|свободный t3)$/, "Freies T3", "Free T3", "T3 libre", "Свободный T3"],
  [/^(?:ft4|free t4|freies t4|свободный т4|свободный t4)$/, "Freies T4", "Free T4", "T4 libre", "Свободный T4"],
  [/^(?:eisen|(?:serum )?iron|железо)$/, "Eisen", "Iron", "Hierro", "Железо"],
  [/^(?:ferritin|ферритин)$/, "Ferritin", "Ferritin", "Ferritina", "Ферритин"],
  [/^(?:transferrin|трансферрин)$/, "Transferrin", "Transferrin", "Transferrina", "Трансферрин"],
  [/^(?:crp|c-rea[ck]tive[sr]? protein(?: crp)?|с-реактивный белок)$/, "C-reaktives Protein (CRP)", "C-reactive protein (CRP)", "Proteína C reactiva (PCR)", "С-реактивный белок"],
  [/^(?:vitamin b12|витамин b12|витамин в12)$/, "Vitamin B12", "Vitamin B12", "Vitamina B12", "Витамин B12"],
  [/^(?:25-oh-vitamin d|vitamin d(?: \(25-oh\))?|витамин d(?: \(25-oh\))?)$/, "Vitamin D (25-OH)", "Vitamin D (25-OH)", "Vitamina D (25-OH)", "Витамин D (25-OH)"],
  [/^(?:fols(?:ä|ae)ure|folic acid|фолиевая кислота)$/, "Folsäure", "Folic acid", "Ácido fólico", "Фолиевая кислота"],
  [/^(?:testosteron(?:,? gesamt)?|testosterone)$/, "Testosteron", "Testosterone", "Testosterona", "Тестостерон"],
  [/^(?:shbg|sex hormone binding globulin(?: \(shbg\))?)$/, "SHBG", "SHBG", "SHBG", "ГСПГ (SHBG)"],
  [/^(?:fai|free androgen index(?: - fai)?)$/, "Freier Androgen-Index (FAI)", "Free androgen index (FAI)", "Índice de andrógenos libres (FAI)", "Индекс свободных андрогенов (FAI)"],
  [/^(?:lh|luteinizing hormone)$/, "Luteinisierendes Hormon (LH)", "Luteinizing hormone (LH)", "Hormona luteinizante (LH)", "Лютеинизирующий гормон (ЛГ)"],
  [/^(?:cortisol|кортизол)$/, "Cortisol", "Cortisol", "Cortisol", "Кортизол"],
  [/^(?:tpsa|psa gesamt|пса общий)$/, "PSA gesamt", "Total PSA", "PSA total", "ПСА общий"],
  [/^(?:zink|zinc|цинк)$/, "Zink", "Zinc", "Zinc", "Цинк"],
  [/^albumin$|^альбумин$/, "Albumin", "Albumin", "Albúmina", "Альбумин"],
  [/^(?:ldh(?: \(lactat-dehydrogenase\))?|lactate dehydrogenase(?: ldh)?|лдг)$/, "Lactatdehydrogenase (LDH)", "Lactate dehydrogenase (LDH)", "Lactato deshidrogenasa (LDH)", "Лактатдегидрогеназа (ЛДГ)"],
  [/^(?:che(?: \(cholinesterase\))?|cholinesterase|холинэстераза)$/, "Cholinesterase", "Cholinesterase", "Colinesterasa", "Холинэстераза"],
  [/^(?:lipase|липаза)$/, "Lipase", "Lipase", "Lipasa", "Липаза"],
  [/^(?:troponin|тропонин)$/, "Troponin", "Troponin", "Troponina", "Тропонин"],
  [/^(?:myoglobin|миоглобин)$/, "Myoglobin", "Myoglobin", "Mioglobina", "Миоглобин"],
  [/^(?:phosphat,? anorganisch|phosphate|фосфор|фосфаты)$/, "Phosphat", "Phosphate", "Fosfato", "Фосфаты"],
  [/^(?:cystatin c|цистатин c|цистатин с)$/, "Cystatin C", "Cystatin C", "Cistatina C", "Цистатин C"],
  [/^(?:parathormon|parathyroid hormone|паратгормон)$/, "Parathormon", "Parathyroid hormone", "Hormona paratiroidea", "Паратгормон"],
  [/^(?:prola[ck]tin|пролактин)$/, "Prolaktin", "Prolactin", "Prolactina", "Пролактин"],
  [/^(?:(?:ö|o)?estradiol|эстрадиол)$/, "Estradiol", "Estradiol", "Estradiol", "Эстрадиол"],
  [/^(?:immunglobulin|immunoglobulin|иммуноглобулин) a$/, "Immunglobulin A", "Immunoglobulin A", "Inmunoglobulina A", "Иммуноглобулин A"],
  [/^(?:immunglobulin|immunoglobulin|иммуноглобулин) g$/, "Immunglobulin G", "Immunoglobulin G", "Inmunoglobulina G", "Иммуноглобулин G"],
  [/^(?:immunglobulin|immunoglobulin|иммуноглобулин) m$/, "Immunglobulin M", "Immunoglobulin M", "Inmunoglobulina M", "Иммуноглобулин M"],
  [/^(?:fibrinogen|фибриноген)$/, "Fibrinogen", "Fibrinogen", "Fibrinógeno", "Фибриноген"],
  [/^(?:bsg|esr|erythrocyte sedimentation rate|соэ)$/, "Blutsenkung (BSG)", "Sedimentation rate (ESR)", "Velocidad de sedimentación (VSG)", "СОЭ"],
  [/^interleukin[- ]?6$|^интерлейкин[- ]?6$/, "Interleukin 6", "Interleukin 6", "Interleucina 6", "Интерлейкин 6"],
  [/^mean platelet volume(?: \(mpv\))?$|^mpv$/, "Mittleres Thrombozytenvolumen (MPV)", "Mean platelet volume (MPV)", "Volumen plaquetario medio (VPM)", "Средний объём тромбоцитов (MPV)"],
];

/** A known analyte in the language of the reader; `null`: only the document's own name is known. */
export function labNameIn(name: string, lang: LabCategoryLang): string | null {
  const key = labAnalyteKey(name);
  const known = SAME.find(([pattern]) => pattern.test(key));
  return known ? known[{ de: 1, en: 2, es: 3, ru: 4 }[lang] as 1] : null;
}

export interface LabJoinProposal {
  names: string[];
  target: string;
}

const GERMAN = /^[a-z0-9äöüß ,.()%#-]+$/;
const ENGLISH = /\((?:rbc|hgb|hct|wbc|plt|neu|eos|bas|lym|mon|rdw)|cytes?\b|haem|corpuscular|\b(?:free|total|acid|iron|urea|sodium|potassium|zinc|protein|alkaline|aminotransferase|cholesterol|creatinine|triglycerides|testosterone|homocysteine|chloride|hormone|density|kinase|index|platelets|transferase)\b/;

/** Names in use that mean the same and are not joined yet. The German one is proposed to stay. */
export function proposeLabJoins(names: Iterable<string>): LabJoinProposal[] {
  const groups = new Map<number, Map<string, string>>();
  for (const name of names) {
    const key = labAnalyteKey(name);
    const at = SAME.findIndex(([pattern]) => pattern.test(key));
    if (at < 0) continue;
    const group = groups.get(at) ?? new Map<string, string>();
    if (!group.has(key)) group.set(key, name.trim());
    groups.set(at, group);
  }
  const rank = (key: string) => (!GERMAN.test(key) ? 2 : ENGLISH.test(key) ? 1 : 0);
  return [...groups.entries()]
    .filter(([, group]) => group.size > 1)
    .sort(([a], [b]) => a - b)
    .map(([, group]) => {
      const sorted = [...group].sort(([a], [b]) => rank(a) - rank(b) || b.length - a.length || a.localeCompare(b)).map(([, name]) => name);
      return { names: sorted, target: sorted[0] };
    });
}
