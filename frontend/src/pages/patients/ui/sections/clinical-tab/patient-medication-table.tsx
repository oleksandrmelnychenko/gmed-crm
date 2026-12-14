import { Fragment, useMemo, type ReactNode } from "react";

import { appDateKey } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import type { ClinicalMedication } from "@/pages/patients/data/patient-clinical";
import { darreichungsformLabel } from "../../../data/medication-options";
import { ClinicalRecordSource } from "../clinical-record-source";

import {
  attributionLabel,
  dateOnly,
  groupedClinicalItems,
  medicationHasEnded,
  uiLang,
  type Bilingual,
  type ClinicalSectionGroup,
  type IndexedClinicalItem,
} from "./helpers";

export function PatientMedicationTable({
  canManage,
  groupOf,
  groups,
  indexed,
  renderActions,
  tx,
}: {
  canManage: boolean;
  groupOf?: (item: ClinicalMedication) => string;
  groups?: ClinicalSectionGroup[];
  indexed: IndexedClinicalItem<ClinicalMedication>[];
  renderActions: (item: ClinicalMedication, index: number) => ReactNode;
  tx: Bilingual;
}) {
  const language = uiLang(tx);
  const fallbackLabel = tx("Другое", "Weitere");
  const sections = useMemo(
    () => groupedClinicalItems(indexed, groups, groupOf, fallbackLabel),
    [fallbackLabel, groupOf, groups, indexed],
  );
  const today = appDateKey();
  const columnCount = canManage ? 13 : 12;
  const doseCell = (value: string | null) => {
    const normalized = value?.trim() ?? "";
    return normalized || <span aria-hidden="true" className="text-muted-foreground/35">—</span>;
  };

  const headCell = "px-2.5 py-2 text-xs font-medium text-muted-foreground";
  const headDoseCell = "px-1.5 py-2 text-center text-xs font-medium text-muted-foreground";
  const bodyCell = "break-words px-2.5 py-2.5 align-middle leading-snug text-foreground";
  const bodyDoseCell = "px-1.5 py-2.5 text-center align-middle font-mono tabular-nums text-foreground";

  return (
    <div className="bg-card">
      <div className="divide-y divide-border/40 lg:hidden">
        {sections.map((section) => (
          <Fragment key={section.key}>
            {section.label && section.key !== "dauer" ? (
              <div className="bg-muted/55 px-3 py-1.5 text-[11px] font-semibold text-muted-foreground">
                {section.label}
              </div>
            ) : null}
            {section.rows.map(({ item, index }) => {
              const attribution = attributionLabel(item, language);
              const ended = medicationHasEnded(item, today);
              const formLabel = darreichungsformLabel(item.form, language);
              const subtitleParts = [item.staerke, formLabel].filter(Boolean);
              return (
                <div
                  key={item.id ?? index}
                  className={cn(
                    "space-y-2.5 p-3 text-xs transition-colors",
                    ended
                      ? "bg-rose-50/70"
                      : item.on_hold
                        ? "bg-amber-50/70"
                        : "bg-card",
                  )}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <p className="whitespace-pre-line break-words text-sm font-medium leading-snug text-foreground">
                        {item.wirkstoff || "—"}
                      </p>
                      <p className="break-words text-xs text-muted-foreground">
                        <span className="font-medium text-foreground">
                          {item.handelsname || tx("Без названия", "Ohne Namen")}
                        </span>
                        {subtitleParts.length > 0 ? (
                          <span className="font-mono"> · {subtitleParts.join(" · ")}</span>
                        ) : null}
                      </p>
                      {item.einnahme_bis ? (
                        <span
                          className={cn(
                            "block text-[11px] font-semibold",
                            ended ? "text-rose-700" : "text-emerald-700",
                          )}
                        >
                          {ended
                            ? tx("Приём завершён", "Einnahme beendet")
                            : tx("Приём до", "Einnahme bis")}{" "}
                          {dateOnly(item.einnahme_bis)}
                        </span>
                      ) : null}
                    </div>
                    {canManage ? (
                      <div className="shrink-0">{renderActions(item, index)}</div>
                    ) : null}
                  </div>

                  {item.on_hold ? (
                    <div className="rounded-md border border-amber-200/80 bg-amber-100/60 px-2.5 py-2 text-amber-900">
                      <span className="block text-[11px] font-semibold">
                        {tx("На холд", "Auf Hold")}
                        {item.hold_from ? ` ${tx("с", "seit")} ${dateOnly(item.hold_from)}` : ""}
                        {item.hold_until ? ` ${tx("до", "bis")} ${dateOnly(item.hold_until)}` : ""}
                      </span>
                      {item.hold_note ? (
                        <span className="mt-0.5 block break-words text-[11px] font-normal">
                          {item.hold_note}
                        </span>
                      ) : null}
                    </div>
                  ) : (
                    <div className="rounded-md border border-border/60 bg-muted/20 p-2">
                      <div className="grid grid-cols-4 gap-1.5 text-center">
                        <div className="min-w-0">
                          <span className="block text-[10px] text-muted-foreground">{tx("Утро", "Morgens")}</span>
                          <span className="mt-0.5 block font-mono tabular-nums text-foreground">
                            {doseCell(item.dose_morgens)}
                          </span>
                        </div>
                        <div className="min-w-0">
                          <span className="block text-[10px] text-muted-foreground">{tx("День", "Mittags")}</span>
                          <span className="mt-0.5 block font-mono tabular-nums text-foreground">
                            {doseCell(item.dose_mittags)}
                          </span>
                        </div>
                        <div className="min-w-0">
                          <span className="block text-[10px] text-muted-foreground">{tx("Вечер", "Abends")}</span>
                          <span className="mt-0.5 block font-mono tabular-nums text-foreground">
                            {doseCell(item.dose_abends)}
                          </span>
                        </div>
                        <div className="min-w-0">
                          <span className="block text-[10px] text-muted-foreground">{tx("Ночь", "Zur Nacht")}</span>
                          <span className="mt-0.5 block font-mono tabular-nums text-foreground">
                            {doseCell(item.dose_nachts)}
                          </span>
                        </div>
                      </div>
                      {item.einheit ? (
                        <p className="mt-1.5 border-t border-border/50 pt-1 text-[11px] text-muted-foreground">
                          {tx("Ед.", "Einheit")}: <span className="text-foreground">{item.einheit}</span>
                        </p>
                      ) : null}
                    </div>
                  )}

                  {item.grund || item.hinweis || attribution ? (
                    <div className="space-y-1 text-xs">
                      {item.grund ? (
                        <p className="break-words">
                          <span className="font-medium text-muted-foreground">{tx("Показание", "Grund")}: </span>
                          <span className="text-foreground">{item.grund}</span>
                        </p>
                      ) : null}
                      {item.hinweis ? (
                        <p className="whitespace-pre-line break-words">
                          <span className="font-medium text-muted-foreground">{tx("Указания", "Hinweise")}: </span>
                          <span className="text-foreground">{item.hinweis}</span>
                        </p>
                      ) : null}
                      {attribution ? (
                        <p className="break-words text-[11px] leading-snug text-muted-foreground">
                          {attribution}
                        </p>
                      ) : null}
                    </div>
                  ) : null}

                  <div className="min-w-0">
                    <ClinicalRecordSource item={item} tx={tx} />
                  </div>
                </div>
              );
            })}
          </Fragment>
        ))}
      </div>

      <div className="hidden overflow-x-auto lg:block">
        <table className="w-full min-w-[1160px] border-collapse text-left text-xs">
          <thead className="border-b border-border/40 bg-card">
            <tr>
              <th scope="col" className={headCell}>{tx("ACT-значение", "ACT-Bedeutung")}</th>
              <th scope="col" className={headCell}>{tx("Торговое название", "Handelsname")}</th>
              <th scope="col" className={headCell}>{tx("Дозировка", "Stärke")}</th>
              <th scope="col" className={headCell}>{tx("Форма", "Form")}</th>
              <th scope="col" className={headDoseCell}>{tx("Утро", "Morgens")}</th>
              <th scope="col" className={headDoseCell}>{tx("День", "Mittags")}</th>
              <th scope="col" className={headDoseCell}>{tx("Вечер", "Abends")}</th>
              <th scope="col" className={headDoseCell}>{tx("Ночь", "Zur Nacht")}</th>
              <th scope="col" className={headCell}>{tx("Ед.", "Einheit")}</th>
              <th scope="col" className={headCell}>{tx("Указания", "Hinweise")}</th>
              <th scope="col" className={headCell}>{tx("Показание", "Grund")}</th>
              <th scope="col" className={headCell}>{tx("Источник", "Quelle")}</th>
              {canManage ? (
                <th scope="col" className="w-[72px] px-1 py-2 text-right text-xs font-medium text-muted-foreground">
                  <span className="sr-only">{tx("Действия", "Aktionen")}</span>
                </th>
              ) : null}
            </tr>
          </thead>
          <tbody className="divide-y divide-border/30">
            {sections.map((section) => (
              <Fragment key={section.key}>
                {section.label && section.key !== "dauer" ? (
                  <tr>
                    <td
                      colSpan={columnCount}
                      className="bg-muted/55 px-2.5 py-1.5 text-[11px] font-semibold text-muted-foreground"
                    >
                      {section.label}
                    </td>
                  </tr>
                ) : null}
                {section.rows.map(({ item, index }) => {
                  const attribution = attributionLabel(item, language);
                  const ended = medicationHasEnded(item, today);
                  return (
                    <tr
                      key={item.id ?? index}
                      className={cn(
                        "transition-colors",
                        ended
                          ? "bg-rose-50/70"
                          : item.on_hold
                            ? "bg-amber-50/70"
                            : "even:bg-muted/20 hover:bg-muted/45",
                      )}
                    >
                      <td className={cn(bodyCell, "whitespace-pre-line font-medium")}>{item.wirkstoff || "—"}</td>
                      <td className={bodyCell}>
                        {item.handelsname || tx("Без названия", "Ohne Namen")}
                        {item.einnahme_bis ? (
                          <span
                            className={cn(
                              "mt-0.5 block text-[10px] font-semibold",
                              ended ? "text-rose-700" : "text-emerald-700",
                            )}
                          >
                            {ended
                              ? tx("Приём завершён", "Einnahme beendet")
                              : tx("Приём до", "Einnahme bis")}{" "}
                            {dateOnly(item.einnahme_bis)}
                          </span>
                        ) : null}
                      </td>
                      <td className={cn(bodyCell, "whitespace-pre-line font-mono")}>{item.staerke || ""}</td>
                      <td className={cn(bodyCell, "whitespace-pre-line")}>
                        {darreichungsformLabel(item.form, language)}
                      </td>
                      {item.on_hold ? (
                        <td colSpan={4} className="px-2.5 py-2 align-top text-left text-amber-800">
                          <span className="block text-[11px] font-semibold">
                            {tx("На холд", "Auf Hold")}
                            {item.hold_from ? ` ${tx("с", "seit")} ${dateOnly(item.hold_from)}` : ""}
                            {item.hold_until ? ` ${tx("до", "bis")} ${dateOnly(item.hold_until)}` : ""}
                          </span>
                          {item.hold_note ? (
                            <span className="mt-0.5 block break-words text-[10px] font-normal">
                              {item.hold_note}
                            </span>
                          ) : null}
                        </td>
                      ) : (
                        <>
                          <td className={bodyDoseCell}>{doseCell(item.dose_morgens)}</td>
                          <td className={bodyDoseCell}>{doseCell(item.dose_mittags)}</td>
                          <td className={bodyDoseCell}>{doseCell(item.dose_abends)}</td>
                          <td className={bodyDoseCell}>{doseCell(item.dose_nachts)}</td>
                        </>
                      )}
                      <td className={cn(bodyCell, "whitespace-nowrap")}>{item.einheit || ""}</td>
                      <td className={bodyCell}>
                        {item.hinweis ? <span className="whitespace-pre-line break-words">{item.hinweis}</span> : null}
                        {attribution ? (
                          <span className="mt-1 block max-w-full break-words text-[10px] leading-snug text-muted-foreground">
                            {attribution}
                          </span>
                        ) : null}
                      </td>
                      <td className={bodyCell}>{item.grund || ""}</td>
                      <td className={cn(bodyCell, "min-w-40")}>
                        <ClinicalRecordSource item={item} tx={tx} />
                      </td>
                      {canManage ? (
                        <td className="px-2 py-2 text-right align-top">
                          {renderActions(item, index)}
                        </td>
                      ) : null}
                    </tr>
                  );
                })}
              </Fragment>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
