import { describe, expect, it } from "vitest";

import { crossingOf, sideOf, sliceAtSamePlace, type SlicePlane } from "./slice-geometry";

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
    expect(sliceAtSamePlace([axial(0), null, axial(8), axial(20)], axial(11))).toBe(2);
    expect(sliceAtSamePlace([axial(0)], sagittal)).toBeNull();
  });

  it("names the sides of the body", () => {
    expect(sideOf([1, 0, 0])).toBe("L");
    expect(sideOf([0, -1, 0])).toBe("A");
    expect(sideOf([0.3, 0.9, -0.4])).toBe("PFL");
  });
});
