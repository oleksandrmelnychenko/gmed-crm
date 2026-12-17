import type { ComponentProps, ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiRequestError } from "@/lib/api";
import type { VideoCallParticipant } from "@/lib/video-call/api";
import { videoCallStaffTexts, videoCallTexts } from "@/lib/video-call/texts";

import { mountElement } from "./test-react-mount";
import { VideoCallAddParticipant, addRefusal } from "./video-call-add-participant";
import { VideoCallOverlayView } from "./video-call-overlay";
import type { PeoplePickerSelection } from "./video-call-people-picker";
import { ME, makeCall, makeScreen } from "./video-call-test-fixtures";

vi.mock("react", async (importOriginal) => {
  const actual = await importOriginal<typeof import("react")>();
  const { wrapReactHooks } = await import("./test-react-mount");
  return wrapReactHooks(actual);
});

vi.mock("@base-ui/react/button", () => ({
  Button: ({ children, ...props }: ComponentProps<"button">) => <button {...props}>{children}</button>,
}));

vi.mock("lucide-react", () => {
  const icon = (name: string) => (props: ComponentProps<"svg">) => <svg data-icon={name} {...props} />;
  return Object.fromEntries(
    [
      "CheckIcon",
      "ChevronDownIcon",
      "Circle",
      "LoaderCircle",
      "Lock",
      "Mic",
      "MicOff",
      "Minimize2",
      "MonitorOff",
      "MonitorUp",
      "MessageSquare",
      "NotebookPen",
      "Ellipsis",
      "PhoneOff",
      "Settings2",
      "Square",
      "UserPlus",
      "Video",
      "VideoOff",
      "Volume2",
      "X",
    ].map((name) => [name, icon(name)]),
  );
});

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    useLang: () => ({ lang: "ru" as const, t: actual.t("ru") }),
  };
});

const toastErrorMock = vi.hoisted(() => vi.fn<(text: string) => void>());

vi.mock("@/components/ui/toast", () => ({
  toast: { error: toastErrorMock, info: vi.fn(), success: vi.fn() },
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: { open?: boolean; children?: ReactNode }) => (open ? <div data-dialog-open="true">{children}</div> : null),
  DialogContent: ({ children, className }: ComponentProps<"div">) => <div className={className}>{children}</div>,
  DialogTitle: ({ children, className }: { children?: ReactNode; className?: string }) => <h2 className={className}>{children}</h2>,
}));

const latestPickerProps = vi.hoisted(() => ({
  current: null as null | {
    refused: string[];
    notice?: string | null;
    onSubmit(selection: PeoplePickerSelection): void;
  },
}));

vi.mock("./video-call-people-picker", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./video-call-people-picker")>();
  return {
    ...actual,
    VideoCallPeoplePicker: (props: {
      refused: string[];
      notice?: string | null;
      onSubmit(selection: PeoplePickerSelection): void;
    }) => {
      latestPickerProps.current = props;
      return <div data-testid="add-participant-picker" />;
    },
  };
});

