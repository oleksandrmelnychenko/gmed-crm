import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ReadOnlyScope } from "@/components/read-only-scope";
import type { AppointmentDetail } from "@/pages/appointments/model/types";

import { MemoizedAppointmentInterpreterSection } from "./workflow-surfaces";

const state = vi.hoisted(() => ({
  user: { id: "ceo-1", role: "ceo" } as { id: string; role: string } | null,
  lang: "ru" as "ru" | "de",
}));

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({ user: state.user }),
}));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => state.lang,
    useLang: () => ({
      lang: state.lang,
      t: actual.t(state.lang),
      setLang: () => {},
    }),
  };
});

function makeDetail(overrides: Partial<AppointmentDetail> = {}): AppointmentDetail {
  return {
    id: "apt-1",
    status: "confirmed",
    date: "2026-12-10",
    interpreter_id: "interpreter-1",
    interpreter_name: "Anna Dolmetsch",
    interpreter_response: "pending",
    interpreter_response_comment: null,
    is_blocked: false,
    ...overrides,
  } as AppointmentDetail;
}

function renderSection(
  detailOverrides: Partial<AppointmentDetail> = {},
  options: {
    currentUserId?: string;
    canAssign?: boolean;
    canRespond?: boolean;
    readOnly?: boolean;
  } = {},
) {
  const element = (
    <MemoizedAppointmentInterpreterSection
      detail={makeDetail(detailOverrides)}
      interpreters={[]}
      currentUserId={options.currentUserId ?? state.user?.id}
      canAssign={options.canAssign ?? false}
      canRespond={options.canRespond ?? true}
      onRefresh={() => {}}
      onError={() => {}}
    />
  );
  return renderToStaticMarkup(
    options.readOnly ? <ReadOnlyScope banner={false}>{element}</ReadOnlyScope> : element,
  );
}

function buttonTag(html: string, testId: string) {
  const pattern = new RegExp(`<button[^>]*data-testid="${testId}"[^>]*>`);
  const match = pattern.exec(html);
  if (!match) throw new Error(`missing button ${testId}`);
  return match[0];
}

function isDisabled(tag: string) {
  return /\sdisabled(=""|\s|>|\/)/.test(tag);
}

function textareaTag(html: string) {
  const match = /<textarea[^>]*>/.exec(html);
  if (!match) throw new Error("missing textarea");
  return match[0];
}

