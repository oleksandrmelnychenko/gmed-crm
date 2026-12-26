import type { LabAnalyteUse } from "@/pages/patients/data/lab-categories-store";
import {
  LAB_CATEGORY_IDS,
  labAnalyteKey,
  labAnalyteKind,
  labCategoryName,
  labCategoryOf,
  type LabCategoryDecisions,
} from "@/pages/patients/model/lab-categories";
import type { LabAliases } from "@/pages/patients/model/lab-names";

export interface LabAnalyteNode {
  key: string;
  name: string;
  /** A unit and heading that lead to this category, for the choice of another. */
  unit: string | null;
  panel: string | null;
  units: string[];
  /** What the documents call the section this analyte stands in. */
  headings: string[];
  /** Other names joined with this one. */
  aliases: string[];
  results: number;
}

export interface LabCategoryNode {
  key: string;
  label: string | null;
  analytes: LabAnalyteNode[];
}

/** Category → its analytes, from what stands in all patient cards. */
export function buildLabAnalyteTree(
  uses: readonly LabAnalyteUse[],
  decisions: LabCategoryDecisions,
  lang: "ru" | "de",
  search = "",
  aliases: LabAliases = new Map(),
): LabCategoryNode[] {
  const joined = new Map<string, string[]>();
  // Of the names the program knows only those some document uses are worth showing.
  const used = new Set(uses.map((use) => labAnalyteKey(use.document_analyte_name ?? "")));
  const written = new Map(uses.map((use) => [labAnalyteKey(use.document_analyte_name ?? ""), use.document_analyte_name?.trim()]));
  for (const alias of aliases.values()) {
    if (alias.built_in && !used.has(alias.alias_key)) continue;
    const key = labAnalyteKey(alias.target_name);
    joined.set(key, [...(joined.get(key) ?? []), written.get(alias.alias_key) || alias.alias_name]);
  }
  const query = search.trim().toLowerCase();
  const nodes = new Map<string, LabCategoryNode>(LAB_CATEGORY_IDS.map((id) => [id, { key: id, label: labCategoryName(id, lang), analytes: [] }]));
  // Headings nobody assigned yet are one list of open decisions.
  const open: LabCategoryNode = { key: "", label: null, analytes: [] };
  const analytes = new Map<string, LabAnalyteNode>();
  for (const use of uses) {
    const category = labCategoryOf(use, lang, decisions);
    const target = nodes.get(category.key) ?? open;
    const key = `${target.key}|${labAnalyteKind(use)}|${labAnalyteKey(use.analyte_name)}`;
    let analyte = analytes.get(key);
    if (!analyte) {
      const others = joined.get(labAnalyteKey(use.analyte_name)) ?? [];
      if (query && ![use.analyte_name, ...others].some((name) => name.toLowerCase().includes(query))) continue;
      analyte = { key, name: use.analyte_name.trim(), unit: use.unit, panel: use.panel, units: [], headings: [], aliases: others, results: 0 };
      analytes.set(key, analyte);
      target.analytes.push(analyte);
    }
    analyte.results += use.result_count;
    const unit = use.unit?.trim();
    const heading = use.panel?.trim();
    if (unit && !analyte.units.includes(unit)) analyte.units.push(unit);
    if (heading && !analyte.headings.includes(heading)) analyte.headings.push(heading);
  }
  const list = [...(open.analytes.length ? [open] : []), ...nodes.values()];
  for (const node of list) node.analytes.sort((a, b) => a.name.localeCompare(b.name));
  return query ? list.filter((node) => node.analytes.length > 0) : list;
}
