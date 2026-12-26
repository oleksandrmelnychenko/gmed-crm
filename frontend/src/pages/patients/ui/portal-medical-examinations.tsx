import { useState, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";

import { ParagraphText } from "@/components/paragraph-text";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export interface PortalExaminationRow {
  id: string;
  title: ReactNode;
  meta: ReactNode;
  result: string | null;
}

/** The patient's examinations: the finding opens on request, one or all at once. */
export function PortalExaminations({ rows, labels, children }: {
  rows: readonly PortalExaminationRow[];
  labels: { expandAll: string; collapseAll: string };
  /** The page's own section frame around the list and its two buttons. */
  children: (body: ReactNode, actions: ReactNode) => ReactNode;
}) {
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const withResult = rows.filter((row) => row.result?.trim()).map((row) => row.id);
  const toggle = (id: string) => setOpen((current) => {
    const next = new Set(current);
    if (!next.delete(id)) next.add(id);
    return next;
  });
  const actions = withResult.length >= 2 ? (
    <div className="ml-auto flex flex-wrap gap-2">
      <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg pointer-coarse:min-h-10" disabled={withResult.every((id) => open.has(id))} onClick={() => setOpen(new Set(withResult))}>
        {labels.expandAll}
      </Button>
      <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg pointer-coarse:min-h-10" disabled={!withResult.some((id) => open.has(id))} onClick={() => setOpen(new Set())}>
        {labels.collapseAll}
      </Button>
    </div>
  ) : null;
  const body = (
    <div className="divide-y divide-border/50 px-3 sm:px-4">
      {rows.map((row) => {
        const expandable = Boolean(row.result?.trim());
        const expanded = expandable && open.has(row.id);
        const head = <>{row.title}{row.meta}</>;
        return (
          <div key={row.id} className="min-w-0 py-2.5 [overflow-wrap:anywhere]">
            {expandable ? (
              <button type="button" aria-expanded={expanded} onClick={() => toggle(row.id)}
                className="flex w-full items-start gap-2 rounded text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:min-h-10">
                <ChevronRight aria-hidden="true" className={cn("mt-0.5 size-4 shrink-0 text-muted-foreground transition-transform", expanded && "rotate-90")} />
                <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1">{head}</span>
              </button>
            ) : <div className="flex flex-wrap items-center gap-x-3 gap-y-1 pl-6">{head}</div>}
            {expanded ? <ParagraphText text={row.result ?? ""} className="mt-1 pl-6 text-sm leading-snug text-foreground" /> : null}
          </div>
        );
      })}
    </div>
  );
  return children(body, actions);
}
