import type React from "react";
import { CircleAlert } from "lucide-react";

import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { releaseDueDateState } from "../model/invoice-model";

type Props = {
  id?: string;
  value: string;
  onChange: (value: string) => void;
  termDays?: number;
  ariaLabel?: string;
  disabled?: boolean;
  className?: string;
};

const pillButtonClass =
  "mt-1 inline-flex cursor-pointer rounded-full text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed";

export function ReleaseDueDateField({ id, value, onChange, termDays, ariaLabel, disabled, className }: Props) {
  const { lang } = useLang();
  const de = lang === "de";
  const state = releaseDueDateState(value, new Date(), termDays);
  const shown = formatAppDate(state.defaultDate);
  const setTermDate = (event: React.MouseEvent<HTMLButtonElement>) => {
    event.preventDefault();
    event.stopPropagation();
    onChange(state.defaultDate);
  };
  return (
    <>
      <Input
        id={id}
        type="date"
        aria-label={ariaLabel}
        disabled={disabled}
        value={value}
        data-testid="release-due-date"
        data-short-term={state.shorterThanTerm ? "true" : undefined}
        className={cn(className, state.shorterThanTerm && "border-amber-400 bg-amber-50 dark:bg-amber-950/20")}
        onChange={(event) => onChange(event.target.value)}
      />
      {state.empty ? (
        <button type="button" className={pillButtonClass} disabled={disabled} onClick={setTermDate}>
          <StatusChip tone="neutral" className="font-mono text-[11px] tabular-nums" data-testid="release-due-date-default">
            {de ? `+${state.termDays} Tage · ${shown}` : `+${state.termDays} дней · ${shown}`}
          </StatusChip>
        </button>
      ) : state.shorterThanTerm ? (
        <button type="button" className={pillButtonClass} disabled={disabled} onClick={setTermDate}>
          <StatusChip tone="warning" className="text-[11px] tabular-nums" data-testid="release-due-date-short">
            <CircleAlert aria-hidden />
            {de ? `Unter ${state.termDays} Tagen · ${shown}` : `Меньше ${state.termDays} дней · ${shown}`}
          </StatusChip>
        </button>
      ) : null}
    </>
  );
}
