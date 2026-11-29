import { useState, type FocusEvent, type ReactNode } from "react";

import { APPOINTMENT_MAX_EXTRA_DAYS } from "@/pages/appointments/model/appointment-span";

/** Why an end date field did not take a typed day, in the UI language. */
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

/**
 * The end date field («Дата окончания») keeps a typed day outside its limits
 * on screen but hands the form nothing, so the visit would keep its previous
 * end without a word. The reason is said once the field is left; `refused`
 * tells a form not to save meanwhile.
 */
export function useEndDateRefusal(lang: string) {
  const [reason, setReason] = useState<string | null>(null);
  const [left, setLeft] = useState(false);
  const onBlur = (event: FocusEvent<HTMLElement>) => {
    const next = event.relatedTarget;
    // Still inside the field: between its day, month and year.
    if (next instanceof Element && event.currentTarget.contains(next) && next.closest('[role="spinbutton"]')) {
      return;
    }
    setLeft(true);
  };
  return {
    /** The field shows a day the form did not get. */
    refused: reason !== null,
    /** The reason as text, whether or not the field was left. */
    text: endDateRefusalText(reason, lang),
    /** The reason once the field was left. */
    message: left ? endDateRefusalText(reason, lang) : null,
    onPickerValidation: (next: string | null) => {
      setReason(next);
      if (next === null) setLeft(false);
    },
    /** Says the reason now: the person tried to finish with the refused day on screen. */
    show: () => setLeft(true),
    /** The field shows the form's value again: the refusal is over. */
    reset: () => {
      setReason(null);
      setLeft(false);
    },
    /** Around the date `Input`: `contents` keeps it out of the layout. */
    wrap: (input: ReactNode) => (
      <span className="contents" onBlur={onBlur}>
        {input}
      </span>
    ),
  };
}
