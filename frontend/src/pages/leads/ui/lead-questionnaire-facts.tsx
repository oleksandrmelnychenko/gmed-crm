import { memo, type ReactNode } from "react";

import { cn } from "@/lib/utils";

export type LeadQuestionnaireFact = {
  key?: string;
  label: ReactNode;
  value: ReactNode;
  wide?: boolean;
};

export const LeadQuestionnaireFacts = memo(function LeadQuestionnaireFacts({
  items,
  className,
}: {
  items: LeadQuestionnaireFact[];
  className?: string;
}) {
  if (items.length === 0) return null;

  const seenKeys = new Map<string, number>();

  return (
    <dl className={cn("grid gap-x-6 gap-y-1 sm:grid-cols-2", className)}>
      {items.map((item) => {
        const baseKey =
          item.key ??
          (typeof item.label === "string" || typeof item.label === "number"
            ? String(item.label)
            : typeof item.value === "string" || typeof item.value === "number"
              ? String(item.value)
              : "fact");
        const count = (seenKeys.get(baseKey) ?? 0) + 1;
        seenKeys.set(baseKey, count);
        const itemKey = count === 1 ? baseKey : `${baseKey}#${count}`;
        return item.wide ? (
          <div key={itemKey} className="min-w-0 py-1 sm:col-span-2">
            <dt className="text-xs font-medium text-muted-foreground">{item.label}</dt>
            <dd className="mt-1 whitespace-pre-wrap break-words text-sm font-medium leading-snug text-foreground">
              {item.value}
            </dd>
          </div>
        ) : (
          <div key={itemKey} className="flex min-w-0 items-center gap-2 py-1">
            <dt className="flex min-w-0 flex-1 items-center gap-2 text-xs font-medium text-muted-foreground">
              <span className="min-w-0 break-words">{item.label}</span>
              <span aria-hidden className="h-px min-w-5 flex-1 self-center bg-border/70" />
            </dt>
            <dd className="min-w-0 max-w-[58%] break-words text-right text-sm font-semibold leading-snug text-foreground">
              {item.value}
            </dd>
          </div>
        );
      })}
    </dl>
  );
});
