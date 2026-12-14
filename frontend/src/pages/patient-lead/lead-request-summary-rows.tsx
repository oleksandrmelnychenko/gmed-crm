import { memo } from "react";

import type { SummaryRow } from "./lead-request-summary";

export const SummaryRows = memo(function SummaryRows({ rows }: { rows: SummaryRow[] }) {
  if (rows.length === 0) return null;
  const seen = new Map<string, number>();
  const rowKey = (base: string) => {
    const count = (seen.get(base) ?? 0) + 1;
    seen.set(base, count);
    return count === 1 ? base : `${base}\0${count}`;
  };
  if (rows.every((row) => !row.label)) {
    return (
      <ul className="mt-1.5 space-y-1 text-sm">
        {rows.map((row) => (
          <li key={rowKey(row.value)} className="break-words">
            {row.value}
          </li>
        ))}
      </ul>
    );
  }
  return (
    <dl className="mt-2 divide-y divide-border/40 text-sm sm:divide-y-0 sm:space-y-1.5">
      {rows.map((row) => (
        <div key={rowKey(`${row.label}\0${row.value}`)} className="py-1.5 first:pt-0 last:pb-0 sm:grid sm:grid-cols-[minmax(0,2fr)_minmax(0,3fr)] sm:gap-3 sm:py-0">
          <dt className="font-mono text-xs leading-5 text-foreground/75">{row.label}</dt>
          <dd className="min-w-0 whitespace-pre-line [overflow-wrap:anywhere]">{row.value}</dd>
        </div>
      ))}
    </dl>
  );
});
