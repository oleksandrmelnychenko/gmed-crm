import type { Dayjs } from "dayjs"

export type PickerDraft = {
  draft: Dayjs | null
  committable: string | null
  lastValue: string
  pending?: true
}

export type PickerDraftStep = {
  state: PickerDraft
  emit: string | null
}

export function formatPickerValue(nextDate: Dayjs | null, format: string) {
  return nextDate && nextDate.isValid() ? nextDate.format(format) : ""
}

function normalizedValue(
  value: string,
  parse: (value: string) => Dayjs | null,
  format: string,
) {
  return formatPickerValue(parse(value), format)
}

export function pickerDraftFromValue(
  value: string,
  parse: (value: string) => Dayjs | null,
  format: string,
): PickerDraft {
  const draft = parse(value)
  return { draft, committable: formatPickerValue(draft, format), lastValue: value }
}

export function applyPickerChange(
  state: PickerDraft,
  nextDate: Dayjs | null,
  validationError: unknown,
  format: string,
  typing = false,
): PickerDraftStep {
  if (typing && nextDate !== null) {
    const committable = validationError || !nextDate.isValid() ? null : formatPickerValue(nextDate, format)
    return { state: { draft: nextDate, committable, lastValue: state.lastValue, pending: true }, emit: null }
  }
  if (nextDate === null) {
    return {
      state: { draft: null, committable: "", lastValue: "" },
      emit: state.lastValue === "" ? null : "",
    }
  }
  if (validationError || !nextDate.isValid()) {
    return { state: { ...state, draft: nextDate, committable: null }, emit: null }
  }
  const formatted = formatPickerValue(nextDate, format)
  return {
    state: { draft: nextDate, committable: formatted, lastValue: formatted },
    emit: formatted === state.lastValue ? null : formatted,
  }
}

export function applyExternalValue(
  state: PickerDraft,
  value: string,
  focused: boolean,
  parse: (value: string) => Dayjs | null,
  format: string,
): PickerDraftStep {
  if (value === state.lastValue) return { state, emit: null }
  const normalized = normalizedValue(value, parse, format)
  if (state.committable !== null && normalized === state.committable) {
    return { state: { ...state, lastValue: value }, emit: null }
  }
  if (focused && state.pending) {
    return { state: { ...state, lastValue: value }, emit: null }
  }
  if (focused) {
    if (state.committable) {
      return { state: { ...state, lastValue: state.committable }, emit: state.committable }
    }
    return { state: { ...state, lastValue: value }, emit: null }
  }
  return {
    state: { draft: parse(value), committable: normalized, lastValue: value },
    emit: null,
  }
}

export function applyPickerBlur(
  state: PickerDraft,
  parse: (value: string) => Dayjs | null,
  format: string,
): PickerDraftStep {
  if (state.pending) return applyPickerCommit(state, parse, format)
  const normalized = normalizedValue(state.lastValue, parse, format)
  if (state.committable === null || state.committable === normalized) {
    return { state, emit: null }
  }
  if (state.committable === "") {
    return {
      state: { draft: parse(state.lastValue), committable: normalized, lastValue: state.lastValue },
      emit: null,
    }
  }
  return {
    state: { ...state, lastValue: state.committable },
    emit: state.committable,
  }
}

export function applyPickerCommit(
  state: PickerDraft,
  parse: (value: string) => Dayjs | null,
  format: string,
): PickerDraftStep {
  if (!state.pending) return { state, emit: null }
  const settled: PickerDraft = { draft: state.draft, committable: state.committable, lastValue: state.lastValue }
  if (state.committable === null || state.committable === normalizedValue(state.lastValue, parse, format)) {
    return { state: settled, emit: null }
  }
  return { state: { ...settled, lastValue: state.committable }, emit: state.committable }
}

export type PastedDate = { year: number; month: number; day: number }

export function parsePastedDate(text: string): PastedDate | null {
  const value = text.trim().replace(/\.$/, "")
  const dayFirst = value.match(/^(\d{1,2})\s*([./-])\s*(\d{1,2})\s*\2\s*(\d{4})$/)
  const isoForm = value.match(/^(\d{4})-(\d{1,2})-(\d{1,2})$/)
  const parts = dayFirst
    ? { day: Number(dayFirst[1]), month: Number(dayFirst[3]), year: Number(dayFirst[4]) }
    : isoForm
      ? { year: Number(isoForm[1]), month: Number(isoForm[2]), day: Number(isoForm[3]) }
      : null
  if (!parts) return null
  const { year, month, day } = parts
  if (year < 1000 || month < 1 || month > 12 || day < 1) return null
  const daysInMonth = new Date(Date.UTC(year, month, 0)).getUTCDate()
  return day <= daysInMonth ? parts : null
}
