import { describe, expect, it } from "vitest";

import { applyFilters, evaluatePredicate, parseNumberOperand, type FilterContext } from "./filter-logic";
import type { FilterPredicate } from "./types";

type Row = {
  id: string;
  name: string;
  age: number | null;
  email: string | null;
  tags: string[];
  insurance: "private" | "public" | "self_pay" | null;
  insuranceProvider?: string | null;
  birth: string | null;
  created: string;
  active: boolean;
};

const rows: Row[] = [
  { id: "1", name: "Anna Müller", age: 34, email: "anna@example.com", tags: ["VIP", "DE"], insurance: "private", insuranceProvider: " Albatros ", birth: "1991-05-14", created: "2026-04-10", active: true },
  { id: "2", name: "Boris Petrov", age: 52, email: null, tags: ["RU"], insurance: "public", birth: "1973-11-02", created: "2026-04-18", active: true },
  { id: "3", name: "Clara O'Neill", age: null, email: "clara@mail.com", tags: [], insurance: null, birth: null, created: "2026-03-01", active: false },
  { id: "4", name: "Дмитро Мельник", age: 41, email: "d.melnyk@mail.com", tags: ["UA", "VIP"], insurance: "self_pay", birth: "1984-08-20", created: "2026-04-20", active: true },
];

const ctx: FilterContext<Row> = {
  accessors: {
    name: (r) => r.name,
    age: (r) => r.age,
    email: (r) => r.email,
    tags: (r) => r.tags,
    insurance: (r) => r.insurance,
    insuranceProvider: (r) => r.insuranceProvider,
    birth: (r) => r.birth,
    created: (r) => r.created,
    active: (r) => r.active,
  },
  now: new Date("2026-04-21T00:00:00Z"),
};

function pred(field: string, operator: FilterPredicate["operator"], value: FilterPredicate["value"]): FilterPredicate {
  return { id: `${field}:${operator}`, field, operator, value };
}

describe("evaluatePredicate — empties", () => {
  it("is_empty on null", () => {
    expect(evaluatePredicate(rows[1], pred("email", "is_empty", null), ctx)).toBe(true);
  });
  it("is_empty on empty string", () => {
    const r = { ...rows[0], email: "   " };
    expect(evaluatePredicate(r, pred("email", "is_empty", null), ctx)).toBe(true);
  });
  it("is_empty on empty array", () => {
    expect(evaluatePredicate(rows[2], pred("tags", "is_empty", null), ctx)).toBe(true);
  });
  it("is_not_empty on populated field", () => {
    expect(evaluatePredicate(rows[0], pred("email", "is_not_empty", null), ctx)).toBe(true);
  });
});

describe("evaluatePredicate — contains", () => {
  it("case-insensitive substring", () => {
    expect(evaluatePredicate(rows[0], pred("name", "contains", "müller"), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("name", "contains", "MÜLLER"), ctx)).toBe(true);
  });
  it("does_not_contain", () => {
    expect(evaluatePredicate(rows[0], pred("name", "does_not_contain", "petrov"), ctx)).toBe(true);
    expect(evaluatePredicate(rows[1], pred("name", "does_not_contain", "petrov"), ctx)).toBe(false);
  });
  it("unicode contains", () => {
    expect(evaluatePredicate(rows[3], pred("name", "contains", "Мельник"), ctx)).toBe(true);
  });
  it("empty operand returns true (no-op)", () => {
    expect(evaluatePredicate(rows[0], pred("name", "contains", ""), ctx)).toBe(true);
  });
  it("contains on null field", () => {
    expect(evaluatePredicate(rows[2], pred("email", "contains", "any"), ctx)).toBe(false);
  });
});

