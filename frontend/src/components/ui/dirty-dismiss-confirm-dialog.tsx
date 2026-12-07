import * as React from "react"
import { createPortal } from "react-dom"
import { FileQuestion, TriangleAlert } from "lucide-react"

import { Button } from "@/components/ui/button"
import { SectionHeading } from "@/components/ui/section-heading"

type DirtyDismissConfirmDialogProps = {
  cancelLabel: string
  confirmDisabled?: boolean
  confirmLabel: string
  destructive?: boolean
  message: string
  onCancel: () => void
  onConfirm: () => void
  open: boolean
  title: string
  /** Optional third action: save the pending changes, then close. */
  saveLabel?: string
  onSave?: () => void
}

export function DirtyDismissConfirmDialog({
  cancelLabel,
  confirmDisabled = false,
  confirmLabel,
  destructive = false,
  message,
  onCancel,
  onConfirm,
  open,
  title,
  saveLabel,
  onSave,
}: DirtyDismissConfirmDialogProps) {
  const cancelButtonRef = React.useRef<HTMLButtonElement | null>(null)
  const confirmButtonRef = React.useRef<HTMLButtonElement | null>(null)
  const saveButtonRef = React.useRef<HTMLButtonElement | null>(null)
  const previouslyFocusedRef = React.useRef<HTMLElement | null>(null)

  React.useEffect(() => {
    if (!open) {
      return
    }

    previouslyFocusedRef.current = document.activeElement as HTMLElement | null

    const frame = window.requestAnimationFrame(() => {
      cancelButtonRef.current?.focus()
    })

    return () => {
      window.cancelAnimationFrame(frame)
      previouslyFocusedRef.current?.focus()
      previouslyFocusedRef.current = null
    }
  }, [open])

  React.useEffect(() => {
    if (!open) {
      return
    }

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Tab") {
        const first = cancelButtonRef.current
        const last = saveButtonRef.current ?? confirmButtonRef.current
        if (!first || !last) return
        if (event.shiftKey && document.activeElement === first) {
          event.preventDefault()
          last.focus()
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault()
          first.focus()
        }
        return
      }

      if (event.key !== "Escape") {
        return
      }

      event.preventDefault()
      event.stopPropagation()
      onCancel()
    }

    document.addEventListener("keydown", handleKeyDown, true)

    return () => {
      document.removeEventListener("keydown", handleKeyDown, true)
    }
  }, [onCancel, open])

  if (!open || typeof document === "undefined") {
    return null
  }

  return createPortal(
    <div
      className="fixed inset-0 z-[1000] flex items-end justify-center bg-[color-mix(in_srgb,var(--overlay,#000)_25%,transparent)] px-3 pt-[max(1.5rem,var(--safe-area-top))] pb-[max(1rem,var(--safe-area-bottom))] sm:items-center sm:px-4 sm:py-6"
      onPointerDown={(event) => {
        event.preventDefault()
        event.stopPropagation()
      }}
    >
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="dirty-dismiss-confirm-title"
        aria-describedby="dirty-dismiss-confirm-message"
        className="max-h-[calc(100dvh-2rem)] w-full max-w-[420px] overflow-y-auto overscroll-contain rounded-xl border border-border bg-popover p-4 text-popover-foreground shadow-2xl"
        onPointerDown={(event) => {
          event.stopPropagation()
        }}
      >
        <div className="space-y-2">
          <h2
            id="dirty-dismiss-confirm-title"
            className="text-sm font-semibold text-foreground"
          >
            <SectionHeading icon={destructive ? TriangleAlert : FileQuestion}>{title}</SectionHeading>
          </h2>
          <p
            id="dirty-dismiss-confirm-message"
            className="text-sm leading-5 text-muted-foreground"
          >
            {message}
          </p>
        </div>
        <div className="mt-4 flex flex-col-reverse gap-2 sm:flex-row sm:flex-wrap sm:justify-end">
          <Button
            ref={cancelButtonRef}
            type="button"
            variant="outline"
            className="min-h-11 w-full rounded-lg sm:h-9 sm:min-h-0 sm:w-auto"
            onClick={onCancel}
          >
            {cancelLabel}
          </Button>
          <Button
            ref={confirmButtonRef}
            type="button"
            variant={destructive ? "destructive" : onSave ? "outline" : "default"}
            className="min-h-11 w-full rounded-lg sm:h-9 sm:min-h-0 sm:w-auto"
            disabled={confirmDisabled}
            onClick={onConfirm}
          >
            {confirmLabel}
          </Button>
          {onSave && saveLabel ? (
            <Button
              ref={saveButtonRef}
              type="button"
              className="min-h-11 w-full rounded-lg sm:h-9 sm:min-h-0 sm:w-auto"
              onClick={onSave}
            >
              {saveLabel}
            </Button>
          ) : null}
        </div>
      </div>
    </div>,
    document.body,
  )
}
