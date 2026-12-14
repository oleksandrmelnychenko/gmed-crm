import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

// base-ui's own routine that a modal dialog runs on every other child of
// <body> (FloatingFocusManager: `markOthers(inside, { ariaHidden: modal })`).
// It is not in the package's exports, so it is loaded by its file.
import { markOthers } from "../../../node_modules/@base-ui/react/floating-ui-react/utils/markOthers.mjs";

import { IncomingVideoCallView } from "./incoming-video-call";
import {
  VIDEO_CALL_FLOATING_ROOT_PROPS,
  VIDEO_CALL_FLOATING_Z_INDEX,
  VideoCallFloatingRoot,
} from "./video-call-layer";
import { VideoCallMiniWindowView } from "./video-call-mini-window";
import { ME, PEER, makeCall, makeScreen } from "./video-call-test-fixtures";
import kitDialogSource from "../ui/dialog.tsx?raw";
import kitSheetSource from "../ui/sheet.tsx?raw";

const clicks = vi.hoisted(() => new Map<string, () => void>());

vi.mock("@/components/ui/button", () => ({
  Button: ({ children, onClick, ...props }: ComponentProps<"button">) => {
    const name = props["aria-label"];
    if (name && onClick) clicks.set(name, () => onClick({} as never));
    return <button {...props}>{children}</button>;
  },
}));

// ---------------------------------------------------------------------------
// A small DOM: enough of `Element` for base-ui's `markOthers` (children,
// parentNode, contains, attributes, `[aria-live]` lookup), built from the
// layer's real markup.

class FakeElement {
  parentNode: FakeElement | null = null;
  children: FakeElement[] = [];
  private attrs = new Map<string, string>();
  ownerDocument: { body: FakeElement };
  readonly nodeName: string;

  constructor(nodeName: string, doc?: { body: FakeElement }) {
    this.nodeName = nodeName;
    this.ownerDocument = doc ?? { body: this };
  }

  append(child: FakeElement) {
    child.parentNode = this;
    child.ownerDocument = this.ownerDocument;
    for (const nested of child.descendants()) nested.ownerDocument = this.ownerDocument;
    this.children.push(child);
    return child;
  }
  getAttribute(name: string) {
    return this.attrs.has(name) ? (this.attrs.get(name) as string) : null;
  }
  setAttribute(name: string, value: string) {
    this.attrs.set(name, value);
  }
  removeAttribute(name: string) {
    this.attrs.delete(name);
  }
  hasAttribute(name: string) {
    return this.attrs.has(name);
  }
  contains(other: FakeElement | null) {
    for (let node = other; node; node = node.parentNode) if (node === this) return true;
    return false;
  }
  descendants(): FakeElement[] {
    return this.children.flatMap((child) => [child, ...child.descendants()]);
  }
  querySelectorAll(selector: string) {
    const name = /^\[([\w-]+)\]$/.exec(selector)?.[1];
    if (!name) throw new Error(`unsupported selector ${selector}`);
    return this.descendants().filter((node) => node.hasAttribute(name));
  }
}

const VOID = new Set(["br", "hr", "img", "input", "meta", "link", "source", "track", "wbr", "area", "base", "col", "embed", "param"]);

