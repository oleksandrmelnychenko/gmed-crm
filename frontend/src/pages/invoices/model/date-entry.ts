/** The bounds of a date field, as `YYYY-MM-DD` like the input's `min`/`max`. */
export type DateEntryBounds = { min?: string | null; max?: string | null };

function boundText(value: string | null | undefined): string | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(value ?? "");
  return match ? `${match[3]}.${match[2]}.${match[1]}` : null;
}

/**
 * Why a date field did not take what was typed.
 *
 * The shared date input keeps a date outside `min`/`max` visible but never
 * hands it to the form (`onPickerValidation` of `@/components/ui/input`), so
 * the form would silently book its previous date: a payment typed for 31.12.
 * was recorded for today (QA 2026-11-10, D-05). The money forms show this
 * text instead and do not submit while it is set. A known bound is named, so
 * the user sees which day is still allowed (QA T5-42).
 */
export function dateEntryRefusalText(
  error: string | null,
  lang: string,
  bounds: DateEntryBounds = {},
): string | null {
  if (!error) return null;
  const de = lang === "de";
  const min = boundText(bounds.min);
  const max = boundText(bounds.max);
  switch (error) {
    case "maxDate":
    case "disableFuture": {
      const text = de ? "Ein Datum in der Zukunft ist nicht zulässig." : "Дата в будущем не допускается.";
      if (!max) return text;
      return `${text} ${de ? "Spätestens" : "Не позже"} ${max}.`;
    }
    case "minDate":
    case "disablePast":
      if (min) {
        return de ? `Das Datum darf nicht vor dem ${min} liegen.` : `Дата не может быть раньше ${min}.`;
      }
      return de
        ? "Das Datum liegt vor dem frühesten zulässigen Tag."
        : "Дата раньше самой ранней допустимой.";
    case "outOfRange": {
      const text = de
        ? "Das Datum liegt außerhalb des zulässigen Zeitraums."
        : "Дата вне допустимого периода.";
      return min && max ? `${text} ${min} – ${max}.` : text;
    }
    default:
      return de
        ? "Das Datum ist unvollständig oder ungültig."
        : "Дата указана не полностью или неверно.";
  }
}
