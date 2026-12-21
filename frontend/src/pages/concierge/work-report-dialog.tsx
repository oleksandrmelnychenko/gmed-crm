import { useEffect, useMemo, useState } from "react";
import { ChevronLeft, ChevronRight, Download, Gauge, LoaderCircle } from "lucide-react";

import { exportCsv } from "@/components/data-table/csv-export";
import type { ColumnDef } from "@/components/data-table/types";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select-field";
import { apiFetch } from "@/lib/api";
import { appDateKey, appDateTimeFormat, formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { localizeTaskTitle } from "@/lib/task-labels";

import { ConciergeDialogBody, ConciergeDialogHeader, conciergeDialogContentClassName } from "./dialog-layout";
import {
  conciergeOperationalItemsListPath,
  conciergeTaskServiceTypeLabel,
  type ConciergeTask,
  type ConciergeTaskServiceType,
} from "./model";
import { formatSpentMinutes } from "./task-work-log-model";
import {
  reportMonthBounds,
  reportPeriodMonth,
  shiftReportMonth,
  workReportByConcierge,
  workReportByPatient,
  workReportByServiceType,
  workReportConcierges,
  workReportCsvText,
  workReportRows,
  workReportTotals,
  type WorkReportGroup,
  type WorkReportRow,
} from "./work-report-model";

const copy = {
  de: {
    title: "Zeit und Kilometer",
    previous: "Vorheriger Monat",
    next: "Nächster Monat",
    allConcierges: "Alle Concierges",
    concierge: "Concierge",
    download: "CSV herunterladen",
    loading: "Wird geladen…",
    loadFailed: "Der Bericht konnte nicht geladen werden",
    empty: "Für diesen Zeitraum ist nichts erfasst",
    from: "Von",
    to: "Bis",
    byServiceType: "Nach Art der Leistung",
    noServiceType: "Ohne Art",
    tasks: "Aufgaben",
    time: "Zeit",
    mileage: "Kilometer",
    km: "km",
    byConcierge: "Nach Concierge",
    byPatient: "Nach Patient",
    noPatient: "Ohne Patient",
    work: "Erfasste Arbeit",
    date: "Datum",
    task: "Aufgabe",
    patient: "Patient",
    order: "Auftrag",
    serviceType: "Art der Leistung",
    workDone: "Was erledigt wurde",
    minutes: "Minuten",
    hiddenPatient: "Patient ohne Namen",
    total: "Gesamt",
    file: "zeit-kilometer",
  },
  ru: {
    title: "Время и километраж",
    previous: "Предыдущий месяц",
    next: "Следующий месяц",
    allConcierges: "Все консьержи",
    concierge: "Консьерж",
    download: "Скачать CSV",
    loading: "Загрузка…",
    loadFailed: "Не удалось загрузить отчёт",
    empty: "За этот период ничего не записано",
    from: "С",
    to: "По",
    byServiceType: "По типу услуги",
    noServiceType: "Без типа",
    tasks: "Задач",
    time: "Время",
    mileage: "Километраж",
    km: "км",
    byConcierge: "По консьержам",
    byPatient: "По пациентам",
    noPatient: "Без пациента",
    work: "Записанная работа",
    date: "Дата",
    task: "Задача",
    patient: "Пациент",
    order: "Заказ",
    serviceType: "Тип услуги",
    workDone: "Что сделано",
    minutes: "Минуты",
    hiddenPatient: "Пациент без имени",
    total: "Итого",
    file: "vremya-kilometrazh",
  },
} as const;

type Labels = (typeof copy)[Lang];

const ALL = "all";
const cell = "px-3 py-2 align-top";
const numberCell = `${cell} whitespace-nowrap text-right font-mono tabular-nums`;
const headCell = "px-3 py-2 text-left text-xs font-medium text-muted-foreground";

function monthTitle(month: string, lang: Lang) {
  const [year, index] = month.split("-").map(Number);
  const text = appDateTimeFormat(lang === "de" ? "de-DE" : "ru-RU", {
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  }).format(new Date(Date.UTC(year, index - 1, 1)));
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function GroupTable({
  heading,
  nameLabel,
  groups,
  emptyName,
  hiddenName,
  labels,
  lang,
  testId,
}: {
  heading: string;
  nameLabel: string;
  groups: WorkReportGroup[];
  emptyName: string;
  /** A row that exists but whose name the viewer may not read. */
  hiddenName: string;
  labels: Labels;
  lang: Lang;
  testId: string;
}) {
  return (
    <section className="overflow-hidden rounded-xl border border-border/70 bg-card" data-testid={testId}>
      <h3 className="border-b border-border/70 px-3 py-2 text-sm font-semibold tracking-tight text-foreground">{heading}</h3>
      <div className="overflow-x-auto">
        <table className="w-full min-w-[300px] text-sm">
          <thead>
            <tr className="border-b border-border/60">
              <th className={headCell}>{nameLabel}</th>
              <th className={`${headCell} text-right`}>{labels.tasks}</th>
              <th className={`${headCell} text-right`}>{labels.time}</th>
              <th className={`${headCell} text-right`}>{labels.mileage}</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border/60">
            {groups.map((group) => (
              <tr key={group.key || "none"}>
                <td className={`${cell} break-words`}>{group.name || (group.key ? hiddenName : emptyName)}</td>
                <td className={numberCell}>{group.tasks}</td>
                <td className={numberCell}>{formatSpentMinutes(group.minutes, lang)}</td>
                <td className={numberCell}>{group.km} {labels.km}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

/**
 * Hours and kilometres the concierges recorded on their tasks, by month. A
 * concierge reads his own; the CEO and the assistant read every concierge.
 * Workload only: nothing here is money.
 */
export function ConciergeWorkReportDialog({
  open,
  onOpenChange,
  viewer,
  lang,
  onOpenTask,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  viewer: { id: string; role: string };
  lang: Lang;
  onOpenTask: (taskId: string) => void;
}) {
  const labels: Labels = copy[lang];
  const ownOnly = viewer.role === "concierge";
  const [period, setPeriod] = useState(() => reportMonthBounds(appDateKey().slice(0, 7)));
  // The arrows step whole months from the month the period starts in.
  const month = reportPeriodMonth(period.from, period.to);
  const stepMonth = (delta: number) =>
    setPeriod((current) => reportMonthBounds(shiftReportMonth((current.from || appDateKey()).slice(0, 7), delta)));
  const periodValid = Boolean(period.from && period.to && period.from <= period.to);
  const [picked, setPicked] = useState<string>(ALL);
  const [tasks, setTasks] = useState<ConciergeTask[] | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    if (!open) return;
    let active = true;
    setFailed(false);
    apiFetch<ConciergeTask[]>(conciergeOperationalItemsListPath(viewer.id, viewer.role, "all"), { cacheTtlMs: 10_000 })
      .then((rows) => { if (active) setTasks(rows); })
      .catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [open, viewer.id, viewer.role]);

  // A concierge reads only his own work: a colleague's task he can see in a
  // shared project never counts for him.
  const concierges = useMemo(() => (ownOnly ? [] : workReportConcierges(tasks ?? [])), [ownOnly, tasks]);
  const conciergeId = ownOnly ? viewer.id : picked === ALL ? null : picked;
  const rows = useMemo(
    () => (periodValid ? workReportRows(tasks ?? [], { from: period.from, to: period.to, conciergeId }) : []),
    [conciergeId, period.from, period.to, periodValid, tasks],
  );
  const totals = workReportTotals(rows);
  const showConcierge = !ownOnly && !conciergeId;

  const download = () => {
    const columns: ColumnDef<WorkReportRow>[] = [
      { id: "date", label: labels.date, accessor: (row) => row.date },
      { id: "concierge", label: labels.concierge, accessor: (row) => workReportCsvText(row.conciergeName) },
      { id: "task", label: labels.task, accessor: (row) => workReportCsvText(localizeTaskTitle(row.title, lang)) },
      { id: "patient", label: labels.patient, accessor: (row) => workReportCsvText(row.patientName) },
      { id: "order", label: labels.order, accessor: (row) => workReportCsvText(row.orderNumber) },
      { id: "type", label: labels.serviceType, accessor: (row) => (row.serviceType ? conciergeTaskServiceTypeLabel(row.serviceType, lang) : "") },
      { id: "done", label: labels.workDone, accessor: (row) => workReportCsvText(row.workSummary) },
      { id: "minutes", label: labels.minutes, accessor: (row) => row.minutes },
      { id: "km", label: labels.mileage, accessor: (row) => row.km },
    ];
    exportCsv(rows, columns, `${labels.file}-${month ?? `${period.from}_${period.to}`}.csv`);
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className={conciergeDialogContentClassName} data-testid="concierge-work-report">
        <ConciergeDialogHeader icon={Gauge} title={labels.title} />
        <ConciergeDialogBody>
          <div className="space-y-3">
            <div className="flex flex-wrap items-center gap-2">
              <div className="flex items-center gap-1">
                <Button type="button" variant="outline" size="icon" className="size-9 rounded-lg" aria-label={labels.previous} onClick={() => stepMonth(-1)}>
                  <ChevronLeft />
                </Button>
                <span className="min-w-[9.5rem] text-center text-sm font-semibold text-foreground" data-testid="concierge-work-report-month">{month ? monthTitle(month, lang) : "—"}</span>
                <Button type="button" variant="outline" size="icon" className="size-9 rounded-lg" aria-label={labels.next} onClick={() => stepMonth(1)}>
                  <ChevronRight />
                </Button>
              </div>
              <div className="flex items-center gap-1.5">
                <Input
                  type="date"
                  className="h-9 w-[9.5rem] rounded-lg"
                  aria-label={labels.from}
                  aria-invalid={!periodValid || undefined}
                  max={period.to || undefined}
                  value={period.from}
                  data-testid="concierge-work-report-from"
                  onChange={(event) => setPeriod((current) => ({ ...current, from: event.target.value }))}
                />
                <span className="text-muted-foreground" aria-hidden>–</span>
                <Input
                  type="date"
                  className="h-9 w-[9.5rem] rounded-lg"
                  aria-label={labels.to}
                  aria-invalid={!periodValid || undefined}
                  min={period.from || undefined}
                  value={period.to}
                  data-testid="concierge-work-report-to"
                  onChange={(event) => setPeriod((current) => ({ ...current, to: event.target.value }))}
                />
              </div>
              {ownOnly ? null : (
                <SelectField
                  className="h-9 w-56"
                  aria-label={labels.concierge}
                  value={picked}
                  onValueChange={setPicked}
                  options={[{ value: ALL, label: labels.allConcierges }, ...concierges.map((person) => ({ value: person.id, label: person.name }))]}
                />
              )}
              <Button type="button" variant="outline" className="ml-auto h-9 rounded-lg px-3.5" disabled={rows.length === 0} onClick={download}>
                <Download />{labels.download}
              </Button>
            </div>

            {failed ? (
              <p className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">{labels.loadFailed}</p>
            ) : tasks === null ? (
              <p className="flex items-center gap-2 py-6 text-sm text-muted-foreground"><LoaderCircle className="size-4 animate-spin" />{labels.loading}</p>
            ) : (
              <>
                <dl className="grid grid-cols-3 gap-2" data-testid="concierge-work-report-totals">
                  {[
                    [labels.tasks, String(totals.tasks)],
                    [labels.time, formatSpentMinutes(totals.minutes, lang) ?? ""],
                    [labels.mileage, `${totals.km} ${labels.km}`],
                  ].map(([label, value]) => (
                    <div key={label} className="rounded-xl border border-border/70 bg-card px-3 py-2">
                      <dt className="text-xs text-muted-foreground">{label}</dt>
                      <dd className="font-mono text-base font-semibold tabular-nums text-foreground">{value}</dd>
                    </div>
                  ))}
                </dl>

                {rows.length === 0 ? (
                  <p className="py-6 text-center text-sm text-muted-foreground">{labels.empty}</p>
                ) : (
                  <>
                    {showConcierge ? (
                      <GroupTable heading={labels.byConcierge} nameLabel={labels.concierge} groups={workReportByConcierge(rows)} emptyName="—" hiddenName="—" labels={labels} lang={lang} testId="concierge-work-report-by-concierge" />
                    ) : null}
                    <GroupTable heading={labels.byPatient} nameLabel={labels.patient} groups={workReportByPatient(rows)} emptyName={labels.noPatient} hiddenName={labels.hiddenPatient} labels={labels} lang={lang} testId="concierge-work-report-by-patient" />
                    <GroupTable
                      heading={labels.byServiceType}
                      nameLabel={labels.serviceType}
                      groups={workReportByServiceType(rows).map((group) => ({
                        ...group,
                        name: group.key ? conciergeTaskServiceTypeLabel(group.key as ConciergeTaskServiceType, lang) : null,
                      }))}
                      emptyName={labels.noServiceType}
                      hiddenName={labels.noServiceType}
                      labels={labels}
                      lang={lang}
                      testId="concierge-work-report-by-type"
                    />

                    <section className="overflow-hidden rounded-xl border border-border/70 bg-card" data-testid="concierge-work-report-rows">
                      <h3 className="border-b border-border/70 px-3 py-2 text-sm font-semibold tracking-tight text-foreground">{labels.work}</h3>
                      <div className="overflow-x-auto">
                        <table className="w-full min-w-[640px] text-sm">
                          <thead>
                            <tr className="border-b border-border/60">
                              <th className={headCell}>{labels.date}</th>
                              <th className={headCell}>{labels.task}</th>
                              {showConcierge ? <th className={headCell}>{labels.concierge}</th> : null}
                              <th className={headCell}>{labels.patient}</th>
                              <th className={`${headCell} text-right`}>{labels.time}</th>
                              <th className={`${headCell} text-right`}>{labels.mileage}</th>
                            </tr>
                          </thead>
                          <tbody className="divide-y divide-border/60">
                            {rows.map((row) => (
                              <tr key={row.taskId} className="cursor-pointer transition-colors hover:bg-muted/40" onClick={() => onOpenTask(row.taskId)}>
                                <td className={`${cell} whitespace-nowrap font-mono text-xs tabular-nums text-muted-foreground`}>{formatAppDate(row.date)}</td>
                                <td className={`${cell} break-words`}>
                                  <button type="button" className="text-left font-medium text-foreground hover:underline" onClick={(event) => { event.stopPropagation(); onOpenTask(row.taskId); }}>
                                    {localizeTaskTitle(row.title, lang)}
                                  </button>
                                  {row.serviceType || row.workSummary ? (
                                    <p className="text-xs text-muted-foreground">
                                      {[row.serviceType ? conciergeTaskServiceTypeLabel(row.serviceType, lang) : null, row.workSummary].filter(Boolean).join(" · ")}
                                    </p>
                                  ) : null}
                                </td>
                                {showConcierge ? <td className={`${cell} break-words`}>{row.conciergeName}</td> : null}
                                <td className={`${cell} break-words`}>
                                  {row.patientName || (row.patientId ? labels.hiddenPatient : labels.noPatient)}
                                  {row.orderNumber ? <p className="font-mono text-xs text-muted-foreground">{row.orderNumber}</p> : null}
                                </td>
                                <td className={numberCell}>{row.minutes > 0 ? formatSpentMinutes(row.minutes, lang) : "—"}</td>
                                <td className={numberCell}>{row.km > 0 ? `${row.km} ${labels.km}` : "—"}</td>
                              </tr>
                            ))}
                          </tbody>
                          <tfoot>
                            <tr className="border-t border-border/70 font-semibold">
                              <td className={cell} colSpan={showConcierge ? 4 : 3}>{labels.total}</td>
                              <td className={numberCell}>{formatSpentMinutes(totals.minutes, lang)}</td>
                              <td className={numberCell}>{totals.km} {labels.km}</td>
                            </tr>
                          </tfoot>
                        </table>
                      </div>
                    </section>
                  </>
                )}
              </>
            )}
          </div>
        </ConciergeDialogBody>
      </DialogContent>
    </Dialog>
  );
}
