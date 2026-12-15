import { useLang } from "@/lib/i18n";
import type { AppointmentFormState } from "../../model/types";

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
              ? { allDay: true, timeStart: "", timeEnd: "", repeatEnabled: false, isOnline: false }
              : { allDay: false },
          )
        }
      />
      {label}
    </label>
  );
}
