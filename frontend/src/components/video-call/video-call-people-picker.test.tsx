import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiRequestError } from "@/lib/api";
import type { CallablePerson } from "@/lib/video-call/api";
import { videoCallStaffTexts, videoCallTexts } from "@/lib/video-call/texts";
import type { PickedPerson } from "@/pages/video-calls/model";

import { mountElement, textOf } from "./test-react-mount";
import {
  VideoCallPeoplePicker,
  VideoCallPeoplePickerView,
  callRefusal,
  refusalToast,
  startCallSucceeded,
  type PeoplePickerSelection,
} from "./video-call-people-picker";

vi.mock("react", async (importOriginal) => {
  const actual = await importOriginal<typeof import("react")>();
  const { wrapReactHooks } = await import("./test-react-mount");
  return wrapReactHooks(actual);
});

vi.mock("@base-ui/react/button", () => ({
  Button: ({ children, ...props }: ComponentProps<"button">) => <button {...props}>{children}</button>,
}));

vi.mock("@base-ui/react/input", () => ({
  Input: (props: ComponentProps<"input">) => <input {...props} />,
}));

const fetchCallablePeopleMock = vi.hoisted(() => vi.fn<(search: string) => Promise<CallablePerson[]>>());

vi.mock("@/lib/video-call/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/video-call/api")>();
  return {
    ...actual,
    fetchCallablePeople: fetchCallablePeopleMock,
  };
});

/** Synthetic people only. */
const COLLEAGUES: CallablePerson[] = ["1", "2", "3", "4", "5", "6"].map((n) => ({
  id: `u-${n}`,
  name: `Kollegin ${n}`,
  role: "billing",
  is_staff: true,
}));
const FAMILY: CallablePerson = {
  id: "u-family",
  name: "Probe Elternteil",
  role: "patient",
  is_staff: false,
  shared_patients: [
    { id: "p-uuid-1", name: "Probe Kind Eins", patient_id: "P-0001" },
    { id: "p-uuid-2", name: "Probe Kind Zwei", patient_id: null },
  ],
};
const SINGLE: CallablePerson = {
  id: "u-single",
  name: "Probe Patientin",
  role: "patient",
  is_staff: false,
  shared_patients: [{ id: "p-uuid-3", name: "Probe Patientin", patient_id: "P-0003" }],
};

const pick = (person: CallablePerson): PickedPerson => ({ userId: person.id, isPortal: !person.is_staff, patientId: null });

function render(overrides: Partial<ComponentProps<typeof VideoCallPeoplePickerView>> = {}) {
  return renderToStaticMarkup(
    <VideoCallPeoplePickerView
      mode="many"
      texts={videoCallStaffTexts("ru")}
      lang="ru"
      people={[...COLLEAGUES, FAMILY, SINGLE]}
      selected={[]}
      refused={[]}
      patientRequired={false}
      search=""
      submitLabel="Позвонить"
      busy={false}
      onSearch={vi.fn()}
      onToggle={vi.fn()}
      onPatient={vi.fn()}
      onSubmit={vi.fn()}
      {...overrides}
    />,
  );
}

/** The `<input type="checkbox">` of the row named `name`. */
function checkboxOf(html: string, name: string): string {
  const row = new RegExp(`<label[^>]*>(?:(?!</label>).)*?${name}(?:(?!</label>).)*</label>`, "s").exec(html)?.[0] ?? "";
  return /<input[^>]*type="checkbox"[^>]*>/.exec(row)?.[0] ?? "";
}

