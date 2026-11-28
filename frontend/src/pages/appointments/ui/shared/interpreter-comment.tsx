import type { ReactNode } from "react";

import { MessageCircle } from "lucide-react";

import { cn } from "@/lib/utils";

/**
 * What the interpreter asked or why they declined, in full: a quiet speech
 * line with the app's own surface colours (owner 2026-11-28: no yellow bar).
 */
export function InterpreterComment({
  as: Tag = "p",
  children,
  className,
  testId,
}: {
  as?: "p" | "dd";
  children: ReactNode;
  className?: string;
  testId?: string;
}) {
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
