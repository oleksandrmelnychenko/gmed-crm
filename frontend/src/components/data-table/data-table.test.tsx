import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { ColumnVisibilityMenu } from "./column-visibility-menu";
import {
  DataTable,
  MOBILE_COLLAPSED_DETAIL_LIMIT,
  MOBILE_DIRECT_DETAIL_LIMIT,
  calculatePinnedTotalWidth,
  partitionMobileDetailColumns,
  shouldEnableStickyPinning,
} from "./data-table";
import { DataTablePager } from "./data-table-pager";
import { FilterBuilder } from "./filter-builder";
import { FilterValueInput } from "./filter-value-input";
import { SplitView } from "./split-view";
import type { ColumnDef } from "./types";

type SampleRow = {
  id: string;
  name: string;
  values: Record<string, string>;
};

function makeColumn(
  id: string,
  overrides: Partial<ColumnDef<SampleRow>> = {},
): ColumnDef<SampleRow> {
  return {
    id,
    label: id.toUpperCase(),
    accessor: (row) => row.values[id] ?? `${id}-${row.id}`,
    ...overrides,
  };
}

const sampleRows: SampleRow[] = [
  {
    id: "r1",
    name: "Alpha Clinic",
    values: {
      name: "Alpha Clinic",
      status: "Active",
      gross: "1250.00 EUR",
      balance: "250.00 EUR",
      latest_value: "490.00 EUR",
      avg: "410.00 EUR",
    },
  },
];

describe("DataTable mobile column partitioning (zero silent column drop)", () => {
  it("renders all detail columns directly when there are <= 8 non-primary visible columns", () => {
    const cols: ColumnDef<SampleRow>[] = [
      makeColumn("name"),
      makeColumn("category"),
      makeColumn("period"),
      makeColumn("due"),
      makeColumn("net"),
      makeColumn("vat"),
      makeColumn("paid"),
      makeColumn("balance", { align: "right" }),
      makeColumn("gross", { align: "right" }),
    ];

    const partition = partitionMobileDetailColumns(cols, "name");
    expect(partition.initial).toHaveLength(MOBILE_DIRECT_DETAIL_LIMIT);
    expect(partition.overflow).toHaveLength(0);
    expect(partition.initial.map((col) => col.id)).toEqual([
      "category",
      "period",
      "due",
      "net",
      "vat",
      "paid",
      "balance",
      "gross",
    ]);

    const html = renderToStaticMarkup(
      <DataTable
        rows={sampleRows}
        columns={cols}
        rowId={(row) => row.id}
      />,
    );
    expect(html).toContain('data-mobile-column-id="balance"');
    expect(html).toContain('data-mobile-column-id="gross"');
    expect(html).toContain("1250.00 EUR");
    expect(html).not.toContain('data-slot="data-table-card-expand"');
  });

  it("prioritizes actions, status, and trailing financial totals and puts remaining columns behind an expand toggle when > 8 details exist", () => {
    const cols: ColumnDef<SampleRow>[] = [
      makeColumn("name"),
      makeColumn("city"),
      makeColumn("specialty"),
      makeColumn("appointments", { filterType: "number" }),
      makeColumn("delivered", { filterType: "number" }),
      makeColumn("cancelled", { filterType: "number" }),
      makeColumn("feedback"),
      makeColumn("status"),
      makeColumn("avg", { filterType: "number" }),
      makeColumn("latest_value", { filterType: "number" }),
      makeColumn("row_actions"),
    ];

    const partition = partitionMobileDetailColumns(cols, "name");
    expect(partition.initial).toHaveLength(MOBILE_COLLAPSED_DETAIL_LIMIT);
    expect(partition.initial.length + partition.overflow.length).toBe(cols.length - 1);

    const initialIds = partition.initial.map((col) => col.id);
    expect(initialIds).toContain("row_actions");
    expect(initialIds).toContain("status");
    expect(initialIds).toContain("avg");
    expect(initialIds).toContain("latest_value");

    const html = renderToStaticMarkup(
      <DataTable
        rows={sampleRows}
        columns={cols}
        rowId={(row) => row.id}
      />,
    );
    expect(html).toContain('data-mobile-column-id="latest_value"');
    expect(html).toContain('data-mobile-column-id="status"');
    expect(html).toContain('data-slot="data-table-card-expand"');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain(`+${partition.overflow.length}`);
    expect(html).toContain("min-h-10");
    expect(html).toContain("pointer-coarse:min-h-11");
  });

  it("preserves explicit mobileDetailColumnIds when provided by the caller", () => {
    const cols: ColumnDef<SampleRow>[] = [
      makeColumn("name"),
      makeColumn("a"),
      makeColumn("b"),
      makeColumn("c"),
    ];

    const partition = partitionMobileDetailColumns(cols, "name", ["c", "a"]);
    expect(partition.initial.map((col) => col.id)).toEqual(["c", "a"]);
    expect(partition.overflow).toEqual([]);
  });
});

