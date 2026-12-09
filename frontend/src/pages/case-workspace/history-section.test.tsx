import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { HistorySection } from "./history-section";

const state = vi.hoisted(() => ({
  lang: "ru" as "ru" | "de",
  history: [
    {
      id: "h-1",
      section: "diagnosis",
      created_at: "2026-12-09T10:00:00Z",
      changed_by: "u-1",
      changed_by_name: "Anna Muster",
      changed_by_role: "patient_manager",
    },
    {
      id: "h-2",
      section: "medication",
      created_at: "2026-12-09T11:00:00Z",
      changed_by: "u-2",
      changed_by_name: "Ben Tech",
      changed_by_role: "it_admin",
    },
    {
      id: "h-3",
      section: "allergies",
      created_at: "2026-12-09T12:00:00Z",
      changed_by: "u-3",
      changed_by_name: "Clara Lead",
      changed_by_role: "teamlead_interpreter",
    },
  ],
}));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => state.lang,
    useLang: () => ({
      lang: state.lang,
      t: actual.t(state.lang),
      setLang: () => {},
    }),
  };
});

vi.mock("./context", () => ({
  useCaseWorkspace: () => ({
    detail: {
      version_count: state.history.length,
      history: state.history,
    },
  }),
}));

describe("HistorySection role labels (QA T2-26)", () => {
  beforeEach(() => {
    state.lang = "ru";
  });

  it("renders localized RU and DE role labels instead of raw role slugs", () => {
    const ruHtml = renderToStaticMarkup(<HistorySection />);
    expect(ruHtml).toContain("Менеджер пациентов");
    expect(ruHtml).toContain("IT-администратор");
    expect(ruHtml).toContain("Тимлид сотрудников");
    expect(ruHtml).not.toContain("patient_manager");
    expect(ruHtml).not.toContain("it_admin");
    expect(ruHtml).not.toContain("teamlead_interpreter");

    state.lang = "de";
    const deHtml = renderToStaticMarkup(<HistorySection />);
    expect(deHtml).toContain("Patientenmanager");
    expect(deHtml).toContain("IT-Admin");
    expect(deHtml).toContain("Teamlead Mitarbeitende");
    expect(deHtml).not.toContain("patient_manager");
    expect(deHtml).not.toContain("it_admin");
    expect(deHtml).not.toContain("teamlead_interpreter");
  });
});
