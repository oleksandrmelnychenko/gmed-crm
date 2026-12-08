import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import {
  clampZoomScale,
  computePinchZoom,
  DOUBLE_TAP_MAX_DELAY_MS,
  DOUBLE_TAP_MAX_DISTANCE_PX,
  isSingleTouchTap,
  isTouchDoubleTap,
  MAX_ZOOM_SCALE,
  MIN_ZOOM_SCALE,
  pointerDistance,
  pointerMidpoint,
  resolveImageTouchAction,
  TAP_MAX_DURATION_MS,
  TAP_MAX_MOVE_PX,
  ZoomableImage,
} from "./zoomable-image";

const tx = (ru: string, de: string) => de || ru;

describe("ZoomableImage gesture helpers", () => {
  it("clamps zoom scale cleanly to [MIN_ZOOM_SCALE, MAX_ZOOM_SCALE]", () => {
    expect(clampZoomScale(0.25)).toBe(MIN_ZOOM_SCALE);
    expect(clampZoomScale(1)).toBe(1);
    expect(clampZoomScale(2.5)).toBe(2.5);
    expect(clampZoomScale(12)).toBe(MAX_ZOOM_SCALE);
    expect(clampZoomScale(Number.NaN)).toBe(MIN_ZOOM_SCALE);
    expect(clampZoomScale(Number.POSITIVE_INFINITY)).toBe(MIN_ZOOM_SCALE);
  });

  it("computes pointer distance and midpoint accurately", () => {
    expect(pointerDistance({ x: 0, y: 0 }, { x: 30, y: 40 })).toBe(50);
    expect(pointerMidpoint({ x: 10, y: 20 }, { x: 50, y: 100 })).toEqual({ x: 30, y: 60 });
  });

  it("computes 2-finger pinch zoom anchored to the pinch midpoint and clamps bounds", () => {
    // Spread fingers to 2x distance around point (150, 100) from scale=1, scroll=(0, 0).
    const zoomedIn = computePinchZoom({
      initialScale: 1,
      initialDistance: 100,
      currentDistance: 200,
      anchorContentX: 150,
      anchorContentY: 100,
      midpointRelativeX: 150,
      midpointRelativeY: 100,
    });
    expect(zoomedIn).toEqual({ scale: 2, scrollLeft: 150, scrollTop: 100 });

    // Simultaneous 2-finger pan right by 30px and down by 20px shifts scroll accordingly.
    const pannedPinch = computePinchZoom({
      initialScale: 1,
      initialDistance: 100,
      currentDistance: 200,
      anchorContentX: 150,
      anchorContentY: 100,
      midpointRelativeX: 180,
      midpointRelativeY: 120,
    });
    expect(pannedPinch).toEqual({ scale: 2, scrollLeft: 120, scrollTop: 80 });

    // Clamps at MAX_ZOOM_SCALE.
    const clampedMax = computePinchZoom({
      initialScale: 4,
      initialDistance: 50,
      currentDistance: 200,
      anchorContentX: 100,
      anchorContentY: 100,
      midpointRelativeX: 100,
      midpointRelativeY: 100,
    });
    expect(clampedMax.scale).toBe(MAX_ZOOM_SCALE);

    // Pinches inward below 1x clamp cleanly to 1x and reset scroll offsets to 0.
    const clampedMin = computePinchZoom({
      initialScale: 1.5,
      initialDistance: 200,
      currentDistance: 50,
      anchorContentX: 100,
      anchorContentY: 100,
      midpointRelativeX: 100,
      midpointRelativeY: 100,
    });
    expect(clampedMin).toEqual({ scale: MIN_ZOOM_SCALE, scrollLeft: 0, scrollTop: 0 });

    // Zero initial distance safely preserves initial scale without NaN.
    const zeroDist = computePinchZoom({
      initialScale: 2,
      initialDistance: 0,
      currentDistance: 120,
      anchorContentX: 100,
      anchorContentY: 100,
      midpointRelativeX: 100,
      midpointRelativeY: 100,
    });
    expect(zeroDist.scale).toBe(2);
    expect(Number.isFinite(zeroDist.scrollLeft)).toBe(true);
  });

  it("sets touch-action to none while zoomed or pinching, and pan-x pan-y at 1x single-pointer", () => {
    expect(resolveImageTouchAction(1, 0)).toBe("pan-x pan-y");
    expect(resolveImageTouchAction(1, 1)).toBe("pan-x pan-y");
    expect(resolveImageTouchAction(1, 2)).toBe("none");
    expect(resolveImageTouchAction(1.25, 0)).toBe("none");
    expect(resolveImageTouchAction(2.5, 1)).toBe("none");
    expect(resolveImageTouchAction(2.5, 2)).toBe("none");
  });

  it("detects valid single touch taps and double-taps within time and distance thresholds", () => {
    const start = { x: 120, y: 200, time: 1000 };
    expect(isSingleTouchTap(start, { x: 120 + TAP_MAX_MOVE_PX, y: 200, time: 1000 + TAP_MAX_DURATION_MS })).toBe(true);
    expect(isSingleTouchTap(start, { x: 120 + TAP_MAX_MOVE_PX + 1, y: 200, time: 1050 })).toBe(false);
    expect(isSingleTouchTap(start, { x: 120, y: 200, time: 1000 + TAP_MAX_DURATION_MS + 1 })).toBe(false);

    const firstTap = { x: 120, y: 200, time: 1050 };
    expect(isTouchDoubleTap(null, firstTap)).toBe(false);
    expect(
      isTouchDoubleTap(firstTap, {
        x: 120 + DOUBLE_TAP_MAX_DISTANCE_PX,
        y: 200,
        time: 1050 + DOUBLE_TAP_MAX_DELAY_MS,
      }),
    ).toBe(true);
    expect(
      isTouchDoubleTap(firstTap, {
        x: 120,
        y: 200,
        time: 1050 + DOUBLE_TAP_MAX_DELAY_MS + 1,
      }),
    ).toBe(false);
    expect(
      isTouchDoubleTap(firstTap, {
        x: 120 + DOUBLE_TAP_MAX_DISTANCE_PX + 1,
        y: 200,
        time: 1200,
      }),
    ).toBe(false);
  });
});

describe("ZoomableImage markup", () => {
  it("renders pan-x pan-y touch-action at 1x, overscroll containment, and touch-friendly zoom controls", () => {
    const html = renderToStaticMarkup(
      <ZoomableImage src="blob:test-image" alt="Laborbefund" tx={tx} />,
    );

    expect(html).toContain('data-testid="lead-document-image-viewer"');
    expect(html).toContain("[touch-action:pan-x_pan-y]");
    expect(html).toContain("touch-action:pan-x pan-y");
    expect(html).toContain("overscroll-contain");
    expect(html).toContain(">100%<");

    // Minus, Plus, and Fit-to-window buttons all expose 40px / 44px touch targets with desktop fine-pointer compaction.
    const touchButtonMatches = html.match(
      /min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0/g,
    );
    expect(touchButtonMatches).toHaveLength(3);
  });
});
