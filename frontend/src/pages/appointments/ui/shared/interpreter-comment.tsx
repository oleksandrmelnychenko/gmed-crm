import type { ReactNode } from "react";

import { MessageCircle } from "lucide-react";

import { cn } from "@/lib/utils";

export function InterpreterComment({
  as: asProp,
  children,
  className,
  testId,
}: {
  as?: "p" | "dd";
  children: ReactNode;
  className?: string;
  testId?: string;
}) {
  const Tag = asProp ?? "p";
  return (
    <Tag
      data-testid={testId}
      className={cn(
        "flex min-w-0 items-start gap-1.5 rounded-lg border border-border/70 bg-muted/30 px-2.5 py-1.5 text-xs leading-snug text-foreground",
        className,
      )}
    >
      <MessageCircle aria-hidden="true" className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
      <span className="min-w-0 whitespace-pre-wrap break-words">{children}</span>
    </Tag>
  );
}
