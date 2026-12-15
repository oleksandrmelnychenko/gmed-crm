import type { SetStateAction } from "react";
import { CalendarClock, CircleAlert, Repeat2 } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { FieldAudienceBadge, fieldAudienceInputClass } from "@/components/ui/field-audience-badge";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import { isOnlineAppointmentAllowed } from "@/lib/video-call/appointment-window";
import { cn } from "@/lib/utils";
import {
  appointmentSelectControlClassName,
  appointmentSlateInputClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import {
  appointmentEndDateProblem,
  hasValidAppointmentSpanTimes,
  moveAppointmentFormDate,
} from "@/pages/appointments/model/appointment-span";
import {
  CARE_PATH_KIND_OPTIONS,
  TYPE_OPTIONS,
} from "@/pages/appointments/model/constants";
import {
  normalizeCarePathKindForAppointmentType,
  useAppointmentLabels,
} from "@/pages/appointments/model/labels";
import type { useAppointmentEndAutofill } from "@/pages/appointments/model/time-autofill";
import type {
  AppointmentCarePathKind,
  AppointmentDetail,
  AppointmentFormState,
  AppointmentKind,
  AppointmentRecurrenceFrequency,
  AppointmentRecurringActionScope,
} from "@/pages/appointments/model/types";
import {
  visitDateWarningText,
  type VisitDateWarning,
} from "@/pages/appointments/model/visit-date-warnings";
import { Field } from "@/pages/appointments/ui/shared/workspace-primitives";

import { AllDayToggle } from "../../shared/all-day-toggle";

const selectClassName = appointmentSelectControlClassName;
const inputClassName = appointmentSlateInputClassName;

export function EditAppointmentTimingSection({
  form,
  canEditAppointmentType,
  endAutofill,
  dateWarnings,
  setFormFromUser,
}: {
  form: AppointmentFormState;
  canEditAppointmentType: boolean;
  endAutofill: ReturnType<typeof useAppointmentEndAutofill>;
  dateWarnings: VisitDateWarning[];
  setFormFromUser: (value: SetStateAction<AppointmentFormState>) => void;
}) {
  const { appointmentText, appointmentTypeLabel, carePathKindLabel } = useAppointmentLabels();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;

  return (
    <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
      <h3>
        <SectionHeading icon={CalendarClock}>
          {appointmentText("appointments_appointment_and_timing")}
        </SectionHeading>
      </h3>
      <div className="grid grid-cols-1 gap-4 @lg:grid-cols-3">
        <Field
          compact
          required
          label={t.appointments_title_col}
          labelAccessory={
            <FieldAudienceBadge
              audience={form.appointmentType === "internal" ? "internal" : "patient"}
              lang={lang}
            />
          }
        >
          <Input
            value={form.title}
            required
            aria-invalid={!form.title.trim()}
            onChange={(event) =>
              setFormFromUser((current) => ({
                ...current,
                title: event.target.value,
              }))
            }
            className={cn(
              inputClassName,
              fieldAudienceInputClass(form.appointmentType === "internal" ? "internal" : "patient"),
              !form.title.trim() && "border-destructive",
            )}
          />
        </Field>
        <Field compact label={t.appointments_type}>
          <NativeComboboxSelect
            value={form.appointmentType}
            onChange={(event) => {
              const appointmentType = event.target.value as AppointmentKind;
              setFormFromUser((current) => ({
                ...current,
                appointmentType,
                providerTaxonomyNodeId: "",
                providerId: appointmentType === "internal" ? "" : current.providerId,
                doctorId: appointmentType === "internal" ? "" : current.doctorId,
                additionalDoctors:
                  appointmentType === "medical" ? current.additionalDoctors : [],
                skipMedicalProviderBinding:
                  appointmentType === "medical"
                    ? current.skipMedicalProviderBinding
                    : false,
                carePathKind: normalizeCarePathKindForAppointmentType(
                  appointmentType,
                  current.carePathKind,
                ),
                isOnline: appointmentType === "internal" ? false : current.isOnline,
              }));
            }}
            className={selectClassName}
            disabled={!canEditAppointmentType}
          >
            {TYPE_OPTIONS.map((value) => (
              <option key={value} value={value}>
                {appointmentTypeLabel(value, tr)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field compact label={appointmentText("appointments_care_path")}>
          <NativeComboboxSelect
            value={form.carePathKind}
            onChange={(event) =>
              setFormFromUser((current) => ({
                ...current,
                carePathKind: event.target.value as AppointmentCarePathKind,
              }))
            }
            className={selectClassName}
            disabled={form.appointmentType !== "medical"}
          >
            {CARE_PATH_KIND_OPTIONS.map((value) => (
              <option key={value} value={value}>
                {carePathKindLabel(value)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
      </div>
      <div className="grid grid-cols-1 gap-4 @lg:grid-cols-2 @2xl:grid-cols-4">
        <Field compact required label={t.appointments_date}>
          <Input
            type="date"
            value={form.date}
            required
            aria-invalid={!form.date}
            onChange={(event) =>
              setFormFromUser((current) =>
                moveAppointmentFormDate(current, event.target.value),
              )
            }
            className={inputClassName}
          />
        </Field>
        {form.allDay ? null : (
          <>
            <Field compact label={appointmentText("appointments_start")}>
              <Input
                type="time"
                value={form.timeStart}
                aria-invalid={
                  !hasValidAppointmentSpanTimes(
                    form.date,
                    form.endDate,
                    form.timeStart,
                    form.timeEnd,
                  )
                }
                onChange={(event) => {
                  const next = endAutofill.changeStart(form, event.target.value);
                  setFormFromUser((current) => {
                    const updated = { ...current, ...next };
                    return {
                      ...updated,
                      isOnline: isOnlineAppointmentAllowed(updated) ? updated.isOnline : false,
                    };
                  });
                }}
                className={inputClassName}
              />
            </Field>
            <Field compact label={appointmentText("appointments_end")}>
              <Input
                type="time"
                value={form.timeEnd}
                aria-invalid={
                  !hasValidAppointmentSpanTimes(
                    form.date,
                    form.endDate,
                    form.timeStart,
                    form.timeEnd,
                  )
                }
                onChange={(event) => {
                  const next = endAutofill.changeEnd(form, event.target.value);
                  setFormFromUser((current) => {
                    const updated = { ...current, ...next };
                    return {
                      ...updated,
                      isOnline: isOnlineAppointmentAllowed(updated) ? updated.isOnline : false,
                    };
                  });
                }}
                className={inputClassName}
              />
            </Field>
          </>
        )}
        <Field compact label={appointmentText("appointments_end_date")}>
          <Input
            type="date"
            value={form.endDate}
            aria-invalid={Boolean(appointmentEndDateProblem(form.date, form.endDate))}
            onChange={(event) =>
              setFormFromUser((current) => ({
                ...current,
                endDate: event.target.value,
              }))
            }
            className={inputClassName}
          />
        </Field>
      </div>
      <AllDayToggle
        form={form}
        onChange={(patch) => setFormFromUser((current) => ({ ...current, ...patch }))}
      />
      {endAutofill.isEndCapped(form.timeEnd, form) ? (
        <p className="text-xs text-amber-700 dark:text-amber-300">
          {t.appointments_time_end_capped}
        </p>
      ) : null}
      {dateWarnings.length > 0 ? (
        <div
          role="status"
          data-testid="edit-appointment-date-warnings"
          className="space-y-1.5"
        >
          {dateWarnings.map((warning) => (
            <div
              key={warning.kind}
              data-testid={`edit-appointment-date-warning-${warning.kind}`}
              className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-900 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
            >
              <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
              <span>{visitDateWarningText(warning, lang)}</span>
            </div>
          ))}
        </div>
      ) : null}
    </section>
  );
}

export function EditAppointmentRecurrenceSection({
  detail,
  form,
  recurrenceScope,
  setFormFromUser,
  setRecurrenceScopeFromUser,
}: {
  detail: AppointmentDetail;
  form: AppointmentFormState;
  recurrenceScope: AppointmentRecurringActionScope;
  setFormFromUser: (value: SetStateAction<AppointmentFormState>) => void;
  setRecurrenceScopeFromUser: (value: SetStateAction<AppointmentRecurringActionScope>) => void;
}) {
  const { appointmentText, recurrenceFrequencyLabel } = useAppointmentLabels();
  const { t } = useLang();

  if (!detail.recurrence_frequency) return null;

  return (
    <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
      <h3>
        <SectionHeading icon={Repeat2}>
          {appointmentText("appointments_repeat_frequency")}
        </SectionHeading>
      </h3>
      <div className="space-y-3 rounded-lg border border-border/60 bg-card p-3">
        <Field compact label={t.appointments_scope_apply_schedule}>
          <NativeComboboxSelect
            value={recurrenceScope}
            onChange={(event) =>
              setRecurrenceScopeFromUser(
                event.target.value as AppointmentRecurringActionScope,
              )
            }
            className={selectClassName}
          >
            <option value="single">{t.appointments_scope_single}</option>
            <option value="following">
              {t.appointments_scope_following}
            </option>
            <option value="series">{t.appointments_scope_series}</option>
          </NativeComboboxSelect>
        </Field>
        <div className="grid grid-cols-1 gap-4 @sm:grid-cols-2 @2xl:grid-cols-4">
          <Field
            compact
            label={appointmentText("appointments_repeat_frequency")}
          >
            <NativeComboboxSelect
              value={form.repeatFrequency}
              onChange={(event) =>
                setFormFromUser((current) => ({
                  ...current,
                  repeatFrequency:
                    event.target.value as AppointmentRecurrenceFrequency,
                }))
              }
              className={selectClassName}
              disabled={recurrenceScope === "single"}
            >
              <option value="daily">{recurrenceFrequencyLabel("daily")}</option>
              <option value="weekly">
                {recurrenceFrequencyLabel("weekly")}
              </option>
              <option value="monthly">
                {recurrenceFrequencyLabel("monthly")}
              </option>
            </NativeComboboxSelect>
          </Field>
          <Field
            compact
            label={appointmentText("appointments_repeat_every")}
          >
            <Input
              inputMode="numeric"
              pattern="[0-9]*"
              value={form.repeatInterval}
              onChange={(event) =>
                setFormFromUser((current) => ({
                  ...current,
                  repeatInterval: event.target.value,
                }))
              }
              className={inputClassName}
              disabled={recurrenceScope === "single"}
            />
          </Field>
          <Field
            compact
            label={t.appointments_repeat_end_mode}
          >
            <NativeComboboxSelect
              value={form.repeatEndMode}
              onChange={(event) =>
                setFormFromUser((current) => ({
                  ...current,
                  repeatEndMode: event.target
                    .value as AppointmentFormState["repeatEndMode"],
                  repeatCount:
                    event.target.value === "count"
                      ? current.repeatCount ||
                        String(detail.recurrence_series_size)
                      : "",
                  repeatUntil:
                    event.target.value === "until"
                      ? current.repeatUntil
                      : "",
                }))
              }
              className={selectClassName}
              disabled={recurrenceScope === "single"}
            >
              <option value="count">{t.appointments_repeat_end_count}</option>
              <option value="until">{t.appointments_repeat_end_until}</option>
            </NativeComboboxSelect>
          </Field>
          {form.repeatEndMode === "count" ? (
            <Field
              compact
              label={appointmentText("appointments_total_occurrences")}
            >
              <Input
                inputMode="numeric"
                pattern="[0-9]*"
                value={form.repeatCount}
                onChange={(event) =>
                  setFormFromUser((current) => ({
                    ...current,
                    repeatCount: event.target.value,
                    repeatUntil: "",
                  }))
                }
                className={inputClassName}
                disabled={recurrenceScope === "single"}
              />
            </Field>
          ) : (
            <Field
              compact
              label={appointmentText("appointments_repeat_until")}
            >
              <Input
                type="date"
                value={form.repeatUntil}
                onChange={(event) =>
                  setFormFromUser((current) => ({
                    ...current,
                    repeatCount: "",
                    repeatUntil: event.target.value,
                  }))
                }
                className={inputClassName}
                disabled={recurrenceScope === "single"}
              />
            </Field>
          )}
        </div>
      </div>
    </section>
  );
}
