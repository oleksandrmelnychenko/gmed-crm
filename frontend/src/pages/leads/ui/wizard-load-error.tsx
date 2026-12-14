import { Button } from "@/components/ui/button";

import type { Tx } from "../model/lead-payer";

export function WizardLoadError({
  message,
  detail,
  onRetry,
  tx,
  disabled: disabledProp,
  testId,
}: {
  message: string;
  detail?: string;
  onRetry: () => void;
  tx: Tx;
  disabled?: boolean;
  testId?: string;
}) {
  const disabled = disabledProp ?? false;
  return (
    <div role="alert" className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-xs text-destructive" data-testid={testId}>
      <span className="[overflow-wrap:anywhere]">{detail ? `${message}: ${detail}` : message}</span>
      <Button type="button" size="sm" variant="default" className="h-7 rounded-lg text-xs" disabled={disabled} onClick={onRetry}>
        {tx("Повторить", "Erneut versuchen")}
      </Button>
    </div>
  );
}
