import type { ReactNode } from "react";
import {
  Circle,
  LoaderCircle,
  Lock,
  Maximize2,
  Mic,
  MicOff,
  MonitorOff,
  MonitorUp,
  NotebookPen,
  PhoneOff,
  Video,
  VideoOff,
  Volume2,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { formatCallDuration, otherPartyLabel, type CallScreen } from "@/lib/video-call/view-model";

import { useCallClock, useCallScreen } from "./use-call-screen";

/**
 * The call in the top bar: who, how long, and the controls. Its footprint is
 * fixed per breakpoint so the bar never grows or wraps: below `sm` only
 * duration, «Развернуть» and «Выйти»; the name is shown from 1536 px (below it
 * is read out, the mini window shows it); up to 1920 px
 * icon buttons named by their tooltip; from 1920 px the buttons carry their
 * words (at 1536 px, `2xl`, the worded panel squeezed the logo while sharing:
 * live run 2026-12-14; with the staff’s «Заметки» it needs 1920 px: 2026-12-16).
 */
export function VideoCallHeaderPanelView({ screen, now }: { screen: CallScreen; now: number }) {
  const { snapshot, actions, texts, staffTexts } = screen;

  if (snapshot.phase === "idle") {
    const resumable = snapshot.resumable;
    if (!resumable) return null;
    return (
      <div data-testid="video-call-panel" className="flex shrink-0 items-center">
        <Button
          type="button"
          size="sm"
          title={texts.return}
          aria-label={texts.return}
          onClick={() => void actions.openPrejoin(resumable.id)}
          className="h-8 px-2"
        >
          <Video aria-hidden="true" />
          <span className="hidden max-w-[10rem] truncate sm:inline">{texts.return}</span>
        </Button>
      </div>
    );
  }

  const call = snapshot.call;
  const inCall = snapshot.phase === "connected" || snapshot.phase === "reconnecting";
  if (!call || (!inCall && snapshot.phase !== "connecting")) return null;

  const name = otherPartyLabel(call, screen.meId);
  const ringingOut = snapshot.phase === "connected" && call.state === "ringing";
  const reconnecting = snapshot.phase === "reconnecting";
  const controls = inCall && !ringingOut;
  const isRecording =
    snapshot.recordingStatus === "recording" || Boolean(call.recording?.all_present_consented);

  return (
    <div
      role="group"
      aria-label={texts.call}
      data-testid="video-call-panel"
      className="flex h-9 shrink-0 items-center gap-0.5 rounded-lg border border-border bg-background pl-2 pr-0.5 min-[1536px]:gap-1"
    >
      <span
        aria-hidden="true"
        className={cn(
          "size-2 shrink-0 rounded-full",
          reconnecting ? "bg-amber-500" : inCall && !ringingOut ? "bg-emerald-500" : "bg-muted-foreground",
        )}
      />
      {snapshot.e2eeActive ? (
        <span
          title={texts.e2ee_active}
          aria-label={texts.e2ee_active}
          className="hidden shrink-0 items-center text-emerald-600 sm:inline-flex dark:text-emerald-400"
        >
          <Lock aria-hidden="true" className="size-3" />
        </span>
      ) : null}
      {isRecording ? (
        <span
          title={texts.recording_active}
          aria-label={texts.recording_active}
          className="inline-flex shrink-0 items-center gap-1 rounded bg-destructive/15 px-1.5 py-0.5 text-[11px] font-semibold text-destructive"
        >
          <Circle aria-hidden="true" className="size-2 fill-current animate-pulse motion-reduce:animate-none" />
          <span>REC</span>
        </span>
      ) : null}
      {/* Below 1536 px read out only: shown, it took the room of the logo (1024 px) and of the page title (1280 px) and pushed the portal's 360 px bar over its edge (the mini window names the person). */}
      <span title={name} className="sr-only text-[13px] font-medium text-foreground min-[1536px]:not-sr-only min-[1536px]:max-w-[7rem] min-[1536px]:truncate">
        {name}
      </span>
      {ringingOut ? (
        <span className="max-w-[6rem] truncate text-[12px] text-muted-foreground sm:max-w-none">{texts.calling}</span>
      ) : reconnecting ? (
        <span title={texts.reconnecting} className="flex shrink-0 items-center gap-1 text-[12px] text-muted-foreground">
          <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin motion-reduce:animate-none" />
          <span className="sr-only min-[1920px]:not-sr-only">{texts.reconnecting}</span>
        </span>
      ) : snapshot.phase === "connected" ? (
        <span className="min-w-[6ch] shrink-0 font-mono text-[12px] tabular-nums text-muted-foreground">
          {formatCallDuration(snapshot.connectedAt, now)}
        </span>
      ) : null}

      {controls ? (
        <>
          <PanelButton
            label={snapshot.micOn ? texts.mic : texts.mic_off}
            icon={snapshot.micOn ? <Mic aria-hidden="true" /> : <MicOff aria-hidden="true" />}
            variant={snapshot.micOn ? "ghost" : "destructive"}
            onClick={() => void actions.toggleMic()}
            className="hidden sm:inline-flex"
          />
          <PanelButton
            label={snapshot.camOn ? texts.camera : texts.camera_off}
            icon={snapshot.camOn ? <Video aria-hidden="true" /> : <VideoOff aria-hidden="true" />}
            variant={snapshot.camOn ? "ghost" : "destructive"}
            onClick={() => void actions.toggleCam()}
            className="hidden sm:inline-flex"
          />
          {snapshot.canShareScreen ? (
            snapshot.sharing ? (
              <>
                {/* Read out only: in words on screen it would push the bar past 1536 px (the stop button names the state). */}
                <span className="sr-only">{texts.sharing}</span>
                <PanelButton
                  label={texts.stop_sharing}
                  icon={<MonitorOff aria-hidden="true" />}
                  variant="default"
                  onClick={() => void actions.toggleScreenShare()}
                  className="hidden sm:inline-flex"
                />
              </>
            ) : (
              <PanelButton
                label={texts.screen}
                icon={<MonitorUp aria-hidden="true" />}
                onClick={() => void actions.toggleScreenShare()}
                className="hidden sm:inline-flex"
              />
            )
          ) : null}
          {staffTexts ? (
            <PanelButton
              label={staffTexts.notes}
              icon={<NotebookPen aria-hidden="true" />}
              variant={screen.notesOpen ? "default" : "ghost"}
              onClick={screen.toggleNotes}
              className="hidden sm:inline-flex"
            />
          ) : null}
          {snapshot.audioBlocked ? (
            <PanelButton
              label={texts.enable_audio}
              icon={<Volume2 aria-hidden="true" />}
              variant="secondary"
              onClick={() => void actions.enableAudio()}
            />
          ) : null}
          <PanelButton
            label={texts.expand}
            icon={<Maximize2 aria-hidden="true" />}
            onClick={() => actions.setView("expanded")}
          />
        </>
      ) : null}
      <PanelButton
        label={texts.leave}
        icon={<PhoneOff aria-hidden="true" />}
        variant="outline"
        onClick={() => void actions.leave()}
        className="text-destructive hover:text-destructive"
      />
    </div>
  );
}

function PanelButton({
  label,
  icon,
  onClick,
  variant = "ghost",
  className,
}: {
  label: string;
  icon: ReactNode;
  onClick: () => void;
  variant?: "ghost" | "outline" | "secondary" | "destructive" | "default";
  className?: string;
}) {
  return (
    <Button
      type="button"
      variant={variant}
      size="sm"
      title={label}
      aria-label={label}
      onClick={onClick}
      className={cn("h-8 min-w-8 px-1.5 min-[1920px]:px-2", className)}
    >
      {icon}
      <span className="hidden min-[1920px]:inline">{label}</span>
    </Button>
  );
}

export function VideoCallHeaderPanel() {
  const screen = useCallScreen();
  const now = useCallClock(screen?.snapshot.phase === "connected");
  if (!screen) return null;
  return <VideoCallHeaderPanelView screen={screen} now={now} />;
}
