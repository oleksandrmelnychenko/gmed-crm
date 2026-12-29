import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { withReadFields } from "@/pages/documents/model/document-date-reading";
import type { DocumentItem } from "@/pages/documents/model/types";

import { DocumentDateInput } from "./document-date-input";

const render = (value: string, document: Partial<DocumentItem>, lang: "de" | "ru" = "de") =>
  renderToStaticMarkup(
    <DocumentDateInput value={value} document={document as DocumentItem} lang={lang} onChange={() => undefined} />,
  );

describe("DocumentDateInput", () => {
  it("says that the date is being read", () => {
    const html = render("", { date_reading: true });
    expect(html).toContain("Datum wird gelesen");
    expect(html).not.toContain("nicht erkannt");
  });

  it("highlights a date that was not recognized", () => {
    expect(render("", { date_reading: false })).toContain("Datum nicht erkannt");
    expect(render("", {}, "ru")).toContain("Дата не распознана");
  });

  it("stays plain with a date and for generated documents", () => {
    expect(render("2023-04-19", {})).not.toContain("nicht erkannt");
    expect(render("", { generated_template_id: "single_order" })).not.toContain("nicht erkannt");
  });
});

describe("withReadFields", () => {
  it("takes what was read and keeps what was typed meanwhile", () => {
    expect(
      withReadFields(
        { date: "", type: "Attest", note: "" },
        { date: "", type: "uploaded_document", note: "" },
        { date: "2023-04-19", type: "befund", note: "" },
      ),
    ).toEqual({ date: "2023-04-19", type: "Attest", note: "" });
  });
});
