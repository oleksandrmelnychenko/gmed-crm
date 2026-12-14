import { type ReactNode } from "react";

import { WritableScope } from "@/components/read-only-scope";
import { cn } from "@/lib/utils";

export function ToolbarField({
  label,
  className,
  children,
}: {
  label: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <label data-slot="toolbar-field" className={cn("flex min-w-0 shrink-0 flex-col", className)}>
      <span className="mb-0.5 flex h-4 min-w-0 items-center truncate text-[10px] font-medium leading-none text-muted-foreground">
        {label}
      </span>
      <WritableScope>{children}</WritableScope>
    </label>
  );
}
