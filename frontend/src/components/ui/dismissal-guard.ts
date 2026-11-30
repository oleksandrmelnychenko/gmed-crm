import * as React from "react"

const DIRTY_DISMISS_REASONS = new Set([
  "outside-press",
  "trigger-press",
  "escape-key",
  "focus-out",
  "close-watcher",
  "close-press",
  "imperative-action",
])

export const CONFIRMED_DISMISS_REASON = "confirmed-dismiss"
const AUXILIARY_OVERLAY_SELECTOR = [
  "[data-overlay-interaction-root]",
  ".MuiPickerPopper-root",
  ".MuiPickersPopper-root",
  ".MuiPickersModalDialog-root",
  ".MuiPickersLayout-root",
  ".MuiDateCalendar-root",
  ".MuiTimeClock-root",
  ".MuiDigitalClock-root",
  ".MuiMultiSectionDigitalClock-root",
  ".MuiDialog-root",
  ".MuiModal-root",
].join(", ")
// A list that already closed but is still on screen for its exit animation
// (`data-closed`) does not count as open: a second Escape right after the one
// that closed the list closes the dialog.
//
// The movable document window (`data-overlay-floating-window`, owner
// 2026-11-30) stays open while staff work in any dialog: a press in it never
// dismisses the dialog, but it is no open list for Escape, and the focus left
// in it does not hold the dialog open on a press outside.
const FLOATING_WINDOW_EXCLUDED = ":not([data-overlay-floating-window])"
const OPEN_AUXILIARY_OVERLAY_SELECTOR = AUXILIARY_OVERLAY_SELECTOR.split(", ")
  .map((selector) => `${selector}:not([data-closed])${FLOATING_WINDOW_EXCLUDED}`)
  .join(", ")
const FOCUSED_AUXILIARY_OVERLAY_SELECTOR = AUXILIARY_OVERLAY_SELECTOR.split(", ")
  .map((selector) => `${selector}${FLOATING_WINDOW_EXCLUDED}`)
  .join(", ")
const EXPANDED_CONTROL_SELECTOR = "[aria-expanded='true'][role='combobox'], [aria-expanded='true'][aria-haspopup]"
const OVERLAY_CONTENT_SELECTOR =
  "[data-slot='sheet-content'], [data-slot='dialog-content']"

function isElementInside(target: EventTarget | null | undefined, selector: string) {
  if (typeof Element === "undefined" || !(target instanceof Element)) {
    return false
  }

  return Boolean(target.closest(selector))
}

export function isOverlayDismissReason(reason: string) {
  return DIRTY_DISMISS_REASONS.has(reason)
}

export function isInternalOverlayInteractionEvent(event: Event | undefined) {
  if (!event) {
    return false
  }

  const relatedTarget =
    "relatedTarget" in event
      ? (event as FocusEvent).relatedTarget
      : null
  const activeElement =
    typeof document === "undefined" ? null : document.activeElement

  return (
    isElementInside(
      event.target,
      `${AUXILIARY_OVERLAY_SELECTOR}, ${OVERLAY_CONTENT_SELECTOR}`,
    ) ||
    isElementInside(
      relatedTarget,
      `${AUXILIARY_OVERLAY_SELECTOR}, ${OVERLAY_CONTENT_SELECTOR}`,
    ) ||
    isElementInside(activeElement, FOCUSED_AUXILIARY_OVERLAY_SELECTOR)
  )
}

/**
 * An Escape pressed inside a list or picker that floats over the dialog (a
 * combobox popup, a date picker): it closes that list only, never the dialog
 * behind it (QA 2026-10-10: Escape in the citizenship list asked "close
 * without saving?").
 */
