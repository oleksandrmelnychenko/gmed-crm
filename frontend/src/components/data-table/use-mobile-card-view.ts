import { useSyncExternalStore } from "react";

export const MOBILE_CARD_VIEW_MEDIA_QUERY =
  "(max-width: 767px), (pointer: coarse) and (max-height: 500px)";

type MatchMediaFn = typeof window.matchMedia;

type MediaChannel = {
  media: MediaQueryList;
  listeners: Set<() => void>;
  onChange: () => void;
  attached: boolean;
};

const CHANNEL_CACHE = new WeakMap<MatchMediaFn, Map<string, MediaChannel>>();

function getMediaChannel(query: string): MediaChannel | null {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return null;
  }
  const matchMediaFn = window.matchMedia;
  let byQuery = CHANNEL_CACHE.get(matchMediaFn);
  if (!byQuery) {
    byQuery = new Map<string, MediaChannel>();
    CHANNEL_CACHE.set(matchMediaFn, byQuery);
  }
  let channel = byQuery.get(query);
  if (!channel) {
    const media = matchMediaFn.call(window, query);
    const listeners = new Set<() => void>();
    const onChange = () => {
      for (const listener of listeners) {
        listener();
      }
    };
    channel = { media, listeners, onChange, attached: false };
    byQuery.set(query, channel);
  }
  return channel;
}

export function subscribeMediaQuery(query: string, onChange: () => void): () => void {
  const channel = getMediaChannel(query);
  if (!channel) return () => {};
  channel.listeners.add(onChange);
  if (!channel.attached && typeof channel.media.addEventListener === "function") {
    channel.media.addEventListener("change", channel.onChange);
    channel.attached = true;
  }
  return () => {
    channel.listeners.delete(onChange);
    if (
      channel.listeners.size === 0 &&
      channel.attached &&
      typeof channel.media.removeEventListener === "function"
    ) {
      channel.media.removeEventListener("change", channel.onChange);
      channel.attached = false;
    }
  };
}

export function getMediaQueryMatches(query: string): boolean {
  const channel = getMediaChannel(query);
  return channel ? channel.media.matches : false;
}

function subscribeMobileCardView(onChange: () => void): () => void {
  return subscribeMediaQuery(MOBILE_CARD_VIEW_MEDIA_QUERY, onChange);
}

function getMobileCardViewSnapshot(): boolean {
  return getMediaQueryMatches(MOBILE_CARD_VIEW_MEDIA_QUERY);
}

function getServerMobileCardViewSnapshot(): boolean {
  return getMediaQueryMatches(MOBILE_CARD_VIEW_MEDIA_QUERY);
}

export function useIsMobileCardView(): boolean {
  return useSyncExternalStore(
    subscribeMobileCardView,
    getMobileCardViewSnapshot,
    getServerMobileCardViewSnapshot,
  );
}
