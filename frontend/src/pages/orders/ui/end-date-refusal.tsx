import { useState, type FocusEvent, type ReactNode } from "react";

import { APPOINTMENT_MAX_EXTRA_DAYS } from "@/pages/appointments/model/appointment-span";

export function endDateRefusalText(reason: string | null, lang: string): string | null {
  if (reason === null) return null;
  const de = lang === "de";
  if (reason === "minDate") {
    return de ? "Das Enddatum liegt vor dem Beginn" : "Дата окончания раньше начала";
  }
  if (reason === "maxDate") {
    return de
      ? `Ein Termin dauert höchstens ${APPOINTMENT_MAX_EXTRA_DAYS} Tage`
      : `Приём длится не дольше ${APPOINTMENT_MAX_EXTRA_DAYS} дней`;
  }
  return de ? "Das Enddatum ist unvollständig" : "Дата окончания введена не полностью";
}

export function useEndDateRefusal(lang: string) {
  const [reason, setReason] = useState<string | null>(null);
  const [left, setLeft] = useState(false);
  const onBlur = (event: FocusEvent<HTMLElement>) => {
    const next = event.relatedTarget;
    if (next instanceof Element && event.currentTarget.contains(next) && next.closest('[role="spinbutton"]')) {
      return;
    }
    setLeft(true);
  };
  return {
    refused: reason !== null,
    text: endDateRefusalText(reason, lang),
    message: left ? endDateRefusalText(reason, lang) : null,
    onPickerValidation: (next: string | null) => {
      setReason(next);
      if (next === null) setLeft(false);
    },
    show: () => setLeft(true),
    reset: () => {
      setReason(null);
      setLeft(false);
    },
    wrap: (input: ReactNode) => (
      <span className="contents" onBlur={onBlur}>
        {input}
      </span>
    ),
  };
}
