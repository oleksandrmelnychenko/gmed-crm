import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { ME, makeCall, makeSnapshot } from "@/components/video-call/video-call-test-fixtures";
import type { RecentVideoCall } from "@/lib/video-call/api";
import { videoCallStaffTexts, videoCallTexts } from "@/lib/video-call/texts";

import { VideoCallsPageView, recentListOutdated } from "./page";

/** Synthetic people only. */
function recent(overrides: Partial<RecentVideoCall>): RecentVideoCall {
  return {
    id: "recent-1",
    kind: "group",
    created_at: "2026-12-14T09:05:00Z",
    ended_at: "2026-12-14T09:17:34Z",
    outgoing: true,
    outcome: "answered",
    duration_seconds: 754,
    people: [
      { user_id: "u-2", name: "Kollegin Zwei", role: "billing", is_staff: true },
      { user_id: "u-3", name: "Probe Patientin", role: "patient", is_staff: false },
    ],
    ...overrides,
  };
}

const OTHER_CALL = makeCall({
  id: "call-2",
  participants: [
    { user_id: ME, name: "Testa Muster", role: "patient_manager", is_staff: true, state: "invited", invited_by: "u-9", invited_at: "2026-12-13T10:00:00Z" },
    { user_id: "u-9", name: "Kollege Neun", role: "interpreter", is_staff: true, state: "present", invited_by: "u-9", invited_at: "2026-12-13T10:00:00Z" },
  ],
});

function render(overrides: Partial<ComponentProps<typeof VideoCallsPageView>> = {}) {
  return renderToStaticMarkup(
    <VideoCallsPageView
      title="Видеозвонки"
      snapshot={makeSnapshot({ phase: "idle", call: null, tiles: [], open: [] })}
      recent={[]}
      recentError={null}
      texts={videoCallTexts("ru")}
      staffTexts={videoCallStaffTexts("ru")}
      lang="ru"
      meId={ME}
      onNewCall={vi.fn()}
      onJoin={vi.fn()}
      onExpand={vi.fn()}
      onRetry={vi.fn()}
      {...overrides}
    />,
  );
}

function buttonOf(html: string, label: string): string {
  return new RegExp(`<button[^>]*>(?:(?!</button>).)*${label}(?:(?!</button>).)*</button>`, "s").exec(html)?.[0] ?? "";
}