describe("evaluatePredicate — is / is_not / equals", () => {
  it("is string equals", () => {
    expect(evaluatePredicate(rows[0], pred("insurance", "is", "private"), ctx)).toBe(true);
    expect(evaluatePredicate(rows[1], pred("insurance", "is", "private"), ctx)).toBe(false);
  });
  it("matches enum strings case/space-insensitively", () => {
    expect(evaluatePredicate(rows[0], pred("insuranceProvider", "is", "albatros"), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("insuranceProvider", "is", "  ALBATROS  "), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("insuranceProvider", "is_not", "  ALBATROS  "), ctx)).toBe(false);
  });
  it("is on null field returns false", () => {
    expect(evaluatePredicate(rows[2], pred("insurance", "is", "private"), ctx)).toBe(false);
  });
  it("is_not on null field returns true (field-is-null passes is_not-X)", () => {
    expect(evaluatePredicate(rows[2], pred("insurance", "is_not", "private"), ctx)).toBe(true);
  });
  it("is boolean", () => {
    expect(evaluatePredicate(rows[0], pred("active", "is", true), ctx)).toBe(true);
    expect(evaluatePredicate(rows[2], pred("active", "is", true), ctx)).toBe(false);
    expect(evaluatePredicate(rows[2], pred("active", "is", false), ctx)).toBe(true);
  });
  it("a day filter finds the timestamps of that Berlin day (QA 2026-10-31, S2-2)", () => {
    const at = (created: string) => ({ ...rows[0], created });
    const day = pred("created", "is", "2026-10-30");
    expect(evaluatePredicate(at("2026-10-30T08:00:00Z"), day, ctx)).toBe(true);
    expect(evaluatePredicate(at("2026-10-29T23:30:00Z"), day, ctx)).toBe(true);
    expect(evaluatePredicate(at("2026-10-31T08:00:00Z"), day, ctx)).toBe(false);
  });
  it("no number crashes a date comparison (QA 2026-10-31, S2-1)", () => {
    const far = { ...rows[0], age: Number.MAX_SAFE_INTEGER };
    expect(evaluatePredicate(far, pred("age", "before", "2026-11-08"), ctx)).toBe(false);
    expect(evaluatePredicate(far, pred("age", "between", { from: "2026-11-08" }), ctx)).toBe(false);
  });
  it("before and after compare numbers as numbers", () => {
    expect(evaluatePredicate(rows[0], pred("age", "before", "40"), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("age", "after", "40"), ctx)).toBe(false);
    expect(evaluatePredicate(rows[0], pred("age", "between", { from: "30", to: "40" }), ctx)).toBe(true);
  });
  it("equals on number", () => {
    expect(evaluatePredicate(rows[0], pred("age", "equals", "34"), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("age", "equals", "35"), ctx)).toBe(false);
  });
  it("equals with an empty string is a no-op for default number filters", () => {
    expect(applyFilters(rows, [pred("age", "equals", "")], ctx)).toEqual(rows);
  });
  it("takes amounts as GMED shows them (QA T2-24)", () => {
    const amount = { ...rows[0], age: 1000 };
    expect(evaluatePredicate(amount, pred("age", "equals", "1.000,00"), ctx)).toBe(true);
    expect(evaluatePredicate(amount, pred("age", "equals", "1.000,00 €"), ctx)).toBe(true);
    expect(evaluatePredicate(amount, pred("age", "equals", "1000.00"), ctx)).toBe(true);
    expect(evaluatePredicate(amount, pred("age", "before", "1.500"), ctx)).toBe(true);
    expect(evaluatePredicate(amount, pred("age", "after", "999,99"), ctx)).toBe(true);
    expect(evaluatePredicate(amount, pred("age", "between", { from: "500", to: "1.000,00" }), ctx)).toBe(true);
    expect(evaluatePredicate(amount, pred("age", "between", { from: "1.000,01" }), ctx)).toBe(false);
  });
});

describe("parseNumberOperand", () => {
  it("reads the German grouping and decimal comma, and refuses other text", () => {
    expect(parseNumberOperand("1.000,00")).toBe(1000);
    expect(parseNumberOperand("12.345.678,9 €")).toBe(12345678.9);
    expect(parseNumberOperand(`1.000,00${String.fromCharCode(0xa0)}€`)).toBe(1000);
    expect(parseNumberOperand("1.500")).toBe(1500);
    expect(parseNumberOperand("1.5")).toBe(1.5);
    expect(parseNumberOperand("2,5")).toBe(2.5);
    expect(parseNumberOperand("-40")).toBe(-40);
    expect(parseNumberOperand("abc")).toBeNull();
    expect(parseNumberOperand("1.00.0")).toBeNull();
  });
});

describe("evaluatePredicate — is_any_of / is_none_of", () => {
  it("is_any_of matches one", () => {
    expect(evaluatePredicate(rows[0], pred("insurance", "is_any_of", ["private", "public"]), ctx)).toBe(true);
    expect(evaluatePredicate(rows[3], pred("insurance", "is_any_of", ["private", "public"]), ctx)).toBe(false);
  });
  it("is_any_of matches string options case/space-insensitively", () => {
    expect(evaluatePredicate(rows[0], pred("insuranceProvider", "is_any_of", [" albatros "]), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("insuranceProvider", "is_none_of", [" albatros "]), ctx)).toBe(false);
  });
  it("is_any_of empty list = no-op (keeps row)", () => {
    expect(evaluatePredicate(rows[0], pred("insurance", "is_any_of", []), ctx)).toBe(true);
  });
  it("is_none_of excludes matches", () => {
    expect(evaluatePredicate(rows[0], pred("insurance", "is_none_of", ["private"]), ctx)).toBe(false);
    expect(evaluatePredicate(rows[1], pred("insurance", "is_none_of", ["private"]), ctx)).toBe(true);
  });
  it("is_none_of on null field passes (not in list)", () => {
    expect(evaluatePredicate(rows[2], pred("insurance", "is_none_of", ["private"]), ctx)).toBe(true);
  });
});

