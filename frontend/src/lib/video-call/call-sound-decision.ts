import type { VideoCallSnapshot } from "./call-store";

export type CallSoundKind = "ring" | "ringback";

/** The sound the snapshot asks for; `key` names the call it belongs to. */
export interface CallSound {
  kind: CallSoundKind;
  key: string;
}

/**
 * The ring while an incoming card is shown (the store's 45 s window while
 * idle or on the camera check of another call; answer, decline, another tab, the call ending or a reset
 * take the card away); otherwise the ring-back while my own connected call
 * still rings and nobody else is in it.
 */
export function callSoundFor(snapshot: VideoCallSnapshot): CallSound | null {
  const card = snapshot.phase === "idle" || snapshot.phase === "prejoin" ? snapshot.incoming[0] : undefined;
  if (card) return { kind: "ring", key: card.id };
  const call = snapshot.call;
  if (!call || snapshot.phase !== "connected" || call.state !== "ringing") return null;
  if (snapshot.tiles.some((tile) => !tile.isLocal)) return null;
  return { kind: "ringback", key: call.id };
}