describe("DataTable responsive layout, scroll, sticky pinning, and touch controls", () => {
  it("applies scrollable mobile card container classes, md breakpoint, coarse-landscape cards, wrapping actions, and touch-safe checkbox wrapper", () => {
    const cols: ColumnDef<SampleRow>[] = [
      makeColumn("name", { pinned: "left", width: 200 }),
      makeColumn("status", { width: 120 }),
      makeColumn("gross", { width: 140 }),
    ];

    const html = renderToStaticMarkup(
      <DataTable
        rows={sampleRows}
        columns={cols}
        rowId={(row) => row.id}
        selectionEnabled
        selectedIds={[]}
        onSelectedIdsChange={vi.fn()}
        rowActions={() => (
          <>
            <button type="button">Edit</button>
            <button type="button">Delete</button>
          </>
        )}
        rowActionsWidth={180}
        className="max-h-[560px]"
        footer={<span>1</span>}
      />,
    );

    // Mobile card scroll container & outer flex min-h-0
    expect(html).toContain('data-slot="data-table-mobile-list"');
    expect(html).toContain("min-h-0 flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch]");
    expect(html).toContain("md:hidden");
    expect(html).toContain("hidden min-h-0 flex-1 overflow-auto");
    expect(html).toContain("md:block");
    expect(html).toContain("[@media(pointer:coarse)_and_(max-height:500px)]:block");
    expect(html).toContain("[@media(pointer:coarse)_and_(max-height:500px)]:hidden");

    // Non-measured rows still set minWidth: gridMinWidth (40 + 200 + 120 + 140 + 180 = 680px)
    expect(html).toContain("min-width:680px");

    // Wrapping mobile card actions
    expect(html).toContain("mt-3 flex flex-wrap items-center justify-end gap-1.5");

    // Touch-safe SelectCheckbox hit wrapper
    expect(html).toContain("inline-flex min-h-10 min-w-10 cursor-pointer items-center justify-center rounded-md pointer-coarse:min-h-11 pointer-coarse:min-w-11");
  });

  it("disables sticky pinning on <1024px viewports and whenever pinned columns consume too much width", () => {
    // Portrait tablet (768px) and landscape phone (844px) always disable sticky pinning
    expect(
      shouldEnableStickyPinning({ windowWidth: 768, containerWidth: 740, pinnedTotalWidth: 200 }),
    ).toBe(false);
    expect(
      shouldEnableStickyPinning({ windowWidth: 844, containerWidth: 820, pinnedTotalWidth: 200 }),
    ).toBe(false);

    // 1024px tablet with wide frozen columns (admin-users 676px, clinics 560px, sops 640px, invoices 440px)
    expect(
      shouldEnableStickyPinning({ windowWidth: 1024, containerWidth: 732, pinnedTotalWidth: 676 }),
    ).toBe(false);
    expect(
      shouldEnableStickyPinning({ windowWidth: 1024, containerWidth: 732, pinnedTotalWidth: 560 }),
    ).toBe(false);
    expect(
      shouldEnableStickyPinning({ windowWidth: 1024, containerWidth: 732, pinnedTotalWidth: 440 }),
    ).toBe(false);

    // Desktop 1280px with 3 frozen patient columns (128 + 240 + 112 = 480px) stays sticky
    expect(
      shouldEnableStickyPinning({ windowWidth: 1280, containerWidth: 988, pinnedTotalWidth: 480 }),
    ).toBe(true);

    // Narrow sheet/modal container on desktop disables sticky pinning
    expect(
      shouldEnableStickyPinning({ windowWidth: 1440, containerWidth: 500, pinnedTotalWidth: 300 }),
    ).toBe(false);
  });

  it("calculates total pinned width including selection, left/right pinned columns, and rowActions", () => {
    const cols: ColumnDef<SampleRow>[] = [
      makeColumn("name", { pinned: "left", width: 220 }),
      makeColumn("role", { pinned: "left", width: 140 }),
      makeColumn("notes", { width: 200 }),
    ];
    expect(
      calculatePinnedTotalWidth(cols, {
        selectionEnabled: true,
        hasRowActions: true,
        rowActionsWidth: 136,
      }),
    ).toBe(40 + 220 + 140 + 136);
  });
});