describe("evaluatePredicate — has_any / has_all / has_none", () => {
  it("has_any matches overlap", () => {
    expect(evaluatePredicate(rows[0], pred("tags", "has_any", ["VIP"]), ctx)).toBe(true);
    expect(evaluatePredicate(rows[1], pred("tags", "has_any", ["VIP"]), ctx)).toBe(false);
  });
  it("has_any normalizes tag values", () => {
    expect(evaluatePredicate(rows[0], pred("tags", "has_any", [" vip "]), ctx)).toBe(true);
  });
  it("has_all requires all", () => {
    expect(evaluatePredicate(rows[0], pred("tags", "has_all", ["VIP", "DE"]), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("tags", "has_all", ["VIP", "RU"]), ctx)).toBe(false);
  });
  it("has_none excludes any overlap", () => {
    expect(evaluatePredicate(rows[0], pred("tags", "has_none", ["RU"]), ctx)).toBe(true);
    expect(evaluatePredicate(rows[1], pred("tags", "has_none", ["RU"]), ctx)).toBe(false);
  });
  it("has_all on empty field fails", () => {
    expect(evaluatePredicate(rows[2], pred("tags", "has_all", ["VIP"]), ctx)).toBe(false);
  });
  it("empty operand list = no-op", () => {
    expect(evaluatePredicate(rows[0], pred("tags", "has_any", []), ctx)).toBe(true);
  });
});

describe("evaluatePredicate — date operators", () => {
  it("before", () => {
    expect(evaluatePredicate(rows[1], pred("birth", "before", "1980-01-01"), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("birth", "before", "1980-01-01"), ctx)).toBe(false);
  });
  it("after", () => {
    expect(evaluatePredicate(rows[0], pred("birth", "after", "1980-01-01"), ctx)).toBe(true);
    expect(evaluatePredicate(rows[1], pred("birth", "after", "1980-01-01"), ctx)).toBe(false);
  });
  it("before on null field fails", () => {
    expect(evaluatePredicate(rows[2], pred("birth", "before", "2000-01-01"), ctx)).toBe(false);
  });
  it("between includes both bounds", () => {
    expect(evaluatePredicate(rows[0], pred("birth", "between", { from: "1990-01-01", to: "1995-12-31" }), ctx)).toBe(true);
    expect(evaluatePredicate(rows[1], pred("birth", "between", { from: "1990-01-01", to: "1995-12-31" }), ctx)).toBe(false);
  });
  it("between with only from", () => {
    expect(evaluatePredicate(rows[0], pred("birth", "between", { from: "1980-01-01" }), ctx)).toBe(true);
    expect(evaluatePredicate(rows[1], pred("birth", "between", { from: "1980-01-01" }), ctx)).toBe(false);
  });
  it("compares timestamps by their German calendar day", () => {
    const at = (created: string) => ({ ...rows[0], created });
    // 22:30Z is already 28 Sep in Berlin; 21:30Z is still the 27th (though the 28th in Kyiv).
    const earlyBerlinDay = at("2026-09-27T22:30:00Z");
    const lateBerlinDay = at("2026-09-27T21:30:00Z");
    const on28 = pred("created", "between", { from: "2026-09-28", to: "2026-09-28" });
    expect(evaluatePredicate(earlyBerlinDay, on28, ctx)).toBe(true);
    expect(evaluatePredicate(lateBerlinDay, on28, ctx)).toBe(false);
    expect(evaluatePredicate(lateBerlinDay, pred("created", "before", "2026-09-28"), ctx)).toBe(true);
    expect(evaluatePredicate(earlyBerlinDay, pred("created", "before", "2026-09-28"), ctx)).toBe(false);
    expect(evaluatePredicate(earlyBerlinDay, pred("created", "after", "2026-09-27"), ctx)).toBe(true);
    expect(evaluatePredicate(at("2026-09-28T21:59:00Z"), pred("created", "between", { to: "2026-09-28" }), ctx)).toBe(true);
  });
  it("date filters with empty operands are no-ops", () => {
    expect(evaluatePredicate(rows[0], pred("birth", "before", ""), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("birth", "after", ""), ctx)).toBe(true);
    expect(evaluatePredicate(rows[0], pred("birth", "between", {}), ctx)).toBe(true);
  });
  it("last_n_days", () => {
    expect(evaluatePredicate(rows[3], pred("created", "last_n_days", { days: 7 }), ctx)).toBe(true);
    expect(evaluatePredicate(rows[2], pred("created", "last_n_days", { days: 7 }), ctx)).toBe(false);
  });
  it("last_n_days invalid days = no-op", () => {
    expect(evaluatePredicate(rows[0], pred("created", "last_n_days", { days: 0 }), ctx)).toBe(true);
  });
});

describe("evaluatePredicate — unknown field", () => {
  it("returns true when accessor missing", () => {
    expect(evaluatePredicate(rows[0], pred("nonexistent", "is", "X"), ctx)).toBe(true);
  });
});

describe("applyFilters", () => {
  it("empty predicates returns all rows (copy)", () => {
    const result = applyFilters(rows, [], ctx);
    expect(result).toHaveLength(rows.length);
    expect(result).not.toBe(rows);
  });
  it("AND combining multiple predicates", () => {
    const result = applyFilters(rows, [
      pred("active", "is", true),
      pred("tags", "has_any", ["VIP"]),
    ], ctx);
    expect(result.map((r) => r.id)).toEqual(["1", "4"]);
  });
  it("no matches returns empty array", () => {
    const result = applyFilters(rows, [
      pred("insurance", "is", "private"),
      pred("name", "contains", "Petrov"),
    ], ctx);
    expect(result).toEqual([]);
  });
});
