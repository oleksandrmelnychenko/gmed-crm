import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";

const mockAuth = {
  user: null as null | {
    id: string;
    role: string;
    portal_mode?: "lead" | "patient" | null;
    patients?: Array<{
      id: string;
      name: string;
      has_active_subscription?: boolean;
      subscription_paused?: boolean;
    }>;
  },
};

vi.mock("@/lib/auth", () => ({
  useAuth: () => mockAuth,
}));

vi.mock("@/lib/nav-state", () => ({
  useNavState: () => ({ collapsed: true, compactViewport: true, toggle: vi.fn(), close: vi.fn() }),
}));

vi.mock("@/lib/use-nav-counters", () => ({
  useNavCounters: () => ({ chatUnread: 3, newLeads: 0 }),
}));

vi.mock("@/lib/portal-patient-context", () => ({
  usePortalPatientId: () => "patient-1",
}));

import {
  isVisualViewportShrunkByKeyboard,
  PatientMobileTabbar,
  subscribeVirtualKeyboardOpen,
  type VirtualKeyboardEnv,
} from "./patient-mobile-tabbar";

function renderTabbar(props: { hidden?: boolean; initialPath?: string } = {}) {
  return renderToStaticMarkup(
    <MemoryRouter initialEntries={[props.initialPath ?? "/"]}>
      <PatientMobileTabbar hidden={props.hidden} />
    </MemoryRouter>,
  );
}

describe("PatientMobileTabbar", () => {
  it("renders a role=toolbar (never a <nav> landmark) for full patients with subscribed chat", () => {
    mockAuth.user = {
      id: "user-1",
      role: "patient",
      portal_mode: "patient",
      patients: [{ id: "patient-1", name: "Anna", has_active_subscription: true }],
    };

    const html = renderTabbar();

    expect(html).toContain('role="toolbar"');
    expect(html).toContain('data-testid="patient-mobile-tabbar"');
    expect(html).not.toContain("<nav");
    expect(html).toContain('href="/appointments"');
    expect(html).toContain('href="/documents"');
    expect(html).toContain('href="/chat"');
    expect(html).toContain(">3<");
    expect(html).toContain('data-testid="patient-tabbar-menu"');
  });

  it("renders a dialog-triggering lock button for chat when the patient has no active tariff", () => {
    mockAuth.user = {
      id: "user-2",
      role: "patient",
      portal_mode: "patient",
      patients: [{ id: "patient-1", name: "Anna", has_active_subscription: false }],
    };

    const html = renderTabbar();

    expect(html).toContain('aria-haspopup="dialog"');
    expect(html).not.toContain('href="/chat"');
  });

  it("does not render for lead cabinet users", () => {
    mockAuth.user = {
      id: "lead-1",
      role: "patient",
      portal_mode: "lead",
      patients: [],
    };

    expect(renderTabbar()).toBe("");
  });

  it("does not render for staff users or when explicitly hidden", () => {
    mockAuth.user = {
      id: "staff-1",
      role: "ceo",
    };
    expect(renderTabbar()).toBe("");

    mockAuth.user = {
      id: "user-1",
      role: "patient",
      portal_mode: "patient",
      patients: [{ id: "patient-1", name: "Anna", has_active_subscription: true }],
    };
    expect(renderTabbar({ hidden: true })).toBe("");
  });
});

