import type { ComponentProps, ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mountElement } from "@/components/video-call/test-react-mount";
import type { PeoplePickerSelection } from "@/components/video-call/video-call-people-picker";
import { ME, makeSnapshot } from "@/components/video-call/video-call-test-fixtures";
import { ApiRequestError } from "@/lib/api";
import type { VideoCallPhase, VideoCallStore } from "@/lib/video-call/call-store";
import { videoCallStaffTexts, videoCallTexts } from "@/lib/video-call/texts";

import { NewCallDialog } from "./new-call-dialog";

vi.mock("react", async (importOriginal) => {
  const actual = await importOriginal<typeof import("react")>();
  const { wrapReactHooks } = await import("@/components/video-call/test-react-mount");
  return wrapReactHooks(actual);
});

const toastErrorMock = vi.hoisted(() => vi.fn<(text: string) => void>());

vi.mock("@/components/ui/toast", () => ({
  toast: { error: toastErrorMock, info: vi.fn(), success: vi.fn() },
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open?: boolean; children?: ReactNode }) => (open ? <div data-dialog-open="true">{children}</div> : null),
  DialogContent: ({ children }: ComponentProps<"div">) => <div>{children}</div>,
  DialogTitle: ({ children }: { children?: ReactNode }) => <h2>{children}</h2>,
}));

// The harness has no React context; the heading's icon reads one.
vi.mock("@/components/ui/section-heading", () => ({
  SectionHeading: ({ children }: { children?: ReactNode }) => <span>{children}</span>,
}));

const latestPickerProps = vi.hoisted(() => ({
  current: null as null | {
    refused: string[];
    patientRequired: boolean;
    notice?: string | null;
    busy: boolean;
    onSubmit(selection: PeoplePickerSelection): void;
  },
}));

vi.mock("@/components/video-call/video-call-people-picker", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/components/video-call/video-call-people-picker")>();
  return {
    ...actual,
    VideoCallPeoplePicker: (props: {
      refused: string[];
      patientRequired: boolean;
      notice?: string | null;
      busy: boolean;
      onSubmit(selection: PeoplePickerSelection): void;
    }) => {
      latestPickerProps.current = props;
      return <div data-testid="picker" />;
    },
  };
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function apiError(status: number, body: Record<string, unknown>): ApiRequestError {
  return new ApiRequestError("refused", {
    status,
    code: typeof body.error === "string" ? body.error : "http_error",
    body: body as never,
  });
}

const flush = async () => {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
};

afterEach(() => {
  toastErrorMock.mockReset();
  latestPickerProps.current = null;
});

function dialogProps(overrides: {
  open?: boolean;
  phase?: VideoCallPhase;
  onClose?: () => void;
  actions?: Pick<VideoCallStore, "startCall" | "getSnapshot">;
} = {}) {
  return {
    open: overrides.open ?? true,
    onClose: overrides.onClose ?? vi.fn(),
    actions: overrides.actions ?? {
      startCall: vi.fn(() => Promise.resolve()),
      getSnapshot: vi.fn(() => makeSnapshot({ phase: "prejoin" })),
    },
    texts: videoCallTexts("ru"),
    staffTexts: videoCallStaffTexts("ru"),
    lang: "ru" as const,
    loadErrorText: "Произошла ошибка",
    meId: ME,
    phase: overrides.phase ?? "idle",
  };
}

describe("NewCallDialog", () => {
  it("auto_closes_when_phase_leaves_idle_while_open", () => {
    const onClose = vi.fn();
    const props = dialogProps({ open: true, phase: "idle", onClose });
    const root = mountElement(<NewCallDialog {...props} />);
    expect(onClose).not.toHaveBeenCalled();

    // Entering prejoin (e.g. answering an incoming ring) closes the dialog automatically.
    root.rerender(<NewCallDialog {...props} phase="prejoin" />);
    expect(onClose).toHaveBeenCalledTimes(1);

    // Closed dialog does not trigger onClose again on further phase changes.
    root.rerender(<NewCallDialog {...props} open={false} phase="connected" />);
    expect(onClose).toHaveBeenCalledTimes(1);
    root.unmount();
  });

  it("shows_refusal_toast_when_startCall_rejects_after_dialog_unmounts", async () => {
    const pending = deferred<void>();
    const onClose = vi.fn();
    const actions: Pick<VideoCallStore, "startCall" | "getSnapshot"> = {
      startCall: vi.fn(() => pending.promise),
      getSnapshot: vi.fn(() => makeSnapshot({ phase: "idle" })),
    };

    const props = dialogProps({ open: true, phase: "idle", onClose, actions });
    const root = mountElement(<NewCallDialog {...props} />);
    expect(latestPickerProps.current).not.toBeNull();

    latestPickerProps.current!.onSubmit({
      userIds: ["u-2"],
      patientId: null,
      portalUserId: null,
      portalHasPatientChoice: false,
    });
    expect(actions.startCall).toHaveBeenCalledWith({ userIds: ["u-2"], patientId: null });

    // Dialog closes (unmounting NewCallForm) while startCall is still in flight.
    root.rerender(<NewCallDialog {...props} open={false} />);

    pending.reject(
      apiError(403, { error: "Forbidden", code: "video_call_invitees_not_allowed", refused_user_ids: ["u-2"] }),
    );
    await flush();

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock).toHaveBeenCalledWith("Нельзя позвонить");
    root.unmount();
  });

  it("shows_specific_message_toast_when_422_refusal_resolves_after_unmount", async () => {
    const pending = deferred<void>();
    const actions: Pick<VideoCallStore, "startCall" | "getSnapshot"> = {
      startCall: vi.fn(() => pending.promise),
      getSnapshot: vi.fn(() => makeSnapshot({ phase: "idle" })),
    };
    const root = mountElement(<NewCallDialog {...dialogProps({ actions })} />);
    latestPickerProps.current!.onSubmit({
      userIds: ["u-p1", "u-p2"],
      patientId: null,
      portalUserId: "u-p1",
      portalHasPatientChoice: false,
    });
    root.unmount();

    pending.reject(apiError(422, { error: "Unprocessable", code: "video_call_one_patient_only" }));
    await flush();

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock).toHaveBeenCalledWith("В звонке может быть только один пациент");
  });

  it("marks_refused_users_in_picker_while_mounted_and_closes_on_prejoin_success", async () => {
    const onClose = vi.fn();
    const actions: Pick<VideoCallStore, "startCall" | "getSnapshot"> = {
      startCall: vi
        .fn<VideoCallStore["startCall"]>()
        .mockRejectedValueOnce(
          apiError(403, { error: "Forbidden", code: "video_call_invitees_not_allowed", refused_user_ids: ["u-2"] }),
        )
        .mockResolvedValueOnce(undefined),
      getSnapshot: vi.fn(() => makeSnapshot({ phase: "prejoin" })),
    };

    const root = mountElement(<NewCallDialog {...dialogProps({ onClose, actions })} />);
    latestPickerProps.current!.onSubmit({
      userIds: ["u-2"],
      patientId: null,
      portalUserId: null,
      portalHasPatientChoice: false,
    });
    await flush();

    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    expect(latestPickerProps.current!.refused).toEqual(["u-2"]);

    latestPickerProps.current!.onSubmit({
      userIds: ["u-3"],
      patientId: null,
      portalUserId: null,
      portalHasPatientChoice: false,
    });
    await flush();
    expect(onClose).toHaveBeenCalledTimes(1);
    root.unmount();
  });
});
