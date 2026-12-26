import { lazy, Suspense, useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { ChevronRight, LoaderCircle, Merge, RefreshCw, Search, X } from "lucide-react";

import { Banner } from "@/components/record-workspace/recipes";
import { PageHeader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { toast } from "@/components/ui/toast";
import { fetchLabAnalytes, joinLabAnalytes, splitLabAnalyte, useLabAliases, useLabCategories, type LabAnalyteUse } from "@/pages/patients/data/lab-categories-store";
import { labAnalyteKey } from "@/pages/patients/model/lab-categories";
import { proposeLabJoins, type LabJoinProposal } from "@/pages/patients/model/lab-names";
import { LabCategorySelect } from "@/pages/patients/ui/lab-category-select";

import { buildLabAnalyteTree } from "../model/lab-analytes";

const LazyLabMergeSheet = lazy(async () => {
  const mod = await import("@/pages/patients/ui/sheets/patient-lab-merge-sheet");
  return { default: mod.LabMergeSheet };
});

export function LabAnalytesDirectory({ tabs }: { tabs: ReactNode }) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const decisions = useLabCategories();
  const aliases = useLabAliases();
  const [mergeOpen, setMergeOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [uses, setUses] = useState<LabAnalyteUse[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [search, setSearch] = useState("");
  const [closed, setClosed] = useState<ReadonlySet<string>>(new Set());

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      setUses(await fetchLabAnalytes());
    } catch (nextError) {
      setError(nextError instanceof Error ? nextError.message : "");
    } finally {
      setLoading(false);
    }
  }, []);
  useEffect(() => {
    void load();
  }, [load]);

  /** Names change what every row stands for, so the list is read again. */
  const change = async (work: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await work();
    } catch (nextError) {
      toast.error(nextError instanceof Error ? nextError.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
    }
    await load();
    setBusy(false);
  };
  const proposals = useMemo(() => proposeLabJoins(uses.map((use) => use.analyte_name)), [uses]);
  const join = (list: readonly LabJoinProposal[]) => change(async () => {
    for (const { names, target } of list) await joinLabAnalytes(names, target);
    toast.success(tx("Объединено у всех пациентов.", "Bei allen Patienten zusammengeführt."));
  });
  const mergeGroups = useMemo(() => {
    const groups = new Map<string, { name: string; count: number; units: string[] }>();
    for (const use of uses) {
      const key = labAnalyteKey(use.analyte_name);
      const group = groups.get(key) ?? { name: use.analyte_name.trim(), count: 0, units: [] };
      group.count += use.result_count;
      const unit = use.unit?.trim();
      if (unit && !group.units.includes(unit)) group.units.push(unit);
      groups.set(key, group);
    }
    return [...groups.values()].sort((a, b) => a.name.localeCompare(b.name)).map(({ name, count, units }) => ({ name, detail: String(count), value: units.join(", "), units }));
  }, [uses]);

  const tree = useMemo(() => buildLabAnalyteTree(uses, decisions, lang, search, aliases), [aliases, decisions, lang, search, uses]);
  const filled = tree.filter((node) => node.analytes.length > 0).map((node) => node.key);
  const isOpen = (key: string) => Boolean(search.trim()) || !closed.has(key);

  return (
    <div className="space-y-4 lg:flex lg:h-full lg:min-h-0 lg:flex-col lg:gap-4 lg:space-y-0">
      <PageHeader
        title={tx("Специализации", "Spezialisierungen")}
        actions={(
          <Button type="button" variant="outline" size="sm" disabled={loading} onClick={() => void load()}>
            <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
            {tx("Обновить", "Aktualisieren")}
          </Button>
        )}
      />
      {tabs}
      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
      <section className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-border/70 bg-card">
        <div className="flex flex-wrap items-center gap-2 border-b border-border/70 p-3">
          <div className="relative min-w-48 flex-1">
            <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input value={search} onChange={(event) => setSearch(event.target.value)} className="h-9 rounded-lg bg-field pl-9"
              placeholder={tx("Поиск показателя", "Parameter suchen")} aria-label={tx("Поиск показателя", "Parameter suchen")} />
          </div>
          <Button type="button" size="sm" disabled={busy || mergeGroups.length < 2} onClick={() => setMergeOpen(true)}>
            <Merge className="size-3.5" />
            {tx("Объединить", "Zusammenführen")}
          </Button>
          <Button type="button" variant="outline" size="sm" disabled={closed.size === 0} onClick={() => setClosed(new Set())}>{tx("Развернуть все", "Alle aufklappen")}</Button>
          <Button type="button" variant="outline" size="sm" disabled={filled.every((key) => closed.has(key))} onClick={() => setClosed(new Set(filled))}>{tx("Свернуть все", "Alle zuklappen")}</Button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain" data-testid="lab-analyte-tree">
          {loading && uses.length === 0 ? (
            <div className="flex min-h-36 items-center justify-center text-muted-foreground"><LoaderCircle className="size-5 animate-spin" /></div>
          ) : (
            <>
            {proposals.length > 0 && !search.trim() ? (
              <div className="border-b border-border/50" data-testid="lab-join-proposals">
                <div className="flex flex-wrap items-center gap-2 bg-amber-50 px-4 py-2.5">
                  <span className="text-sm font-semibold text-foreground">{tx("Одинаковые показатели", "Gleiche Parameter")}</span>
                  <span className="rounded-full border border-amber-200 bg-background px-2 py-0.5 font-mono text-[11px] text-amber-800 tabular-nums">{proposals.length}</span>
                  <Button type="button" size="sm" className="ml-auto" disabled={busy} onClick={() => void join(proposals)}>
                    {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Merge className="size-3.5" />}
                    {tx("Объединить все", "Alle zusammenführen")}
                  </Button>
                </div>
                <ul className="divide-y divide-border/40">
                  {proposals.map((proposal) => (
                    <li key={proposal.target} className="flex flex-wrap items-center gap-2 px-4 py-2 text-sm">
                      <span className="font-medium text-foreground">{proposal.target}</span>
                      <span className="min-w-0 flex-1 basis-60 break-words text-muted-foreground">← {proposal.names.slice(1).join(" · ")}</span>
                      <Button type="button" size="sm" variant="outline" disabled={busy} onClick={() => void join([proposal])}>{tx("Объединить", "Zusammenführen")}</Button>
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
            {tree.map((node) => (
            <div key={node.key} className="border-b border-border/50">
              <button type="button" aria-expanded={isOpen(node.key)} disabled={node.analytes.length === 0}
                className="flex w-full items-center gap-2 bg-muted/30 px-4 py-2.5 text-left disabled:opacity-60"
                onClick={() => setClosed((current) => {
                  const next = new Set(current);
                  if (!next.delete(node.key)) next.add(node.key);
                  return next;
                })}>
                <ChevronRight aria-hidden="true" className={cn("size-4 shrink-0 text-muted-foreground transition-transform", isOpen(node.key) && node.analytes.length > 0 && "rotate-90")} />
                <span className="min-w-0 truncate text-sm font-semibold text-foreground">{node.label ?? tx("Без категории", "Ohne Kategorie")}</span>
                <span className={cn(
                  "rounded-full border px-2 py-0.5 font-mono text-[11px] tabular-nums",
                  node.key === "" ? "border-amber-200 bg-amber-50 text-amber-800" : "border-border/60 bg-background text-muted-foreground",
                )}>{node.analytes.length}</span>
              </button>
              {isOpen(node.key) ? (
                <ul className="divide-y divide-border/40">
                  {node.analytes.map((analyte) => (
                    <li key={analyte.key} className="grid items-center gap-2 py-2 pr-4 pl-10 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_90px_260px]">
                      <span className="min-w-0">
                        <span className="block text-sm font-medium break-words text-foreground">{analyte.name}</span>
                        <span className="block text-xs text-muted-foreground">{analyte.units.join(", ") || "—"}</span>
                        {analyte.aliases.length > 0 ? (
                          <span className="mt-1 flex flex-wrap gap-1">
                            {analyte.aliases.map((alias) => (
                              <span key={alias} className="inline-flex items-center gap-1 rounded-full border border-border/60 bg-muted/40 py-0.5 pr-1 pl-2 text-xs text-foreground">
                                {alias}
                                <button type="button" disabled={busy} className="rounded-full p-0.5 text-muted-foreground hover:text-destructive"
                                  aria-label={`${tx("Отделить", "Trennen")}: ${alias}`} title={tx("Отделить", "Trennen")}
                                  onClick={() => void change(() => splitLabAnalyte(alias))}>
                                  <X className="size-3" aria-hidden="true" />
                                </button>
                              </span>
                            ))}
                          </span>
                        ) : null}
                      </span>
                      <span className="min-w-0 text-xs break-words text-muted-foreground">
                        <span className="font-semibold">{tx("В документах", "In Dokumenten")}: </span>
                        {analyte.headings.join(" · ") || tx("не указано", "nicht angegeben")}
                      </span>
                      <span className="font-mono text-xs tabular-nums text-muted-foreground md:text-right" title={tx("Результаты", "Ergebnisse")}>{analyte.results}</span>
                      <LabCategorySelect analyteName={analyte.name} unit={analyte.unit} panel={analyte.panel} />
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
            ))}
            </>
          )}
        </div>
      </section>
      {mergeOpen ? (
        <Suspense fallback={null}>
          <LazyLabMergeSheet groups={mergeGroups} open onOpenChange={setMergeOpen} onMerged={() => void load()} />
        </Suspense>
      ) : null}
    </div>
  );
}
