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
      className="fixed inset-0 z-[1000] flex touch-none items-center justify-center bg-[color-mix(in_srgb,var(--overlay,#000)_25%,transparent)] pl-[max(0.75rem,var(--safe-area-left))] pr-[max(0.75rem,var(--safe-area-right))] pt-[max(1rem,calc(var(--vvt,0px)+var(--safe-area-top)))] pb-[max(1rem,var(--safe-area-bottom),calc(100dvh-var(--vvh,100dvh)-var(--vvt,0px)+1rem))] sm:pl-[max(1rem,var(--safe-area-left))] sm:pr-[max(1rem,var(--safe-area-right))] sm:pt-[max(1.5rem,calc(var(--vvt,0px)+var(--safe-area-top)))] sm:pb-[max(1.5rem,var(--safe-area-bottom),calc(100dvh-var(--vvh,100dvh)-var(--vvt,0px)+1.5rem))]"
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
        className="max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] w-full max-w-[420px] overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] rounded-xl border border-border bg-popover p-4 text-popover-foreground shadow-2xl"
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
            className="min-h-11 w-full rounded-lg sm:h-9 sm:min-h-0 sm:w-auto [@media(pointer:coarse)_and_(hover:none)]:h-auto [@media(pointer:coarse)_and_(hover:none)]:min-h-11"
            onClick={onCancel}
          >
            {cancelLabel}
          </Button>
          <Button
            ref={confirmButtonRef}
            type="button"
            variant={destructive ? "destructive" : onSave ? "outline" : "default"}
            className="min-h-11 w-full rounded-lg sm:h-9 sm:min-h-0 sm:w-auto [@media(pointer:coarse)_and_(hover:none)]:h-auto [@media(pointer:coarse)_and_(hover:none)]:min-h-11"
            disabled={confirmDisabled}
            onClick={onConfirm}
          >
            {confirmLabel}
          </Button>
          {onSave && saveLabel ? (
            <Button
              ref={saveButtonRef}
              type="button"
              className="min-h-11 w-full rounded-lg sm:h-9 sm:min-h-0 sm:w-auto [@media(pointer:coarse)_and_(hover:none)]:h-auto [@media(pointer:coarse)_and_(hover:none)]:min-h-11"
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
