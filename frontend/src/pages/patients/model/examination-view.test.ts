import { describe, expect, it } from "vitest";

import type { ClinicalExamination } from "@/pages/patients/data/patient-clinical";

import { examinationChoices, examinationOrgans, examinationType, keepStoredOrder, viewExaminations } from "./examination-view";

const exam = (title: string, performed_on: string | null = null, more: Partial<ClinicalExamination> = {}) =>
  ({ title, performed_on, kind: null, status: "final", result: null, note: null, doctor_title: null, doctor_name: null, provider_name: null, ...more }) as ClinicalExamination;
const all = { search: "", type: null, organ: null };
const none = () => [];

const list = [
  exam("Sonographie der Schilddrüse vom 12.05.2025", "2025-05-12", { doctor_name: "Muster B", provider_name: "Praxis Nord" }),
  exam("Abdomensonographie", "2023-10-24", { doctor_name: "Muster A" }),
  exam("Schilddrüsensonographie vom 29.10.2025", "2025-10-29", { doctor_name: "Muster B" }),
  exam("Endokrinologische Untersuchung und Beratung", "2025-10-29"),
  exam("MRT des Kopfes"),
];

describe("examinations", () => {
  it("reads type and organ from the title", () => {
    expect(list.map((item) => examinationType(item))).toEqual(["sonography", "sonography", "sonography", "exam", "mri"]);
    expect(examinationOrgans(list[2])).toEqual(["thyroid"]);
    expect(examinationType(exam("Kontrolle", null, { kind: "histology" }))).toBe("histology");
    expect(examinationType(exam("Lymphknotendonographie"))).toBe("sonography");
    expect(examinationType(exam("Notiz"))).toBe("other");
  });

  it("knows the types and words of the office", () => {
    const directory = [{ id: "type_1", name_de: "Kapillaroskopie", name_ru: "Капилляроскопия", words: ["kapillar"] }];
    const own = exam("Kapillaroskopie der Finger");
    expect(examinationType(own, directory)).toBe("type_1");
    expect(viewExaminations([own], all, "type", "ru", none, directory).groups?.[0].label).toBe("Капилляроскопия (1)");
  });

  it("shows all ultrasounds of the thyroid", () => {
    const shown = viewExaminations(list, { search: "", type: "sonography", organ: "thyroid" }, "newest", "ru", none);
    expect(shown.items.map((item) => item.performed_on)).toEqual(["2025-10-29", "2025-05-12"]);
    expect(viewExaminations(list, { ...all, search: "узи щитовидной" }, "newest", "ru", none).items).toHaveLength(2);
  });

  it("sorts by date, without a date last", () => {
    expect(viewExaminations(list, all, "newest", "ru", none).items.at(-1)?.title).toBe("MRT des Kopfes");
    expect(viewExaminations(list, all, "oldest", "ru", none).items[0].title).toBe("Abdomensonographie");
  });

  it("groups by doctor and names what is missing last", () => {
    const { groups } = viewExaminations(list, all, "doctor", "ru", none);
    expect(groups?.map((group) => group.label)).toEqual(["Muster A (1)", "Muster B (2)", "Не указано (2)"]);
  });

  it("offers types and organs in use", () => {
    expect(examinationChoices(list).types[0]).toEqual(["sonography", 3]);
    expect(examinationChoices(list).organs[0]).toEqual(["thyroid", 2]);
  });
});

describe("keepStoredOrder", () => {
  const stored = [{ n: 1 }, { n: 2 }, { n: 3 }, { n: 4 }];
  const shown = [stored[2], stored[0]];

  it("changes, removes and adds without moving the rest", () => {
    expect(keepStoredOrder(stored, shown, [shown[0], { n: 10 }]).map((item) => item.n)).toEqual([10, 2, 3, 4]);
    expect(keepStoredOrder(stored, shown, [shown[1]]).map((item) => item.n)).toEqual([1, 2, 4]);
    expect(keepStoredOrder(stored, shown, [...shown, { n: 5 }]).map((item) => item.n)).toEqual([1, 2, 3, 4, 5]);
  });
});
