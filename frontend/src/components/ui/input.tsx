import * as React from "react"
import { Input as InputPrimitive } from "@base-ui/react/input"
import { DatePicker } from "@mui/x-date-pickers/DatePicker"
import { DateTimePicker } from "@mui/x-date-pickers/DateTimePicker"
import { LocalizationProvider } from "@mui/x-date-pickers/LocalizationProvider"
import { TimePicker } from "@mui/x-date-pickers/TimePicker"
import { deDE, enUS, ruRU, ukUA } from "@mui/x-date-pickers/locales"
import dayjs, { type Dayjs } from "dayjs"
import "dayjs/locale/en-gb"
import "dayjs/locale/uk"

import { AppAdapterDayjs } from "@/lib/app-date-adapter"
import { useLang, type Lang } from "@/lib/i18n"
import { cn } from "@/lib/utils"
import { readOnlyDisables, useReadOnly, type ReadOnlyExemptProps } from "@/components/read-only-scope"
import { useOverlayDirtyField } from "@/components/ui/dismissal-guard"
import {
  applyExternalValue,
  applyPickerBlur,
  applyPickerChange,
  applyPickerCommit,
  formatPickerValue,
  parsePastedDate,
  pickerDraftFromValue,
  type PickerDraftStep,
} from "@/components/ui/picker-draft"

export { formatPickerValue }

const DATE_FORMAT = "DD.MM.YYYY"
const DATE_VALUE_FORMAT = "YYYY-MM-DD"
const DATETIME_LOCAL_FORMAT = "DD.MM.YYYY HH:mm"
const DATETIME_LOCAL_VALUE_FORMAT = "YYYY-MM-DDTHH:mm"
const TIME_FORMAT = "HH:mm"
const TIME_PICKER_REFERENCE_DATE = "2000-01-01T00:00:00"
/** A pause this long in the last segment finishes a typed value (see `schedulePauseCommit`). */
const PICKER_PAUSE_COMMIT_MS = 800

function hasClassToken(className: string | undefined, token: string) {
  if (!className) {
    return false
  }
  return className.split(/\s+/).includes(token)
}

function parseDateValue(value: string | number | readonly string[] | undefined) {
  if (typeof value !== "string" || value.length === 0) {
    return null
  }
  const parsed = dayjs(value)
  return parsed.isValid() ? parsed : null
}

export function parseTimeValue(value: string | number | readonly string[] | undefined) {
  if (typeof value !== "string" || value.length === 0) {
    return null
  }
  const match = value.match(/^(\d{1,2}):(\d{1,2})$/)
  if (!match) return null
  const hour = Number(match[1])
  const minute = Number(match[2])
  if (hour < 0 || hour > 23 || minute < 0 || minute > 59) return null
  return getTimePickerReferenceDate().hour(hour).minute(minute)
}

// The desktop variant everywhere: typed segments stay editable and a click on
// the field never swaps it for the modal calendar, also on touch devices and
// in automation without a fine pointer (QA 2026-10-12 C2-02).
const PICKER_DESKTOP_MODE = "@media all"
const COMPACT_PICKER_QUERY = "(max-width: 639px)"

function subscribeCompactPickerQuery(onChange: () => void) {
  const query = typeof window === "undefined" ? undefined : window.matchMedia?.(COMPACT_PICKER_QUERY)
  query?.addEventListener?.("change", onChange)
  return () => query?.removeEventListener?.("change", onChange)
}

function getCompactPickerSnapshot() {
  return typeof window !== "undefined" && Boolean(window.matchMedia?.(COMPACT_PICKER_QUERY).matches)
}

export function getTimePickerReferenceDate() {
  return dayjs(TIME_PICKER_REFERENCE_DATE)
}

function emitDateChange(
  onChange: React.ChangeEventHandler<HTMLInputElement> | undefined,
  nextValue: string,
  id: string | undefined,
  name: string | undefined,
) {
  if (!onChange) {
    return
  }

  const event = {
    target: { value: nextValue, id, name },
    currentTarget: { value: nextValue, id, name },
  } as unknown as React.ChangeEvent<HTMLInputElement>

  onChange(event)
}

