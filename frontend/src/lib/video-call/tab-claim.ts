/**
 * Tells the other tabs of this browser that a call was answered (or declined)
 * here, so that they stop ringing. Where `BroadcastChannel` is missing every
 * method is a no-op and each tab rings on its own until the 45 seconds pass.
 */
export interface TabClaim {
  claim(callId: string): void;
  release(callId: string): void;
  /** Claims made by other tabs; returns the unsubscribe. */
  onClaimed(listener: (callId: string) => void): () => void;
}

type ClaimMessage = { type: "claim" | "release"; callId: string };

const DEFAULT_CHANNEL = "gmed-video-call";

function isClaimMessage(value: unknown): value is ClaimMessage {
  if (typeof value !== "object" || value === null) return false;
  const message = value as Record<string, unknown>;
  return (message.type === "claim" || message.type === "release") && typeof message.callId === "string";
}

export function createTabClaim(channelName: string = DEFAULT_CHANNEL): TabClaim {
  const listeners = new Set<(callId: string) => void>();
  let channel: BroadcastChannel | null = null;
  if (typeof BroadcastChannel === "function") {
    try {
      channel = new BroadcastChannel(channelName);
    } catch {
      channel = null;
    }
  }
  channel?.addEventListener("message", (event: MessageEvent) => {
    if (!isClaimMessage(event.data) || event.data.type !== "claim") return;
    const { callId } = event.data;
    for (const listener of listeners) listener(callId);
  });

  const post = (message: ClaimMessage) => {
    try {
      channel?.postMessage(message);
    } catch {
      /* A closed channel: the other tabs ring until their 45 seconds pass. */
    }
  };

  return {
    claim: (callId) => post({ type: "claim", callId }),
    release: (callId) => post({ type: "release", callId }),
    onClaimed(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}
