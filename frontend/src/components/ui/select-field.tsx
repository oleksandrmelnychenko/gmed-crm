"use client"

import { Select } from "@base-ui/react/select"
import { CheckIcon, ChevronDownIcon } from "lucide-react"
import type React from "react"

import { readOnlyDisables, useReadOnly, type ReadOnlyExemptProps } from "@/components/read-only-scope"
import { useOverlayDirtyField } from "@/components/ui/dismissal-guard"
import { cn } from "@/lib/utils"

export type SelectFieldOption = {
  value: string
  label: React.ReactNode
  disabled?: boolean
}

export function SelectField({
  value,
  options,
  onValueChange,
  disabled: disabledProp,
  className,
  title,
  "aria-label": ariaLabel,
  "aria-invalid": ariaInvalid,
  "data-readonly": readOnlyExempt,
}: {
  value: string
  options: SelectFieldOption[]
  onValueChange: (value: string) => void
  disabled?: boolean
  className?: string
  title?: string
  "aria-label"?: string
  "aria-invalid"?: boolean
} & ReadOnlyExemptProps) {
  const updateOverlayField = useOverlayDirtyField(value)
  const readOnly = useReadOnly()
  const disabled =
    disabledProp || readOnlyDisables(readOnly, { "data-readonly": readOnlyExempt })

  return (
    <Select.Root
      value={value}
      disabled={disabled}
      items={options}
      modal={false}
      onValueChange={(nextValue) => {
        if (nextValue == null || nextValue === value) return
        updateOverlayField(nextValue)
        onValueChange(nextValue)
      }}
    >
      <Select.Trigger
        data-slot="select-field-trigger"
        title={title}
        aria-label={ariaLabel}
        aria-invalid={ariaInvalid}
        className={cn(
          "flex h-11 w-full min-w-0 cursor-pointer items-center justify-between gap-2 rounded-lg border border-input bg-field px-3 py-2 text-base text-foreground outline-none transition-colors hover:bg-muted/35 focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/35 disabled:cursor-not-allowed disabled:opacity-50 md:h-9 md:text-sm",
          className,
        )}
      >
        <Select.Value className="min-w-0 flex-1 truncate text-left" />
        <Select.Icon className="shrink-0 text-muted-foreground">
          <ChevronDownIcon className="size-4" />
        </Select.Icon>
      </Select.Trigger>
      <Select.Portal>
        <Select.Positioner
          data-overlay-interaction-root=""
          sideOffset={4}
          align="start"
          collisionPadding={8}
          alignItemWithTrigger={false}
          className="isolate z-[300]"
        >
          <Select.Popup
            data-overlay-interaction-root=""
            className="relative isolate z-[300] max-h-[var(--available-height)] min-w-(--anchor-width) max-w-[min(32rem,calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right)))] overflow-hidden rounded-lg border border-border bg-popover [background-image:linear-gradient(var(--control-popover,var(--popover)),var(--control-popover,var(--popover)))] text-popover-foreground shadow-xl animation-duration-100 data-[side=bottom]:slide-in-from-top-2 data-[side=top]:slide-in-from-bottom-2 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95"
          >
            <Select.List className="max-h-[min(18rem,var(--available-height))] overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] p-1">
              {options.map((option) => (
                <Select.Item
                  key={option.value}
                  value={option.value}
                  data-slot="select-field-item"
                  disabled={option.disabled}
                  className="relative flex min-h-11 w-full cursor-pointer select-none items-center gap-2 rounded-md py-2 pr-8 pl-2.5 text-sm outline-none data-disabled:pointer-events-none data-disabled:opacity-50 data-highlighted:bg-[var(--control-highlight,var(--accent))] data-highlighted:text-accent-foreground md:min-h-8 md:py-1.5 md:pl-2"
                >
                  <Select.ItemText className="min-w-0 flex-1 whitespace-normal break-words leading-snug md:truncate">
                    {option.label}
                  </Select.ItemText>
                  <Select.ItemIndicator className="absolute right-2 flex size-4 items-center justify-center">
                    <CheckIcon className="size-4" />
                  </Select.ItemIndicator>
                </Select.Item>
              ))}
            </Select.List>
          </Select.Popup>
        </Select.Positioner>
      </Select.Portal>
    </Select.Root>
  )
}