describe("AppointmentInterpreterSection response controls", () => {
  beforeEach(() => {
    state.user = { id: "ceo-1", role: "ceo" };
    state.lang = "ru";
  });

  it("lets CEO accept or decline on behalf of another assigned interpreter without discussion_requested", () => {
    const html = renderSection({
      interpreter_id: "interpreter-2",
      interpreter_name: "Anna Dolmetsch",
      interpreter_response: "pending",
    });

    expect(html).toContain('data-testid="interpreter-response-state"');
    expect(html).toContain("Ждёт ответа");
    expect(html).not.toContain("Ждёт вашего ответа");
    expect(html).toContain('data-testid="interpreter-response-on-behalf"');
    expect(html).toContain("Ответить за переводчика: Anna Dolmetsch");
    expect(html).toContain('data-testid="interpreter-response-accepted"');
    expect(html).toContain("Принять");
    expect(html).toContain('data-testid="interpreter-response-declined"');
    expect(html).toContain("Отклонить");
    expect(html).not.toContain('data-testid="interpreter-response-discussion_requested"');
    expect(isDisabled(buttonTag(html, "interpreter-response-accepted"))).toBe(false);
    expect(isDisabled(buttonTag(html, "interpreter-response-declined"))).toBe(false);
    expect(isDisabled(textareaTag(html))).toBe(false);
  });

  it("renders German on-behalf labels and fallback text when interpreter name is absent", () => {
    state.lang = "de";
    const namedHtml = renderSection({
      interpreter_id: "interpreter-2",
      interpreter_name: "Anna Dolmetsch",
      interpreter_response: "pending",
    });
    expect(namedHtml).toContain("Im Namen von Anna Dolmetsch antworten");
    expect(namedHtml).toContain("Annehmen");
    expect(namedHtml).toContain("Ablehnen");
    expect(namedHtml).toContain("Antwort steht aus");
    expect(namedHtml).not.toContain('data-testid="interpreter-response-discussion_requested"');

    const unnamedHtml = renderSection({
      interpreter_id: "interpreter-2",
      interpreter_name: null,
      interpreter_response: "pending",
    });
    expect(unnamedHtml).toContain("Im Namen des Dolmetschers antworten");
  });

  it("gives CEO all three response options when assigned as the interpreter themselves", () => {
    const html = renderSection({
      interpreter_id: "ceo-1",
      interpreter_name: "CEO User",
      interpreter_response: "pending",
    });

    expect(html).toContain("Ждёт вашего ответа");
    expect(html).not.toContain('data-testid="interpreter-response-on-behalf"');
    expect(html).toContain('data-testid="interpreter-response-accepted"');
    expect(html).toContain('data-testid="interpreter-response-declined"');
    expect(html).toContain('data-testid="interpreter-response-discussion_requested"');
    expect(isDisabled(buttonTag(html, "interpreter-response-discussion_requested"))).toBe(true);
  });

  it("allows CEO to switch an existing response on behalf of another interpreter", () => {
    const acceptedHtml = renderSection({
      interpreter_id: "interpreter-2",
      interpreter_response: "accepted",
    });
    expect(isDisabled(buttonTag(acceptedHtml, "interpreter-response-accepted"))).toBe(true);
    expect(buttonTag(acceptedHtml, "interpreter-response-accepted")).toContain(
      'aria-pressed="true"',
    );
    expect(isDisabled(buttonTag(acceptedHtml, "interpreter-response-declined"))).toBe(false);

    const discussionHtml = renderSection({
      interpreter_id: "interpreter-2",
      interpreter_response: "discussion_requested",
      interpreter_response_comment: "Нужен номер кабинета",
    });
    expect(discussionHtml).toContain("Нужно уточнение");
    expect(isDisabled(buttonTag(discussionHtml, "interpreter-response-accepted"))).toBe(false);
    expect(isDisabled(buttonTag(discussionHtml, "interpreter-response-declined"))).toBe(false);
    expect(discussionHtml).not.toContain('data-testid="interpreter-response-discussion_requested"');
  });

  it("hides response controls when no interpreter is assigned or the appointment is cancelled", () => {
    expect(
      renderSection({
        interpreter_id: null,
        interpreter_name: null,
        interpreter_response: null,
      }),
    ).not.toContain('data-testid="interpreter-response-state"');

    expect(
      renderSection({
        interpreter_id: "interpreter-2",
        status: "cancelled",
      }),
    ).not.toContain('data-testid="interpreter-response-state"');
  });

  it("shows only the last answer on a completed appointment, without controls (QA T2-29)", () => {
    const html = renderSection({
      interpreter_id: "interpreter-2",
      status: "completed",
      interpreter_response: "accepted",
    });

    expect(html).toContain('data-testid="interpreter-response-state"');
    expect(html).not.toContain("Без ответа");
    expect(html).not.toContain("Ждёт ответа");
    expect(html).not.toContain('data-testid="interpreter-response-on-behalf"');
    expect(html).not.toContain('data-testid="interpreter-response-accepted"');
    expect(html).not.toContain('data-testid="interpreter-response-declined"');
    expect(html).not.toContain('data-testid="interpreter-response-discussion_requested"');
    expect(html).not.toContain("<textarea");
  });

  it("does not ask the interpreter for an answer on a completed visit (QA T2-29)", () => {
    state.user = { id: "interpreter-1", role: "interpreter" };
    const html = renderSection(
      {
        interpreter_id: "interpreter-1",
        status: "completed",
        interpreter_response: "pending",
        interpreter_response_comment: null,
      },
      { currentUserId: "interpreter-1", canRespond: true, readOnly: true },
    );

    expect(html).toContain("Без ответа");
    expect(html).not.toContain("Ждёт вашего ответа");
    expect(html).not.toContain('data-testid="interpreter-response-accepted"');
    expect(html).not.toContain("<textarea");
  });

  it("blocks non-CEO roles from answering on behalf of another assigned interpreter", () => {
    for (const role of ["teamlead_interpreter", "interpreter", "patient_manager"] as const) {
      state.user = { id: `${role}-1`, role };
      const html = renderSection(
        { interpreter_id: "interpreter-2" },
        { currentUserId: `${role}-1`, canRespond: role !== "patient_manager" },
      );
      expect(html, role).not.toContain('data-testid="interpreter-response-state"');
      expect(html, role).not.toContain('data-testid="interpreter-response-accepted"');
    }
  });

  it("keeps full response controls writable for an assigned interpreter inside ReadOnlyScope", () => {
    state.user = { id: "interpreter-1", role: "interpreter" };
    const html = renderSection(
      { interpreter_id: "interpreter-1", interpreter_response: "pending" },
      { currentUserId: "interpreter-1", canRespond: true, readOnly: true },
    );

    expect(html).not.toContain('data-testid="interpreter-response-on-behalf"');
    expect(isDisabled(buttonTag(html, "interpreter-response-accepted"))).toBe(false);
    expect(isDisabled(buttonTag(html, "interpreter-response-declined"))).toBe(false);
    expect(html).toContain('data-testid="interpreter-response-discussion_requested"');
  });
});
