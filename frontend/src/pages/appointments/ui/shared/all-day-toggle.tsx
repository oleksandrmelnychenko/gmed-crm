import { useLang } from "@/lib/i18n";
import type { AppointmentFormState } from "../../model/types";

/**
 * «Весь день» / «Ganztägig» (client list 2026-12-10): a visit without times
 * that takes its days as a whole, e.g. a hospital stay from one day to
 * another. It has no times and does not repeat; the patient's other visits of
 * those days may lie inside it.
 */
export function AllDayToggle({
  form,
  onChange,
  disabled,
}: {
  form: Pick<AppointmentFormState, "allDay">;
  onChange: (patch: Partial<AppointmentFormState>) => void;
  disabled?: boolean;
}) {
  const { lang } = useLang();
  const label = lang === "de" ? "Ganztägig" : "Весь день";
  return (
    <label className="inline-flex items-center gap-2 text-sm text-foreground">
      <input
        type="checkbox"
        data-testid="appointment-all-day"
        className="size-4 accent-[var(--brand)]"
        checked={Boolean(form.allDay)}
        disabled={disabled}
        onChange={(event) =>
          onChange(
            event.target.checked
              ? { allDay: true, timeStart: "", timeEnd: "", repeatEnabled: false }
              : { allDay: false },
          )
        }
      />
      {label}
    </label>
  );
}
