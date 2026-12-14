import { Rows2, Rows3, Rows4 } from "lucide-react";
import { memo } from "react";

import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import type { DensityLevel } from "./types";

type DensityOption = {
  value: DensityLevel;
  label?: string;
  icon: typeof Rows3;
};

const DEFAULT_OPTIONS: readonly DensityOption[] = [
  { value: "comfortable", icon: Rows2 },
  { value: "compact", icon: Rows3 },
  { value: "condensed", icon: Rows4 },
];

export type DensityToggleProps = {
  value: DensityLevel;
  onChange: (value: DensityLevel) => void;
  options?: readonly DensityOption[];
  labels?: Partial<Record<DensityLevel, string>>;
  className?: string;
  ariaLabel?: string;
};

export const DensityToggle = memo(function DensityToggle({
  value,
  onChange,
  options,
  labels,
  className,
  ariaLabel,
}: DensityToggleProps) {
  const { t } = useLang();
  const resolvedOptions = options ?? DEFAULT_OPTIONS;
  const defaultLabels: Record<DensityLevel, string> = {
    comfortable: t.table_density_comfortable,
    compact: t.table_density_compact,
    condensed: t.table_density_condensed,
  };

  return (
    <div
      role="radiogroup"
      aria-label={ariaLabel ?? t.table_density}
      className={cn(
        "inline-flex items-center rounded-lg border border-border bg-background p-0.5",
        className,
      )}
    >
      {resolvedOptions.map((option) => {
        const selected = option.value === value;
        const Icon = option.icon;
        const label = labels?.[option.value] ?? option.label ?? defaultLabels[option.value];
        return (
          <button
            key={option.value}
            type="button"
            role="radio"
            aria-checked={selected}
            aria-label={label}
            title={label}
            data-density-value={option.value}
            onClick={() => onChange(option.value)}
            className={cn(
              "inline-flex min-h-9 min-w-9 items-center justify-center rounded-md text-muted-foreground transition-colors pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:h-6 lg:pointer-fine:min-h-0 lg:pointer-fine:w-7 lg:pointer-fine:min-w-0",
              "hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50",
              selected && "bg-foreground text-background shadow-sm hover:bg-foreground hover:text-background",
            )}
          >
            <Icon className="size-3.5" />
          </button>
        );
      })}
    </div>
  );
});

export const DENSITY_ROW_HEIGHT: Record<DensityLevel, number> = {
  comfortable: 34,
  compact: 30,
  condensed: 26,
};
