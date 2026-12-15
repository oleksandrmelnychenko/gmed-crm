import * as React from "react"
import { Dialog as SheetPrimitive } from "@base-ui/react/dialog"

import { cn } from "@/lib/utils"
import { Button } from "@/components/ui/button"
import {
  createConfirmedDismissEventDetails,
  isOverlayDirty,
  isOwnOverlayEvent,
  isAuxiliaryOverlayEscape,
  isCancelDismissControl,
  isInternalOverlayInteractionEvent,
  OverlayDirtyContext,
  shouldConfirmDirtyDismiss,
  useOverlayDirtyNativeListeners,
} from "@/components/ui/dismissal-guard"
import { createOverlayDirtyTracker } from "@/components/ui/overlay-dirty-tracker"
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog"
import { FloatingLayerInline } from "@/components/ui/floating-layer"
import { useLang } from "@/lib/i18n"
import { useInAppNavigationBlocker } from "@/lib/use-unsaved-guard"
import { XIcon } from "lucide-react"

type SheetRootProps = SheetPrimitive.Root.Props & {
  allowImplicitDismissal?: boolean
  dirty?: boolean
  requireChanges?: boolean
}

function Sheet({
  allowImplicitDismissal = false,
  requireChanges = false,
  dirty,
  onOpenChange,
  open,
  ...props
}: SheetRootProps) {
  const { t } = useLang()
  const [dirtyTracker] = React.useState(createOverlayDirtyTracker)
  const actionsRef = React.useRef<SheetPrimitive.Root.Actions | null>(null)
  const allowConfirmedDismissRef = React.useRef(false)
  const pendingConfirmActionRef = React.useRef<(() => void) | null>(null)
  const dirtyPublishTimerRef = React.useRef<number | null>(null)
  const [internalDirty, setInternalDirty] = React.useState(false)
  const [uncontrolledOpen, setUncontrolledOpen] = React.useState(Boolean(props.defaultOpen))
  const [resetVersion, bumpResetVersion] = React.useReducer((version: number) => version + 1, 0)
  const [confirmOpen, setConfirmOpen] = React.useState(false)
  const isOpen = open ?? uncontrolledOpen
  const isOpenRef = React.useRef(isOpen)
  const getCurrentDirty = React.useCallback(
    () => isOverlayDirty(dirty, dirtyTracker.isDirty()),
    [dirty, dirtyTracker],
  )

  const clearPendingDirtyPublish = React.useCallback(() => {
    if (dirtyPublishTimerRef.current !== null) {
      window.clearTimeout(dirtyPublishTimerRef.current)
      dirtyPublishTimerRef.current = null
    }
  }, [])

  React.useEffect(() => clearPendingDirtyPublish, [clearPendingDirtyPublish])

  React.useLayoutEffect(() => {
    isOpenRef.current = isOpen
    if (dirty === false || isOpen === false) {
      clearPendingDirtyPublish()
      dirtyTracker.reset()
      bumpResetVersion()
      setInternalDirty(false)
    }
  }, [clearPendingDirtyPublish, dirty, dirtyTracker, isOpen])

  const resetInternalDirty = React.useCallback(() => {
    clearPendingDirtyPublish()
    dirtyTracker.reset()
    bumpResetVersion()
    setInternalDirty(false)
  }, [clearPendingDirtyPublish, dirtyTracker])

  const closeAfterConfirmedDismiss = React.useCallback(() => {
    if (open !== undefined) {
      onOpenChange?.(
        false,
        createConfirmedDismissEventDetails() as Parameters<
          NonNullable<SheetPrimitive.Root.Props["onOpenChange"]>
        >[1],
      )
      return
    }

    actionsRef.current?.close()
  }, [onOpenChange, open])

  const confirmDismiss = React.useCallback((onConfirm?: () => void) => {
    if (allowImplicitDismissal) {
      return true
    }

    if (allowConfirmedDismissRef.current) {
      return true
    }

    const currentDirty = getCurrentDirty()

    if (!currentDirty) {
      return true
    }

    pendingConfirmActionRef.current = onConfirm ?? closeAfterConfirmedDismiss
    setConfirmOpen(true)

    return false
  }, [
    allowImplicitDismissal,
    closeAfterConfirmedDismiss,
    getCurrentDirty,
  ])
  const handleConfirmDismiss = React.useCallback(() => {
    const action = pendingConfirmActionRef.current ?? closeAfterConfirmedDismiss

    pendingConfirmActionRef.current = null
    setConfirmOpen(false)
    allowConfirmedDismissRef.current = true
    resetInternalDirty()
    action()
    window.setTimeout(() => {
      allowConfirmedDismissRef.current = false
    }, 0)
  }, [closeAfterConfirmedDismiss, resetInternalDirty])
  const handleCancelDismiss = React.useCallback(() => {
    pendingConfirmActionRef.current = null
    setConfirmOpen(false)
  }, [])
  const updateField = React.useCallback((key: unknown, previous: string, current: string) => {
    if (!isOpenRef.current) return
    const previousDirty = dirtyTracker.isDirty()
    dirtyTracker.update(key, previous, current)
    // Native capture runs before React commits the field value. Publish after
    // its onChange handler, while getCurrentDirty can still read synchronously.
    if (previousDirty !== dirtyTracker.isDirty()) {
      clearPendingDirtyPublish()
      dirtyPublishTimerRef.current = window.setTimeout(() => {
        dirtyPublishTimerRef.current = null
        if (!isOpenRef.current) return
        setInternalDirty(dirtyTracker.isDirty())
      }, 0)
    }
  }, [clearPendingDirtyPublish, dirtyTracker])
  const dirtyContext = React.useMemo(
    () => ({ confirmDismiss, updateField, resetDirty: resetInternalDirty, resetVersion, requireChanges, isDirty: isOverlayDirty(dirty, internalDirty) }),
    [confirmDismiss, dirty, internalDirty, updateField, resetInternalDirty, resetVersion, requireChanges],
  )

  const isDirtyForNavigation = React.useCallback(
    () =>
      isOpen
      && !allowImplicitDismissal
      && !allowConfirmedDismissRef.current
      && getCurrentDirty(),
    [allowImplicitDismissal, getCurrentDirty, isOpen],
  )
  useInAppNavigationBlocker(isDirtyForNavigation, {
    signal: isOpen && !allowImplicitDismissal && isOverlayDirty(dirty, internalDirty),
    onBeforeProceed: resetInternalDirty,
  })

  const handleOpenChange = React.useCallback<
    NonNullable<SheetPrimitive.Root.Props["onOpenChange"]>
  >(
    (nextOpen, eventDetails) => {
      if (nextOpen) {
        resetInternalDirty()
      }

      if (!nextOpen && eventDetails.reason === "focus-out") {
        eventDetails.cancel()
        return
      }

      if (
        !nextOpen &&
        eventDetails.reason === "outside-press" &&
        isInternalOverlayInteractionEvent(eventDetails.event)
      ) {
        eventDetails.cancel()
        return
      }

      // Escape in a list or picker over the sheet closes that list only.
      if (!nextOpen && isAuxiliaryOverlayEscape(eventDetails.reason, eventDetails.event)) {
        eventDetails.cancel()
        return
      }

      if (
        !allowImplicitDismissal &&
        shouldConfirmDirtyDismiss(
          nextOpen,
          eventDetails.reason,
          getCurrentDirty(),
        )
      ) {
        if (!confirmDismiss(closeAfterConfirmedDismiss)) {
          eventDetails.cancel()
          return
        }
      }

      if (open === undefined) {
        setUncontrolledOpen(nextOpen)
      }
      onOpenChange?.(nextOpen, eventDetails)
    },
    [
      allowImplicitDismissal,
      closeAfterConfirmedDismiss,
      confirmDismiss,
      getCurrentDirty,
      onOpenChange,
      open,
      resetInternalDirty,
    ]
  )

  return (
    <>
      <OverlayDirtyContext.Provider value={dirtyContext}>
        <SheetPrimitive.Root
          actionsRef={actionsRef}
          data-slot="sheet"
          onOpenChange={handleOpenChange}
          open={open}
          {...props}
        />
      </OverlayDirtyContext.Provider>
      <DirtyDismissConfirmDialog
        open={confirmOpen}
        title={t.common_discard_unsaved_confirm}
        message={t.common_overlay_dismiss_blocked}
        cancelLabel={t.common_cancel}
        confirmLabel={t.common_ok}
        onCancel={handleCancelDismiss}
        onConfirm={handleConfirmDismiss}
      />
    </>
  )
}

