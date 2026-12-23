import type { ReactNode } from "react";
import { ExternalLink } from "lucide-react";

import { formatAppDate } from "@/lib/app-time-zone";
import type { Translations } from "@/lib/i18n";

import type { ListEntry, SanctionsHit } from "./api";
import { countryList, dobMatchLabel, formatListBirthDate, listEntryNames, regulationLabel, safeLegalActUrl } from "./model";

export function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid gap-0.5 sm:grid-cols-[140px_minmax(0,1fr)] sm:gap-3">
      <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
      <dd className="min-w-0 break-words text-[13px]">{children || "—"}</dd>
    </div>
  );
}

/** What the EU list says about one person or organisation. */
export function ListEntryDetails({ entry, dob, listVersionDate, t, lang }: {
  entry: ListEntry;
  dob: SanctionsHit["match_details"]["dob"];
  listVersionDate: string | null;
  t: Translations;
  lang: "ru" | "de";
}) {
  const listBirthDates = entry.birth_dates
    .map((birth) => formatListBirthDate(birth, t))
    .filter(Boolean)
    .join("; ");
  const dobMatch = dobMatchLabel(dob, t);
  return (
    <dl className="space-y-2">
      <Row label={t.sanctions_field_names}>
        <ul className="space-y-0.5">
          {listEntryNames(entry).map((listName) => (
            <li key={listName}>{listName}</li>
          ))}
        </ul>
      </Row>
      {entry.subject_type === "entity" ? null : (
        <Row label={t.sanctions_field_dob}>
          {listBirthDates}
          {dobMatch ? (
            <>
              {listBirthDates ? " " : null}
              <span className="text-xs text-muted-foreground">{dobMatch}</span>
            </>
          ) : null}
        </Row>
      )}
      {entry.subject_type === "entity" ? null : (
        <Row label={t.sanctions_field_citizenships}>{countryList(entry.citizenships, lang)}</Row>
      )}
      <Row label={t.sanctions_field_regulation}>
        <ul className="space-y-0.5">
          {entry.regulations.map((regulation, index) => {
            const url = safeLegalActUrl(regulation.url);
            return (
              <li key={`${regulation.number_title ?? ""}-${index}`} className="flex flex-wrap items-center gap-1.5">
                <span>{regulationLabel(regulation)}</span>
                {regulation.publication_date ? (
                  <span className="text-xs text-muted-foreground">{formatAppDate(regulation.publication_date)}</span>
                ) : null}
                {url ? (
                  <a
                    href={url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="inline-flex items-center gap-0.5 text-xs font-semibold text-primary hover:underline"
                  >
                    {t.sanctions_legal_act}
                    <ExternalLink className="size-3" aria-hidden />
                  </a>
                ) : null}
              </li>
            );
          })}
        </ul>
      </Row>
      <Row label={t.sanctions_field_eu_reference}>{entry.eu_reference ?? ""}</Row>
      {entry.un_reference ? <Row label={t.sanctions_field_un_reference}>{entry.un_reference}</Row> : null}
      {entry.remark ? (
        <Row label={t.sanctions_field_remark}>
          <span className="whitespace-pre-line text-xs">{entry.remark}</span>
        </Row>
      ) : null}
      <Row label={t.sanctions_field_list_version}>{listVersionDate ? formatAppDate(listVersionDate) : ""}</Row>
    </dl>
  );
}