describe("VideoCallsPageView", () => {
  it("the_page_offers_new_call_and_lists_running_and_recent_calls", () => {
    const empty = render();
    expect(empty).toContain("Видеозвонки");
    const newCall = buttonOf(empty, "Новый звонок");
    expect(newCall).toContain('data-variant="default"');
    expect(newCall).not.toMatch(/\sdisabled=""/);
    // Nothing running: no «Сейчас идёт» section.
    expect(empty).not.toContain("Сейчас идёт");
    expect(empty).toContain("Последние звонки");
    expect(empty).toContain("Звонков пока нет");

    const html = render({
      snapshot: makeSnapshot({ phase: "idle", call: null, tiles: [], open: [OTHER_CALL] }),
      recent: [recent({})],
    });
    expect(html).toContain("Сейчас идёт");
    expect(html).toContain("Kollege Neun");
    expect(buttonOf(html, "Присоединиться")).not.toMatch(/\sdisabled=""/);
    expect(html).toContain("Kollegin Zwei, Probe Patientin");
    expect(html).toContain("14.12.2026");
    expect(html).toContain("10:05");
    expect(html).toContain("Исходящий");
    expect(html).not.toContain("Звонков пока нет");

    // While a call is being set up in this tab, nothing new can start.
    const busy = render({ snapshot: makeSnapshot({ phase: "prejoin", open: [OTHER_CALL] }) });
    expect(buttonOf(busy, "Новый звонок")).toMatch(/\sdisabled=""/);
    expect(buttonOf(busy, "Присоединиться")).toMatch(/\sdisabled=""/);
  });

  it("separates leaving the current room, ending an authorized call and returning to a conference", () => {
    const mine = makeCall({ id: "call-current", kind: "group", can_end: true });
    const active = render({
      snapshot: makeSnapshot({ phase: "connected", call: mine, open: [mine] }),
      onEnd: vi.fn(), onLeave: vi.fn(),
    });
    expect(buttonOf(active, "Выйти")).not.toBe("");
    expect(buttonOf(active, "Завершить для всех")).not.toBe("");
    const left = { ...mine, can_end: false, participants: mine.participants.map((p) =>
      p.user_id === ME ? { ...p, state: "left" as const } : p) };
    const inactive = render({
      snapshot: makeSnapshot({ phase: "idle", call: null, open: [left] }),
      onEnd: vi.fn(), onLeave: vi.fn(),
    });
    expect(buttonOf(inactive, "Вернуться в звонок")).not.toBe("");
    expect(buttonOf(inactive, "Завершить для всех")).toBe("");
    expect(buttonOf(inactive, "Выйти")).toBe("");
  });

  it("a_running_call_of_this_tab_offers_expand_not_join", () => {
    const mine = makeCall({ id: "call-1" });
    const html = render({ snapshot: makeSnapshot({ phase: "connected", call: mine, open: [mine] }) });
    expect(html).toContain("Вы в звонке");
    expect(buttonOf(html, "Развернуть")).not.toBe("");
    expect(buttonOf(html, "Присоединиться")).toBe("");
  });

  it("a_call_i_am_in_elsewhere_says_so_and_still_offers_join", () => {
    const elsewhere = makeCall({
      id: "call-3",
      participants: [
        { user_id: ME, name: "Testa Muster", role: "patient_manager", is_staff: true, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
        { user_id: "u-9", name: "Kollege Neun", role: "interpreter", is_staff: true, state: "present", invited_by: ME, invited_at: "2026-12-13T10:00:00Z" },
      ],
    });
    const html = render({ snapshot: makeSnapshot({ phase: "idle", call: null, tiles: [], open: [elsewhere] }) });
    expect(html).toContain("Вы в звонке");
    expect(buttonOf(html, "Присоединиться")).not.toBe("");
    const de = render({
      staffTexts: videoCallStaffTexts("de"),
      texts: videoCallTexts("de"),
      lang: "de",
      snapshot: makeSnapshot({ phase: "idle", call: null, tiles: [], open: [elsewhere] }),
    });
    expect(de).toContain("Sie sind im Anruf");
    // Only rung, not in it: no such words.
    expect(render({ snapshot: makeSnapshot({ phase: "idle", call: null, tiles: [], open: [OTHER_CALL] }) })).not.toContain("Вы в звонке");
  });

  it("recent_rows_show_length_or_outcome_in_words", () => {
    const html = render({
      recent: [
        recent({ id: "r-1" }),
        recent({ id: "r-2", outgoing: false, outcome: "missed", duration_seconds: null }),
        recent({ id: "r-3", outcome: "declined", duration_seconds: null }),
        recent({ id: "r-4", outcome: "unanswered", duration_seconds: null }),
      ],
    });
    expect(html).toMatch(/<span[^>]*font-mono[^>]*>12:34<\/span>/);
    expect(html).toContain("Входящий");
    expect(html).toContain("Пропущен");
    expect(html).toContain("Отклонён");
    expect(html).toContain("Без ответа");

    const de = render({
      staffTexts: videoCallStaffTexts("de"),
      texts: videoCallTexts("de"),
      lang: "de",
      recent: [recent({ outcome: "answered", duration_seconds: null })],
    });
    expect(de).toContain("Stattgefunden");
  });

  it("a_failed_recent_list_offers_a_retry", () => {
    const html = render({ recent: null, recentError: "Произошла ошибка" });
    expect(html).toContain("Произошла ошибка");
    expect(buttonOf(html, "Повторить")).not.toBe("");
    expect(html).not.toContain("Звонков пока нет");
  });
});

describe("recent list details", () => {
  it("the_names_line_has_the_full_list_as_title_and_wraps_to_two_lines", () => {
    const html = render({ recent: [recent({})] });
    const names = html.match(/<span[^>]*title="Kollegin Zwei, Probe Patientin"[^>]*>Kollegin Zwei, Probe Patientin<\/span>/);
    expect(names, html).not.toBeNull();
    expect(names![0]).toContain("line-clamp-2");
    expect(names![0]).not.toContain("truncate");
  });

  it("the_list_is_read_again_only_when_a_call_ended_since_the_last_render", () => {
    // Mounted after earlier calls ended: no second read.
    expect(recentListOutdated({ openBefore: 0, openNow: 0, finishedBefore: 3, finishedNow: 3 })).toBe(false);
    expect(recentListOutdated({ openBefore: 0, openNow: 0, finishedBefore: 3, finishedNow: 4 })).toBe(true);
    expect(recentListOutdated({ openBefore: 2, openNow: 1, finishedBefore: 0, finishedNow: 0 })).toBe(true);
    expect(recentListOutdated({ openBefore: 1, openNow: 2, finishedBefore: 0, finishedNow: 0 })).toBe(false);
  });

  it("offers older calls only while there are any", () => {
    expect(buttonOf(render({ recent: [recent({})] }), "Показать ещё")).toBe("");
    expect(buttonOf(render({ recent: [recent({})], onShowMore: vi.fn() }), "Показать ещё")).not.toBe("");
    // A filter that found nothing yet in the newer calls does not say there are none.
    expect(render({ recent: [], onShowMore: vi.fn() })).not.toContain("Звонков пока нет");
  });

  it("renders_ceo_scope_toggle_filters_badges_and_crud_actions", () => {
    const html = render({
      isCeo: true,
      scope: "all",
      onScopeChange: vi.fn(),
      search: "Konsilium",
      onSearchChange: vi.fn(),
      outcomeFilter: "answered",
      onOutcomeFilterChange: vi.fn(),
      hasRecordingFilter: true,
      onHasRecordingFilterChange: vi.fn(),
      onOpenDetails: vi.fn(),
      onCallAgain: vi.fn(),
      onDeleteCall: vi.fn(),
      recent: [
        recent({
          id: "rec-call-1",
          title: "Первичная консультация",
          has_notes: true,
          recording_count: 2,
          can_edit: true,
          can_delete: true,
        }),
      ],
    });
    expect(html).toContain("Мои звонки");
    expect(html).toContain("Все звонки");
    expect(html).toContain("Первичная консультация");
    expect(html).toContain("Запись");
    expect(html).toContain("Заметка");
    expect(html).toMatch(/<button[^>]*aria-label="Открыть: /);
    expect(html).toContain("Перезвонить");
    expect(html).toContain("Удалить звонок");

    // Non-CEO should not see the CEO scope toggle
    const nonCeo = render({ isCeo: false, onScopeChange: vi.fn() });
    expect(nonCeo).not.toContain("Все звонки");
  });
});
