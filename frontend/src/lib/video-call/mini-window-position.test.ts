import { describe, expect, it } from "vitest";

import { clampMiniWindowPosition } from "./mini-window-position";

const VIEWPORT = { width: 1280, height: 800 };
const SIZE = { width: 240, height: 135 };

describe("clampMiniWindowPosition", () => {
  it("keeps a position that is inside", () => {
    expect(clampMiniWindowPosition({ x: 300, y: 200 }, VIEWPORT, SIZE, 8)).toEqual({ x: 300, y: 200 });
  });

  it("pulls a window past any edge back inside with the margin", () => {
    expect(clampMiniWindowPosition({ x: -50, y: -10 }, VIEWPORT, SIZE, 8)).toEqual({ x: 8, y: 8 });
    expect(clampMiniWindowPosition({ x: 5000, y: 5000 }, VIEWPORT, SIZE, 8)).toEqual({ x: 1280 - 240 - 8, y: 800 - 135 - 8 });
  });

  it("puts the window at the margin when the viewport is smaller than it", () => {
    expect(clampMiniWindowPosition({ x: 100, y: 100 }, { width: 200, height: 100 }, SIZE, 8)).toEqual({ x: 8, y: 8 });
  });

  it("rounds to whole pixels", () => {
    expect(clampMiniWindowPosition({ x: 10.6, y: 20.2 }, VIEWPORT, SIZE, 8)).toEqual({ x: 11, y: 20 });
  });
});
