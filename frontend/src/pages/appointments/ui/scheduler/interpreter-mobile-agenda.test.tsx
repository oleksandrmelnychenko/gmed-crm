import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { InterpreterMobileAgenda } from "./interpreter-mobile-agenda";

describe("InterpreterMobileAgenda mobile layout & filters", () => {
  it("renders a responsive stats grid and a mobile Filters trigger with active count", () => {
    const html = renderToStaticMarkup(
      <InterpreterMobileAgenda
        todayLabel="Termine heute"
        pendingLabel="Antwort offen"
        weekLabel="Diese Woche"
        searchLabel="Suche"
        searchPlaceholder="Suchen"
        resetLabel="Zurücksetzen"
        todayScopeLabel="Heute"
        weekScopeLabel="Woche"
        mineScopeLabel="Meine"
        todayAppointments={2}
        mobileAgendaPendingCount={1}
        mobileAgendaWeekCount={5}
        searchValue=""
        onSearchChange={vi.fn()}
        todayScopeActive={false}
        weekScopeActive={false}
        mineScopeActive={false}
        onApplyTodayScope={vi.fn()}
        onApplyWeekScope={vi.fn()}
        onApplyMineScope={vi.fn()}
        scopeOptions={[]}
        activeOperationalScope="all"
        onApplyOperationalScope={vi.fn()}
        onResetQuickScopes={vi.fn()}
        filtersLabel="Filter"
        activeFilterCount={3}
        onOpenFilters={vi.fn()}
        sections={[]}
        emptyText="Keine Termine"
        onOpenDetail={vi.fn()}
      />,
    );

    expect(html).toContain("grid-cols-1");
    expect(html).toContain("min-[380px]:grid-cols-3");
    expect(html).toContain('data-testid="mobile-agenda-filters-trigger"');
    expect(html).toContain("Filter");
    expect(html).toContain(">3<");
    expect(html).toContain("text-base");
  });
});
