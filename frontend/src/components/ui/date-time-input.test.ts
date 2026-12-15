import { createElement } from "react"
import { afterEach, describe, expect, it, vi } from "vitest"

import { mountElement } from "@/components/video-call/test-react-mount"
import DateTimeInput from "./date-time-input"

vi.mock("react", async (original) => {
  const { wrapReactHooks } = await import("@/components/video-call/test-react-mount")
  return wrapReactHooks(await original<typeof import("react")>())
})
vi.mock("@/components/ui/dismissal-guard", () => {
  const noop = () => undefined
  return { useOverlayDirtyField: () => noop }
})
vi.mock("@/lib/i18n", () => ({ useLang: () => ({ lang: "de" }) }))
vi.mock("@base-ui/react/popover", () => ({
  Popover: {
    Root: ({ children }: { children: React.ReactNode }) => children,
    Trigger: "button",
    Portal: () => null,
  },
}))
vi.mock("lucide-react", () => ({
  Calendar: "i", Clock: "i", ChevronDown: "i", ChevronLeft: "i", ChevronRight: "i",
}))

afterEach(() => vi.unstubAllGlobals())

describe("DateTimeInput manual entry", () => {
  it.each([
    ["date", "day", "2026-01-05", "32", null],
    ["date", "month", "2026-01-05", "13", null],
    ["time", "hours", "12:00", "29", null],
    ["date", "day", "2026-02-01", "31", null],
    ["date", "day", "2026-01-05", "31", "2026-01-31"],
    ["time", "hours", "12:00", "23", "23:00"],
  ] as const)("checks %s %s on %s with %s", (type, segment, value, entry, expected) => {
    vi.stubGlobal("window", { setTimeout, clearTimeout })
    vi.stubGlobal("Node", class {})
    const change = vi.fn()
    const validation = vi.fn()
    const root = mountElement(createElement(DateTimeInput, {
      type, value, required: true, "aria-label": "Test", onChange: change, onPickerValidation: validation,
    }))
    const props = (attr: string, name: string) => root.find((node) => node.props[attr] === name)!.props
    const field = () => props("data-slot", "picker-root")
    const spin = () => props("data-segment", segment)
    try {
      ;(field().onFocus as () => void)()
      ;(spin().onFocus as () => void)()
      for (const key of entry) {
        ;(spin().onKeyDown as (event: unknown) => void)({ key, preventDefault() {} })
      }
      for (const slot of ["picker-sections", "picker-root"]) {
        ;(props("data-slot", slot).onBlur as (event: unknown) => void)({ relatedTarget: null })
      }
      if (expected === null) {
        expect(change).not.toHaveBeenCalled()
        expect(validation).toHaveBeenLastCalledWith("invalidDate")
        expect(field()["aria-invalid"]).toBe("true")
      } else {
        expect(change).toHaveBeenCalledTimes(1)
        expect(change.mock.calls[0][0].target.value).toBe(expected)
        expect(validation).toHaveBeenLastCalledWith(null)
        expect(field()["aria-invalid"]).toBeUndefined()
      }
    } finally {
      root.unmount()
    }
  })
})
