import { cn } from "@/lib/utils";

// Both states keep one font weight: a bolder selected tab is wider and moves its neighbours.
export function portalTabTone(selected: boolean) {
  return selected ? "border-border bg-muted/50 font-medium text-foreground"
    : "border-transparent font-medium text-muted-foreground hover:bg-muted/50 hover:text-foreground";
}

export function portalFilterClass(selected: boolean) {
  return cn("inline-flex min-h-11 items-center justify-center gap-1.5 rounded-lg border px-3 py-1.5 text-sm leading-5 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring sm:min-h-9 sm:px-2.5 sm:py-1", portalTabTone(selected));
}
