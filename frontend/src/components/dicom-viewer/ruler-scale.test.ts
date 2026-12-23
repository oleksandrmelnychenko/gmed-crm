import { describe, expect, it } from "vitest";

import { lengthInMillimetres, lengthText, rulerScaleOf, scaleBarOf, type ScaleHeader } from "./ruler-scale";

const area = {
  RegionLocationMinX0: 0, RegionLocationMaxX1: 100, RegionLocationMinY0: 0, RegionLocationMaxY1: 100,
  PhysicalDeltaX: 0.01, PhysicalDeltaY: -0.01, PhysicalUnitsXDirection: 3, PhysicalUnitsYDirection: 3,
};

function header(Modality: string, fields: Omit<ScaleHeader, "Modality"> = {}): ScaleHeader {
  return { Modality, ...fields };
}

describe("ruler scale", () => {
  it("measures slices by their pixel spacing, rows first", () => {
    const scale = rulerScaleOf(header("CT", { PixelSpacing: [0.5, 0.25] }))!;
    expect(scale.approximate).toBe(false);
    expect(lengthInMillimetres(scale, [10, 10], [50, 10])).toBe(10);
    expect(lengthInMillimetres(scale, [10, 10], [10, 50])).toBe(20);
  });

  it("calls an X-ray and the overview of a CT approximate", () => {
    expect(rulerScaleOf(header("CT", { PixelSpacing: [1, 1], ImageType: ["ORIGINAL", "PRIMARY", "LOCALIZER"] }))?.approximate).toBe(true);
    expect(rulerScaleOf(header("DX", { ImagerPixelSpacing: [0.2, 0.2] }))).toEqual({ x: 0.2, y: 0.2, approximate: true });
  });

  it("takes the magnification of an X-ray out where the file states it", () => {
    const at = { ImagerPixelSpacing: [0.3, 0.3], DistanceSourceToDetector: 1200, DistanceSourceToPatient: 800 };
    expect(rulerScaleOf(header("XA", at))?.x).toBeCloseTo(0.2);
    expect(rulerScaleOf(header("MG", { ImagerPixelSpacing: [0.18, 0.18], EstimatedRadiographicMagnificationFactor: 1.8 }))?.x).toBeCloseTo(0.1);
    expect(rulerScaleOf(header("XA", { ImagerPixelSpacing: [0.3, 0.3] }))).toBeNull();
    expect(rulerScaleOf(header("DX", { ...at, PixelSpacing: [0.25, 0.25] }))?.x).toBe(0.25);
  });

  it("gives no length where the file states no meaningful scale", () => {
    expect(rulerScaleOf(header("CT"))).toBeNull();
    expect(rulerScaleOf(header("DX"))).toBeNull();
    expect(rulerScaleOf(header("SC", { PixelSpacing: [1, 1] }))).toBeNull();
    expect(rulerScaleOf(header("US", { PixelSpacing: [0, 0] }))).toBeNull();
  });

  it("measures ultrasound inside its calibrated area only", () => {
    const scale = rulerScaleOf(header("US", { SequenceOfUltrasoundRegions: [area] }))!;
    expect(lengthInMillimetres(scale, [0, 0], [50, 0])).toBeCloseTo(5);
    expect(lengthInMillimetres(scale, [0, 0], [150, 0])).toBeNull();
  });

  it("keeps the bar beside the image round and within its room", () => {
    expect(scaleBarOf(0.5, 300)).toEqual({ millimetres: 150, pixels: 300 });
    expect(scaleBarOf(0.5, 299)?.millimetres).toBe(100);
    expect(scaleBarOf(0, 300)).toBeNull();
  });

  it("writes the length the way the reader expects it", () => {
    expect(lengthText(23.44, false, { locale: "ru-RU", millimetres: "мм" })).toBe("23,4 мм");
    expect(lengthText(23.44, true, { locale: "en-GB", millimetres: "mm" })).toBe("≈ 23 mm");
  });
});