function createKeyboardHarness(initial: { innerHeight?: number; vvHeight?: number; vvScale?: number; coarse?: boolean } = {}) {
  let innerHeight = initial.innerHeight ?? 844;
  let activeElement: EventTarget | null = null;
  let nextFrameId = 1;
  const frames = new Map<number, () => void>();
  const vvListeners = new Set<() => void>();
  const docListeners = {
    focusin: new Set<(event: { target: EventTarget | null; relatedTarget?: EventTarget | null }) => void>(),
    focusout: new Set<(event: { target: EventTarget | null; relatedTarget?: EventTarget | null }) => void>(),
  };

  const vv = {
    height: initial.vvHeight ?? innerHeight,
    scale: initial.vvScale ?? 1,
    addEventListener: (_type: "resize", listener: () => void) => {
      vvListeners.add(listener);
    },
    removeEventListener: (_type: "resize", listener: () => void) => {
      vvListeners.delete(listener);
    },
  };

  const env: VirtualKeyboardEnv = {
    getInnerHeight: () => innerHeight,
    matchMedia: () => ({ matches: initial.coarse ?? true }),
    visualViewport: vv,
    requestAnimationFrame: (callback) => {
      const id = nextFrameId++;
      frames.set(id, callback);
      return id;
    },
    cancelAnimationFrame: (handle) => {
      frames.delete(handle);
    },
    document: {
      getActiveElement: () => activeElement,
      addEventListener: (type, listener) => {
        docListeners[type].add(listener);
      },
      removeEventListener: (type, listener) => {
        docListeners[type].delete(listener);
      },
    },
  };

  const states: boolean[] = [];
  const unsubscribe = subscribeVirtualKeyboardOpen(env, (open) => {
    states.push(open);
  });

  return {
    vv,
    states,
    latest: () => states[states.length - 1],
    setInnerHeight: (value: number) => {
      innerHeight = value;
    },
    setActiveElement: (node: EventTarget | null) => {
      activeElement = node;
    },
    fireResize: () => {
      vvListeners.forEach((listener) => listener());
    },
    fireFocusIn: (target: EventTarget | null) => {
      activeElement = target;
      docListeners.focusin.forEach((listener) => listener({ target }));
    },
    fireFocusOut: (target: EventTarget | null, relatedTarget: EventTarget | null = null) => {
      activeElement = relatedTarget;
      docListeners.focusout.forEach((listener) => listener({ target, relatedTarget }));
    },
    flushFrames: () => {
      const pending = Array.from(frames.values());
      frames.clear();
      pending.forEach((cb) => cb());
    },
    unsubscribe,
  };
}

describe("PatientMobileTabbar virtual keyboard detection", () => {
  it("ignores pinch-zoom when evaluating visualViewport height shrinkage", () => {
    expect(isVisualViewportShrunkByKeyboard(844, { height: 500, scale: 1.5 })).toBe(false);
    expect(isVisualViewportShrunkByKeyboard(844, { height: 500, scale: 1.05 })).toBe(false);
    expect(isVisualViewportShrunkByKeyboard(844, { height: 500, scale: 1 })).toBe(true);

    const harness = createKeyboardHarness({ innerHeight: 844, vvHeight: 844, vvScale: 1 });
    expect(harness.latest()).toBe(false);

    // Pinch-zooming to 1.6x shrinks visualViewport.height by >130px but must NOT hide the tabbar.
    harness.vv.scale = 1.6;
    harness.vv.height = 527;
    harness.fireResize();
    expect(harness.latest()).toBe(false);

    harness.unsubscribe();
  });

  it("clears keyboardOpen when Android Back dismisses the keyboard without blurring the input", () => {
    const textInput = { tagName: "INPUT", type: "text" } as unknown as EventTarget;
    const harness = createKeyboardHarness({ innerHeight: 844, vvHeight: 844, vvScale: 1, coarse: true });

    // Tapping a text field on a coarse-pointer device opens the keyboard.
    harness.fireFocusIn(textInput);
    expect(harness.latest()).toBe(true);

    // Keyboard shrinks visualViewport.
    harness.vv.height = 510;
    harness.fireResize();
    expect(harness.latest()).toBe(true);

    // Android Back hides the keyboard: visualViewport returns to full height while
    // activeElement remains on the text input.
    harness.vv.height = 844;
    harness.fireResize();
    expect(harness.latest()).toBe(false);

    harness.unsubscribe();
  });

  it("defers focusout evaluation cleanly and keeps keyboard open when moving directly between text fields", () => {
    const firstInput = { tagName: "INPUT", type: "text" } as unknown as EventTarget;
    const secondInput = { tagName: "TEXTAREA" } as unknown as EventTarget;
    const harness = createKeyboardHarness({ innerHeight: 844, vvHeight: 844, vvScale: 1, coarse: true });

    harness.fireFocusIn(firstInput);
    expect(harness.latest()).toBe(true);

    // Moving focus directly to another text entry element keeps keyboardOpen true without flicker.
    harness.fireFocusOut(firstInput, secondInput);
    expect(harness.latest()).toBe(true);

    // Blurring to non-input clears keyboardOpen once the deferred animation frame runs.
    harness.fireFocusOut(secondInput, null);
    expect(harness.latest()).toBe(true);
    harness.flushFrames();
    expect(harness.latest()).toBe(false);

    harness.unsubscribe();
  });
});
