import { useMemo, useState } from "react";
import { LoaderCircle, PillBottle } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { CountBadge } from "@/components/ui-shell";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { formatCount } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";
import type { MedicationImportHistoryEvent } from "@/pages/patients/data/clinical-document-import";
import type { MedicationHistorySeries } from "@/pages/patients/data/medication-document-import";
import { darreichungsformLabel } from "../../../data/medication-options";
import { ClinicalRecordSource } from "../clinical-record-source";

import {
  EVENT_WORDS,
  MEDICATION_SERIES_WORDS,
  localizedMedicationRoute,
  localizedMedicationStatus,
  medicationHistoryRegimen,
  medicationHistoryText,
  uiLang,
  type Bilingual,
} from "./helpers";

export function MedicationHistoryTree({
  series,
  total,
  loadingMore,
  tx,
  onLoadMore,
}: {
  series: MedicationHistorySeries[];
  total: number;
  loadingMore: boolean;
  tx: Bilingual;
  onLoadMore: () => void;
}) {
  const [openSeries, setOpenSeries] = useState<Record<string, boolean>>({});
  const language = uiLang(tx);
  const loadedEventCount = useMemo(
    () => series.reduce((sum, group) => sum + group.events.length, 0),
    [series],
  );

  const actionMeta = (action: MedicationImportHistoryEvent["event_type"]) => {
    if (action === "deduplicated") {
      return { label: tx("Подтверждено повторным документом", "Durch weiteres Dokument bestätigt"), tone: "border-slate-200 bg-slate-50 text-slate-700" };
    }
    if (action === "regimen_changed") {
      return { label: tx("Изменение схемы", "Schemaänderung"), tone: "border-sky-200 bg-sky-50 text-sky-800" };
    }
    if (action === "status_transition") {
      return { label: tx("Изменение статуса", "Statuswechsel"), tone: "border-amber-200 bg-amber-50 text-amber-800" };
    }
    if (action === "historical_observation") {
      return { label: tx("Историческое наблюдение", "Historische Beobachtung"), tone: "border-violet-200 bg-violet-50 text-violet-800" };
    }
    return { label: tx("Создано", "Erstellt"), tone: "border-emerald-200 bg-emerald-50 text-emerald-800" };
  };

  return (
    <section className="rounded-xl border border-border/70 bg-card">
      <header className="flex flex-wrap items-start justify-between gap-2 border-b border-border/60 px-4 py-3">
        <div className="flex flex-wrap items-center gap-2">
          <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={PillBottle}>{tx("История медикаментов", "Medikationsverlauf")}</SectionHeading></h3>
          <CountBadge>
            {formatCount(language as Lang, series.length, MEDICATION_SERIES_WORDS)}
          </CountBadge>
        </div>
        <Badge variant="outline" className="rounded-full border-sky-200 bg-sky-50 text-sky-800">
          {formatCount(language, total, EVENT_WORDS)}
        </Badge>
      </header>

      <div className="space-y-2 p-3">
        {series.length === 0 ? (
          <div className="rounded-xl border border-dashed border-border/60 bg-muted/20 px-5 py-8 text-sm text-muted-foreground">
            {tx("Пока нет записей", "Noch keine Einträge")}
          </div>
        ) : null}
        {series.map((group, index) => {
          const isOpen = openSeries[group.key] ?? index === 0;
          const current = group.current;
          const currentRegimen = current
            ? [
                current.staerke,
                darreichungsformLabel(current.form, language),
                localizedMedicationRoute(current.einnahmeform, tx),
                [current.dose_morgens, current.dose_mittags, current.dose_abends, current.dose_nachts]
                  .some(Boolean)
                  ? `${[current.dose_morgens ?? "0", current.dose_mittags ?? "0", current.dose_abends ?? "0", current.dose_nachts ?? "0"].join("-")}${current.einheit ? ` ${current.einheit}` : ""}`
                  : null,
              ].filter(Boolean).join(" · ")
            : "";
          return (
            <details
              key={group.key}
              open={isOpen}
              onToggle={(event) => {
                const nextOpen = event.currentTarget.open;
                setOpenSeries((currentMap) =>
                  currentMap[group.key] === nextOpen
                    ? currentMap
                    : { ...currentMap, [group.key]: nextOpen },
                );
              }}
              className="group rounded-lg border border-border/60 bg-card [content-visibility:auto] [contain-intrinsic-size:auto_72px]"
            >
              <summary className="grid cursor-pointer list-none gap-2 px-3 py-2.5 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center [&::-webkit-details-marker]:hidden">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <p className="truncate text-sm font-semibold text-foreground">
                      {current?.handelsname || group.identity || tx("Медикамент", "Medikament")}
                    </p>
                    {current?.wirkstoff && current.handelsname ? (
                      <span className="text-xs text-muted-foreground">{current.wirkstoff}</span>
                    ) : null}
                    {current?.status ? (
                      <Badge variant="outline" className="rounded-full border-emerald-200 bg-emerald-50 text-[10px] text-emerald-800">
                        {localizedMedicationStatus(current.status, tx)}
                      </Badge>
                    ) : null}
                  </div>
                  <p className="mt-0.5 break-words text-xs leading-4 text-muted-foreground">
                    {currentRegimen || tx("Текущая схема отсутствует", "Kein aktuelles Schema")}
                  </p>
                </div>
                <div className="flex items-center gap-2 sm:justify-end">
                  <span className="text-xs text-muted-foreground">
                    {formatCount(language, group.events.length, EVENT_WORDS)}
                  </span>
                  <span aria-hidden className="text-base text-muted-foreground transition-transform group-open:rotate-90">›</span>
                </div>
              </summary>

              {isOpen ? (
                <div className="border-t border-border/50 p-3">
                  {current ? (
                    <div className="mb-2.5 overflow-hidden rounded-lg border border-emerald-200/80 bg-emerald-50/25">
                      <div className="grid gap-1.5 border-b border-emerald-200/70 px-3 py-2.5 sm:grid-cols-[minmax(11rem,0.4fr)_minmax(0,1fr)] sm:items-center">
                        <p className="text-[10px] font-semibold text-emerald-800">{tx("Текущее состояние", "Aktueller Stand")}</p>
                        <p className="text-xs font-semibold text-foreground">{localizedMedicationStatus(current.status, tx)}</p>
                      </div>
                      <div className="grid gap-1.5 border-b border-emerald-200/70 px-3 py-2.5 sm:grid-cols-[minmax(11rem,0.4fr)_minmax(0,1fr)] sm:items-center">
                        <p className="text-[10px] font-semibold text-emerald-800">{tx("Схема", "Schema")}</p>
                        <p className="break-words text-xs text-foreground">{currentRegimen || "—"}</p>
                      </div>
                      <div className="grid gap-1.5 border-b border-emerald-200/70 px-3 py-2.5 sm:grid-cols-[minmax(11rem,0.4fr)_minmax(0,1fr)] sm:items-center">
                        <p className="text-[10px] font-semibold text-emerald-800">{tx("Дата источника", "Quelldatum")}</p>
                        <p className="text-xs text-foreground">{current.source_date || current.einnahme_von || "—"}</p>
                      </div>
                      <div className="grid gap-1.5 px-3 py-2.5 sm:grid-cols-[minmax(11rem,0.4fr)_minmax(0,1fr)] sm:items-center">
                        <p className="text-[10px] font-semibold text-emerald-800">{tx("Страна", "Land")}</p>
                        <p className="text-xs text-foreground">{current.source_country || "—"}</p>
                      </div>
                    </div>
                  ) : null}

                  <div className="overflow-hidden rounded-lg border border-border/50 bg-card">
                    {group.events.map((event) => {
                      const action = actionMeta(event.event_type);
                      const regimen = medicationHistoryRegimen(event.new_value, tx);
                      const status = medicationHistoryText(event.new_value, "status");
                      return (
                        <article key={event.id} className="border-b border-border/50 bg-card px-3 py-2.5 last:border-b-0">
                          <div className="flex flex-wrap items-start justify-between gap-2">
                            <div className="min-w-0">
                              <div className="flex flex-wrap items-center gap-1.5">
                                <Badge variant="outline" className={cn("rounded-full text-[10px]", action.tone)}>
                                  {action.label}
                                </Badge>
                                <span className="text-xs font-semibold text-foreground">
                                  {event.source_date
                                    ? formatAppDate(event.source_date) || event.source_date
                                    : formatAppDate(event.created_at)}
                                </span>
                                {status ? <span className="text-xs text-muted-foreground">{localizedMedicationStatus(status, tx)}</span> : null}
                              </div>
                              <p className="mt-1 break-words text-xs font-medium leading-5 text-foreground">
                                {regimen || tx("Схема не указана", "Kein Schema angegeben")}
                              </p>
                            </div>
                            <div className="max-w-full text-right text-[11px] leading-5 text-muted-foreground">
                              <ClinicalRecordSource
                                item={event}
                                tx={tx}
                                className="ml-auto max-w-[360px] [&>button]:ml-auto [&>span]:ml-auto"
                              />
                              <p>
                                {[event.source_country, event.source_page ? `${tx("стр.", "S.")} ${event.source_page}` : null]
                                  .filter(Boolean).join(" · ") || "—"}
                              </p>
                            </div>
                          </div>
                          {event.reviewed_by_name ? (
                            <p className="mt-1.5 text-[11px] text-muted-foreground">
                              {tx("Проверил", "Geprüft von")}: {event.reviewed_by_name}
                            </p>
                          ) : null}
                          {event.source_raw_text ? (
                            <details className="mt-2 rounded-md border border-border/40 bg-muted/10 px-2.5 py-1.5">
                              <summary className="cursor-pointer text-[11px] font-medium text-muted-foreground">
                                {tx("OCR-фрагмент", "OCR-Quelltext")}
                              </summary>
                              <p className="mt-1.5 max-h-40 overflow-y-auto whitespace-pre-wrap break-words font-mono text-[11px] leading-4 text-foreground">
                                {event.source_raw_text}
                              </p>
                            </details>
                          ) : null}
                        </article>
                      );
                    })}
                    {group.events.length === 0 ? (
                      <p className="rounded-lg border border-dashed border-border/60 px-4 py-5 text-sm text-muted-foreground">
                        {tx("Для текущей записи ещё нет OCR-событий.", "Für den aktuellen Eintrag gibt es noch keine OCR-Ereignisse.")}
                      </p>
                    ) : null}
                  </div>
                </div>
              ) : null}
            </details>
          );
        })}
        {total > loadedEventCount ? (
          <div className="flex justify-center pt-2">
            <Button type="button" variant="outline" disabled={loadingMore} onClick={onLoadMore}>
              {loadingMore ? <LoaderCircle className="size-4 animate-spin" /> : null}
              {tx("Загрузить более ранние события", "Ältere Ereignisse laden")}
            </Button>
          </div>
        ) : null}
      </div>
    </section>
  );
}
