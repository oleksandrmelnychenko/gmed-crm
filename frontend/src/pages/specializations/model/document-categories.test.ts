import { describe, expect, it } from "vitest";

import type { DirectoryCategory } from "../data/document-categories-api";
import { categoryError, groupCategories } from "./document-categories";

const item = (key: string, parent_key: string | null, name_de: string, name_ru: string): DirectoryCategory => ({
  key,
  parent_key,
  name_de,
  name_ru,
  selectable: true,
  custom: false,
  document_count: 0,
});

const directory = [
  item("finance", null, "Finanzen", "Финансы"),
  item("invoice", "finance", "Rechnung", "Счёт"),
  item("insurance", "finance", "Versicherung", "Страхование"),
  item("other", null, "Sonstige", "Прочее"),
];

const keys = (search: string) =>
  groupCategories(directory, search).map(({ group, items }) => [group.key, items.map((entry) => entry.key)]);

describe("document category directory", () => {
  it("keeps empty groups and searches both languages", () => {
    expect(keys("")).toEqual([
      ["finance", ["invoice", "insurance"]],
      ["other", []],
    ]);
    expect(keys("rechn")).toEqual([["finance", ["invoice"]]]);
    expect(keys("финансы")).toEqual([["finance", ["invoice", "insurance"]]]);
    expect(keys("xyz")).toEqual([]);
  });

  it("names the server refusals in the page language", () => {
    const tx = (_ru: string, de: string) => de;
    expect(categoryError(new Error("Category is used by documents"), tx)).toBe(
      "Die Kategorie wird in Dokumenten verwendet.",
    );
  });
});