/** Synthetic people only: me, an interpreter without the patient, and the patient I try to add. */
const CALL = makeCall({
  kind: "group",
  patient_id: null,
  participants: [
    { user_id: ME, name: "Testa Muster", role: "patient_manager", is_staff: true, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
    { user_id: "u-int", name: "Dora Dolmetsch", role: "interpreter", is_staff: true, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
    { user_id: "u-col", name: "Clara Kollegin", role: "billing", is_staff: true, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
  ],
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

describe("addRefusal", () => {
  it("a_refusal_about_someone_already_in_the_call_is_named", () => {
    const ru = addRefusal(["u-int"], "u-patient", CALL, videoCallStaffTexts("ru"));
    // The picked person is marked; the participant is named from the call the adder sees.
    expect(ru.refused).toEqual(["u-patient", "u-int"]);
    expect(ru.notice).toBe("Нельзя добавить, пока в звонке: Dora Dolmetsch");

    const two = addRefusal(["u-patient", "u-int", "u-col"], "u-patient", CALL, videoCallStaffTexts("de"));
    expect(two.refused).toEqual(["u-patient", "u-int", "u-col"]);
    expect(two.notice).toBe("Nicht möglich, solange im Anruf: Dora Dolmetsch, Clara Kollegin");
  });

  it("a_refusal_of_only_the_picked_person_needs_no_notice", () => {
    const only = addRefusal(["u-patient"], "u-patient", CALL, videoCallStaffTexts("ru"));
    expect(only).toEqual({ refused: ["u-patient"], notice: null });
    // An id the adder cannot see is never named.
    expect(addRefusal(["u-unknown"], "u-patient", CALL, videoCallStaffTexts("ru")).notice).toBeNull();
  });
});

describe("VideoCallAddParticipant stateful behavior", () => {
  it("toasts_refusal_when_addParticipant_rejects_after_dialog_unmounts", async () => {
    const pending = deferred<void>();
    const actions = { addParticipant: vi.fn(() => pending.promise) };
    const onClose = vi.fn();

    const root = mountElement(
      <VideoCallAddParticipant
        open
        onClose={onClose}
        call={CALL}
        actions={actions}
        texts={videoCallTexts("ru")}
        staffTexts={videoCallStaffTexts("ru")}
        lang="ru"
      />,
    );
    expect(latestPickerProps.current).not.toBeNull();
    latestPickerProps.current!.onSubmit({
      userIds: ["u-patient"],
      patientId: "p-1",
      portalUserId: "u-patient",
      portalHasPatientChoice: false,
    });

    // Close dialog before the POST answers -> AddParticipantForm unmounts.
    root.rerender(
      <VideoCallAddParticipant
        open={false}
        onClose={onClose}
        call={CALL}
        actions={actions}
        texts={videoCallTexts("ru")}
        staffTexts={videoCallStaffTexts("ru")}
        lang="ru"
      />,
    );

    pending.reject(
      apiError(403, { error: "Forbidden", code: "video_call_invitees_not_allowed", refused_user_ids: ["u-int"] }),
    );
    await flush();

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock).toHaveBeenCalledWith("Нельзя добавить, пока в звонке: Dora Dolmetsch");

    // A video_call_ended refusal after unmount stays silent (ended notice already explains it).
    toastErrorMock.mockReset();
    const endedPending = deferred<void>();
    actions.addParticipant.mockReturnValueOnce(endedPending.promise);
    root.rerender(
      <VideoCallAddParticipant
        open
        onClose={onClose}
        call={CALL}
        actions={actions}
        texts={videoCallTexts("ru")}
        staffTexts={videoCallStaffTexts("ru")}
        lang="ru"
      />,
    );
    latestPickerProps.current!.onSubmit({
      userIds: ["u-other"],
      patientId: null,
      portalUserId: null,
      portalHasPatientChoice: false,
    });
    root.unmount();

    endedPending.reject(apiError(409, { error: "Conflict", code: "video_call_ended" }));
    await flush();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("closes_the_add_participant_dialog_for_good_when_mayAdd_becomes_false", async () => {
    const fivePeople: VideoCallParticipant[] = Array.from({ length: 5 }, (_, n) => ({
      user_id: n === 0 ? ME : `u-${n}`,
      name: n === 0 ? "Testa Muster" : `Kollegin ${n}`,
      role: "patient_manager",
      is_staff: true,
      state: "present",
      invited_by: ME,
      invited_at: "2026-12-13T10:00:00Z",
    }));
    const sixPeople: VideoCallParticipant[] = [
      ...fivePeople,
      {
        user_id: "u-5",
        name: "Kollegin 5",
        role: "billing",
        is_staff: true,
        state: "invited",
        invited_by: ME,
        invited_at: "2026-12-13T10:01:00Z",
      },
    ];

    const openScreen = makeScreen({ view: "expanded", call: makeCall({ kind: "group", participants: fivePeople }) });
    const root = mountElement(<VideoCallOverlayView screen={openScreen} now={61_000} />);

    // Open «Добавить участника».
    const addBtn = root.find((el) => el.type === "button" && el.props["aria-label"] === "Добавить участника");
    expect(addBtn).toBeDefined();
    (addBtn!.props.onClick as () => void)();
    await vi.waitFor(() => {
      expect(root.find((el) => el.props["data-testid"] === "add-participant-picker")).toBeDefined();
    });

    // Call reaches 6 participants -> mayAdd becomes false -> dialog closes.
    const fullScreen = makeScreen({ view: "expanded", call: makeCall({ kind: "group", participants: sixPeople }) });
    root.rerender(<VideoCallOverlayView screen={fullScreen} now={61_000} />);
    expect(root.find((el) => el.props["data-testid"] === "add-participant-picker")).toBeUndefined();

    // Even if someone later declines (mayAdd returns to true), the dialog stays closed.
    root.rerender(<VideoCallOverlayView screen={openScreen} now={61_000} />);
    expect(root.find((el) => el.props["data-testid"] === "add-participant-picker")).toBeUndefined();
    root.unmount();
  });
});
