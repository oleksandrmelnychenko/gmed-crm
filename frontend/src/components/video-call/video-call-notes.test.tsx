import type { ComponentProps } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { callNotes } from "@/lib/video-call/call-notes-store";
import { videoCallStaffTexts } from "@/lib/video-call/texts";

import { mountElement, type MountedRoot } from "./test-react-mount";
import { useCallScreen } from "./use-call-screen";
import { VideoCallNotesWindow } from "./video-call-notes";
import { makeCall, makeScreen, makeSnapshot, ME } from "./video-call-test-fixtures";

vi.mock("react", async (importOriginal) => {
  const { wrapReactHooks } = await import("./test-react-mount");
  return wrapReactHooks(await importOriginal<typeof import("react")>());
});
vi.mock("lucide-react", () => ({ X: () => null, Check: () => null, NotebookPen: () => null }));
vi.mock("@/components/ui/button", () => ({ Button: (props: ComponentProps<"button">) => <button {...props} /> }));
vi.mock("@/components/ui/dirty-dismiss-confirm-dialog", () => ({
  DirtyDismissConfirmDialog: ({ open, onConfirm }: { open: boolean; onConfirm: () => void }) =>
    open ? <button aria-label="discard" onClick={onConfirm} /> : null,
}));
vi.mock("@/lib/auth", () => ({ useAuth: () => ({ user: { id: userId } }) }));
vi.mock("@/lib/i18n", () => ({ useLang: () => ({ lang: "de", t: {} }) }));
vi.mock("@/lib/portal-i18n", () => ({ usePortalLang: () => ({ portalLang: "de" }) }));
vi.mock("@/pages/patient-lead/lead-cabinet-language", () => ({ useLeadCabinetLang: () => "de" }));
vi.mock("./video-call-provider", () => ({ useVideoCall: () => ({ ...screen, enabled: true }) }));
vi.mock("./use-window-drag", () => ({ useWindowDrag: () => ({}) }));
vi.mock("@/lib/video-call/api", async (original) => ({
  ...await original<typeof import("@/lib/video-call/api")>(),
  fetchVideoCallDetails: async () => ({ notes: "personal" }),
  updateVideoCallMetadata: (...args: unknown[]) => save(...args),
}));

const save = vi.fn();
const labels = videoCallStaffTexts("de");
let userId = ME;
let screen = makeScreen();
let root: MountedRoot | undefined;

beforeEach(async () => {
  vi.stubGlobal("window", Object.assign(new EventTarget(), { setTimeout, clearTimeout }));
  vi.stubGlobal("document", new EventTarget());
  userId = ME;
  screen = makeScreen({ call: makeCall() });
  save.mockReset().mockResolvedValue({ notes: "edited" });
  await callNotes.open({ callId: "call-1", userId, name: "Test", patientId: null });
});

afterEach(() => {
  root?.unmount();
  root = undefined;
  callNotes.discard();
  vi.unstubAllGlobals();
});

function click(label: string) {
  const button = root?.find((el) => el.props["aria-label"] === label);
  (button?.props.onClick as () => void)();
}

describe("personal notes window", () => {
  it("hides the old text immediately on an account switch", () => {
    root = mountElement(<VideoCallNotesWindow />);
    expect(root.find((el) => el.type === "textarea")?.props.value).toBe("personal");
    userId = "other";
    root.rerender(<VideoCallNotesWindow />);
    expect(root.find((el) => el.type === "textarea")).toBeUndefined();
  });

  it("warns about closing the tab only while a save is outstanding", async () => {
    root = mountElement(<VideoCallNotesWindow />);
    const canUnload = () => window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
    expect(canUnload()).toBe(true);
    callNotes.setText("edited");
    expect(canUnload()).toBe(false);
    await callNotes.flush();
    expect(canUnload()).toBe(true);
  });

  it("saves on Escape without propagating it to the call", async () => {
    root = mountElement(<VideoCallNotesWindow />);
    callNotes.setText("edited");
    const stopPropagation = vi.fn();
    const window = root.find((el) => el.props["data-testid"] === "video-call-notes");
    (window?.props.onKeyDown as (event: unknown) => void)({
      key: "Escape", preventDefault: vi.fn(), stopPropagation, nativeEvent: {},
    });
    expect(stopPropagation).toHaveBeenCalledOnce();
    await vi.waitFor(() => expect(callNotes.getSnapshot()).toBeNull());
    expect(save).toHaveBeenCalledExactlyOnceWith("call-1", { notes: "edited", notes_base: "personal" });
  });

  it("keeps the draft when close fails and requires explicit discard", async () => {
    save.mockRejectedValue(new TypeError("offline"));
    root = mountElement(<VideoCallNotesWindow />);
    callNotes.setText("edited");
    click(labels.close);
    await vi.waitFor(() => expect(callNotes.getSnapshot()?.save).toBe("failed"));
    click(labels.close);
    expect(callNotes.getSnapshot()?.text).toBe("edited");
    click("discard");
    expect(callNotes.getSnapshot()).toBeNull();
  });

  it.each(["leave", "endForAll"] as const)("never applies a delayed %s to a new call", async (how) => {
    function Controls() {
      const call = useCallScreen();
      return <button onClick={call?.actions[how]} />;
    }
    callNotes.setText("edited");
    root = mountElement(<Controls />);
    const button = root.find((el) => el.type === "button");
    const finishing = (button?.props.onClick as () => Promise<void>)();
    expect(save).toHaveBeenCalledOnce();
    vi.mocked(screen.actions.getSnapshot).mockReturnValue(makeSnapshot({ call: makeCall({ id: "new" }) }));
    await finishing;
    expect(screen.actions[how]).not.toHaveBeenCalled();
  });
});