describe("DataTable toolbar builders, pager, and SplitView mobile safeguards", () => {
  it("renders touch-safe pager controls with desktop compact override", () => {
    const html = renderToStaticMarkup(
      <DataTablePager
        pageIndex={1}
        pageSize={50}
        totalPages={3}
        totalRows={120}
        previousLabel="Previous"
        nextLabel="Next"
        onPageChange={vi.fn()}
      />,
    );

    expect(html).toContain("min-h-10");
    expect(html).toContain("min-w-10");
    expect(html).toContain("pointer-coarse:min-h-11");
    expect(html).toContain("pointer-coarse:min-w-11");
    expect(html).toContain("lg:pointer-fine:size-8");
  });

  it("prevents iOS zoom on FilterValueInput fields and gives clear buttons touch-safe targets", () => {
    const textCol = makeColumn("name", { filterType: "text" });
    const multiCol = makeColumn("tags", {
      filterType: "multi_enum",
      filterOptions: [{ value: "vip", label: "VIP" }],
    });
    const daysCol = makeColumn("created", { filterType: "date" });

    const textHtml = renderToStaticMarkup(
      <FilterValueInput
        column={textCol}
        rows={sampleRows}
        operator="contains"
        value="abc"
        onChange={vi.fn()}
      />,
    );
    expect(textHtml).toContain("text-base");
    expect(textHtml).toContain("lg:text-xs");
    expect(textHtml).toContain("pointer-coarse:text-base");

    const daysHtml = renderToStaticMarkup(
      <FilterValueInput
        column={daysCol}
        rows={sampleRows}
        operator="last_n_days"
        value={{ days: 7 }}
        onChange={vi.fn()}
      />,
    );
    expect(daysHtml).toContain("text-base");
    expect(daysHtml).toContain("pointer-coarse:text-base");

    const multiHtml = renderToStaticMarkup(
      <FilterValueInput
        column={multiCol}
        rows={sampleRows}
        operator="is_any_of"
        value={["vip"]}
        onChange={vi.fn()}
      />,
    );
    expect(multiHtml).toContain("text-base");
    expect(multiHtml).toContain("pointer-coarse:text-base");
    expect(multiHtml).toContain("min-h-9 min-w-9");
    expect(multiHtml).toContain("pointer-coarse:min-h-11 pointer-coarse:min-w-11");
  });

  it("renders touch-safe chip remove buttons in FilterBuilder", () => {
    const cols = [makeColumn("name", { filterType: "text" })];
    const html = renderToStaticMarkup(
      <FilterBuilder
        columns={cols}
        rows={sampleRows}
        filters={[{ id: "f1", field: "name", operator: "contains", value: "Alpha" }]}
        onChange={vi.fn()}
      />,
    );

    expect(html).toContain("min-h-9 min-w-9");
    expect(html).toContain("pointer-coarse:min-h-11 pointer-coarse:min-w-11");
  });

  it("hides freeze badge on ColumnVisibilityMenu trigger when mobile card view disables freezing", () => {
    const cols = [makeColumn("name"), makeColumn("status")];
    const mobileHtml = renderToStaticMarkup(
      <ColumnVisibilityMenu
        columns={cols}
        hiddenColumns={[]}
        onChange={vi.fn()}
        frozenColumns={["name"]}
        onFrozenColumnsChange={vi.fn()}
        freezeUnavailable
      />,
    );
    const desktopHtml = renderToStaticMarkup(
      <ColumnVisibilityMenu
        columns={cols}
        hiddenColumns={[]}
        onChange={vi.fn()}
        frozenColumns={["name"]}
        onFrozenColumnsChange={vi.fn()}
        freezeUnavailable={false}
      />,
    );

    expect(mobileHtml).not.toContain("lucide-pin");
    expect(desktopHtml).toContain("lucide-pin");
  });

  it("renders SplitView with safe-area insets, touch momentum scroll, and 40-44px close button", () => {
    const overlayHtml = renderToStaticMarkup(
      <SplitView
        viewMode="overlay"
        active
        pane={<div>Details</div>}
        onClose={vi.fn()}
      >
        <div>Table</div>
      </SplitView>,
    );

    expect(overlayHtml).toContain("pb-[max(0.75rem,var(--safe-area-bottom))]");
    expect(overlayHtml).toContain("pl-[var(--safe-area-left)]");
    expect(overlayHtml).toContain("pr-[var(--safe-area-right)]");
    expect(overlayHtml).toContain("overscroll-y-contain");
    expect(overlayHtml).toContain("[-webkit-overflow-scrolling:touch]");
    expect(overlayHtml).toContain("size-10");
    expect(overlayHtml).toContain("pointer-coarse:size-11");

    const splitHtml = renderToStaticMarkup(
      <SplitView
        viewMode="split"
        active
        pane={<div>Details</div>}
        onClose={vi.fn()}
      >
        <div>Table</div>
      </SplitView>,
    );

    expect(splitHtml).toContain("pb-[max(0.75rem,var(--safe-area-bottom))]");
    expect(splitHtml).toContain("pr-[var(--safe-area-right)]");
    expect(splitHtml).toContain("overscroll-y-contain");
    expect(splitHtml).toContain("[-webkit-overflow-scrolling:touch]");
    expect(splitHtml).toContain("size-10");
    expect(splitHtml).toContain("pointer-coarse:size-11");
  });
});