function submitButton(html: string, label: string): string {
  return new RegExp(`<button[^>]*>(?:(?!</button>).)*${label}(?:(?!</button>).)*</button>`, "s").exec(html)?.[0] ?? "";
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const flushMicrotasks = async () => {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
};

describe("VideoCallPeoplePickerView", () => {
  it("a_portal_login_with_two_patients_asks_which_patient_and_marks_trigger_aria_invalid", () => {
    const unticked = render();
    expect(unticked).not.toContain('aria-label="Пациент"');

    const ticked = render({ selected: [pick(FAMILY)] });
    expect(ticked).toContain('aria-label="Пациент"');
    expect(ticked).not.toContain('aria-invalid="true"');

    const required = render({ selected: [pick(FAMILY)], patientRequired: true });
    // `aria-invalid="true"` is placed on the SelectField trigger button itself, not on the wrapper div.
    expect(required).toMatch(/<button[^>]*data-slot="select-field-trigger"[^>]*aria-label="Пациент"[^>]*aria-invalid="true"/);
    expect(required).not.toMatch(/<div[^>]*aria-invalid="true"/);

    // One shared patient: nothing to choose.
    expect(render({ selected: [pick(SINGLE)] })).not.toContain('aria-label="Пациент"');
  });

  it("a_refused_person_is_marked_in_words", () => {
    const html = render({ selected: [pick(COLLEAGUES[0]!), pick(FAMILY)], refused: [FAMILY.id] });
    expect(html.match(/Нельзя позвонить/g)?.length).toBe(1);
    const row = new RegExp(`<label[^>]*>(?:(?!</label>).)*Probe Elternteil(?:(?!</label>).)*</label>`, "s").exec(html)?.[0] ?? "";
    expect(row).toContain("Нельзя позвонить");
    expect(render()).not.toContain("Нельзя позвонить");
  });

  it("the_sixth_person_cannot_be_ticked", () => {
    const html = render({ selected: COLLEAGUES.slice(0, 5).map(pick) });
    for (const person of COLLEAGUES.slice(0, 5)) {
      const box = checkboxOf(html, person.name);
      expect(box).toContain("checked");
      expect(box).not.toMatch(/\sdisabled=""/);
    }
    expect(checkboxOf(html, "Kollegin 6")).toMatch(/\sdisabled=""/);
    expect(checkboxOf(html, "Probe Elternteil")).toMatch(/\sdisabled=""/);
  });

  it("a_second_portal_login_cannot_be_ticked", () => {
    const html = render({ selected: [pick(SINGLE)] });
    expect(checkboxOf(html, "Probe Elternteil")).toMatch(/\sdisabled=""/);
    expect(checkboxOf(html, "Kollegin 1")).not.toMatch(/\sdisabled=""/);
    expect(html).toMatch(/<input[^>]*type="search"[^>]*maxLength="100"|<input[^>]*maxLength="100"[^>]*type="search"/);
    // Role words, not codes.
    expect(html).toContain("Бухгалтерия");
    expect(html).toContain("Поиск");
  });

  it("the_call_button_is_filled_and_disabled_without_a_choice", () => {
    const empty = submitButton(render(), "Позвонить");
    expect(empty).toContain('data-variant="default"');
    expect(empty).toMatch(/\sdisabled=""/);

    const chosen = submitButton(render({ selected: [pick(COLLEAGUES[0]!)] }), "Позвонить");
    expect(chosen).toContain('data-variant="default"');
    expect(chosen).not.toMatch(/\sdisabled=""/);

    const busy = submitButton(render({ selected: [pick(COLLEAGUES[0]!)], busy: true }), "Позвонить");
    expect(busy).toMatch(/\sdisabled=""/);

    // No form: Enter in the search box never submits.
    const html = render({ selected: [pick(COLLEAGUES[0]!)] });
    expect(html).not.toContain("<form");
    expect(chosen).toContain('type="button"');
  });
});

describe("VideoCallPeoplePicker stateful behavior", () => {
  beforeEach(() => {
    fetchCallablePeopleMock.mockReset();
    vi.useFakeTimers();
    vi.stubGlobal("window", {
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  function mountPicker(overrides: Partial<ComponentProps<typeof VideoCallPeoplePicker>> = {}) {
    const onSubmit = vi.fn<(selection: PeoplePickerSelection) => void>();
    const root = mountElement(
      <VideoCallPeoplePicker
        mode="many"
        texts={videoCallStaffTexts("ru")}
        lang="ru"
        excludeUserIds={[]}
        refused={[]}
        patientRequired={false}
        submitLabel="Позвонить"
        busy={false}
        loadErrorText="Произошла ошибка"
        retryLabel="Повторить"
        onSubmit={onSubmit}
        {...overrides}
      />,
    );
    return { root, onSubmit };
  }

  function setSearch(root: ReturnType<typeof mountElement>, value: string) {
    const input = root.find((el) => el.type === "input" && el.props.type === "search");
    expect(input).toBeDefined();
    (input!.props.onChange as (event: { target: { value: string } }) => void)({ target: { value } });
  }

  function toggleRow(root: ReturnType<typeof mountElement>, name: string) {
    const label = root.find((el) => el.type === "label" && textOf(el).includes(name));
    expect(label).toBeDefined();
    const box = label!.children.find(
      (child) => typeof child !== "string" && child.type === "input" && child.props.type === "checkbox",
    );
    expect(box && typeof box !== "string").toBe(true);
    if (box && typeof box !== "string") {
      (box.props.onChange as () => void)();
    }
  }

  it("debounces_fetchCallablePeople_and_cancels_stale_requestSeq_responses", async () => {
    const first = deferred<CallablePerson[]>();
    const second = deferred<CallablePerson[]>();
    fetchCallablePeopleMock.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    const { root } = mountPicker();
    expect(fetchCallablePeopleMock).not.toHaveBeenCalled();

    // Typing before 250 ms cancels the initial empty fetch.
    vi.advanceTimersByTime(200);
    setSearch(root, "  Anna  ");
    vi.advanceTimersByTime(249);
    expect(fetchCallablePeopleMock).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(fetchCallablePeopleMock).toHaveBeenCalledTimes(1);
    expect(fetchCallablePeopleMock).toHaveBeenCalledWith("Anna");

    // A second query starts while the first is still in flight.
    setSearch(root, "Clara");
    vi.advanceTimersByTime(250);
    expect(fetchCallablePeopleMock).toHaveBeenCalledTimes(2);
    expect(fetchCallablePeopleMock).toHaveBeenLastCalledWith("Clara");

    // Newer response arrives first.
    second.resolve([COLLEAGUES[1]!]);
    await flushMicrotasks();
    expect(root.text()).toContain("Kollegin 2");
    expect(root.text()).not.toContain("Kollegin 1");

    // Stale first response resolves late and is ignored by requestSeq.
    first.resolve([COLLEAGUES[0]!]);
    await flushMicrotasks();
    expect(root.text()).toContain("Kollegin 2");
    expect(root.text()).not.toContain("Kollegin 1");

    // A stale rejection also does not overwrite the good list with an error banner.
    const third = deferred<CallablePerson[]>();
    const fourth = deferred<CallablePerson[]>();
    fetchCallablePeopleMock.mockReturnValueOnce(third.promise).mockReturnValueOnce(fourth.promise);
    setSearch(root, "Dora");
    vi.advanceTimersByTime(250);
    setSearch(root, "Emil");
    vi.advanceTimersByTime(250);
    fourth.resolve([COLLEAGUES[2]!]);
    await flushMicrotasks();
    third.reject(new Error("stale failure"));
    await flushMicrotasks();
    expect(root.text()).toContain("Kollegin 3");
    expect(root.text()).not.toContain("Произошла ошибка");

    root.unmount();
  });

  it("shows_load_error_and_retries_on_click", async () => {
    fetchCallablePeopleMock
      .mockRejectedValueOnce(new Error("offline"))
      .mockResolvedValueOnce([COLLEAGUES[0]!]);

    const { root } = mountPicker();
    vi.advanceTimersByTime(250);
    await flushMicrotasks();

    expect(root.text()).toContain("Произошла ошибка");
    const retryBtn = root.find((el) => el.type === "button" && textOf(el).includes("Повторить"));
    expect(retryBtn).toBeDefined();

    (retryBtn!.props.onClick as () => void)();
    vi.advanceTimersByTime(250);
    await flushMicrotasks();

    expect(fetchCallablePeopleMock).toHaveBeenCalledTimes(2);
    expect(root.text()).not.toContain("Произошла ошибка");
    expect(root.text()).toContain("Kollegin 1");
    root.unmount();
  });

  it("keeps_ticked_people_listed_and_submitted_across_search_changes", async () => {
    fetchCallablePeopleMock
      .mockResolvedValueOnce([COLLEAGUES[0]!, COLLEAGUES[1]!])
      .mockResolvedValueOnce([COLLEAGUES[2]!]);

    const { root, onSubmit } = mountPicker();
    vi.advanceTimersByTime(250);
    await flushMicrotasks();

    // Tick Kollegin 1 from the first result set.
    toggleRow(root, "Kollegin 1");

    // Search narrows to Kollegin 3 only; Kollegin 1 must remain visible and checked.
    setSearch(root, "3");
    vi.advanceTimersByTime(250);
    await flushMicrotasks();

    expect(root.text()).toContain("Kollegin 1");
    expect(root.text()).toContain("Kollegin 3");
    expect(root.text()).not.toContain("Kollegin 2");

    // Tick Kollegin 3 as well, then submit both.
    toggleRow(root, "Kollegin 3");
    const submitBtn = root.find((el) => el.type === "button" && textOf(el).includes("Позвонить"));
    expect(submitBtn).toBeDefined();
    expect(submitBtn!.props.disabled).toBe(false);
    (submitBtn!.props.onClick as () => void)();

    expect(onSubmit).toHaveBeenCalledWith({
      userIds: ["u-1", "u-3"],
      patientId: null,
      portalUserId: null,
      portalHasPatientChoice: false,
    });

    // Unticking Kollegin 1 removes them since they are not in the current search results.
    toggleRow(root, "Kollegin 1");
    expect(root.text()).not.toContain("Kollegin 1");
    expect(root.text()).toContain("Kollegin 3");
    root.unmount();
  });
});

/** As `apiFetch` throws it: `code` = `body.error`, the video routes add `body.code`. */
function apiError(status: number, body: Record<string, unknown>): ApiRequestError {
  return new ApiRequestError("refused", {
    status,
    code: typeof body.error === "string" ? body.error : "http_error",
    body: body as never,
  });
}

describe("callRefusal", () => {
  const texts = videoCallTexts("ru");
  const staff = videoCallStaffTexts("ru");
  const refusal = (error: unknown) => callRefusal(error, texts, staff);

  it("every_server_refusal_has_its_reaction", () => {
    expect(
      refusal(apiError(403, { error: "Forbidden", code: "video_call_invitees_not_allowed", refused_user_ids: ["u-1", "u-2"] })),
    ).toEqual({ kind: "refused", userIds: ["u-1", "u-2"] });
    // The chat check: only `body.error`, no `code`.
    expect(refusal(apiError(422, { error: "patient_context_required", message: "x" }))).toEqual({ kind: "patient_required" });
    expect(refusal(apiError(423, { error: "Locked" }))).toEqual({ kind: "restricted" });
    const message = (status: number, code: string) => refusal(apiError(status, { error: "x", code }));
    expect(message(422, "video_call_one_patient_only")).toEqual({ kind: "message", text: "В звонке может быть только один пациент" });
    expect(message(422, "video_call_too_many_people")).toEqual({ kind: "message", text: "Не больше пяти человек" });
    expect(message(409, "video_call_full")).toEqual({ kind: "message", text: "В звонке уже 6 участников" });
    expect(message(409, "video_call_already_invited")).toEqual({ kind: "message", text: "Уже в звонке" });
    expect(message(403, "video_call_not_present")).toEqual({ kind: "message", text: "Сначала войдите в звонок" });
    expect(message(409, "video_call_ended")).toEqual({ kind: "ended" });
  });

  it("a_refusal_after_the_dialog_closed_is_a_toast_with_the_same_words", () => {
    expect(refusalToast({ kind: "refused", userIds: ["u-1"] }, texts, staff)).toBe("Нельзя позвонить");
    expect(refusalToast({ kind: "restricted" }, texts, staff)).toBe("Нельзя позвонить");
    expect(refusalToast({ kind: "message", text: "Уже в звонке" }, texts, staff)).toBe("Уже в звонке");
    expect(refusalToast({ kind: "patient_required" }, texts, staff)).toBe("Не удалось подключиться к звонку");
    expect(refusalToast({ kind: "failed" }, texts, staff)).toBe("Не удалось подключиться к звонку");
    // The call ended: the ended notice already says it.
    expect(refusalToast({ kind: "ended" }, texts, staff)).toBeNull();
  });

  it("a_start_that_did_nothing_is_no_success", () => {
    expect(startCallSucceeded({ phase: "prejoin" })).toBe(true);
    expect(startCallSucceeded({ phase: "idle" })).toBe(false);
    expect(startCallSucceeded({ phase: "connected" })).toBe(false);
  });

  it("anything_else_is_the_generic_failure", () => {
    expect(refusal(apiError(500, { error: "Internal Server Error" }))).toEqual({ kind: "failed" });
    expect(refusal(apiError(422, { error: "x", code: "video_call_invalid_invitees" }))).toEqual({ kind: "failed" });
    expect(refusal(new ApiRequestError("offline", { code: "network" }))).toEqual({ kind: "failed" });
    expect(refusal(null)).toEqual({ kind: "failed" });
  });
});
