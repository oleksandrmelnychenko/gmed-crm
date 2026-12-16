import { ChevronDown, ChevronUp } from "lucide-react";
import { useState, type ReactNode } from "react";

import { Button } from "@/components/ui/button";

const COLLAPSED_ITEMS = 5;
// One or two more rows are shown right away: a button would take the same room.
const COLLAPSE_FROM = COLLAPSED_ITEMS + 3;

export type CollapsibleListLabels = { more: (hidden: number) => string; less: string };

/** A long list shows its first entries; the rest open on request. Allergies and CAVE never use it. */
export function CollapsibleList<T>({
  title,
  items,
  renderItem,
  className,
  labels,
}: {
  title?: ReactNode;
  items: readonly T[];
  renderItem: (item: T) => ReactNode;
  className: string;
  labels: CollapsibleListLabels;
}) {
  const [expanded, setExpanded] = useState(false);
  const collapsible = items.length >= COLLAPSE_FROM;
  const shown = collapsible && !expanded ? items.slice(0, COLLAPSED_ITEMS) : items;
  const Icon = expanded ? ChevronUp : ChevronDown;
  const button = (
    <Button
      type="button"
      size="sm"
      variant="ghost"
      aria-expanded={expanded}
      className="h-7 gap-1 px-2 text-xs text-muted-foreground hover:text-foreground pointer-coarse:min-h-11"
      onClick={() => setExpanded((value) => !value)}
    >
      <Icon aria-hidden="true" className="size-3.5" />
      {expanded ? labels.less : labels.more(items.length - COLLAPSED_ITEMS)}
    </Button>
  );
  return (
    <>
      {title ? (
        <div className="flex items-start justify-between gap-2">
          {title}
          {collapsible && expanded ? <div className="-mt-1.5">{button}</div> : null}
        </div>
      ) : null}
      {items.length > 0 ? (
        <ul className={className}>{shown.map(renderItem)}</ul>
      ) : (
        <span className="text-xs text-muted-foreground">—</span>
      )}
      {collapsible ? <div className="mt-1">{button}</div> : null}
    </>
  );
}
