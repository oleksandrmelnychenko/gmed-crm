import * as React from "react"
import { Input as InputPrimitive } from "@base-ui/react/input"

import { cn } from "@/lib/utils"
import { readOnlyDisables, useReadOnly, type ReadOnlyExemptProps } from "@/components/read-only-scope"
import type { PickerLang } from "@/components/ui/date-time-input"

export type { PickerLang }

const LazyDateTimeInput = React.lazy(() => import("@/components/ui/date-time-input"))

const INPUT_BASE_CLASS =
  "h-8 w-full min-w-0 rounded-lg border border-input bg-field px-2.5 py-1 text-base transition-colors outline-none file:inline-flex file:h-6 file:border-0 file:bg-transparent file:text-sm file:font-medium file:text-foreground placeholder:text-[var(--control-placeholder,var(--muted-foreground))] focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/25 disabled:pointer-events-none disabled:cursor-not-allowed disabled:bg-muted disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-2 aria-invalid:ring-destructive/20 md:text-sm dark:disabled:bg-input/80 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40"

export function normalizeInputStep(
  type: React.ComponentProps<"input">["type"],
  step: React.ComponentProps<"input">["step"],
) {
  return type === "time" && step === undefined ? 60 : step
}

function Input({
  className,
  type,
  value,
  onChange,
  id,
  name,
  required,
  disabled: disabledProp,
  onBlur,
  min,
  max,
  step,
  "data-readonly": readOnlyExempt,
  pickerLang,
  onPickerValidation,
  ...props
}: React.ComponentProps<"input"> & ReadOnlyExemptProps & {
  /** Language of the date picker texts; defaults to the UI language. */
  pickerLang?: PickerLang
  /**
   * A date or time picker reports why a typed value is not taken ("minDate",
   * "maxDate", "invalidDate", …; null once a value is taken or cleared), so a
   * form can say it at the field instead of keeping the old value silently.
   */
  onPickerValidation?: (error: string | null) => void
}) {
  const readOnlyScope = useReadOnly()
  const disabled =
    disabledProp || readOnlyDisables(readOnlyScope, { type, "data-readonly": readOnlyExempt })

  const dateTimeType =
    type === "date"
      ? "date"
      : type === "datetime-local"
        ? "datetime-local"
        : type === "time"
          ? "time"
          : null

  if (dateTimeType) {
    const fallbackValue =
      typeof value === "string" && dateTimeType === "date" && /^\d{4}-\d{2}-\d{2}$/.test(value)
        ? `${value.slice(8, 10)}.${value.slice(5, 7)}.${value.slice(0, 4)}`
        : value
    return (
      <React.Suspense
        fallback={
          <InputPrimitive
            type="text"
            readOnly
            data-slot="input"
            className={cn(INPUT_BASE_CLASS, className)}
            value={fallbackValue}
            id={id}
            name={name}
            required={required}
            disabled={disabled}
            onBlur={onBlur}
            {...props}
          />
        }
      >
        <LazyDateTimeInput
          type={dateTimeType}
          className={className}
          value={value}
          onChange={onChange}
          id={id}
          name={name}
          required={required}
          disabled={disabled}
          onBlur={onBlur}
          min={min}
          max={max}
          step={step}
          pickerLang={pickerLang}
          onPickerValidation={onPickerValidation}
          {...props}
        />
      </React.Suspense>
    )
  }

  return (
    <InputPrimitive
      type={type}
      data-slot="input"
      className={cn(INPUT_BASE_CLASS, className)}
      value={value}
      onChange={onChange}
      id={id}
      name={name}
      required={required}
      disabled={disabled}
      onBlur={onBlur}
      min={min}
      max={max}
      step={normalizeInputStep(type, step)}
      {...props}
    />
  )
}

export { Input }
