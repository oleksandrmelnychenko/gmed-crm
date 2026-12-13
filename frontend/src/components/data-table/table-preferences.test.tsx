import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { DataTableSurface } from "./data-table-surface";
import {
  isPersistableFilter,
  readTablePreferences,
  tablePreferenceScope,
  writeTablePreferences,
} from "./table-preferences";
import type { ColumnDef, FilterPredicate } from "./types";

type Row = { id: string; name: string; status: string; city: string };

function memoryStorage(): Storage {
  const items = new Map<string, string>();
  return {
    get length() {
      return items.size;
    },
    clear: () => items.clear(),
    getItem: (key) => items.get(key) ?? null,
    key: (index) => [...items.keys()][index] ?? null,
    removeItem: (key) => void items.delete(key),
    setItem: (key, value) => void items.set(key, String(value)),
  };
}

const columns: ColumnDef<Row>[] = [
  { id: "name", label: "Name", accessor: (row) => row.name },
  {
    id: "status",
    label: "Status",
    accessor: (row) => row.status,
    filterType: "enum",
    filterOptions: [
      { value: "Активно", label: "Активно" },
      { value: "Черновик", label: "Черновик" },
    ],
  },
  { id: "city", label: "City", accessor: (row) => row.city },
];

const rows: Row[] = [
  { id: "1", name: "Alpha", status: "Активно", city: "Berlin" },
  { id: "2", name: "Beta", status: "Черновик", city: "Hamburg" },
];

beforeEach(() => {
  vi.stubGlobal("window", {
    localStorage: memoryStorage(),
    location: { pathname: "/providers" },
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("tablePreferenceScope", () => {
  it("names one view per table, not per record", () => {
    expect(
      tablePreferenceScope(
        "patient-billing-expenses-6bf55377-9ea2-4901-a6e0-879b7bdd6944",
        [],
        "/x",
      ),
    ).toBe("table:patient-billing-expenses-:id");
    expect(
      tablePreferenceScope(
        undefined,
        ["file", "number", "date", "status"],
        "/patients/6bf55377-9ea2-4901-a6e0-879b7bdd6944",
      ),
    ).toBe("table:/patients/:id#file,number,date");
  });
});

describe("isPersistableFilter", () => {
  const predicate = (field: string, operator: FilterPredicate["operator"], value: FilterPredicate["value"]) =>
    ({ id: field, field, operator, value }) satisfies FilterPredicate;

  it("keeps fixed choices, dates and empty checks, never typed text", () => {
    expect(isPersistableFilter(predicate("status", "is", "Активно"), columns[1])).toBe(true);
    expect(isPersistableFilter(predicate("name", "contains", "Ivanov"), columns[0])).toBe(false);
    expect(isPersistableFilter(predicate("name", "is_empty", null), columns[0])).toBe(true);
    expect(
      isPersistableFilter(predicate("date", "last_n_days", { days: 7 }), {
        id: "date",
        label: "Date",
        accessor: () => "",
        filterType: "date",
      }),
    ).toBe(true);
  });

  it("drops a choice from a list built out of the rows (names)", () => {
    expect(
      isPersistableFilter(predicate("patient", "is", "Anna Relcheck"), {
        id: "patient",
        label: "Patient",
        accessor: () => "",
        filterType: "enum",
        filterOptions: (list) => list.map(() => ({ value: "x", label: "x" })),
      }),
    ).toBe(false);
  });
});

describe("DataTableSurface view preferences", () => {
  it("opens with the columns, sort and filters the user left", () => {
    const scope = tablePreferenceScope(undefined, ["name", "status", "city"], "/providers");
    writeTablePreferences(scope, {
      lang: "ru",
      hidden: ["city"],
      filters: [{ id: "f1", field: "status", operator: "is", value: "Черновик" }],
      sort: [{ field: "name", dir: "desc" }],
    });

    const html = renderToStaticMarkup(
      <DataTableSurface rows={rows} columns={columns} rowId={(row) => row.id} />,
    );

    expect(html).toContain("Beta");
    expect(html).not.toContain("Alpha");
    expect(html).not.toContain(">City<");
    expect(html).not.toContain("Hamburg");
  });

  it("drops stored filters set in another language", () => {
    const scope = tablePreferenceScope(undefined, ["name", "status", "city"], "/providers");
    writeTablePreferences(scope, {
      lang: "de",
      filters: [{ id: "f1", field: "status", operator: "is", value: "Entwurf" }],
    });

    const html = renderToStaticMarkup(
      <DataTableSurface rows={rows} columns={columns} rowId={(row) => row.id} />,
    );

    expect(html).toContain("Alpha");
    expect(html).toContain("Beta");
  });

  it("stores nothing when the view is the table's default", () => {
    const scope = tablePreferenceScope("providers-list", [], "/providers");
    writeTablePreferences(scope, { lang: "ru", hidden: [], shown: [] });
    expect(readTablePreferences(scope)).toBeNull();
  });
});
