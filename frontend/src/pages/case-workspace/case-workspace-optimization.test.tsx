import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

const workspaceState = vi.hoisted(() => ({
  caseId: "case-1",
  canEdit: true,
  clinicalDiagnoses: [
    {
      kind: "main",
      label: "Hypertonie",
      icd_code: "I10",
      specialization_ids: ["spec-cardio"],
      diagnosed_on: "2026-10-01",
    },
    {
      kind: "main",
      label: "Hypertonie",
      icd_code: "I10",
      specialization_ids: ["spec-cardio"],
      diagnosed_on: "2026-10-01",
    },
  ],
  clinicalExaminations: [],
  clinicalNarratives: [],
}));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => "de" as const,
    useLang: () => ({ lang: "de" as const, t: actual.t("de"), setLang: () => {} }),
  };
});

vi.mock("./context", () => ({
  useCaseWorkspace: () => workspaceState,
}));

import { CaseItemList } from "./case-item-list";
import { SpecializationDiagnosesSection } from "./specialization-diagnoses-section";
import { publishCaseSpecializations } from "./subject-store";

describe("case-workspace optimization & isolation", () => {
  it("does not invoke formContent while CaseItemList editor sheet is closed", () => {
    const formContent = vi.fn(() => <div>Form body</div>);
    const markup = renderToStaticMarkup(
      <CaseItemList
        title="Befunde"
        items={[
          { id: "item-1", title: "Befund A" },
          { id: "item-2", title: "Befund B" },
        ]}
        blankItem={{ id: "", title: "" }}
        cloneItem={(item) => ({ ...item })}
        isValid={(item) => Boolean(item.title.trim())}
        save={async () => true}
        busy={false}
        sectionError=""
        canEdit
        sheetTitle={{ create: "Neu anlegen", edit: "Bearbeiten" }}
        emptyTitle="Leer"
        addFirstLabel="Neu"
        missingPrimaryMessage="Fehlt"
        cardContent={(item) => <span>{item.title}</span>}
        formContent={formContent}
      />,
    );

    expect(markup).toContain("Befund A");
    expect(markup).toContain("Befund B");
    expect(markup).toContain("[content-visibility:auto]");
    expect(formContent).not.toHaveBeenCalled();
  });

  it("lazy-loads specialty and patient record sections in CaseWorkspace index", () => {
    const indexSource = readFileSync(resolve(__dirname, "index.tsx"), "utf8");
    expect(indexSource).toContain('import("./cardiology-section")');
    expect(indexSource).toContain('import("./patient-record-sections")');
    expect(indexSource).toContain('import("./specialization-diagnoses-section")');
    expect(indexSource).not.toMatch(/^import .*from "\.\/cardiology-section"/m);
    expect(indexSource).not.toMatch(/^import .*from "\.\/patient-record-sections"/m);
  });

  it("renders SpecializationDiagnosesSection safely with SSR snapshots, deduplicated keys, and content-visibility", () => {
    publishCaseSpecializations("case-1", [
      {
        id: "spec-cardio",
        code: "cardiology",
        name_de: "Kardiologie",
        name_ru: "Кардиология",
      } as Parameters<typeof publishCaseSpecializations>[1][number],
    ]);
    const markup = renderToStaticMarkup(
      <SpecializationDiagnosesSection specializationId="spec-cardio" />,
    );
    expect(markup).toContain("I10");
    expect(markup).toContain("[content-visibility:auto]");
    expect(markup.match(/Hypertonie/g)).toHaveLength(2);
  });
});
