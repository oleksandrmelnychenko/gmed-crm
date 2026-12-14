import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ColumnVisibilityMenu } from "./column-visibility-menu";
import { DataTable } from "./data-table";
import { SELECTION_COLUMN_WIDTH, computeColumnLayouts } from "./data-table-layout";
import { DataTablePager } from "./data-table-pager";
import {
  DataTableDesktopRow,
  DataTableHeader,
  DataTableMobileCard,
  DefaultSkeleton,
  SelectCheckbox,
} from "./data-table-parts";
import { DensityToggle } from "./density-toggle";
import { FilterBuilder } from "./filter-builder";
import { applyFilters, evaluatePredicate } from "./filter-logic";
import { FilterValueInput } from "./filter-value-input";
import { applySearch } from "./search";
import { SortBuilder } from "./sort-builder";
import { applySort, compareRows } from "./sort-logic";
import { SplitView } from "./split-view";
import type { ColumnDef, FilterPredicate } from "./types";
import { useVersionedLocalStorage } from "./use-local-storage";
import {
  MOBILE_CARD_VIEW_MEDIA_QUERY,
  getMediaQueryMatches,
  subscribeMediaQuery,
} from "./use-mobile-card-view";

type Row = {
  id: string;
  name: string;
  status: string;
  amount: number;
  tags: string[];
  createdAt: string;
};

