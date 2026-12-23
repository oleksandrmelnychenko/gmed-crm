import { describe, expect, it } from "vitest";

import { crossingOf, distanceTo, sideOf, sliceAfterMove, sliceAtSamePlace, sliceThrough, type SlicePlane } from "./slice-geometry";

const axial = (z: number, frame = "f"): SlicePlane => ({ frame, origin: [-100, -100, z], across: [1, 0, 0], down: [0, 1, 0], width: 200, height: 200 });
const sagittal: SlicePlane = { frame: "f", origin: [10, -100, 100], across: [0, 1, 0], down: [0, 0, -1], width: 200, height: 200 };

describe("slice geometry", () => {
  it("draws an axial slice on a sagittal image at its height", () => {
    const line = crossingOf(sagittal, axial(30))!;
    expect(line.map((point) => Math.round(point[2]))).toEqual([30, 30]);
    expect(line.map((point) => Math.round(point[0]))).toEqual([10, 10]);
    expect(line.map((point) => Math.round(point[1])).sort((a, b) => a - b)).toEqual([-100, 100]);
  });

  it("draws nothing for parallel slices, another examination or a slice beside the image", () => {
    expect(crossingOf(axial(0), axial(30))).toBeNull();
    expect(crossingOf(sagittal, axial(30, "other"))).toBeNull();
    expect(crossingOf({ ...sagittal, origin: [500, -100, 100] }, axial(30))).toBeNull();
  });

  it("finds the slice at the same height in a parallel series only", () => {
    expect(sliceAtSamePlace([axial(0), null, axial(8), axial(20)], axial(11))).toEqual({ index: 2, distance: 3 });
    expect(sliceAtSamePlace([axial(0)], sagittal)).toBeNull();
  });

  it("moves a parallel series of another day by the same distance", () => {
    const later = [0, 5, 10, 15, 20].map((z) => axial(z + 300, "later"));
    expect(sliceAfterMove(later, later[1], axial(40), axial(52))?.index).toBe(3);
    expect(sliceAfterMove(later, later[1], axial(40), sagittal)).toBeNull();
    // One millimetre at a time: the thick series follows when the sum reaches it.
    const steps = [41, 42, 43, 44, 45, 46].map((z) => sliceAfterMove(later, later[1], axial(40), axial(z))?.index);
    expect(steps).toEqual([1, 1, 2, 2, 2, 2]);
  });

  it("finds a place in the body in another direction of slices", () => {
    const place = { frame: "f", point: [10, 0, 31] as const };
    expect(sliceThrough([axial(0), axial(30), axial(60)], place)).toEqual({ index: 1, distance: 1 });
    expect(distanceTo(axial(30), place)).toBeCloseTo(1);
    expect(distanceTo(sagittal, place)).toBeCloseTo(0);
    expect(sliceThrough([axial(30, "other")], place)).toBeNull();
    expect(distanceTo(axial(30), { frame: "f", point: [500, 0, 30] })).toBeNull();
  });

  it("names the sides of the body", () => {
    expect(sideOf([1, 0, 0])).toBe("L");
    expect(sideOf([0, -1, 0])).toBe("A");
    expect(sideOf([0.3, 0.9, -0.4])).toBe("PFL");
  });
});
