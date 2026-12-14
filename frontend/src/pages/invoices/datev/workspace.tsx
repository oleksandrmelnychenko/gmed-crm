import { Suspense, lazy, useDeferredValue, useState } from "react";
import { ArrowUpRight, Building2, Cable, Check, Eye, FileText, FlaskConical, Link2, RefreshCw, Search, Unplug } from "lucide-react";
import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { DATEV_DEMO_INVOICES, DATEV_DEMO_PATIENTS, datevDate, datevMoney, filterDemoInvoices, isValidDemoBinding, suggestDemoPatient, type DatevBindingFilter, type DatevDemoBinding, type DatevDemoInvoice } from "./model";
import { useDatevText } from "./text";

const LazyDatevInvoiceDialog = lazy(async () => {
  const mod = await import("./invoice-dialog");
  return { default: mod.DatevInvoiceDialog };
});

const DEMO_PATIENTS_BY_ID = new Map(DATEV_DEMO_PATIENTS.map((item) => [item.id, item] as const));

export function DatevWorkspace({ active, demo, onModeChange, onConnection }: {
  active: boolean; demo: boolean; onModeChange: (demo: boolean) => void; onConnection?: () => void;
}) {
  const { text, lang } = useDatevText();
  const [search, setSearch] = useState("");
  const deferredSearch = useDeferredValue(search);
  const [filter, setFilter] = useState<DatevBindingFilter>("all");
  const [bindings, setBindings] = useState<Record<string, DatevDemoBinding>>({});
  const [selected, setSelected] = useState<DatevDemoInvoice | null>(null);
  const [notice, setNotice] = useState<"saved" | "refreshed" | null>(null);
  const rows = filterDemoInvoices(deferredSearch, filter, bindings);
  const linkedCount = DATEV_DEMO_INVOICES.filter((invoice) => bindings[invoice.id] && isValidDemoBinding(invoice.id, bindings[invoice.id])).length;
  const columns: ColumnDef<DatevDemoInvoice>[] = [
    { id: "number", label: text.number, accessor: (row) => row.number, required: true, width: 190, sortable: true, render: (row) => <button type="button" className="inline-flex items-center gap-2 text-left font-medium text-foreground hover:underline" onClick={(event) => { event.stopPropagation(); setSelected(row); }}><FileText className="size-3.5 text-muted-foreground" />{row.number}</button> },
    { id: "supplier", label: text.supplier, accessor: (row) => row.supplier, width: 210, sortable: true },
    { id: "recipient", label: text.recipient, accessor: (row) => row.recipient, width: 170, sortable: true },
    { id: "date", label: text.date, accessor: (row) => row.date, width: 150, sortable: true, render: (row) => <span className="text-muted-foreground">{datevDate(row.date)}</span> },
    { id: "total", label: text.total, accessor: (row) => row.grossCents, width: 145, sortable: true, render: (row) => <span className="font-medium tabular-nums">{datevMoney(row.grossCents)}</span> },
    { id: "binding", label: text.binding, width: 200, accessor: (row) => bindings[row.id] ? text.linked : suggestDemoPatient(row) ? text.suggested : text.needsClient, render: (row) => {
      const binding = bindings[row.id];
      const patient = binding ? DEMO_PATIENTS_BY_ID.get(binding.patientId) : undefined;
      return patient ? <div><Badge variant="secondary"><Check className="mr-1 size-3" />{text.linked}</Badge><div className="mt-1 text-xs text-muted-foreground">{patient.first_name} {patient.last_name}</div></div> : <Badge variant="outline">{suggestDemoPatient(row) ? text.suggested : text.needsClient}</Badge>;
    } },
  ];
  return <div hidden={!active} className="space-y-4" data-testid="datev-workspace">
    <div className="flex flex-wrap items-center justify-between gap-3">
      <div className="flex flex-wrap items-center gap-2"><h2><SectionHeading icon={Building2}>{demo ? text.demoCompany : text.systemName}</SectionHeading></h2><Badge variant="secondary"><Eye className="mr-1 size-3" />{text.readOnly}</Badge></div>
      <div className="flex w-fit max-w-full flex-wrap gap-1 rounded-lg border border-border bg-card p-0.5" role="group" aria-label={text.mode}>
        {[false, true].map((isDemo) => (
          <Button key={String(isDemo)} type="button" variant="ghost" data-workspace-tab size="sm"
            aria-pressed={demo === isDemo} onClick={() => { setNotice(null); onModeChange(isDemo); }}>
            {isDemo ? <FlaskConical aria-hidden className="size-4" /> : <Cable aria-hidden className="size-4" />}
            {isDemo ? text.demo : text.live}
          </Button>
        ))}
      </div>
    </div>
    {!demo ? <section className="flex min-h-[360px] flex-col items-center justify-center rounded-xl border bg-card px-5 py-12 text-center">
      <Badge variant="outline">{lang === "de" ? "Belegabruf nicht verfügbar" : "Получение оригиналов недоступно"}</Badge>
      <h3 className="mt-3"><SectionHeading icon={Unplug}>{text.disconnectedTitle}</SectionHeading></h3>
      <p className="mt-2 max-w-lg text-sm leading-6 text-muted-foreground">{text.disconnectedHint}</p>
      <div className="mt-5 flex flex-wrap justify-center gap-2">{onConnection ? <Button type="button" variant="outline" onClick={onConnection}><Link2 className="size-4" />{text.connection}</Button> : null}<Button type="button" onClick={() => onModeChange(true)}><Eye className="size-4" />{text.openDemo}</Button></div>
      {!onConnection ? <p className="mt-4 text-xs text-muted-foreground">{text.adminConnectionHint}</p> : null}
      <p className="mt-6 text-xs text-muted-foreground">{text.lastSync}: {text.never}</p>
    </section> : <>
      <div className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 p-3 text-xs leading-5 text-amber-950 dark:border-amber-800 dark:bg-amber-950/30 dark:text-amber-100"><Badge variant="outline" className="shrink-0">{text.demo}</Badge><span>{text.demoNotice}</span></div>
      <dl className="grid grid-cols-2 gap-3 xl:grid-cols-4">
        {[[text.count, DATEV_DEMO_INVOICES.length], [text.linkedCount, linkedCount], [text.needsReview, DATEV_DEMO_INVOICES.length - linkedCount], [text.totalAmount, datevMoney(DATEV_DEMO_INVOICES.reduce((sum, row) => sum + row.grossCents, 0))]].map(([label, value]) => <div key={label} className="rounded-xl border bg-card px-4 py-3"><dt className="text-xs text-muted-foreground">{label}</dt><dd className="mt-2 text-xl font-semibold tabular-nums">{value}</dd></div>)}
      </dl>
      {notice ? <p role="status" className="rounded-lg bg-muted/30 px-3 py-2 text-xs">{notice === "saved" ? text.saved : text.demoRefreshed}</p> : null}
      <DataTableSurface
        rows={rows} columns={columns} rowId={(row) => row.id} defaultDensity="compact" defaultFrozenColumns={["number"]}
        onRowClick={setSelected} pagination={{ pageSize: 25 }}
        toolbarStart={<>
          <div className="relative w-full min-w-0 flex-1 sm:min-w-[200px] sm:max-w-sm"><Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" /><Input aria-label={text.search} placeholder={text.search} value={search} onChange={(event) => setSearch(event.target.value)} className="h-9 pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs" /></div>
          <NativeComboboxSelect aria-label={text.binding} className="min-h-9 w-full min-w-0 text-xs pointer-coarse:min-h-11 sm:w-[180px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" value={filter} onChange={(event) => setFilter(event.target.value as DatevBindingFilter)}><option value="all">{text.all}</option><option value="linked">{text.linked}</option><option value="unlinked">{text.unlinked}</option></NativeComboboxSelect>
          <Button type="button" variant="outline" size="sm" className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" onClick={() => setNotice("refreshed")}><RefreshCw className="size-3.5" />{text.reloadDemo}</Button>
        </>}
        rowActions={(row) => <Button type="button" size="icon-sm" variant="ghost" aria-label={`${text.view} ${row.number}`} onClick={() => setSelected(row)}><ArrowUpRight className="size-4" /></Button>}
        emptyState={<div className="space-y-2 py-10 text-center"><p className="font-medium">{text.empty}</p><p className="text-sm text-muted-foreground">{text.emptyHint}</p><Button type="button" variant="outline" size="sm" onClick={() => { setSearch(""); setFilter("all"); }}>{text.clear}</Button></div>}
      />
    </>}
    {active && demo && selected ? (
      <Suspense fallback={null}>
        <LazyDatevInvoiceDialog key={selected.id} invoice={selected} binding={bindings[selected.id]} onClose={() => setSelected(null)} onSave={(binding) => {
          if (!isValidDemoBinding(selected.id, binding)) return;
          setBindings((current) => ({ ...current, [selected.id]: binding }));
          setNotice("saved");
          setSelected(null);
        }} />
      </Suspense>
    ) : null}
  </div>;
}
