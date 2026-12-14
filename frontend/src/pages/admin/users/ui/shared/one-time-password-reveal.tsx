import { useEffect, useState } from "react";
import { Check, Copy, KeyRound } from "lucide-react";

import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";

export function OneTimePasswordReveal({
  password,
  title,
  hint,
  copyLabel,
  copiedLabel,
}: {
  password: string;
  title: string;
  hint: string;
  copyLabel: string;
  copiedLabel: string;
}) {
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 2000);
    return () => window.clearTimeout(timer);
  }, [copied]);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(password);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  };

  return (
    <section
      className="space-y-3 rounded-xl border border-amber-200 bg-amber-50 p-3.5"
      role="status"
      data-testid="one-time-password-panel"
    >
      <h3>
        <SectionHeading icon={KeyRound}>{title}</SectionHeading>
      </h3>
      <div className="flex flex-wrap items-center gap-2">
        <code
          className="select-all rounded-lg border border-amber-200 bg-card px-3 py-2 font-mono text-base tracking-wide text-foreground"
          data-testid="one-time-password"
        >
          {password}
        </code>
        <Button
          type="button"
          variant="outline"
          className="min-h-10 gap-1.5 rounded-lg bg-card px-3.5 pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-9"
          onClick={() => void copy()}
        >
          {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
          {copied ? copiedLabel : copyLabel}
        </Button>
      </div>
      <p className="text-xs text-amber-900/80">{hint}</p>
    </section>
  );
}