// Whether a list or picker was open when the last Escape went down. Recorded in
// the capture phase, before the list closes and leaves the DOM: a searchable
// list's own input is gone by the time the dialog hears the key (DEV check
// 2026-10-11: Escape in the service search closed the whole lead wizard).
//
// Kept per key event, not as one flag that the first reader clears: the dialog
// may hear the same Escape more than once (its own key handler and the
// document listener), and the second reading then asked "close without
// saving?" right after the list closed (QA 2026-10-25, F-V1).
const escapeEventsWhileListOpen = new WeakSet<Event>()
// When an Escape last met an open list or panel, for `auxiliaryOverlayEscapedRecently`.
// The topbar's panels are no overlay of the dialog: they say so with
// `data-overlay-escape-panel`.
let lastAuxiliaryEscapeAt = Number.NEGATIVE_INFINITY
// When a multi-select list last closed on a pick (`noteMultiSelectPick`).
let lastMultiSelectPickAt = Number.NEGATIVE_INFINITY
const MULTI_SELECT_PICK_ESCAPE_MS = 1500

/**
 * A multi-select list (citizenships, languages, specialisations) closes on
 * each pick, but people press Escape right after it to leave the list they
 * had just open — and the dialog behind closed with it (QA 2026-11-13, F-C2:
 * Escape after picking a citizenship closed the lead wizard). The list says
 * when it closed on a pick.
 */
export function noteMultiSelectPick(now = Date.now()) {
  lastMultiSelectPickAt = now
}

/** Whether an Escape at `now` still belongs to the multi-select list that closed on a pick at `pickedAt`. */
export function escapeFollowsMultiSelectPick(now: number, pickedAt = lastMultiSelectPickAt) {
  return now >= pickedAt && now - pickedAt < MULTI_SELECT_PICK_ESCAPE_MS
}

if (typeof document !== "undefined") {
  document.addEventListener(
    "keydown",
    (event) => {
      if (event.key !== "Escape") return
      if (escapeFollowsMultiSelectPick(Date.now())) {
        // One Escape only: the next one is the dialog's again.
        lastMultiSelectPickAt = Number.NEGATIVE_INFINITY
        escapeEventsWhileListOpen.add(event)
        lastAuxiliaryEscapeAt = Date.now()
      } else if (document.querySelector(OPEN_AUXILIARY_OVERLAY_SELECTOR) !== null) {
        escapeEventsWhileListOpen.add(event)
        lastAuxiliaryEscapeAt = Date.now()
      } else if (document.querySelector(`${EXPANDED_CONTROL_SELECTOR}, [data-overlay-escape-panel]`) !== null) {
        lastAuxiliaryEscapeAt = Date.now()
      }
    },
    true,
  )
}

/**
 * Whether an Escape that met an open list, popover or panel went down just now.
 * For a dialog that must stay under them whatever event reaches it: one key press
 * can arrive there twice, after the list has already left the DOM (QA 2026-10-31,
 * Escape in the specialization list and in the notifications closed the lead wizard).
 */
export function auxiliaryOverlayEscapedRecently(windowMs = 300) {
  return Date.now() - lastAuxiliaryEscapeAt < windowMs
}

export function isAuxiliaryOverlayEscape(reason: string, event: Event | undefined) {
  if (reason !== "escape-key" || !event) {
    return false
  }
  if (escapeEventsWhileListOpen.has(event)) {
    return true
  }
  // A list, picker or field inside the dialog already handled this Escape
  // (it closed itself and prevented the default).
  if (event.defaultPrevented) {
    return true
  }

  const activeElement =
    typeof document === "undefined" ? null : document.activeElement

  // A closing list keeps the focus in its search input until its exit
  // animation ends; that list is closed already.
  return (
    isElementInside(event.target, OPEN_AUXILIARY_OVERLAY_SELECTOR) ||
    isElementInside(activeElement, OPEN_AUXILIARY_OVERLAY_SELECTOR) ||
    // The input of a combobox whose list is open: the list is portaled, the key
    // goes to the input inside the dialog (DEV check 2026-10-11: Escape closed
    // the whole lead wizard instead of the specialization list).
    isElementInside(event.target, EXPANDED_CONTROL_SELECTOR) ||
    isElementInside(activeElement, EXPANDED_CONTROL_SELECTOR) ||
    // A list still open anywhere when the dialog hears the key: the focus may
    // have stayed on the dialog while the list floats in its portal.
    (typeof document !== "undefined" &&
      document.querySelector(OPEN_AUXILIARY_OVERLAY_SELECTOR) !== null)
  )
}

