import { Fragment, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";

import { formatCount } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";
import { formatAppDate } from "@/lib/app-time-zone";

import type { PatientLabResult } from "../../../model/detail-resource-types";
import { labUnitKey } from "../../../model/lab-categories";
import { formatLabReference, formatLabResult } from "../../../model/lab-format";
import { PARAMETER_WORDS, uiLang, type Bilingual } from "./helpers";
import { isAbnormal, type LabChange, type LabMatrix as Matrix, type LabMatrixRow, type LabShownResult } from "./lab-matrix-model";

const NAME_CELL = "sticky left-0 z-10 w-[190px] min-w-[190px] max-w-[190px] border-r border-border/60 bg-card px-3 sm:w-[320px] sm:min-w-[320px] sm:max-w-[320px]";

function flagWord(result: PatientLabResult, tx: Bilingual) {
  if (result.abnormal_flag === "low") return tx("Ниже нормы", "Unter der Norm");
  if (result.abnormal_flag === "high") return tx("Выше нормы", "Über der Norm");
  if (result.abnormal_flag === "abnormal") return tx("Отклонение", "Auffällig");
  return null;
}

function Value({ result, unit, tx }: { result: LabShownResult; unit: string; tx: Bilingual }) {
  const word = flagWord(result, tx);
  const ownUnit = result.unit?.trim() ?? "";
  return (
    <span className={cn("block whitespace-nowrap", word && "font-semibold text-rose-700")} title={[word, formatLabReference(result.reference_text, uiLang(tx)), result.printed ? `${tx("В документе", "Im Dokument")}: ${result.printed}` : null].filter(Boolean).join(" · ") || undefined}>
      {formatLabResult(result, uiLang(tx))}
      {ownUnit && labUnitKey(ownUnit) !== labUnitKey(unit) ? <span className="ml-1 text-[11px] text-muted-foreground">{ownUnit}</span> : null}
      {word ? (
        <>
          <span aria-hidden="true" className="ml-1">{result.abnormal_flag === "low" ? "↓" : result.abnormal_flag === "high" ? "↑" : "!"}</span>
          <span className="sr-only">{word}</span>
        </>
      ) : null}
    </span>
  );
}

function Change({ change, tx }: { change: LabChange; tx: Bilingual }) {
  const locale = uiLang(tx) === "de" ? "de-DE" : "ru-RU";
  const signed = (value: number, digits: number) =>
    new Intl.NumberFormat(locale, { signDisplay: "exceptZero", minimumFractionDigits: digits, maximumFractionDigits: digits }).format(value);
  // Whether more is better depends on the analyte: the colour follows the norm.
  const tone = isAbnormal(change.to)
    ? "border-rose-200 bg-rose-50 text-rose-700"
    : isAbnormal(change.from)
      ? "border-emerald-200 bg-emerald-50 text-emerald-700"
      : "border-border bg-muted/50 text-muted-foreground";
  return (
    <span className="flex items-center justify-end gap-2" title={`${formatAppDate(change.from.measured_at)} → ${formatAppDate(change.to.measured_at)}`}>
      <span className="text-foreground">{signed(change.difference, change.digits)}</span>
      {change.percent === null ? null : (
        <span className={cn("min-w-[62px] rounded-full border px-2 py-0.5 text-center text-[11px] font-semibold", tone)}>
          {signed(change.percent, 1)}%
        </span>
      )}
    </span>
  );
}

export function LabMatrix({ matrix, tx, closedPanels, onClosedPanelsChange, renderDetails, selected, onToggleSelected }: {
  matrix: Matrix;
  closedPanels: ReadonlySet<string>;
  onClosedPanelsChange: (next: ReadonlySet<string>) => void;
  tx: Bilingual;
  renderDetails: (row: LabMatrixRow) => ReactNode;
  /** Rows chosen to be joined; without it no row can be chosen. */
  selected?: ReadonlySet<string>;
  onToggleSelected?: (row: LabMatrixRow) => void;
}) {
  const [openRow, setOpenRow] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement | null>(null);
  const several = matrix.dates.length > 1;
  const columns = 1 + matrix.dates.length + (several ? 1 : 0);

  // Details are as wide as the window, not as the table under it.
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => setWidth(element.clientWidth));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // With many examinations the latest ones are what is looked for.
  useLayoutEffect(() => {
    if (scroller.current) scroller.current.scrollLeft = scroller.current.scrollWidth;
  }, [matrix.dates.length]);

  const togglePanel = (key: string) => {
    const next = new Set(closedPanels);
    if (!next.delete(key)) next.add(key);
    onClosedPanelsChange(next);
  };

  return (
    <div ref={scroller} className="max-h-[680px] overflow-auto" data-testid="lab-matrix">
      <table className="w-full border-separate border-spacing-0 text-sm">
        <thead className="sticky top-0 z-20">
          <tr className="text-xs text-muted-foreground">
            <th scope="col" className={cn(NAME_CELL, "z-30 border-b bg-muted py-2 text-left font-semibold")}>{tx("Показатель", "Parameter")}</th>
            {matrix.dates.map((date) => (
              <th key={date} scope="col" className="min-w-[112px] border-b border-border/60 bg-muted px-3 py-2 text-right font-mono font-semibold tabular-nums">{formatAppDate(date)}</th>
            ))}
            {several ? <th scope="col" className="min-w-[160px] border-b border-l border-border/60 bg-muted px-3 py-2 text-right font-semibold">{tx("Изменение", "Veränderung")}</th> : null}
          </tr>
        </thead>
        <tbody>
          {matrix.panels.map((panel) => {
            const open = !closedPanels.has(panel.key);
            return (
              <Fragment key={panel.key}>
                <tr>
                  <th scope="rowgroup" colSpan={columns} className="border-b border-border/60 bg-muted/40 p-0 text-left">
                    <button type="button" aria-expanded={open} onClick={() => togglePanel(panel.key)}
                      className="sticky left-0 flex max-w-full items-center gap-2 px-3 py-2 text-left">
                      <ChevronRight aria-hidden="true" className={cn("size-4 shrink-0 text-muted-foreground transition-transform", open && "rotate-90")} />
                      <span className="truncate text-sm font-semibold text-foreground">{panel.name ?? tx("Без категории", "Ohne Kategorie")}</span>
                      <span className="shrink-0 text-xs font-normal text-muted-foreground">{formatCount(uiLang(tx), panel.rows.length, PARAMETER_WORDS)}</span>
                      {panel.abnormal > 0 ? (
                        <span className="shrink-0 rounded-full border border-rose-200 bg-rose-50 px-2 py-0.5 text-[11px] font-semibold text-rose-700">
                          {tx("Отклонений", "Auffällig")}: {panel.abnormal}
                        </span>
                      ) : null}
                    </button>
                  </th>
                </tr>
                {open ? panel.rows.map((row) => {
                  const expanded = openRow === row.key;
                  const unit = row.latest.unit?.trim() ?? "";
                  return (
                    <Fragment key={row.key}>
                      <tr className="group cursor-pointer" onClick={() => setOpenRow(expanded ? null : row.key)}>
                        <th scope="row" className={cn(NAME_CELL, "border-b border-b-border/40 py-1.5 text-left font-normal group-hover:bg-muted")}>
                          <span className="flex min-w-0 items-center gap-2">
                          {selected && onToggleSelected ? (
                            <input
                              type="checkbox"
                              className="size-4 shrink-0 cursor-pointer accent-[var(--primary)]"
                              checked={selected.has(row.key)}
                              aria-label={`${tx("Выбрать", "Auswählen")}: ${row.name}${unit ? `, ${unit}` : ""}`}
                              onClick={(event) => event.stopPropagation()}
                              onChange={() => onToggleSelected(row)}
                            />
                          ) : null}
                          <button type="button" aria-expanded={expanded} className="flex w-full min-w-0 items-center gap-2 text-left"
                            onClick={(event) => { event.stopPropagation(); setOpenRow(expanded ? null : row.key); }}>
                            <ChevronRight aria-hidden="true" className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", expanded && "rotate-90")} />
                            <span className="min-w-0">
                              <span className="block truncate font-medium text-foreground" title={row.name}>{row.name}</span>
                              <span className="block truncate text-[11px] text-muted-foreground" title={formatLabReference(row.latest.reference_text, uiLang(tx)) || undefined}>
                                {[unit, formatLabReference(row.latest.reference_text, uiLang(tx))].filter(Boolean).join(" · ") || "—"}
                              </span>
                            </span>
                          </button>
                          </span>
                        </th>
                        {matrix.dates.map((date) => {
                          const cell = row.cells.get(date);
                          return (
                            <td key={date} className="border-b border-border/40 px-3 py-1.5 text-right font-mono tabular-nums text-foreground group-hover:bg-muted/50">
                              {cell
                                ? cell.results.map((result) => <Value key={result.id} result={result} unit={unit} tx={tx} />)
                                : <span className="text-muted-foreground/60">—</span>}
                            </td>
                          );
                        })}
                        {several ? (
                          <td className="border-b border-l border-border/40 px-3 py-1.5 text-right font-mono tabular-nums group-hover:bg-muted/50">
                            {row.change
                              ? <Change change={row.change} tx={tx} />
                              : row.isNew
                                ? <span className="rounded-full border border-sky-200 bg-sky-50 px-2 py-0.5 font-sans text-[11px] font-semibold text-sky-700">{tx("Новый", "Neu")}</span>
                                : <span className="text-muted-foreground/60">—</span>}
                          </td>
                        ) : null}
                      </tr>
                      {expanded ? (
                        <tr>
                          <td colSpan={columns} className="border-b border-border/60 bg-muted/40 p-0">
                            <div className="sticky left-0 p-1.5" style={{ width: width || undefined }}>{renderDetails(row)}</div>
                          </td>
                        </tr>
                      ) : null}
                    </Fragment>
                  );
                }) : null}
              </Fragment>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