/** Parses React's static markup (well formed) into fake elements. */
function parseInto(parent: FakeElement, html: string) {
  const stack = [parent];
  const tag = /<\/?([a-zA-Z][\w-]*)((?:\s+[\w:-]+(?:="[^"]*")?)*)\s*(\/?)>/g;
  for (let match = tag.exec(html); match; match = tag.exec(html)) {
    const [whole, name, rawAttrs, selfClosing] = match;
    if (whole.startsWith("</")) {
      stack.pop();
      continue;
    }
    const element = new FakeElement(name.toUpperCase());
    for (const attr of rawAttrs.matchAll(/([\w:-]+)(?:="([^"]*)")?/g)) {
      element.setAttribute(attr[1], attr[2] ?? "");
    }
    stack[stack.length - 1].append(element);
    if (!selfClosing && !VOID.has(name.toLowerCase())) stack.push(element);
  }
}

function hiddenFromUse(element: FakeElement): boolean {
  for (let node: FakeElement | null = element; node; node = node.parentNode) {
    if (node.getAttribute("aria-hidden") === "true" || node.hasAttribute("inert")) return true;
  }
  return false;
}

function button(root: FakeElement, name: string): FakeElement {
  const found = root.descendants().find((node) => node.nodeName === "BUTTON" && node.getAttribute("aria-label") === name);
  if (!found) throw new Error(`no button ${name}`);
  return found;
}

const RINGING = makeCall({ id: "call-9", state: "ringing", initiator_user_id: ME });

/** The page with an open kit dialog: app root, the call's floating root, the dialog's portal. */
function pageWithOpenDialog(floatingRootProps: Record<string, string>) {
  const body = new FakeElement("BODY");
  const app = body.append(new FakeElement("DIV"));
  app.setAttribute("id", "root");
  parseInto(app, '<header><button aria-label="Benachrichtigungen">x</button></header><main><form><input name="note"/></form></main>');

  // The call's floating layer, as the layer renders it (in the browser: a portal into <body>).
  const ringing = makeScreen({ phase: "idle", call: null, tiles: [], connectedAt: null, incoming: [RINGING] }, { meId: PEER, isStaff: false, portal: true, lang: "de" });
  const connected = makeScreen({}, { lang: "de" });
  const floating = body.append(new FakeElement("DIV"));
  for (const [key, value] of Object.entries(floatingRootProps)) floating.setAttribute(key, value);
  parseInto(
    floating,
    renderToStaticMarkup(
      <>
        <IncomingVideoCallView screen={ringing} />
        <VideoCallMiniWindowView screen={connected} />
      </>,
    ),
  );

  // A kit dialog's portal: base-ui's internal backdrop, the kit overlay, the popup.
  const portal = body.append(new FakeElement("DIV"));
  portal.setAttribute("data-base-ui-portal", "");
  const internalBackdrop = portal.append(new FakeElement("DIV"));
  internalBackdrop.setAttribute("data-base-ui-inert", "");
  portal.append(new FakeElement("DIV")).setAttribute("data-slot", "dialog-overlay");
  const popup = portal.append(new FakeElement("DIV"));
  popup.setAttribute("role", "dialog");
  parseInto(popup, '<form><input name="title"/><button aria-label="Speichern">Speichern</button></form>');

  // What FloatingFocusManager does for a modal popup.
  const cleanups = [
    markOthers([popup, portal] as never, { ariaHidden: true, mark: false }),
    markOthers([popup, portal] as never),
  ];
  return { body, app, floating, cleanups };
}

let cleanups: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of cleanups) cleanup();
  cleanups = [];
  clicks.clear();
});

describe("VideoCallLayer above an open dialog", () => {
  it("an_incoming_call_and_leave_stay_usable_above_an_open_dialog", () => {
    const page = pageWithOpenDialog(VIDEO_CALL_FLOATING_ROOT_PROPS);
    cleanups = page.cleanups;

    // The dialog hid the page behind it …
    expect(page.app.getAttribute("aria-hidden")).toBe("true");
    expect(hiddenFromUse(button(page.app, "Benachrichtigungen"))).toBe(true);
    // … but not the incoming card's «Annehmen» nor the mini window's «Verlassen».
    expect(hiddenFromUse(button(page.floating, "Annehmen"))).toBe(false);
    expect(hiddenFromUse(button(page.floating, "Ablehnen"))).toBe(false);
    expect(hiddenFromUse(button(page.floating, "Verlassen"))).toBe(false);
    expect(page.floating.getAttribute("aria-live")).toBe("off");
  });

  it("without the floating root the dialog would hide the leave button", () => {
    const page = pageWithOpenDialog({});
    cleanups = page.cleanups;
    expect(hiddenFromUse(button(page.floating, "Verlassen"))).toBe(true);
  });

  it("the floating root renders the layer's own props", () => {
    const html = renderToStaticMarkup(<VideoCallFloatingRoot><span>x</span></VideoCallFloatingRoot>);
    expect(html).toBe('<div aria-live="off" data-overlay-interaction-root="" data-overlay-floating-window="" data-video-call-floating=""><span>x</span></div>');
  });

  it("sits above every dialog and sheet layer of the kit", () => {
    const kit = [kitDialogSource, kitSheetSource].join("\n");
    const layers = [...kit.matchAll(/(?:^|[\s"'`])z-(?:(\d+)|\[(\d+)\])/g)].map((match) => Number(match[1] ?? match[2]));
    expect(layers.length).toBeGreaterThan(0);
    expect(Math.max(...layers)).toBeLessThan(VIDEO_CALL_FLOATING_Z_INDEX);

    const card = renderToStaticMarkup(
      <IncomingVideoCallView screen={makeScreen({ phase: "idle", call: null, tiles: [], incoming: [RINGING] })} />,
    );
    const mini = renderToStaticMarkup(<VideoCallMiniWindowView screen={makeScreen()} />);
    for (const html of [card, mini]) {
      expect(html).toContain(`z-[${VIDEO_CALL_FLOATING_Z_INDEX}]`);
    }
  });

  it("answer and leave receive their click", () => {
    const ringing = makeScreen({ phase: "idle", call: null, tiles: [], connectedAt: null, incoming: [RINGING] });
    renderToStaticMarkup(<IncomingVideoCallView screen={ringing} />);
    clicks.get("Ответить")?.();
    expect(ringing.actions.openPrejoin).toHaveBeenCalledWith("call-9");

    const connected = makeScreen();
    renderToStaticMarkup(<VideoCallMiniWindowView screen={connected} />);
    clicks.get("Выйти")?.();
    expect(connected.actions.leave).toHaveBeenCalledTimes(1);
    expect(connected.actions.endForAll).not.toHaveBeenCalled();
  });
});