export function normalizeInputStep(
  type: React.ComponentProps<"input">["type"],
  step: React.ComponentProps<"input">["step"],
) {
  return type === "time" && step === undefined ? 60 : step
}

export function timePickerMinutesStep(step: React.ComponentProps<"input">["step"]) {
  if (step === undefined || step === "any") {
    return 1
  }
  const seconds = typeof step === "number" ? step : Number(step)
  if (!Number.isFinite(seconds) || seconds <= 0) {
    return 1
  }
  return Math.max(1, Math.round(seconds / 60))
}

/** The value format a picker hands to the form ("YYYY-MM-DD", "YYYY-MM-DDTHH:mm", "HH:mm"). */
export function pickerValueFormat(type: React.ComponentProps<"input">["type"]) {
  if (type === "time") return TIME_FORMAT
  if (type === "datetime-local") return DATETIME_LOCAL_VALUE_FORMAT
  return DATE_VALUE_FORMAT
}

/** Reads a form value of a picker of this type. */
export function parsePickerValue(type: React.ComponentProps<"input">["type"], value: string) {
  return type === "time" ? parseTimeValue(value) : parseDateValue(value)
}

/**
 * Picker texts in the UI language: the action bar ("Отмена"/"Ок" instead of
 * CANCEL/OK), screen-reader labels and the empty field placeholder
 * ("ДД.ММ.ГГГГ" / "TT.MM.JJJJ" instead of DD.MM.YYYY).
 */
export const PICKER_LOCALE_TEXT = {
  de: deDE.components.MuiLocalizationProvider.defaultProps.localeText,
  ru: ruRU.components.MuiLocalizationProvider.defaultProps.localeText,
  // The lead cabinet also speaks UA and EN.
  // MUI ships Latin placeholders for Ukrainian; use ДД.ММ.РРРР.
  uk: {
    ...ukUA.components.MuiLocalizationProvider.defaultProps.localeText,
    fieldYearPlaceholder: (params: { digitAmount: number }) => "Р".repeat(params.digitAmount),
    fieldMonthPlaceholder: (params: { contentType: string }) => (params.contentType === "letter" ? "ММММ" : "ММ"),
    fieldDayPlaceholder: () => "ДД",
  },
  en: enUS.components.MuiLocalizationProvider.defaultProps.localeText,
} satisfies Record<Lang | "uk" | "en", unknown>

export type PickerLang = keyof typeof PICKER_LOCALE_TEXT

/** dayjs locale of a picker language: the month and weekday names of the calendar. */
export const PICKER_ADAPTER_LOCALE = {
  de: "de",
  ru: "ru",
  uk: "uk",
  en: "en-gb",
} satisfies Record<PickerLang, string>

/**
 * The visible label of a date field for its accessible name. Date fields sit
 * in a `<label>` (or are named by `<label for>`), but MUI renders the value
 * as spin buttons in a group that the label does not name.
 */
export function pickerVisibleLabel(anchor: HTMLElement | null, id?: string): string | undefined {
  if (!anchor) return undefined
  const byFor = id
    ? Array.from(anchor.ownerDocument.querySelectorAll("label")).find(
        (label) => label.htmlFor === id,
      )
    : undefined
  const label = anchor.closest("label") ?? byFor
  if (!label) return undefined
  const copy = label.cloneNode(true) as HTMLElement
  copy
    .querySelectorAll("[data-picker-anchor], input, select, textarea, button")
    .forEach((node) => node.remove())
  const text = copy.textContent?.replace(/\s+/g, " ").trim()
  return text || undefined
}