function SheetPortal({ ...props }: SheetPrimitive.Portal.Props) {
  return <SheetPrimitive.Portal data-slot="sheet-portal" {...props} />
}

function SheetOverlay({ className, ...props }: SheetPrimitive.Backdrop.Props) {
  return (
    <SheetPrimitive.Backdrop
      data-slot="sheet-overlay"
      className={cn(
        // No backdrop-filter here for the same reason as the dialog overlay:
        // opacity transitions on a blurred full-viewport layer flash the whole
        // page in Chrome on macOS.
        "fixed inset-0 z-50 touch-none bg-[color-mix(in_srgb,var(--overlay,#000)_10%,transparent)] transition-opacity duration-150 motion-reduce:transition-none data-ending-style:opacity-0 data-starting-style:opacity-0",
        className
      )}
      {...props}
    />
  )
}

function SheetContent({
  className,
  children,
  inline = false,
  onChangeCapture,
  onClickCapture,
  onInputCapture,
  onSubmitCapture,
  overlayClassName,
  side = "right",
  showCloseButton = true,
  showOverlay = true,
  ...props
}: SheetPrimitive.Popup.Props & {
  inline?: boolean
  overlayClassName?: string
  side?: "top" | "right" | "bottom" | "left"
  showCloseButton?: boolean
  showOverlay?: boolean
}) {
  const { t } = useLang()
  const dirtyContext = React.useContext(OverlayDirtyContext)
  const contentRef = useOverlayDirtyNativeListeners<HTMLDivElement>()
  const handleSubmitCapture: React.FormEventHandler<HTMLDivElement> = (event) => {
    if (isOwnOverlayEvent(event) && dirtyContext?.requireChanges && !dirtyContext.isDirty) {
      event.preventDefault()
      event.stopPropagation()
      return
    }
    ;(onSubmitCapture as ((event: unknown) => void) | undefined)?.(event)
  }

  const handleClickCapture = React.useCallback<
    React.MouseEventHandler<HTMLDivElement>
  >(
    (event) => {
      if (
        dirtyContext &&
        isOwnOverlayEvent(event) &&
        isCancelDismissControl(event.target, t.common_cancel) &&
        !dirtyContext.confirmDismiss()
      ) {
        event.preventDefault()
        event.stopPropagation()
        return
      }

      ;(onClickCapture as ((event: unknown) => void) | undefined)?.(event)
    },
    [dirtyContext, onClickCapture, t.common_cancel]
  )

  if (inline) {
    return (
      <div
        ref={contentRef}
        data-slot="sheet-content"
        data-side={side}
        className={cn(
          "flex min-h-0 flex-col gap-4 overscroll-contain bg-popover text-sm text-popover-foreground",
          className
        )}
        onChangeCapture={onChangeCapture}
        onClickCapture={handleClickCapture}
        onInputCapture={onInputCapture}
        onSubmitCapture={handleSubmitCapture}
        {...(props as React.ComponentProps<"div">)}
      >
        {children}
      </div>
    )
  }

  return (
    <SheetPortal>
      {showOverlay ? <SheetOverlay className={overlayClassName} /> : null}
      <SheetPrimitive.Popup
        ref={contentRef}
        data-slot="sheet-content"
        data-side={side}
        className={cn(
          "fixed z-50 flex min-h-0 flex-col gap-4 overflow-hidden overscroll-contain [-webkit-overflow-scrolling:touch] bg-popover bg-clip-padding text-sm text-popover-foreground shadow-lg transition-[opacity,transform] duration-300 ease-[cubic-bezier(0.32,0.72,0,1)] motion-reduce:transition-none data-[side=bottom]:inset-x-0 data-[side=bottom]:bottom-0 data-[side=bottom]:h-auto data-[side=bottom]:max-h-[calc(var(--vvh,100dvh)-var(--safe-area-top)-0.5rem)] data-[side=bottom]:border-t data-[side=bottom]:pb-[var(--safe-area-bottom)] data-[side=bottom]:pl-[var(--safe-area-left)] data-[side=bottom]:pr-[var(--safe-area-right)] data-[side=bottom]:has-[[data-slot=sheet-footer]]:pb-0 data-[side=bottom]:data-ending-style:translate-y-full data-[side=bottom]:data-starting-style:translate-y-full data-[side=left]:max-sm:top-[var(--vvt,0px)] data-[side=left]:max-sm:h-[var(--vvh,100dvh)] data-[side=left]:left-0 data-[side=left]:w-full data-[side=left]:border-r data-[side=left]:border-border data-[side=left]:max-sm:pt-[var(--safe-area-top)] data-[side=left]:max-sm:pb-[var(--safe-area-bottom)] data-[side=left]:max-sm:pl-[var(--safe-area-left)] data-[side=left]:max-sm:pr-[var(--safe-area-right)] data-[side=left]:has-[[data-slot=sheet-footer]]:max-sm:pb-0 data-[side=left]:has-[[data-slot=sheet-body]]:max-sm:pb-0 data-[side=left]:data-ending-style:-translate-x-full data-[side=left]:data-starting-style:-translate-x-full data-[side=right]:max-sm:top-[var(--vvt,0px)] data-[side=right]:max-sm:h-[var(--vvh,100dvh)] data-[side=right]:right-0 data-[side=right]:w-full data-[side=right]:border-l data-[side=right]:border-border data-[side=right]:max-sm:pt-[var(--safe-area-top)] data-[side=right]:max-sm:pb-[var(--safe-area-bottom)] data-[side=right]:max-sm:pl-[var(--safe-area-left)] data-[side=right]:max-sm:pr-[var(--safe-area-right)] data-[side=right]:has-[[data-slot=sheet-footer]]:max-sm:pb-0 data-[side=right]:has-[[data-slot=sheet-body]]:max-sm:pb-0 data-[side=right]:data-ending-style:translate-x-full data-[side=right]:data-starting-style:translate-x-full data-[side=top]:inset-x-0 data-[side=top]:top-0 data-[side=top]:h-auto data-[side=top]:max-h-[calc(var(--vvh,100dvh)-var(--safe-area-bottom)-0.5rem)] data-[side=top]:border-b data-[side=top]:pt-[var(--safe-area-top)] data-[side=top]:pl-[var(--safe-area-left)] data-[side=top]:pr-[var(--safe-area-right)] data-[side=top]:data-ending-style:-translate-y-full data-[side=top]:data-starting-style:-translate-y-full data-[side=left]:sm:top-[max(0.75rem,var(--safe-area-top))] data-[side=left]:sm:bottom-[max(0.75rem,var(--safe-area-bottom))] data-[side=left]:sm:left-[max(0.75rem,var(--safe-area-left))] data-[side=left]:sm:w-[min(92vw,calc(100vw-1.5rem-var(--safe-area-left)-var(--safe-area-right)))] data-[side=left]:sm:rounded-lg data-[side=left]:sm:border data-[side=right]:sm:top-[max(0.75rem,var(--safe-area-top))] data-[side=right]:sm:bottom-[max(0.75rem,var(--safe-area-bottom))] data-[side=right]:sm:right-[max(0.75rem,var(--safe-area-right))] data-[side=right]:sm:w-[min(92vw,calc(100vw-1.5rem-var(--safe-area-left)-var(--safe-area-right)))] data-[side=right]:sm:rounded-lg data-[side=right]:sm:border data-[side=left]:sm:max-w-[min(92vw,34rem)] data-[side=left]:md:max-w-[min(85vw,40rem)] data-[side=left]:lg:max-w-[50vw] data-[side=right]:sm:max-w-[min(92vw,34rem)] data-[side=right]:md:max-w-[min(85vw,40rem)] data-[side=right]:lg:max-w-[50vw]",
          className
        )}
        onChangeCapture={onChangeCapture}
        onClickCapture={handleClickCapture}
        onInputCapture={onInputCapture}
        onSubmitCapture={handleSubmitCapture}
        {...props}
      >
        <FloatingLayerInline>{children}</FloatingLayerInline>
        {showCloseButton && (
          <SheetPrimitive.Close
            data-slot="sheet-close"
            render={
              <Button
                variant="ghost"
                className={cn(
                  "absolute z-10 max-sm:size-10",
                  side === "bottom"
                    ? "top-3 right-[calc(0.75rem+var(--safe-area-right))]"
                    : side === "left"
                      ? "top-[calc(0.75rem+var(--safe-area-top))] right-3 sm:top-3"
                      : "top-[calc(0.75rem+var(--safe-area-top))] right-[calc(0.75rem+var(--safe-area-right))] sm:top-3 sm:right-3",
                )}
                size="icon-sm"
              />
            }
          >
            <XIcon
            />
            <span className="sr-only">{t.common_close}</span>
          </SheetPrimitive.Close>
        )}
      </SheetPrimitive.Popup>
    </SheetPortal>
  )
}

function SheetHeader({ className, ...props }: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="sheet-header"
      className={cn("flex flex-col gap-0.5 p-4", className)}
      {...props}
    />
  )
}

function SheetTitle({ className, ...props }: SheetPrimitive.Title.Props) {
  return (
    <SheetPrimitive.Title
      data-slot="sheet-title"
      className={cn(
        "font-heading text-base font-medium text-foreground",
        className
      )}
      {...props}
    />
  )
}

function useSheetDismissalGuard(onDismiss: () => void) {
  const dirtyContext = React.useContext(OverlayDirtyContext)

  return React.useCallback(() => {
    if (dirtyContext && !dirtyContext.confirmDismiss(onDismiss)) {
      return
    }

    onDismiss()
  }, [dirtyContext, onDismiss])
}

export {
  Sheet,
  SheetContent,
  SheetHeader,
  SheetTitle,
  useSheetDismissalGuard,
}
