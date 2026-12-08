import { useSyncExternalStore } from "react";

export const MOBILE_CARD_VIEW_MEDIA_QUERY =
  "(max-width: 767px), (pointer: coarse) and (max-height: 500px)";

function subscribeMobileCardView(onChange: () => void): () => void {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return () => {};
  }
  const media = window.matchMedia(MOBILE_CARD_VIEW_MEDIA_QUERY);
  if (typeof media.addEventListener === "function") {
    media.addEventListener("change", onChange);
    return () => media.removeEventListener("change", onChange);
  }
  return () => {};
}

function getMobileCardViewSnapshot(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia(MOBILE_CARD_VIEW_MEDIA_QUERY).matches;
}

function getServerMobileCardViewSnapshot(): boolean {
  return false;
}

export function useIsMobileCardView(): boolean {
  return useSyncExternalStore(
    subscribeMobileCardView,
    getMobileCardViewSnapshot,
    getServerMobileCardViewSnapshot,
  );
}
