import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

const mockAuthUser = {
  user: { id: "staff-1", role: "patient_manager" } as null | { id: string; role: string },
};

vi.mock("@/lib/i18n", () => ({
  useLang: () => ({ lang: "de" as const }),
}));

vi.mock("@/lib/auth", () => ({
  useOptionalAuthUser: () => mockAuthUser.user,
}));

import { DetachDocumentButton } from "./detach-document-button";
import {
  clampFloatingPosition,
  clampFloatingTop,
  DEFAULT_FLOATING_TOP,
  FLOATING_VIEWPORT_MARGIN,
  FloatingDocumentViewerPanel,
  isCompactFloatingViewport,
  widthBesideForm,
} from "./floating-document-viewer";

const tx = (ru: string, de: string) => de || ru;

function renderPanel(props: Partial<Parameters<typeof FloatingDocumentViewerPanel>[0]> = {}) {
  return renderToStaticMarkup(
    <FloatingDocumentViewerPanel
      title="Befund.pdf"
      page={{ index: 0, total: 3 }}
      busy={false}
      onPage={vi.fn()}
      onClose={vi.fn()}
      tx={tx}
      {...props}
    >
      <div>Preview body</div>
    </FloatingDocumentViewerPanel>,
  );
}

describe("FloatingDocumentViewer viewport helpers", () => {
  it("selects docked compact mode on narrow phones and short landscape viewports", () => {
    expect(isCompactFloatingViewport({ width: 360, height: 800 })).toBe(true);
    expect(isCompactFloatingViewport({ width: 375, height: 667 })).toBe(true);
    expect(isCompactFloatingViewport({ width: 390, height: 844 })).toBe(true);
    expect(isCompactFloatingViewport({ width: 767, height: 1024 })).toBe(true);
    expect(isCompactFloatingViewport({ width: 844, height: 390 })).toBe(true);
    expect(isCompactFloatingViewport({ width: 768, height: 520 })).toBe(true);

    expect(isCompactFloatingViewport({ width: 768, height: 521 })).toBe(false);
    expect(isCompactFloatingViewport({ width: 768, height: 1024 })).toBe(false);
    expect(isCompactFloatingViewport({ width: 1024, height: 768 })).toBe(false);
    expect(isCompactFloatingViewport({ width: 1440, height: 900 })).toBe(false);
  });

  it("clamps drag bounds so the right edge and Close button never slide off-screen", () => {
    const viewport = { width: 1280, height: 800 };
    const panel = { width: 672, headerHeight: 52 };

    const farRight = clampFloatingPosition({ x: 1200, y: 100 }, panel, viewport);
    expect(farRight.x).toBe(1280 - 672 - FLOATING_VIEWPORT_MARGIN);
    expect(farRight.x + panel.width).toBeLessThanOrEqual(viewport.width - FLOATING_VIEWPORT_MARGIN);

    const farLeft = clampFloatingPosition({ x: -400, y: 100 }, panel, viewport);
    expect(farLeft.x).toBe(FLOATING_VIEWPORT_MARGIN);

    const farBottom = clampFloatingPosition({ x: 200, y: 950 }, panel, viewport);
    expect(farBottom.y).toBe(800 - 52 - FLOATING_VIEWPORT_MARGIN);
    expect(farBottom.y + panel.headerHeight).toBeLessThanOrEqual(viewport.height - FLOATING_VIEWPORT_MARGIN);

    const farTop = clampFloatingPosition({ x: 200, y: -60 }, panel, viewport);
    expect(farTop.y).toBe(FLOATING_VIEWPORT_MARGIN);
  });

  it("re-clamps floating position on tablet/browser orientation and resize changes", () => {
    const panel = { width: 672, headerHeight: 52 };

    const landscapePos = clampFloatingPosition({ x: 344, y: 200 }, panel, { width: 1024, height: 768 });
    expect(landscapePos.x).toBe(344);

    const afterPortraitRotate = clampFloatingPosition(landscapePos, panel, { width: 768, height: 1024 });
    expect(afterPortraitRotate.x).toBe(768 - 672 - FLOATING_VIEWPORT_MARGIN);
    expect(afterPortraitRotate.x + panel.width).toBeLessThanOrEqual(768 - FLOATING_VIEWPORT_MARGIN);

    const portraitLowPos = clampFloatingPosition({ x: 40, y: 940 }, panel, { width: 768, height: 1024 });
    expect(portraitLowPos.y).toBe(940);

    const afterLandscapeRotate = clampFloatingPosition(portraitLowPos, panel, { width: 1024, height: 768 });
    expect(afterLandscapeRotate.y).toBe(768 - 52 - FLOATING_VIEWPORT_MARGIN);
    expect(afterLandscapeRotate.y + panel.headerHeight).toBeLessThanOrEqual(768 - FLOATING_VIEWPORT_MARGIN);
  });

  it("keeps the right edge accessible even when the panel temporarily exceeds viewport width", () => {
    const clamped = clampFloatingPosition(
      { x: 50, y: DEFAULT_FLOATING_TOP },
      { width: 700, headerHeight: 52 },
      { width: 600, height: 800 },
    );
    expect(clamped.x + 700).toBe(600 - FLOATING_VIEWPORT_MARGIN);
    expect(clampFloatingTop(DEFAULT_FLOATING_TOP, 800, 52)).toBe(DEFAULT_FLOATING_TOP);
  });
});

