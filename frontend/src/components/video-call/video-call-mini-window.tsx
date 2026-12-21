import { Maximize2, Mic, MicOff, PhoneOff, Volume2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { MINI_WINDOW_SIZE } from "@/lib/video-call/mini-window-position";
import { isInCall, miniWindowTile, otherPartyLabel, type CallScreen } from "@/lib/video-call/view-model";

import { TrackView } from "./track-view";
import { useCallScreen } from "./use-call-screen";
import { useWindowDrag } from "./use-window-drag";

/**
 * The picture of a running call, bottom right above the portal's tab bar
 * until the user drags it elsewhere. It is there on every page (also where
 * no top bar is), so «Выйти» is always within reach; hidden only while the
 * call is expanded.
 */
export function VideoCallMiniWindowView({ screen }: { screen: CallScreen }) {
  const { snapshot, actions, texts } = screen;
  const call = snapshot.call;
  const tile = miniWindowTile(snapshot);
  const { style, handlers } = useWindowDrag(
    MINI_WINDOW_SIZE, undefined, tile?.kind === "screen" ? () => actions.setView("expanded") : undefined,
  );
  if (!call || !isInCall(snapshot)) return null;
  // Keep the remote track bound across a layout change. In particular, collapsing
  // must not leave LiveKit's adaptive stream without an attached video element.
  const expanded = snapshot.view === "expanded";

  const name = tile?.name || otherPartyLabel(call, screen.meId);
  const meParticipant = screen.meId ? call.participants.find((p) => p.user_id === screen.meId) : undefined;
  const needsRecordingConsent =
    Boolean(call.recording?.requested_by) &&
    call.recording?.requested_by !== screen.meId &&
    (meParticipant?.recording_consent ?? null) === null;
  // The own states in words: the header shows them as icons only below 1920 px.
  const states = [
    snapshot.phase === "reconnecting" ? texts.reconnecting : null,
    snapshot.recordingStatus === "recording" || call.recording?.all_present_consented
      ? texts.recording_active
      : null,
    snapshot.micOn ? null : texts.mic_off,
    snapshot.camOn ? null : texts.camera_off,
    snapshot.sharing ? texts.sharing : null,
  ].filter((state): state is string => state !== null);

  return (
    <section
      aria-label={texts.call}
      hidden={expanded}
      inert={expanded}
      data-testid={expanded ? undefined : "video-call-mini-window"}
      style={style}
      {...handlers}
      className="fixed bottom-[calc(5rem+var(--safe-area-bottom))] right-[max(0.75rem,var(--safe-area-right))] z-[60] h-[135px] w-[240px] cursor-grab touch-none overflow-hidden rounded-xl border border-border bg-card shadow-lg select-none active:cursor-grabbing lg:bottom-[max(1rem,var(--safe-area-bottom))]"
    >
      <TrackView
        trackKey={tile?.key ?? ""}
        bindKey={`${tile?.key ?? ""}:${snapshot.connectedAt ?? 0}`}
        showVideo={Boolean(tile && (tile.kind === "screen" || tile.camOn))}
        name={name}
        attach={screen.attach}
        fit={tile?.kind === "screen" ? "contain" : "cover"}
      />
      <div className="absolute inset-x-0 top-0 flex min-w-0 flex-col gap-0.5 bg-gradient-to-b from-black/55 to-transparent px-2 pt-1.5 pb-3 text-white">
        <span className="truncate text-[12px] font-medium">{name}</span>
        {states.map((state) => (
          <span key={state} data-call-state className="truncate text-[11px] leading-tight">
            {state}
          </span>
        ))}
      </div>
      <div className="absolute inset-x-0 bottom-0 flex flex-col gap-1 p-1.5">
        {needsRecordingConsent ? (
          <div className="rounded bg-amber-500/95 p-1.5 text-[11px] text-amber-950 shadow">
            <p className="font-semibold leading-tight">{texts.recording_consent_title}</p>
            <div className="mt-1 flex gap-1">
              <Button
                type="button"
                size="xs"
                variant="secondary"
                className="flex-1"
                onClick={() => void actions.respondRecordingConsent("granted")}
              >
                {texts.recording_consent_allow}
              </Button>
              <Button
                type="button"
                size="xs"
                variant="outline"
                onClick={() => void actions.respondRecordingConsent("declined")}
              >
                {texts.recording_consent_decline}
              </Button>
            </div>
          </div>
        ) : null}
        {snapshot.audioBlocked ? (
          <Button
            type="button"
            size="xs"
            variant="secondary"
            title={texts.enable_audio}
            aria-label={texts.enable_audio}
            onClick={() => void actions.enableAudio()}
            className="w-full"
          >
            <Volume2 aria-hidden="true" />
            {texts.enable_audio}
          </Button>
        ) : null}
        <div className="flex justify-end gap-1">
          {/* From `sm` up the top bar has the microphone. */}
          <Button
            type="button"
            size="xs"
            variant="secondary"
            title={snapshot.micOn ? texts.mic : texts.mic_off}
            aria-label={snapshot.micOn ? texts.mic : texts.mic_off}
            aria-pressed={snapshot.micOn}
            onClick={() => void actions.toggleMic()}
            className={cn("mr-auto size-11 p-0 sm:hidden", !snapshot.micOn && "text-destructive hover:text-destructive")}
          >
            {snapshot.micOn ? <Mic aria-hidden="true" className="size-5" /> : <MicOff aria-hidden="true" className="size-5" />}
          </Button>
          <Button
            type="button"
            size="xs"
            variant="secondary"
            title={texts.expand}
            aria-label={texts.expand}
            onClick={() => actions.setView("expanded")}
            className="max-sm:size-11 max-sm:p-0"
          >
            <Maximize2 aria-hidden="true" className="size-3 max-sm:size-5" />
            <span className="max-sm:hidden">{texts.expand}</span>
          </Button>
          <Button
            type="button"
            size="xs"
            variant="secondary"
            title={texts.leave}
            aria-label={texts.leave}
            onClick={() => void actions.leave()}
            className="text-destructive hover:text-destructive max-sm:size-11 max-sm:p-0"
          >
            <PhoneOff aria-hidden="true" className="size-3 max-sm:size-5" />
            <span className="max-sm:hidden">{texts.leave}</span>
          </Button>
        </div>
      </div>
    </section>
  );
}

export function VideoCallMiniWindow() {
  const screen = useCallScreen();
  if (!screen) return null;
  return <VideoCallMiniWindowView screen={screen} />;
}
