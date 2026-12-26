import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { ChevronRight, LoaderCircle, RefreshCw, Search } from "lucide-react";

import { Banner } from "@/components/record-workspace/recipes";
import { PageHeader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { fetchLabAnalytes, useLabCategories, type LabAnalyteUse } from "@/pages/patients/data/lab-categories-store";
import { LabCategorySelect } from "@/pages/patients/ui/lab-category-select";

import { buildLabAnalyteTree } from "../model/lab-analytes";

export function LabAnalytesDirectory({ tabs }: { tabs: ReactNode }) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const decisions = useLabCategories();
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

  const tree = useMemo(() => buildLabAnalyteTree(uses, decisions, lang, search), [decisions, lang, search, uses]);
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
          <Button type="button" variant="outline" size="sm" disabled={closed.size === 0} onClick={() => setClosed(new Set())}>{tx("Развернуть все", "Alle aufklappen")}</Button>
          <Button type="button" variant="outline" size="sm" disabled={filled.every((key) => closed.has(key))} onClick={() => setClosed(new Set(filled))}>{tx("Свернуть все", "Alle zuklappen")}</Button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain" data-testid="lab-analyte-tree">
          {loading && uses.length === 0 ? (
            <div className="flex min-h-36 items-center justify-center text-muted-foreground"><LoaderCircle className="size-5 animate-spin" /></div>
          ) : tree.map((node) => (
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
        </div>
      </section>
    </div>
  );
}
