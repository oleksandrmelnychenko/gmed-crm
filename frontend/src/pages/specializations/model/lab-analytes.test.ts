import { expect, it } from "vitest";

import { labCategoryDecisions } from "@/pages/patients/model/lab-categories";

import { buildLabAnalyteTree } from "./lab-analytes";

const use = (analyte_name: string, unit: string, panel: string | null, result_count = 1) => ({ analyte_name, unit, panel, result_count });

it("gathers an analyte from different headings under one category", () => {
  const uses = [use("AP (Alkalische Phosphatase)", "U/l", "Leberwerte", 2), use("AP (Alkalische Phosphatase)", "U/l", "Enzyme"), use("AP (Alkalische Phosphatase)", "U/l", null), use("Sonderwert", "x", "Extra")];
  const tree = buildLabAnalyteTree(uses, new Map(), "de");
  expect(tree[0]).toMatchObject({ key: "", analytes: [{ name: "Sonderwert", headings: ["Extra"] }] });
  expect(tree.find((node) => node.key === "liver")!.analytes).toMatchObject([{ results: 4, headings: ["Leberwerte", "Enzyme"] }]);

  const moved = buildLabAnalyteTree(uses, labCategoryDecisions([{ analyte_key: "sonderwert", kind: "amount", category: "hormones" }]), "de");
  expect(moved[0].key).not.toBe("");
  expect(moved.find((node) => node.key === "hormones")!.analytes.map((analyte) => analyte.name)).toEqual(["Sonderwert"]);
  expect(buildLabAnalyteTree(uses, new Map(), "de", "alk").map((node) => node.key)).toEqual(["liver"]);
});
