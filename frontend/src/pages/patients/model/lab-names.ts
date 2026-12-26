import { labAnalyteKey } from "./lab-categories";

/** A name the office joined with another one, for all patients. */
export interface LabAlias {
  alias_key: string;
  alias_name: string;
  target_name: string;
}

export type LabAliases = ReadonlyMap<string, LabAlias>;

export function labAliases(list: readonly LabAlias[] | null | undefined): LabAliases {
  return new Map((list ?? []).map((alias) => [alias.alias_key, alias]));
}

/** The name an analyte goes by, whatever the document calls it. */
export function labCanonicalName(name: string, aliases: LabAliases): string {
  return aliases.get(labAnalyteKey(name))?.target_name ?? name;
}

/**
 * Names of the same analyte in German, English, Russian and as an abbreviation.
 * Only whole names: "Zink i.B." (whole blood), "Active B12" or "CRP hs" are other
 * measurements and must not be proposed.
 */
const SAME: readonly RegExp[] = [
  /^(?:erythro[cz]yten?|erythrocytes|red blood cells|эритроциты)(?: \(rbc\))?$/,
  /^(?:h(?:ä|ae)moglobin|hemoglobin|гемоглобин|hb)(?: \((?:hgb|hb)\))?$/,
  /^(?:h(?:ä|ae)mato[kc]rit|hematocrit|гематокрит)(?: \(hct\))?$/,
  /^(?:leu[ck]ozyten|leukocytes|white blood cells|лейкоциты)(?: \(wbc\))?$/,
  /^(?:thrombozyten|platelets|тромбоциты)(?: \(plt\))?$/,
  /^(?:mcv|mean corpuscular volume(?: \(mcv\))?)$/,
  /^(?:mch(?: \(hbe\))?|mean corpuscular ha?emoglobin(?: \(mch\))?)$/,
  /^(?:mchc|mean corpuscular ha?emoglobin concentration(?: \(mchc\))?)$/,
  /^(?:erythrozytenverteilungsbreite|rdw(?:-cv)?|red cell distribution width(?: \(rdw-cv\))?)$/,
  /^(?:neutrophile(?: granulozyten)?|neutrophils?(?: \(neu [#%]\))?|нейтрофилы)$/,
  /^(?:eosinophile(?: granulozyten)?|eosinophils?(?: \(eos [#%]\))?|эозинофилы)$/,
  /^(?:basophile(?: granulozyten)?|basophils?(?: \(bas [#%]\))?|базофилы)$/,
  /^(?:lymphozyten|lymphocytes?(?: \(lym [#%]\))?|лимфоциты)$/,
  /^(?:monozyten|monocytes?(?: \(mon [#%]\))?|моноциты)$/,
  /^(?:prothrombinzeit \(quick\)|quick|протромбин по квику)$/,
  /^(?:inr(?: \(internat\. normal\. ratio\))?|мно(?: \(inr\))?)$/,
  /^(?:a?ptt(?: \(part\. thromboplastinzeit\))?|ачтв)$/,
  /^(?:d-dimere?|d-димер|д-димер)$/,
  /^(?:natrium|sodium|натрий)$/,
  /^(?:kalium|potassium|калий)$/,
  /^(?:calcium|kalzium|кальций)$/,
  /^(?:magnesium|магний)$/,
  /^(?:chlorid|chloride|хлориды)$/,
  /^(?:kreatinin|creatinine|креатинин)$/,
  /^(?:harnstoff|urea|мочевина)$/,
  /^(?:harns(?:ä|ae)ure|uric acid|мочевая кислота)$/,
  /^(?:e?gfr(?: \(ckd[ -]epi(?:-formel| 2009)?\))?|скорость клубочковой фильтрации \(ckd-epi, расчётная\))$/,
  /^hba1c(?: %| \((?:ifcc|ngsp)\))?$/,
  /^(?:glu[ck]ose|глюкоза)$/,
  /^(?:cholesterin,? gesamt|gesamtcholesterin|cholesterin|(?:total )?cholesterol|общий холестерин)$/,
  /^(?:ldl(?:-cholesterin)?|low density lipoproteins?|лпнп)$/,
  /^(?:hdl(?:-cholesterin)?|high density lipoproteins?|лпвп)$/,
  /^non[- ]hdl[- ]cholester(?:in|ol)(?: calculation)?$/,
  /^(?:triglyceride|triglycerides|триглицериды)$/,
  /^(?:lp ?\(a\)|lipoprotein ?\(a\))$/,
  /^(?:got(?: \(asat\))?|asat|ast|aspartate aminotransferase ast|аст)$/,
  /^(?:gpt(?: \(alat\))?|alat|alt|alanine aminotransferase alt|алт)$/,
  /^(?:gamma-gt|ggt|gamma-glutamyltransferase ggt|ггт)$/,
  /^(?:ap(?: \(alkalische phosphatase\))?|alkalische phosphatase|alkaline phosphatase(?: alp)?|щелочная фосфатаза)$/,
  /^(?:bilirubin(?: total|,? gesamt)?|билирубин общий)$/,
  /^(?:eiwei(?:ß|ss),? gesamt|gesamteiwei(?:ß|ss)|total protein|общий белок)$/,
  /^(?:ck(?: \(creatinkinase\))?|(?:total )?creatine kinase ck)$/,
  /^(?:homocystein|homocysteine|гомоцистеин)$/,
  /^(?:tsh|ттг)$/,
  /^(?:ft3|free t3|freies t3|свободный т3|свободный t3)$/,
  /^(?:ft4|free t4|freies t4|свободный т4|свободный t4)$/,
  /^(?:eisen|(?:serum )?iron|железо)$/,
  /^(?:ferritin|ферритин)$/,
  /^(?:transferrin|трансферрин)$/,
  /^(?:crp|c-rea[ck]tive[sr]? protein(?: crp)?|с-реактивный белок)$/,
  /^(?:vitamin b12|витамин b12|витамин в12)$/,
  /^(?:25-oh-vitamin d|vitamin d(?: \(25-oh\))?|витамин d(?: \(25-oh\))?)$/,
  /^(?:fols(?:ä|ae)ure|folic acid|фолиевая кислота)$/,
  /^(?:testosteron(?:,? gesamt)?|testosterone)$/,
  /^(?:shbg|sex hormone binding globulin(?: \(shbg\))?)$/,
  /^(?:fai|free androgen index(?: - fai)?)$/,
  /^(?:lh|luteinizing hormone)$/,
  /^(?:cortisol|кортизол)$/,
  /^(?:tpsa|psa gesamt|пса общий)$/,
  /^(?:zink|zinc|цинк)$/,
];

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
    const at = SAME.findIndex((pattern) => pattern.test(key));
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
