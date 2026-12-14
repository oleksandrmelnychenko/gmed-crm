import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

import {
  inputClass as shellInputClass,
  selectClass as shellSelectClass,
} from "@/components/ui-shell";
import { SectionHeading } from "@/components/ui/section-heading";
import { cn } from "@/lib/utils";

import { text } from "../../model/profile-mapper";

export const interpreterInputClass = cn(
  shellInputClass,
  "text-base lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base",
);

export const interpreterSelectClass = cn(shellSelectClass, "pointer-coarse:h-11");

export function Metric({
  label,
  value,
}: {
  label: string;
  value: ReactNode;
}) {
  return (
    <div className="rounded-lg border border-border bg-background px-3 py-2">
      <span className="block text-[11px] font-medium text-muted-foreground">
        {label}
      </span>
      <span className="mt-1 block text-base font-semibold text-foreground">
        {value}
      </span>
    </div>
  );
}

export function OperationsList({
  icon,
  title,
  items,
  empty,
  renderItem,
}: {
  icon: LucideIcon;
  title: string;
  items: Record<string, unknown>[];
  empty: string;
  renderItem: (item: Record<string, unknown>) => ReactNode;
}) {
  const visibleItems = items.slice(0, 4);
  const hiddenCount = Math.max(items.length - visibleItems.length, 0);
  return (
    <div className="rounded-lg border border-border bg-background p-3">
      <h3>
        <SectionHeading icon={icon}>{title}</SectionHeading>
      </h3>
      <div className="mt-2 space-y-2">
        {visibleItems.length > 0 ? (
          <>
            {visibleItems.map((item, index) => (
              <div
                key={text(item.id) || `${title}-${index}`}
                className="rounded-md bg-muted/35 px-3 py-2 text-xs text-foreground"
              >
                {renderItem(item)}
              </div>
            ))}
            {hiddenCount > 0 ? (
              <p className="pt-0.5 text-[11px] font-medium text-muted-foreground">
                +{hiddenCount}
              </p>
            ) : null}
          </>
        ) : (
          <p className="text-xs text-muted-foreground">{empty}</p>
        )}
      </div>
    </div>
  );
}
