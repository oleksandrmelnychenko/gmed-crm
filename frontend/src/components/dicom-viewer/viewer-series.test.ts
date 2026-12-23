import { describe, expect, it } from "vitest";

import type { ImagingSeries } from "./imaging-api";
import { seriesOfStudy } from "./viewer-series";

const names = { series: "Серия", images: "Снимков", film: "Кадров", report: "Заключение" };
const of = (...series: Partial<ImagingSeries>[]) => seriesOfStudy({
  id: "s", study_date: null, description: null, institution: null,
  series: series.map((item, index) => ({ id: `r${index}`, series_number: index + 1, modality: "CT", description: null, body_part: null, instance_ids: [], ...item })),
}, names, (id) => `/file/${id}`);

describe("seriesOfStudy", () => {
  it("keeps slices one stack", () => {
    const [stack] = of({ instance_ids: ["a", "b"], frame_counts: [1, 1] });
    expect(stack).toMatchObject({ id: "r0", label: "Серия 1", detail: "CT · Снимков: 2", imageIds: ["wadouri:/file/a", "wadouri:/file/b"] });
  });

  it("lets every film of an ultrasound stand on its own", () => {
    const result = of({ modality: "US", description: "Schilddrüse", instance_ids: ["a", "b", "c"], frame_counts: [1, 3, 2] });
    expect(result.map((item) => [item.label, item.imageIds.length, Boolean(item.film)])).toEqual([
      ["Schilddrüse", 1, false], ["Schilddrüse · 1", 3, true], ["Schilddrüse · 2", 2, true],
    ]);
    expect(result[1].imageIds[2]).toBe("wadouri:/file/b?frame=3");
  });

  it("offers a report as a document and drops empty series", () => {
    expect(of({}, { modality: "DOC", instance_ids: ["p"] })).toEqual([
      { id: "r1:p", label: "Заключение", detail: "Заключение", modality: "DOC", imageIds: [], documentUrl: "/file/p" },
    ]);
  });
});