export function shouldConfirmDirtyDismiss(
  open: boolean,
  reason: string,
  isDirty: boolean,
) {
  return !open && isDirty && isOverlayDismissReason(reason)
}

export function isOverlayDirty(
  controlledDirty: boolean | undefined,
  markedDirty: boolean,
) {
  return controlledDirty ?? markedDirty
}

export function isOwnOverlayEvent(event: { target: EventTarget | null; currentTarget: EventTarget | null }) {
  return event.target instanceof Element && event.target.closest(OVERLAY_CONTENT_SELECTOR) === event.currentTarget
}

function normalizeDismissalLabel(value: string | null | undefined) {
  return value?.replace(/\s+/g, " ").trim().toLocaleLowerCase() ?? ""
}

export function isCancelDismissControl(
  target: EventTarget | null,
  cancelLabel: string,
) {
  if (!(target instanceof Element)) {
    return false
  }

  const control = target.closest("button, [role='button']")

  if (!control || !(control instanceof HTMLElement)) {
    return false
  }

  if (
    control.getAttribute("data-slot") === "sheet-close" ||
    control.getAttribute("data-slot") === "dialog-close" ||
    // "Cancel" of an inline form inside the overlay closes only that form
    // (QA D-08: it closed the whole invoice card).
    control.hasAttribute("data-inline-cancel")
  ) {
    return false
  }

  const normalizedCancelLabel = normalizeDismissalLabel(cancelLabel)

  if (!normalizedCancelLabel) {
    return false
  }

  return [
    control.textContent,
    control.getAttribute("aria-label"),
    control.getAttribute("title"),
  ].some((value) => normalizeDismissalLabel(value) === normalizedCancelLabel)
}

export function confirmDirtyDismiss(
  isDirty: boolean,
  message: string,
  confirmFn?: (message: string) => boolean,
) {
  if (!isDirty) {
    return true
  }

  const confirm =
    confirmFn ??
    (typeof window === "undefined" ? (() => true) : window.confirm.bind(window))

  return confirm(message)
}

export type OverlayDirtyContextValue = {
  isDirty: boolean
  requireChanges: boolean
  confirmDismiss: (onConfirm?: () => void) => boolean
  updateField: (key: unknown, previous: string, current: string) => void
  resetDirty: () => void
  resetVersion: number
}

export const OverlayDirtyContext =
  React.createContext<OverlayDirtyContextValue | null>(null)

export function useOverlaySaveDisabled(requireChanges?: boolean) {
  const context = React.useContext(OverlayDirtyContext)
  return Boolean(context && (requireChanges ?? context.requireChanges) && !context.isDirty)
}

export function useOverlayDirtyField(value: string) {
  const dirtyContext = React.useContext(OverlayDirtyContext)
  const updateField = dirtyContext?.updateField
  const key = React.useId()
  const editedRef = React.useRef(false)

  // Keep the comparison in sync with controlled values, including undo/reset.
  React.useLayoutEffect(() => {
    if (editedRef.current) updateField?.(key, value, value)
  }, [updateField, key, value])

  return React.useCallback((nextValue: string) => {
    editedRef.current = true
    updateField?.(key, value, nextValue)
  }, [updateField, key, value])
}

export function useOverlayDirtyReset() {
  const dirtyContext = React.useContext(OverlayDirtyContext)

  return React.useCallback(() => {
    dirtyContext?.resetDirty()
  }, [dirtyContext])
}