function getPickerControlStyle(className: string | undefined) {
  const isTall = hasClassToken(className, "h-10")
  const isShellHeight = hasClassToken(className, "h-9")
  const isRoundedXl = hasClassToken(className, "rounded-xl")
  const hasThemeBorder = hasClassToken(className, "border-border") || hasClassToken(className, "border-slate-200")
  const hasMutedBackground = hasClassToken(className, "bg-muted") || hasClassToken(className, "bg-slate-50")
  const hasCardBackground = hasClassToken(className, "bg-card")
  const controlHeight = isTall ? "2.5rem" : isShellHeight ? "2.25rem" : "2rem"
  const controlRadius = isRoundedXl ? "0.75rem" : "0.5rem"
  const controlBorderColor = hasThemeBorder ? "var(--border)" : "var(--input)"
  const controlBackground = hasClassToken(className, "bg-transparent")
    ? "transparent"
    : hasMutedBackground
      ? "var(--muted)"
      : hasCardBackground
        ? "var(--card)"
        : "var(--field)"

  return {
    controlHeight,
    controlRadius,
    controlBorderColor,
    controlBackground,
  }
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
  const isPicker = type === "date" || type === "datetime-local" || type === "time"
  const pickerValue = typeof value === "string" ? value : ""
  const pickerFormat = pickerValueFormat(type)
  const updateOverlayField = useOverlayDirtyField(pickerValue)
  const timePickerReferenceDate = React.useMemo(() => getTimePickerReferenceDate(), [])
  const { lang } = useLang()
  const pickerAnchorRef = React.useRef<HTMLSpanElement | null>(null)
  const explicitAriaLabel = typeof props["aria-label"] === "string" ? props["aria-label"] : undefined
  const ariaLabelledBy =
    typeof props["aria-labelledby"] === "string" ? props["aria-labelledby"] : undefined
  const [visibleLabel, setVisibleLabel] = React.useState<string | undefined>()
  // The field shows its own last published value; the form gets complete,
  // allowed dates only (see picker-draft.ts).
  const [pickerDraft, setPickerDraft] = React.useState(() =>
    pickerDraftFromValue(isPicker ? pickerValue : "", (raw) => parsePickerValue(type, raw), pickerFormat),
  )
  const pickerDraftRef = React.useRef(pickerDraft)
  const pickerFocusedRef = React.useRef(false)
  /** A key was pressed in the field since it got the focus: its changes are typing. */
  const pickerKeyTypedRef = React.useRef(false)
  const pickerPauseTimerRef = React.useRef<number | null>(null)
  const onChangeRef = React.useRef(onChange)
  const isCompactPicker = React.useSyncExternalStore(
    subscribeCompactPickerQuery,
    getCompactPickerSnapshot,
    () => false,
  )

  React.useEffect(() => {
    onChangeRef.current = onChange
  }, [onChange])

  React.useEffect(() => {
    if (!isPicker || explicitAriaLabel || ariaLabelledBy) return
    setVisibleLabel(pickerVisibleLabel(pickerAnchorRef.current, id))
  }, [ariaLabelledBy, explicitAriaLabel, id, isPicker, lang])

  const applyPickerStep = React.useCallback((step: PickerDraftStep) => {
    if (step.state !== pickerDraftRef.current) {
      pickerDraftRef.current = step.state
      setPickerDraft(step.state)
    }
    if (step.emit !== null) {
      updateOverlayField(step.emit)
      emitDateChange(onChangeRef.current, step.emit, id, name)
    }
  }, [id, name, updateOverlayField])

  React.useEffect(() => {
    if (!isPicker) return
    applyPickerStep(
      applyExternalValue(
        pickerDraftRef.current,
        pickerValue,
        pickerFocusedRef.current,
        (raw) => parsePickerValue(type, raw),
        pickerFormat,
      ),
    )
  }, [applyPickerStep, isPicker, pickerFormat, pickerValue, type])

  const handlePickerChange = (nextDate: Dayjs | null, context: { validationError: unknown; source?: string }) => {
    onPickerValidation?.(
      nextDate === null
        ? null
        : typeof context.validationError === "string"
          ? context.validationError
          : context.validationError || !nextDate.isValid()
            ? "invalidDate"
            : null,
    )
    // Keys typed into the field reach the form when the field is left, not at every complete
    // date on the way (QA 2026-11-11 V-01); a choice in the calendar or time list, a value set
    // by the browser (autofill) and a whole paste count at once.
    const typing = pickerFocusedRef.current && pickerKeyTypedRef.current && context.source !== "view"
    applyPickerStep(applyPickerChange(pickerDraftRef.current, nextDate, context.validationError, pickerFormat, typing))
    if (typing) schedulePauseCommit()
  }

  const commitPending = () => {
    if (pickerPauseTimerRef.current !== null) {
      window.clearTimeout(pickerPauseTimerRef.current)
      pickerPauseTimerRef.current = null
    }
    if (!pickerDraftRef.current.pending) return
    applyPickerStep(applyPickerCommit(pickerDraftRef.current, (raw) => parsePickerValue(type, raw), pickerFormat))
  }

  // A pause in the last segment (the year, the minutes) with a complete allowed value finishes
  // the field as well: forms that store by themselves after a pause keep doing so. On the way
  // through the day and month no pause counts, and the year passes only refused values
  // (0002, 0019, 0199 lie before the earliest allowed date), so no in-between date is stored.
  const schedulePauseCommit = () => {
    if (pickerPauseTimerRef.current !== null) window.clearTimeout(pickerPauseTimerRef.current)
    pickerPauseTimerRef.current = window.setTimeout(() => {
      pickerPauseTimerRef.current = null
      const sections = pickerAnchorRef.current?.querySelectorAll('[role="spinbutton"]')
      const last = sections && sections.length > 0 ? sections[sections.length - 1] : null
      if (!last || last.ownerDocument.activeElement !== last) return
      if (pickerDraftRef.current.committable === null) return
      commitPending()
    }, PICKER_PAUSE_COMMIT_MS)
  }

  React.useEffect(() => () => {
    if (pickerPauseTimerRef.current !== null) window.clearTimeout(pickerPauseTimerRef.current)
  }, [])

  const handlePickerKeyDown = (event: React.KeyboardEvent<HTMLElement>) => {
    // Enter finishes a typed date as leaving the field does: a form sent with Enter gets it.
    if (event.key === "Enter") {
      commitPending()
      return
    }
    if (!["Tab", "Shift", "Control", "Alt", "Meta", "Escape"].includes(event.key)) pickerKeyTypedRef.current = true
  }

  const handlePickerFocus = () => {
    pickerFocusedRef.current = true
  }

  const handlePickerBlur = (event: React.FocusEvent<HTMLDivElement>) => {
    onBlur?.(event as unknown as React.FocusEvent<HTMLInputElement>)
    const next = event.relatedTarget
    if (next instanceof Node && event.currentTarget.contains(next)) return
    pickerFocusedRef.current = false
    pickerKeyTypedRef.current = false
    if (pickerPauseTimerRef.current !== null) {
      window.clearTimeout(pickerPauseTimerRef.current)
      pickerPauseTimerRef.current = null
    }
    applyPickerStep(applyPickerBlur(pickerDraftRef.current, (raw) => parsePickerValue(type, raw), pickerFormat))
  }

  // A whole date pasted into a date field (QA 2026-10-12, A2-03): MUI takes a
  // paste only into the selected segment, so "05.06.1970" pasted into "TT"
  // filled nothing. The captured paste fills the whole date instead; other
  // text goes to the field as before.
  const handlePickerPaste = (event: React.ClipboardEvent<HTMLElement>) => {
    if (type !== "date" || disabled || props.readOnly) return
    const pasted = parsePastedDate(event.clipboardData?.getData("text") ?? "")
    if (!pasted) return
    event.preventDefault()
    event.stopPropagation()
    const next = dayjs(new Date(pasted.year, pasted.month - 1, pasted.day))
    const minDate = typeof min === "string" && min ? parseDateValue(min) : null
    const maxDate = typeof max === "string" && max ? parseDateValue(max) : null
    const outOfRange =
      Boolean(minDate && next.isBefore(minDate, "day")) || Boolean(maxDate && next.isAfter(maxDate, "day"))
    applyPickerStep(
      // A whole pasted date is finished at once: no in-between dates pass on the way.
      applyPickerChange(pickerDraftRef.current, next, outOfRange ? "outOfRange" : null, pickerFormat),
    )
  }

  if (type === "date" || type === "datetime-local" || type === "time") {
    const {
      controlHeight,
      controlRadius,
      controlBorderColor,
      controlBackground,
    } = getPickerControlStyle(className)
    const accessibleName = explicitAriaLabel ?? visibleLabel
    // MUI keeps the real value in a hidden input (aria-hidden, not focusable);
    // the name belongs on the group of spin buttons people actually reach.
    const htmlInputProps = {
      ...props,
      "data-overlay-dirty-ignore": "",
      min,
      max,
      step,
      readOnly: props.readOnly,
      "aria-label": undefined,
      "aria-labelledby": undefined,
    }
    const sharedTextFieldProps = {
      id,
      name,
      required,
      onFocus: handlePickerFocus,
      onBlur: handlePickerBlur,
      fullWidth: true,
      className: "w-full",
      size: "small" as const,
      // Without an explicit marker MUI flags unfinished or disallowed dates itself.
      error: props["aria-invalid"] === true || props["aria-invalid"] === "true" ? true : undefined,
      slotProps: {
        input: {
          // The group of date/time spin buttons is what assistive technology
          // announces; name it like the field's visible label.
          ...(ariaLabelledBy
            ? { "aria-labelledby": ariaLabelledBy }
            : accessibleName
              ? { "aria-label": accessibleName }
              : {}),
          className: cn(
            "w-full min-w-0 px-2.5 py-1 text-base transition-colors outline-none placeholder:text-[var(--control-placeholder,var(--muted-foreground))] focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/25 disabled:pointer-events-none disabled:cursor-not-allowed disabled:bg-muted disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-2 aria-invalid:ring-destructive/20 md:text-sm dark:disabled:bg-input/80 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40",
            className,
          ),
          sx: {
            height: controlHeight,
            minHeight: controlHeight,
            borderRadius: controlRadius,
            backgroundColor: controlBackground,
            color: "inherit",
            boxShadow: "none",
            transitionProperty: "color, background-color, border-color, text-decoration-color, fill, stroke, box-shadow",
            transitionDuration: "150ms",
            transitionTimingFunction: "cubic-bezier(0.4, 0, 0.2, 1)",
            "& .MuiPickersOutlinedInput-notchedOutline": {
              borderColor: `${controlBorderColor} !important`,
            },
            "&:hover .MuiPickersOutlinedInput-notchedOutline": {
              borderColor: `${controlBorderColor} !important`,
            },
            "&.Mui-focused .MuiPickersOutlinedInput-notchedOutline, &.MuiPickersInputBase-focused .MuiPickersOutlinedInput-notchedOutline": {
              borderColor: `${controlBorderColor} !important`,
              borderWidth: "1px !important",
            },
            "&.MuiPickersInputBase-colorPrimary, &.MuiPickersInputBase-colorSecondary": {
              color: "inherit",
            },
            "&.MuiPickersInputBase-colorPrimary.Mui-focused .MuiPickersOutlinedInput-notchedOutline, &.MuiPickersInputBase-colorPrimary.MuiPickersInputBase-focused .MuiPickersOutlinedInput-notchedOutline": {
              borderColor: `${controlBorderColor} !important`,
            },
            "&.Mui-focused, &.MuiPickersInputBase-focused": {
              boxShadow: "0 0 0 2px color-mix(in srgb, var(--ring) 25%, transparent)",
            },
            "&:not(.Mui-focused):not(.MuiPickersInputBase-focused)": {
              boxShadow: "none",
            },
            "&.Mui-error .MuiPickersOutlinedInput-notchedOutline": {
              borderColor: "var(--destructive)",
            },
            "&.Mui-disabled": {
              opacity: 0.5,
              cursor: "not-allowed",
            },
            "& .MuiPickersInputBase-input": {
              padding: "0.25rem 0.625rem",
              fontSize: "0.875rem",
              "@media (max-width: 767px), (pointer: coarse)": {
                fontSize: "1rem",
              },
            },
            "& .MuiPickersInputBase-sectionsContainer, & .MuiPickersSectionList-sectionContent, & .MuiPickersInputBase-sectionContent": {
              fontSize: "0.8125rem",
              lineHeight: 1.4,
              // MUI section fields navigate by highlighting the active section, not a
              // text caret; the blinking caret in the empty leading section shows as a
              // stray "cursor before the field" (notably in Edge). Suppress it.
              caretColor: "transparent",
              "@media (max-width: 767px), (pointer: coarse)": {
                fontSize: "1rem",
              },
            },
            "@media (pointer: coarse)": {
              height: "auto",
              minHeight: "2.75rem",
              fontSize: "1rem",
              "&&& .MuiIconButton-root": {
                minWidth: "2.75rem",
                minHeight: "2.75rem",
              },
            },
          },
        },
        htmlInput: htmlInputProps,
      },
    }

    // The anchor finds the field's visible label; `contents` keeps it out of
    // the layout. The nested provider only adds the UI-language texts; a picker
    // in its own language also gets its own calendar names.
    // Inside a wrapping <label> (no htmlFor) the browser forwards a click on a
    // date/time section to the label's first control, MUI's "open" button: the
    // calendar opens and takes the focus from the section being typed into.
    // Keep the click where it landed; the buttons themselves still work.
    const handlePickerAnchorClick = (event: React.MouseEvent<HTMLSpanElement>) => {
      const target = event.target instanceof Element ? event.target : null
      if (target && !target.closest("button, input, a, select, textarea")) event.preventDefault()
    }

    const wrapPicker = (picker: React.ReactNode) => (
      <LocalizationProvider
        {...(pickerLang ? { dateAdapter: AppAdapterDayjs, adapterLocale: PICKER_ADAPTER_LOCALE[pickerLang] } : {})}
        localeText={PICKER_LOCALE_TEXT[pickerLang ?? lang]}
      >
        <span ref={pickerAnchorRef} data-picker-anchor="" className="contents" onPasteCapture={handlePickerPaste} onKeyDownCapture={handlePickerKeyDown} onClick={handlePickerAnchorClick}>
          {picker}
        </span>
      </LocalizationProvider>
    )

    const pickerPaperSlot = {
      className: "gmed-picker-paper",
      sx: {
        maxWidth: "calc(100vw - 16px - var(--safe-area-left) - var(--safe-area-right))",
        maxHeight: "calc(var(--vvh, 100dvh) - 16px - var(--safe-area-top) - var(--safe-area-bottom))",
        overflowX: "auto",
        overflowY: "auto",
        overscrollBehavior: "contain",
        WebkitOverflowScrolling: "touch",
        "@media (max-width: 639px)": {
          overflowX: "hidden",
          "& .MuiDateCalendar-root": {
            width: "min(320px, calc(100vw - 24px))",
            maxWidth: "100%",
            marginInline: "auto",
          },
          "& .MuiPickersLayout-contentWrapper": {
            display: "flex",
            flexDirection: "column",
            alignItems: "stretch",
          },
          "& .MuiPickersLayout-contentWrapper > .MuiDivider-vertical": {
            width: "100%",
            height: "1px",
            borderRightWidth: 0,
            borderBottomWidth: "1px",
          },
          "& .MuiMultiSectionDigitalClock-root, & .MuiDigitalClock-root": {
            width: "100%",
            justifyContent: "center",
            maxHeight: "196px",
          },
          "& .MuiMultiSectionDigitalClockSection-root": {
            maxHeight: "196px",
          },
        },
      },
    }
    const pickerPopperSlot = {
      sx: { zIndex: 300 },
      modifiers: [
        {
          name: "flip",
          options: {
            padding: 8,
            fallbackPlacements: ["bottom-end", "top-start", "top-end", "right-start", "left-start"],
          },
        },
        {
          name: "preventOverflow",
          options: {
            padding: 8,
            altAxis: true,
            tether: false,
          },
        },
      ],
    }

    if (type === "datetime-local") {
      return wrapPicker(
        <DateTimePicker
          desktopModeMediaQuery={PICKER_DESKTOP_MODE}
          value={pickerDraft.draft}
          onChange={handlePickerChange}
          minDateTime={typeof min === "string" && min ? parseDateValue(min) ?? undefined : undefined}
          maxDateTime={typeof max === "string" && max ? parseDateValue(max) ?? undefined : undefined}
          disabled={disabled}
          readOnly={props.readOnly}
          format={DATETIME_LOCAL_FORMAT}
          ampm={false}
          displayWeekNumber={!isCompactPicker}
          slotProps={{
            desktopPaper: pickerPaperSlot,
            mobilePaper: pickerPaperSlot,
            popper: pickerPopperSlot,
            textField: sharedTextFieldProps,
          }}
        />
      )
    }

    if (type === "time") {
      return wrapPicker(
        <TimePicker
          desktopModeMediaQuery={PICKER_DESKTOP_MODE}
          value={pickerDraft.draft}
          // Hours and minutes can be typed; the clock button opens the lists,
          // and "OK", Escape or a click elsewhere close them.
          onChange={handlePickerChange}
          onAccept={handlePickerChange}
          minTime={typeof min === "string" && min ? parseTimeValue(min) ?? undefined : undefined}
          maxTime={typeof max === "string" && max ? parseTimeValue(max) ?? undefined : undefined}
          disabled={disabled}
          readOnly={props.readOnly}
          referenceDate={timePickerReferenceDate}
          format={TIME_FORMAT}
          ampm={false}
          minutesStep={timePickerMinutesStep(step)}
          views={["hours", "minutes"]}
          slotProps={{
            desktopPaper: pickerPaperSlot,
            mobilePaper: pickerPaperSlot,
            popper: pickerPopperSlot,
            textField: sharedTextFieldProps,
          }}
        />
      )
    }

    return wrapPicker(
      <DatePicker
        desktopModeMediaQuery={PICKER_DESKTOP_MODE}
        value={pickerDraft.draft}
        onChange={handlePickerChange}
        minDate={typeof min === "string" && min ? parseDateValue(min) ?? undefined : undefined}
        maxDate={typeof max === "string" && max ? parseDateValue(max) ?? undefined : undefined}
        disabled={disabled}
        readOnly={props.readOnly}
        format={DATE_FORMAT}
        displayWeekNumber={!isCompactPicker}
        slotProps={{
          desktopPaper: pickerPaperSlot,
          mobilePaper: pickerPaperSlot,
          popper: pickerPopperSlot,
          textField: sharedTextFieldProps,
        }}
      />
    )
  }

  return (
    <InputPrimitive
      type={type}
      data-slot="input"
      className={cn(
        "h-8 w-full min-w-0 rounded-lg border border-input bg-field px-2.5 py-1 text-base transition-colors outline-none file:inline-flex file:h-6 file:border-0 file:bg-transparent file:text-sm file:font-medium file:text-foreground placeholder:text-[var(--control-placeholder,var(--muted-foreground))] focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/25 disabled:pointer-events-none disabled:cursor-not-allowed disabled:bg-muted disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-2 aria-invalid:ring-destructive/20 md:text-sm dark:disabled:bg-input/80 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40",
        className
      )}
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
