import * as React from "react"

const MOBILE_BREAKPOINT = 1024
const MOBILE_MEDIA_QUERY = `(max-width: ${MOBILE_BREAKPOINT - 1}px)`

function getInitialIsMobile(): boolean {
  return typeof window !== "undefined" && typeof window.matchMedia === "function"
    ? window.matchMedia(MOBILE_MEDIA_QUERY).matches
    : false
}

export function useIsMobile() {
  const [isMobile, setIsMobile] = React.useState<boolean>(getInitialIsMobile)

  React.useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return
    }
    const mql = window.matchMedia(MOBILE_MEDIA_QUERY)
    const onChange = (event?: MediaQueryListEvent) => {
      setIsMobile(
        typeof event?.matches === "boolean" ? event.matches : mql.matches,
      )
    }
    if (typeof mql.addEventListener === "function") {
      mql.addEventListener("change", onChange)
    }
    setIsMobile(mql.matches)
    return () => {
      if (typeof mql.removeEventListener === "function") {
        mql.removeEventListener("change", onChange)
      }
    }
  }, [])

  return isMobile
}