export function useOverlayDirtyNativeListeners<T extends HTMLElement>() {
  const dirtyContext = React.useContext(OverlayDirtyContext)
  const updateField = dirtyContext?.updateField
  const resetVersion = dirtyContext?.resetVersion
  return React.useCallback((content: T | null) => {
    if (!content || !updateField) return
    // A saved/discarded draft establishes a new baseline even if the popup is
    // still mounted for its closing animation.

    const baseline = new WeakMap<Element, string>()
    const edited = new WeakSet<Element>()
    const selector = "input, textarea, select"
    const fieldValue = (field: Element) => {
      if (field instanceof HTMLInputElement) {
        if (["hidden", "submit", "button", "reset", "search"].includes(field.type)) return null
        if (field.type === "checkbox" || field.type === "radio") return String(field.checked)
        if (field.type === "file") {
          return JSON.stringify(Array.from(field.files ?? []).map((file) => [file.name, file.size, file.lastModified]))
        }
        return field.value
      }
      if (field instanceof HTMLTextAreaElement) return field.value
      if (field instanceof HTMLSelectElement) return JSON.stringify(Array.from(field.selectedOptions, (option) => option.value))
      return null
    }
    const ownsField = (field: Element) =>
      field.closest(OVERLAY_CONTENT_SELECTOR) === content &&
      !field.closest("[data-overlay-dirty-ignore], [aria-hidden='true']")
    const remember = (field: Element) => {
      if (!ownsField(field) || edited.has(field)) return
      const value = fieldValue(field)
      if (value !== null) baseline.set(field, value)
    }
    const rememberFields = () => content.querySelectorAll(selector).forEach((field) => {
      if (!ownsField(field)) return
      if (!edited.has(field)) {
        remember(field)
        return
      }
      const current = fieldValue(field)
      const initial = baseline.get(field)
      if (current !== null && initial !== undefined) updateField(field, initial, current)
    })
    rememberFields()
    // React also updates default values when a controlled field is reset, e.g.
    // after posting an inline comment. Reconcile those changes without requiring
    // another keystroke. Async/conditional fields establish their own baseline.
    const observer = new MutationObserver(rememberFields)
    observer.observe(content, {
      childList: true,
      characterData: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["value", "checked"],
    })
    const beforeEdit = (event: Event) => {
      if (event.target instanceof Element) remember(event.target)
    }
    const update = (event: Event) => {
      const field = event.target
      if (!(field instanceof Element) || !ownsField(field)) return
      const current = fieldValue(field)
      if (current === null) return
      const initial = baseline.get(field)
      if (initial === undefined) return
      edited.add(field)
      updateField(field, initial, current)
      // Radio groups and dependent controls can change without their own event.
      content.querySelectorAll(selector).forEach((other) => {
        if (other === field || !ownsField(other)) return
        const value = fieldValue(other)
        const previous = baseline.get(other)
        if (value !== null && previous !== undefined && (edited.has(other) || value !== previous)) {
          edited.add(other)
          updateField(other, previous, value)
        }
      })
    }

    content.addEventListener("focusin", beforeEdit, true)
    content.addEventListener("beforeinput", beforeEdit, true)
    content.addEventListener("input", update, true)
    content.addEventListener("change", update, true)

    return () => {
      observer.disconnect()
      content.removeEventListener("focusin", beforeEdit, true)
      content.removeEventListener("beforeinput", beforeEdit, true)
      content.removeEventListener("input", update, true)
      content.removeEventListener("change", update, true)
    }
  }, [updateField, resetVersion])
}

export function createConfirmedDismissEventDetails() {
  let canceled = false
  let propagationAllowed = false

  return {
    reason: CONFIRMED_DISMISS_REASON,
    event:
      typeof Event === "undefined"
        ? undefined
        : new Event(CONFIRMED_DISMISS_REASON),
    cancel() {
      canceled = true
    },
    allowPropagation() {
      propagationAllowed = true
    },
    get isCanceled() {
      return canceled
    },
    get isPropagationAllowed() {
      return propagationAllowed
    },
    trigger: undefined,
    preventUnmountOnClose() {},
  }
}