describe("FloatingDocumentViewerPanel markup", () => {
  it("docks inside safe-area insets on compact viewports without CSS resize or right:16 clipping", () => {
    const html = renderPanel({ initialCompact: true });

    expect(html).toContain('data-testid="lead-document-floating-viewer"');
    expect(html).toContain('data-floating-mode="docked"');
    expect(html).toContain("data-overlay-interaction-root");
    expect(html).toContain("data-overlay-floating-window");
    expect(html).toContain("top-[max(0.5rem,var(--safe-area-top))]");
    expect(html).toContain("bottom-[max(0.5rem,var(--safe-area-bottom))]");
    expect(html).toContain("left-[max(0.5rem,var(--safe-area-left))]");
    expect(html).toContain("right-[max(0.5rem,var(--safe-area-right))]");
    expect(html).toContain("var(--vvh,100dvh)");
    expect(html).toContain("cursor-default");
    expect(html).not.toContain("70vh");
    expect(html).not.toContain("resize");
    expect(html).not.toContain("right:16");
    expect(html).toContain("overscroll-contain");
    expect(html).toContain("[-webkit-overflow-scrolling:touch]");
  });

  it("uses visual viewport height, pointer-fine resize, and touch-friendly header buttons in floating mode", () => {
    const html = renderPanel({ initialCompact: false });

    expect(html).toContain('data-floating-mode="floating"');
    expect(html).toContain("h-[min(calc(var(--vvh,100dvh)*0.7),44rem)]");
    expect(html).not.toContain("70vh");
    expect(html).toContain("pointer-fine:resize");
    expect(html).toContain("cursor-move");
    expect(html).toContain("overscroll-contain [-webkit-overflow-scrolling:touch]");

    const touchButtonMatches = html.match(
      /min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0/g,
    );
    expect(touchButtonMatches).toHaveLength(3);
  });
});

describe("DetachDocumentButton", () => {
  it("renders touch-friendly sizing for staff users and hides for patients", () => {
    mockAuthUser.user = { id: "staff-1", role: "patient_manager" };
    const staffHtml = renderToStaticMarkup(
      <DetachDocumentButton documentId="doc-1" title="Arztbrief.pdf" />,
    );
    expect(staffHtml).toContain('data-testid="document-preview-detach"');
    expect(staffHtml).toContain(
      "min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0",
    );

    mockAuthUser.user = { id: "patient-1", role: "patient" };
    const patientHtml = renderToStaticMarkup(
      <DetachDocumentButton documentId="doc-1" title="Arztbrief.pdf" />,
    );
    expect(patientHtml).toBe("");
  });
});

describe("window beside an open form", () => {
  it("takes the free space to the right of the form and leaves wide or tight screens alone", () => {
    expect(widthBesideForm(976, 1440)).toBe(440);
    expect(widthBesideForm(1216, 1920)).toBeNull();
    expect(widthBesideForm(900, 1024)).toBeNull();
    expect(widthBesideForm(null, 1440)).toBeNull();
  });
});