const sampleRows: Row[] = [
  {
    id: "r1",
    name: "Müller, Anna",
    status: "active",
    amount: 250.5,
    tags: ["vip", "de"],
    createdAt: "2026-10-10T10:00:00Z",
  },
  {
    id: "r2",
    name: "Weiß, Boris",
    status: "pending",
    amount: 99.0,
    tags: ["follow_up"],
    createdAt: "2026-10-15T10:00:00Z",
  },
  {
    id: "r3",
    name: "Böhm, Clara",
    status: "active",
    amount: 410.0,
    tags: ["vip", "priority"],
    createdAt: "2026-10-20T10:00:00Z",
  },
];

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("data-table Wave 2 perf & isolation invariants", () => {
  it("wraps hot row, card, header, pager, and toolbar controls in React.memo", () => {
    const memoSymbol = Symbol.for("react.memo");
    for (const component of [
      DataTableHeader,
      DataTableDesktopRow,
      DataTableMobileCard,
      SelectCheckbox,
      DefaultSkeleton,
      ColumnVisibilityMenu,
      SortBuilder,
      FilterBuilder,
      FilterValueInput,
      DensityToggle,
      DataTablePager,
    ]) {
      expect((component as { $$typeof?: symbol }).$$typeof).toBe(memoSymbol);
    }
  });

  it("precomputes left and right pinned column offsets in O(cols) and clears styles when disabled", () => {
    const columns: ColumnDef<Row>[] = [
      { id: "name", label: "Name", accessor: (r) => r.name, pinned: "left", width: 200 },
      { id: "status", label: "Status", accessor: (r) => r.status, pinned: "left", width: 120 },
      { id: "tags", label: "Tags", accessor: (r) => r.tags },
      { id: "amount", label: "Amount", accessor: (r) => r.amount, pinned: "right", width: 140, filterType: "number" },
      { id: "actions", label: "Actions", accessor: () => "", pinned: "right", width: 80 },
    ];

    const enabled = computeColumnLayouts(columns, true, true);
    expect(enabled[0].pinStyle).toEqual({ left: SELECTION_COLUMN_WIDTH });
    expect(enabled[1].pinStyle).toEqual({ left: SELECTION_COLUMN_WIDTH + 200 });
    expect(enabled[2].pinStyle).toBeUndefined();
    expect(enabled[3].pinStyle).toEqual({ right: 80 });
    expect(enabled[4].pinStyle).toEqual({ right: 0 });
    expect(enabled[3].align).toBe("right");
    expect(enabled[4].isActionsColumn).toBe(true);

    const disabled = computeColumnLayouts(columns, true, false);
    for (const layout of disabled) {
      expect(layout.isPinned).toBe(false);
      expect(layout.pinStyle).toBeUndefined();
    }
  });

  it("skips hidden mobile card rendering on desktop viewports while rendering content-visibility cards on mobile", () => {
    const makeMatchMedia = (isMobile: boolean) =>
      vi.fn((query: string) => ({
        matches: query === MOBILE_CARD_VIEW_MEDIA_QUERY ? isMobile : false,
        media: query,
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        addListener: vi.fn(),
        removeListener: vi.fn(),
        dispatchEvent: vi.fn(),
      }));

    const desktopRenderCell = vi.fn((row: Row) => <span>{row.name}</span>);
    const cols: ColumnDef<Row>[] = [
      { id: "name", label: "Name", accessor: (r) => r.name, render: desktopRenderCell },
      { id: "status", label: "Status", accessor: (r) => r.status },
    ];

    vi.stubGlobal("window", {
      innerWidth: 1440,
      matchMedia: makeMatchMedia(false),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });

    const desktopHtml = renderToStaticMarkup(
      <DataTable rows={sampleRows} columns={cols} rowId={(r) => r.id} />,
    );
    expect(desktopHtml).toContain('data-slot="data-table-mobile-list"');
    expect(desktopHtml).not.toContain('data-mobile-column-id="status"');
    expect(desktopRenderCell).not.toHaveBeenCalled();

    const mobileRenderCell = vi.fn((row: Row) => <span>{row.name}</span>);
    const mobileCols: ColumnDef<Row>[] = [
      { id: "name", label: "Name", accessor: (r) => r.name, render: mobileRenderCell },
      { id: "status", label: "Status", accessor: (r) => r.status },
    ];

    vi.stubGlobal("window", {
      innerWidth: 390,
      matchMedia: makeMatchMedia(true),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });

    const mobileHtml = renderToStaticMarkup(
      <DataTable rows={sampleRows} columns={mobileCols} rowId={(r) => r.id} />,
    );
    expect(mobileHtml).toContain('data-mobile-column-id="status"');
    expect(mobileHtml).toContain("[content-visibility:auto]");
    expect(mobileHtml).toContain("[contain-intrinsic-size:auto_180px]");
    expect(mobileRenderCell).toHaveBeenCalledTimes(sampleRows.length);
  });

  it("defers closed popover content and computes dynamic filterOptions at most once per FilterChip", () => {
    const dynamicOptions = vi.fn((rows: readonly Row[]) =>
      Array.from(new Set(rows.map((r) => r.status))).map((value) => ({ value, label: value })),
    );
    const columns: ColumnDef<Row>[] = [
      { id: "name", label: "Name", accessor: (r) => r.name, filterType: "text", sortable: true },
      {
        id: "status",
        label: "Status",
        accessor: (r) => r.status,
        filterType: "enum",
        filterOptions: dynamicOptions,
        sortable: true,
      },
    ];

    const colMenuHtml = renderToStaticMarkup(
      <ColumnVisibilityMenu columns={columns} hiddenColumns={[]} onChange={vi.fn()} />,
    );
    expect(colMenuHtml).not.toContain('role="menu"');

    const sortHtml = renderToStaticMarkup(
      <SortBuilder columns={columns} value={[]} onChange={vi.fn()} />,
    );
    expect(sortHtml).not.toContain("data-table-sort-menu");

    // Non-empty filter does not eagerly mount editor or picker.
    const filterHtml = renderToStaticMarkup(
      <FilterBuilder
        columns={columns}
        rows={sampleRows}
        filters={[{ id: "f1", field: "status", operator: "is", value: "active" }]}
        onChange={vi.fn()}
      />,
    );
    expect(filterHtml).not.toContain("data-table-filter-picker");
    expect(filterHtml).not.toContain("data-table-filter-editor");
    expect(dynamicOptions).toHaveBeenCalledTimes(1);

    // Empty editable filter derives activeEditingId during initial render (no effect cascade)
    // and passes resolved options down without re-invoking dynamicOptions.
    dynamicOptions.mockClear();
    const autoEditHtml = renderToStaticMarkup(
      <FilterBuilder
        columns={columns}
        rows={sampleRows}
        filters={[{ id: "f2", field: "status", operator: "is", value: "" }]}
        onChange={vi.fn()}
      />,
    );
    expect(autoEditHtml).toContain("data-table-filter-editor");
    expect(dynamicOptions).toHaveBeenCalledTimes(1);
  });

  it("deduplicates matchMedia listeners across multiple subscribers and cleans up on last unsubscribe", () => {
    const addEventListener = vi.fn();
    const removeEventListener = vi.fn();
    let currentMatches = false;
    const matchMedia = vi.fn((query: string) => ({
      get matches() {
        return currentMatches;
      },
      media: query,
      onchange: null,
      addEventListener,
      removeEventListener,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    }));

    vi.stubGlobal("window", { matchMedia });

    const listenerA = vi.fn();
    const listenerB = vi.fn();
    const unsubA = subscribeMediaQuery("(min-width: 1280px)", listenerA);
    const unsubB = subscribeMediaQuery("(min-width: 1280px)", listenerB);

    expect(matchMedia).toHaveBeenCalledTimes(1);
    expect(addEventListener).toHaveBeenCalledTimes(1);
    expect(getMediaQueryMatches("(min-width: 1280px)")).toBe(false);

    currentMatches = true;
    const registeredHandler = addEventListener.mock.calls[0]?.[1] as () => void;
    registeredHandler();
    expect(listenerA).toHaveBeenCalledTimes(1);
    expect(listenerB).toHaveBeenCalledTimes(1);
    expect(getMediaQueryMatches("(min-width: 1280px)")).toBe(true);

    unsubA();
    expect(removeEventListener).not.toHaveBeenCalled();
    unsubB();
    expect(removeEventListener).toHaveBeenCalledTimes(1);
  });

  it("reads versioned localStorage safely and falls back on schema mismatch", () => {
    const store = new Map<string, string>([
      ["k-match", JSON.stringify({ v: 2, d: ["a", "b"] })],
      ["k-stale", JSON.stringify({ v: 1, d: ["old"] })],
    ]);
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => {
          store.set(k, v);
        },
      },
    });

    function Probe({ storageKey }: { storageKey: string }) {
      const [val] = useVersionedLocalStorage<string[]>(storageKey, ["fallback"], 2);
      return <span>{val.join(",")}</span>;
    }

    expect(renderToStaticMarkup(<Probe storageKey="k-match" />)).toContain("a,b");
    expect(renderToStaticMarkup(<Probe storageKey="k-stale" />)).toContain("fallback");
    expect(renderToStaticMarkup(<Probe storageKey="k-missing" />)).toContain("fallback");
  });

  it("evaluates row accessors once per row during applySort (Schwartzian transform) and matches compareRows", () => {
    const largeRows: Row[] = Array.from({ length: 200 }, (_, i) => ({
      id: `row-${i}`,
      name: `Patient ${(i * 37) % 200}`,
      status: i % 3 === 0 ? "active" : "pending",
      amount: ((i * 73) % 500) + 0.25,
      tags: i % 2 === 0 ? ["vip"] : ["std"],
      createdAt: `2026-10-${String((i % 28) + 1).padStart(2, "0")}T10:00:00Z`,
    }));

    const nameAccessor = vi.fn((r: Row) => r.name);
    const amountAccessor = vi.fn((r: Row) => r.amount);
    const ctx = { accessors: { name: nameAccessor, amount: amountAccessor }, locale: "de-DE" };
    const singleStack = [{ field: "name", dir: "asc" as const }];

    const sortedSingle = applySort(largeRows, singleStack, ctx);
    expect(nameAccessor).toHaveBeenCalledTimes(largeRows.length);
    for (let i = 1; i < sortedSingle.length; i += 1) {
      expect(compareRows(sortedSingle[i - 1], sortedSingle[i], singleStack, ctx)).toBeLessThanOrEqual(0);
    }

    nameAccessor.mockClear();
    amountAccessor.mockClear();
    const multiStack = [
      { field: "amount", dir: "desc" as const },
      { field: "name", dir: "asc" as const },
    ];
    const sortedMulti = applySort(largeRows, multiStack, ctx);
    expect(nameAccessor).toHaveBeenCalledTimes(largeRows.length);
    expect(amountAccessor).toHaveBeenCalledTimes(largeRows.length);
    for (let i = 1; i < sortedMulti.length; i += 1) {
      expect(compareRows(sortedMulti[i - 1], sortedMulti[i], multiStack, ctx)).toBeLessThanOrEqual(0);
    }
  });

  it("precompiles applyFilters predicates identically to evaluatePredicate and skips no-op predicates", () => {
    const nameAccessor = vi.fn((r: Row) => r.name);
    const ctx = {
      accessors: {
        name: nameAccessor,
        status: (r: Row) => r.status,
        amount: (r: Row) => r.amount,
        tags: (r: Row) => r.tags,
        createdAt: (r: Row) => r.createdAt,
      },
      now: new Date("2026-10-21T00:00:00Z"),
    };

    const noopResult = applyFilters(
      sampleRows,
      [{ id: "noop", field: "name", operator: "contains", value: "" }],
      ctx,
    );
    expect(noopResult).toHaveLength(sampleRows.length);
    expect(nameAccessor).not.toHaveBeenCalled();

    const predicates: FilterPredicate[] = [
      { id: "p1", field: "status", operator: "is_any_of", value: ["ACTIVE"] },
      { id: "p2", field: "tags", operator: "has_all", value: ["vip"] },
      { id: "p3", field: "amount", operator: "between", value: { from: "200", to: "450" } },
      { id: "p4", field: "createdAt", operator: "last_n_days", value: { days: 12 } },
    ];
    const filtered = applyFilters(sampleRows, predicates, ctx);
    const expected = sampleRows.filter((row) =>
      predicates.every((p) => evaluatePredicate(row, p, ctx)),
    );
    expect(filtered).toEqual(expected);
    expect(filtered.map((r) => r.id)).toEqual(["r1", "r3"]);
  });

  it("handles German umlaut folding and phone-digit search accurately in applySearch", () => {
    const contacts = [
      { id: "1", name: "Jürgen Weiß", phone: "+49 30 1234-5678" },
      { id: "2", name: "Anna Böhm", phone: "+49 89 9876-5432" },
    ];
    const ctx = { fields: [(c: (typeof contacts)[number]) => c.name, (c: (typeof contacts)[number]) => c.phone] };

    expect(applySearch(contacts, "juergen weiss", ctx).map((c) => c.id)).toEqual(["1"]);
    expect(applySearch(contacts, "123456", ctx).map((c) => c.id)).toEqual(["1"]);
    expect(applySearch(contacts, "boehm 9876", ctx).map((c) => c.id)).toEqual(["2"]);
  });

  it("renders SplitView overlay pane using semantic <dialog open> constrained to viewport height", () => {
    const html = renderToStaticMarkup(
      <SplitView viewMode="overlay" active pane={<div>Details</div>} onClose={vi.fn()}>
        <div>Main</div>
      </SplitView>,
    );
    expect(html).toContain("<dialog");
    expect(html).toContain("open=");
    expect(html).toContain("h-full");
    expect(html).toContain("max-h-full");
    expect(html).not.toContain('role="dialog"');
  });
});
