import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Suspense, lazy, useEffect, useState, type ReactNode } from "react";
import {
  Circle,
  Ellipsis,
  LoaderCircle,
  Lock,
  Maximize2,
  MessageSquare,
  Mic,
  MicOff,
  Minimize2,
  MonitorOff,
  MonitorUp,
  NotebookPen,
  PhoneOff,
  Settings2,
  Square,
  UserPlus,
  Video,
  VideoOff,
  Volume2,
  X,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { SelectField } from "@/components/ui/select-field";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/utils";
import { errorCode, type CallTile } from "@/lib/video-call/call-store";
import {
  absentParticipants,
  canAddParticipant,
  canRingAgain,
  formatCallDuration,
  isInCall,
  otherPartyLabel,
  participantOf,
  participantRoleLabel,
  stillRinging,
  type CallScreen,
} from "@/lib/video-call/view-model";

import { CallNoiseSelect } from "./call-noise-select";
import { TrackView } from "./track-view";
import "./video-call-mobile.css";
import "./video-call-desktop.css";
import { useCallClock, useCallScreen } from "./use-call-screen";
import { conferenceTexts, hasConferenceChat } from "@/lib/video-call/conference-chat";
import { ConferenceChat, ConferenceUnread, type ConferenceDrafts } from "./conference-chat";
import { VideoCallNotesColumn } from "./video-call-notes";

const VideoCallAddParticipant = lazy(() =>
  import("./video-call-add-participant").then((module) => ({
    default: module.VideoCallAddParticipant,
  })),
);

/**
 * The expanded call: every picture with name and role, and all controls.
 * Escape and «Свернуть» go back to the panel; only «Выйти» and «Завершить
 * для всех» end anything.
 */
export function VideoCallOverlayView({ screen, now }: { screen: CallScreen; now: number }) {
  const { snapshot, actions, texts } = screen;
  const [devicesOpen, setDevicesOpen] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);
  const [addOpen, setAddOpen] = useState(false);
  const [endingId, setEndingId] = useState<string | null>(null);
  const [chatId, setChatId] = useState<string | null>(null);
  const [drafts] = useState<ConferenceDrafts>(() => new Map());
  const call = snapshot.call;
  useEffect(() => () => drafts.clear(), [drafts, call?.id, screen.meId]);
  const open = Boolean(call) && isInCall(snapshot) && snapshot.view === "expanded";
  useEffect(() => {
    if (!open) {
      setMoreOpen(false);
      setDevicesOpen(false);
      setEndingId(null);
    }
  }, [open]);
  const staffTexts = screen.staffTexts;
  const mayAdd = open && staffTexts !== null && canAddParticipant(snapshot, screen.meId, screen.isStaff);
  // Collapsed, ended, reconnecting or full: the add dialog closes for good, never to pop up again by itself.
  useEffect(() => {
    if (!mayAdd) setAddOpen(false);
  }, [mayAdd]);
  // People whose «Позвонить ещё раз» request is currently in flight.
  const [ringing, setRinging] = useState<ReadonlySet<string>>(() => new Set());
  if (!call) return null;

  const ringAgain = async (userId: string) => {
    if (ringing.has(userId)) return;
    setRinging((prev) => {
      const next = new Set(prev);
      next.add(userId);
      return next;
    });
    try {
      await actions.ringAgain(userId);
    } catch (error) {
      const code = errorCode(error);
      if (code === "video_call_rung_recently" || code === "video_call_not_ringable") {
        // Rung by someone else meanwhile or back in the call: refresh to show current state.
        void actions.refresh();
      } else if (staffTexts) {
        // The refusal words live with the people picker (its own chunk).
        const { callRefusal, refusalToast } = await import("./video-call-people-picker");
        const text = refusalToast(callRefusal(error, texts, staffTexts), texts, staffTexts);
        if (text) toast.error(text);
      }
    } finally {
      setRinging((prev) => {
        if (!prev.has(userId)) return prev;
        const next = new Set(prev);
        next.delete(userId);
        return next;
      });
    }
  };

  const chatAvailable = screen.canChat && hasConferenceChat(call);
  const chatOpen = chatAvailable && chatId === call.id;
  const ringingOut = snapshot.phase === "connected" && call.state === "ringing";
  const absent = absentParticipants(call, screen.meId);
  const share = snapshot.tiles.find((tile) => tile.kind === "screen" && !tile.isLocal)
    ?? snapshot.tiles.find((tile) => tile.kind === "screen");
  const columns =
    snapshot.tiles.length <= 1 ? "grid-cols-1" : snapshot.tiles.length <= 4 ? "grid-cols-1 sm:grid-cols-2" : "grid-cols-2 lg:grid-cols-3";
  const meParticipant = screen.meId ? participantOf(call, screen.meId) : undefined;
  const recordingRequestedBy = call.recording?.requested_by ?? null;
  const recordingAllConsented = Boolean(call.recording?.all_present_consented);
  const myRecordingConsent = meParticipant?.recording_consent ?? null;
  const needsMyRecordingConsent =
    Boolean(recordingRequestedBy) &&
    recordingRequestedBy !== screen.meId &&
    myRecordingConsent === null;
  const isRecordingActive = recordingAllConsented || snapshot.recordingStatus === "recording";
  const isRecordingWaiting = Boolean(recordingRequestedBy) && !recordingAllConsented;
  const isRecordingUploading = snapshot.recordingStatus === "uploading";
  const canToggleRecording =
    screen.isStaff &&
    snapshot.phase === "connected" &&
    meParticipant?.state === "present" &&
    !isRecordingUploading &&
    // The file is in the requester's browser: others stop only once that person is gone.
    (!recordingRequestedBy || recordingRequestedBy === screen.meId ||
      participantOf(call, recordingRequestedBy)?.state !== "present");

  const toggleDevices = () => {
    if (!devicesOpen) void actions.loadDevices();
    setDevicesOpen(!devicesOpen);
  };

  return (
    <Dialog
      open={open}
      allowImplicitDismissal
      onOpenChange={(next) => {
        // Escape collapses to the panel; it never leaves the call.
        if (!next) actions.setView("panel");
      }}
    >
      <DialogContent
        showCloseButton={false}
        data-testid="video-call-overlay"
        onKeyDownCapture={(event) => {
          if (event.key !== "Escape" || (!moreOpen && !devicesOpen)) return;
          event.preventDefault();
          event.stopPropagation();
          setMoreOpen(false);
          setDevicesOpen(false);
        }}
        onPointerDownCapture={(event) => {
          if (moreOpen && !(event.target as HTMLElement).closest(".call-extras, .call-more")) setMoreOpen(false);
        }}
        className="call-overlay inset-0 top-0 left-0 right-0 flex h-[var(--vvh,100dvh)] max-h-none w-full max-w-none translate-x-0 translate-y-0 flex-col gap-3 rounded-none bg-background p-3 pt-[max(0.75rem,var(--safe-area-top))] pb-[max(0.75rem,var(--safe-area-bottom))] ring-0 sm:left-0 sm:right-0 sm:w-full sm:max-h-none sm:max-w-none sm:translate-x-0 sm:p-4"
      >
        <div className="call-heading flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
          <button type="button" className="call-minimise" aria-label={texts.collapse} title={texts.collapse}
            onClick={() => actions.setView("panel")}>
            <Minimize2 aria-hidden="true" className="size-5" />
            <span>{texts.collapse}</span>
          </button>
          <DialogTitle className="call-title min-w-0 truncate pr-0 text-base font-semibold sm:pr-0">
            {otherPartyLabel(call, screen.meId)}
          </DialogTitle>
          {snapshot.e2eeActive ? (
            <span className="call-encryption inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2 py-0.5 text-xs font-medium text-emerald-700 dark:text-emerald-300">
              <Lock aria-hidden="true" className="size-3" />
              {texts.e2ee_active}
            </span>
          ) : null}
          {isRecordingUploading ? (
            <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/15 px-2 py-0.5 text-xs font-medium text-amber-700 dark:text-amber-300">
              <LoaderCircle aria-hidden="true" className="size-3 animate-spin motion-reduce:animate-none" />
              {texts.recording_uploading}
            </span>
          ) : isRecordingActive ? (
            <span className="inline-flex items-center gap-1.5 rounded-full bg-destructive/15 px-2.5 py-0.5 text-xs font-semibold text-destructive">
              <Circle aria-hidden="true" className="size-2 fill-current animate-pulse motion-reduce:animate-none" />
              {texts.recording_active}
              {recordingRequestedBy !== screen.meId ? (
                <button
                  type="button"
                  onClick={() => void actions.respondRecordingConsent("declined")}
                  className="ml-1 underline hover:no-underline"
                >
                  {texts.recording_withdraw_consent}
                </button>
              ) : null}
            </span>
          ) : isRecordingWaiting ? (
            <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/15 px-2 py-0.5 text-xs font-medium text-amber-700 dark:text-amber-300">
              {texts.recording_waiting_consent}
            </span>
          ) : null}
          {snapshot.phase === "reconnecting" ? (
            <span className="flex items-center gap-1 text-sm text-muted-foreground">
              <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin motion-reduce:animate-none" />
              {texts.reconnecting}
            </span>
          ) : ringingOut ? (
            <span className="text-sm text-muted-foreground">{texts.calling}</span>
          ) : (
            <span className="call-duration font-mono text-sm tabular-nums text-muted-foreground">
              {formatCallDuration(snapshot.connectedAt, now)}
            </span>
          )}
          {snapshot.sharing ? <span className="text-sm text-muted-foreground">{texts.sharing}</span> : null}
        </div>

        {needsMyRecordingConsent ? (
          <div
            role="alertdialog"
            aria-label={texts.recording_consent_title}
            className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3.5 py-2.5 text-sm"
          >
            <div className="min-w-0 space-y-0.5">
              <p className="font-semibold text-foreground">{texts.recording_consent_title}</p>
              <p className="text-xs text-muted-foreground">{texts.recording_consent_body}</p>
            </div>
            <div className="flex shrink-0 items-center gap-2">
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => void actions.respondRecordingConsent("declined")}
              >
                {texts.recording_consent_decline}
              </Button>
              <Button
                type="button"
                size="sm"
                onClick={() => void actions.respondRecordingConsent("granted")}
              >
                {texts.recording_consent_allow}
              </Button>
            </div>
          </div>
        ) : null}

        {absent.length > 0 ? (
          <ul className="call-absent flex min-w-0 flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground">
            {absent.map((person) => (
              <li key={person.userId} className="flex min-w-0 items-center gap-2">
                <span className="min-w-0 truncate">
                  {`${person.name} · ${
                    person.state === "left" ? texts.participant_left
                    : person.state === "busy" ? texts.busy
                    : person.state === "declined"
                      ? texts.participant_declined
                      : stillRinging(call, person.invitedAt, now)
                        ? texts.calling
                        : texts.participant_no_answer
                  }`}
                </span>
                {staffTexts && canRingAgain(snapshot, screen.meId, screen.isStaff, person, now) ? (
                  <Button
                    type="button"
                    variant="link"
                    size="sm"
                    className="h-auto shrink-0 p-0"
                    disabled={ringing.has(person.userId)}
                    onClick={() => void ringAgain(person.userId)}
                  >
                    {staffTexts.ring_again}
                  </Button>
                ) : null}
              </li>
            ))}
          </ul>
        ) : null}

        <div className="call-stage flex min-h-0 flex-1 flex-col gap-2 lg:flex-row"
          data-panel={chatOpen || (staffTexts && screen.notesOpen) ? "open" : undefined}>
          {share ? (
            <SharedScreenLayout key={call.id + share.key} screen={screen} share={share} />
          ) : (
            <div className={cn("grid call-tiles min-h-0 min-w-0 flex-1 auto-rows-fr gap-2 overflow-y-auto", columns)}
              data-count={snapshot.tiles.length}
              data-pair={snapshot.tiles.length === 2 && snapshot.tiles.some((tile) => tile.isLocal) ? "true" : undefined}>
              {snapshot.tiles.map((tile) => (
                <CallTileView key={tile.key} tile={tile} screen={screen} />
              ))}
            </div>
          )}
          {chatOpen && screen.meId ? (
            <ConferenceChat id={call.id} myId={screen.meId} lang={screen.lang} drafts={drafts}
              onClose={() => setChatId(null)} inCall />
          ) : staffTexts && screen.notesOpen ? (
            <VideoCallNotesColumn texts={texts} staffTexts={staffTexts} onOpenRecord={() => actions.setView("panel")} />
          ) : null}
        </div>

        <div className="call-dock">
        {devicesOpen ? (
          <div className="call-devices grid items-start gap-3 rounded-lg border border-border bg-card p-3 sm:grid-cols-3">
            <button type="button" className="call-device-close" aria-label={texts.devices} onClick={() => setDevicesOpen(false)}>
              <X aria-hidden="true" className="size-5" />
            </button>
            <DeviceSelect
              label={texts.camera}
              devices={snapshot.devices.cameras}
              inUse={snapshot.devicesInUse?.camera}
              onChange={(id) => void actions.switchDevice("camera", id)}
            />
            <DeviceSelect
              label={texts.mic}
              devices={snapshot.devices.microphones}
              inUse={snapshot.devicesInUse?.microphone}
              onChange={(id) => void actions.switchDevice("microphone", id)}
            />
            <CallNoiseSelect texts={texts} />
          </div>
        ) : null}

        <div className="call-actions flex flex-wrap items-stretch justify-center gap-2">
          <ControlButton
            active={snapshot.micOn}
            label={snapshot.micOn ? texts.mic : texts.mic_off}
            icon={snapshot.micOn ? <Mic aria-hidden="true" /> : <MicOff aria-hidden="true" />}
            onClick={() => void actions.toggleMic()}
          />
          <ControlButton
            active={snapshot.camOn}
            label={snapshot.camOn ? texts.camera : texts.camera_off}
            icon={snapshot.camOn ? <Video aria-hidden="true" /> : <VideoOff aria-hidden="true" />}
            onClick={() => void actions.toggleCam()}
          />
          {chatAvailable && screen.meId ? (
            <ControlButton
              className="call-work call-chat"
              active={chatOpen}
              label={conferenceTexts(screen.lang).label}
              icon={(
                <span className="relative">
                  <MessageSquare aria-hidden="true" className="size-4" />
                  {!chatOpen && open && <ConferenceUnread key={call.id} id={call.id} />}
                </span>
              )}
              variant={chatOpen ? "default" : "secondary"}
              onClick={() => setChatId(chatOpen ? null : call.id)}
            />
          ) : null}
          {snapshot.audioBlocked ? (
            <ControlButton
              className="call-enable-audio"
              label={texts.enable_audio}
              icon={<Volume2 aria-hidden="true" />}
              variant="secondary"
              onClick={() => void actions.enableAudio()}
            />
          ) : null}
          <button type="button" className="call-more" aria-expanded={moreOpen} aria-label={texts.more_actions}
            title={texts.more_actions} onClick={() => { setDevicesOpen(false); setMoreOpen(!moreOpen); }}>
            {moreOpen ? <X aria-hidden="true" /> : <Ellipsis aria-hidden="true" />}
          </button>
          <div className="call-extras" role="group" aria-label={texts.more_actions} data-open={moreOpen} onClick={(event) => {
            if ((event.target as HTMLElement).closest("button")) setMoreOpen(false);
          }}>
            {snapshot.canShareScreen ? (
              <ControlButton
                className={snapshot.sharing ? "call-active" : undefined}
                label={snapshot.sharing ? texts.stop_sharing : texts.screen}
                icon={snapshot.sharing ? <MonitorOff aria-hidden="true" /> : <MonitorUp aria-hidden="true" />}
                onClick={() => void actions.toggleScreenShare()}
              />
            ) : null}
            <ControlButton
              className={devicesOpen ? "call-active" : undefined}
              label={texts.devices}
              icon={devicesOpen ? <X aria-hidden="true" /> : <Settings2 aria-hidden="true" />}
              onClick={toggleDevices}
            />
            {mayAdd && staffTexts ? (
              <ControlButton
                className="call-work call-add"
                label={staffTexts.add_participant}
                icon={<UserPlus aria-hidden="true" />}
                variant="default"
                onClick={() => setAddOpen(true)}
              />
            ) : null}
            {staffTexts ? (
              <ControlButton
                className="call-work call-notes"
                active={!chatOpen && screen.notesOpen}
                label={staffTexts.notes}
                icon={<NotebookPen aria-hidden="true" />}
                variant={!chatOpen && screen.notesOpen ? "default" : "secondary"}
                onClick={() => {
                  setChatId(null);
                  if (!chatOpen || !screen.notesOpen) screen.toggleNotes();
                }}
              />
            ) : null}
            {canToggleRecording ? (
              isRecordingActive || isRecordingWaiting ? (
                <ControlButton
                  className="call-work call-danger"
                  label={texts.stop_recording}
                  icon={<Square aria-hidden="true" className="fill-current" />}
                  variant="destructive"
                  onClick={() => void actions.stopRecording()}
                />
              ) : (
                <ControlButton
                  className="call-work"
                  label={texts.record}
                  icon={<Circle aria-hidden="true" className="fill-destructive text-destructive" />}
                  onClick={() => void actions.requestRecording()}
                />
              )
            ) : null}
            {call.can_end ? (
              <ControlButton
                className="call-end call-danger"
                label={texts.end_for_all}
                icon={<PhoneOff aria-hidden="true" />}
                variant="destructive"
                onClick={() => setEndingId(call.id)}
              />
            ) : null}
          </div>
          <ControlButton
            className="call-leave"
            label={texts.leave}
            icon={<PhoneOff aria-hidden="true" />}
            variant="outline"
            onClick={() => void actions.leave()}
          />
          {chatAvailable || staffTexts ? <span aria-hidden="true" className="call-divider" /> : null}
          <span aria-hidden="true" className="call-divider call-divider-end" />
        </div>
        </div>

        {staffTexts && call.can_end && (
          <DirtyDismissConfirmDialog open={endingId === call.id} destructive
            title={texts.end_for_all} message={staffTexts.confirm_end} cancelLabel={staffTexts.cancel}
            confirmLabel={texts.end_for_all} onCancel={() => setEndingId(null)}
            onConfirm={() => {
              setEndingId(null);
              if (actions.getSnapshot().call?.id === call.id) {
                void actions.endForAll().catch(() => toast.error(staffTexts.end_failed));
              }
            }} />
        )}
        {staffTexts && addOpen && mayAdd ? (
          <Suspense fallback={null}>
            <VideoCallAddParticipant
              open
              onClose={() => setAddOpen(false)}
              call={call}
              actions={actions}
              texts={texts}
              staffTexts={staffTexts}
              lang={screen.lang === "ru" ? "ru" : "de"}
            />
          </Suspense>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

/** The share gets the main area. Keep the presenter's camera within one tap. */
function SharedScreenLayout({ screen, share }: { screen: CallScreen; share: CallTile }) {
  const [selection, setSelection] = useState({ key: share.key, solo: false });
  const tiles = screen.snapshot.tiles;
  const main = tiles.find((tile) => tile.key === selection.key) ?? share;
  const solo = selection.solo && selection.key === main.key;
  const rank = (tile: CallTile) => tile === share ? 0 : tile.userId === share.userId ? 1 : 2;
  const others = tiles.filter((tile) => tile !== main).sort((a, b) => rank(a) - rank(b));

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-2 md:flex-row" data-testid="video-call-presentation">
      <CallTileView
        tile={main}
        screen={screen}
        mode={solo ? "solo" : "main"}
        onSelect={others.length ? () => setSelection({ key: main.key, solo: !solo }) : undefined}
      />
      {others.length > 0 && (
        <div className={cn(
          "min-h-0 shrink-0 gap-2 overflow-auto overscroll-contain",
          solo ? "hidden" : "flex h-[clamp(4.5rem,22%,9rem)] md:h-auto md:w-[clamp(10rem,23%,21rem)] md:flex-col",
        )}>
          {others.map((tile) => (
            <CallTileView
              key={tile.key}
              tile={tile}
              screen={screen}
              mode="thumbnail"
              onSelect={() => setSelection({ key: tile.key, solo: false })}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function CallTileView({ tile, screen, mode, onSelect }: {
  tile: CallTile;
  screen: CallScreen;
  mode?: "main" | "thumbnail" | "solo";
  onSelect?: () => void;
}) {
  const { texts, snapshot } = screen;
  const person = participantOf(snapshot.call, tile.userId);
  const role = tile.isLocal ? "" : participantRoleLabel(person ?? { role: tile.role, is_staff: false }, screen);
  const camera = tile.kind === "camera";
  const large = mode === "main" || mode === "solo";
  const label = [mode === "solo" ? texts.show_tiles : texts.focus_tile, tile.isLocal ? texts.you : tile.name,
    camera ? texts.camera : texts.screen].join(" · ");
  return (
    <figure
      data-tile-mode={mode}
      data-tile-kind={tile.kind}
      data-local={tile.isLocal ? "true" : undefined}
      data-speaking={camera && tile.micOn && snapshot.speakingIds?.includes(tile.userId) ? "true" : undefined}
      className={cn(
        "relative m-0 overflow-hidden rounded-lg border border-border bg-muted",
        large ? "min-h-0 min-w-0 flex-1 bg-black" : mode === "thumbnail"
          ? "aspect-video h-full shrink-0 md:h-auto md:w-full"
          : "min-h-[8rem]",
      )}
    >
      <TrackView
        trackKey={tile.key}
        bindKey={`${tile.key}:${snapshot.connectedAt ?? 0}`}
        showVideo={!camera || tile.camOn}
        name={tile.name}
        attach={screen.attach}
        mirrored={tile.isLocal && camera}
        fit={camera && !large ? "cover" : "contain"}
        className="absolute inset-0"
      />
      {onSelect && (
        <button
          type="button"
          aria-label={label}
          title={label}
          onClick={onSelect}
          className={cn(
            "group absolute inset-0 z-10 rounded-lg focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-primary",
            mode === "solo" ? "cursor-zoom-out" : "cursor-zoom-in",
          )}
        >
          <span className="absolute right-2 top-2 rounded-md bg-black/65 p-1.5 text-white group-hover:bg-black/90">
            {mode === "solo"
              ? <Minimize2 className="size-4" aria-hidden="true" />
              : <Maximize2 className="size-4" aria-hidden="true" />}
          </span>
        </button>
      )}
      <figcaption className={cn(
        "pointer-events-none absolute bottom-0 left-0 flex max-w-full items-center gap-x-2 gap-y-1 px-2.5 py-1.5 text-[12px] text-white",
        mode ? "rounded-tr-md bg-black/65" : "right-0 flex-wrap bg-gradient-to-t from-black/60 to-transparent pt-4",
      )}>
        <span className="truncate font-medium">{tile.isLocal ? texts.you : tile.name}</span>
        {role && mode !== "thumbnail" ? <span className="call-role opacity-80">{role}</span> : null}
        {!camera ? <span className="opacity-80">{texts.screen}</span> : null}
        {camera && !tile.micOn ? (
          <span className="call-status inline-flex items-center gap-1 rounded bg-black/40 px-1.5 py-0.5">
            <MicOff aria-hidden="true" className="size-3" />
            {texts.mic_off}
          </span>
        ) : null}
        {camera && !tile.camOn ? (
          <span className="call-status inline-flex items-center gap-1 rounded bg-black/40 px-1.5 py-0.5">
            <VideoOff aria-hidden="true" className="size-3" />
            {texts.camera_off}
          </span>
        ) : null}
      </figcaption>
    </figure>
  );
}

/** Shows the device really in use: a refused switch leaves it where it was. */
function DeviceSelect({
  label,
  devices,
  inUse,
  onChange,
}: {
  label: string;
  devices: { id: string; label: string }[];
  inUse: string | undefined;
  onChange: (id: string) => void;
}) {
  const options = devices.map((device, index) => ({ value: device.id, label: device.label || `${label} ${index + 1}` }));
  const current = inUse || options[0]?.value || "";
  return (
    <div className="grid gap-1.5">
      <span className="text-[13px] font-medium text-foreground">{label}</span>
      <SelectField
        aria-label={label}
        value={current}
        options={options.length > 0 ? options : [{ value: "", label, disabled: true }]}
        disabled={options.length === 0}
        onValueChange={onChange}
      />
    </div>
  );
}

function ControlButton({
  className,
  active,
  label,
  icon,
  onClick,
  variant = "secondary",
}: {
  className?: string;
  active?: boolean;
  label: string;
  icon: ReactNode;
  onClick: () => void;
  variant?: "default" | "secondary" | "outline" | "destructive";
}) {
  return (
    <Button
      type="button"
      variant={variant}
      title={label}
      aria-label={label}
      onClick={onClick}
      aria-pressed={active}
      className={cn("h-auto min-h-11 min-w-[5.5rem] flex-col gap-1 px-3 py-2 text-[12px] whitespace-normal", className)}
    >
      {icon}
      <span>{label}</span>
    </Button>
  );
}

export function VideoCallOverlay() {
  const screen = useCallScreen();
  const now = useCallClock(screen?.snapshot.phase === "connected" && screen.snapshot.view === "expanded");
  if (!screen) return null;
  return <VideoCallOverlayView screen={screen} now={now} />;
}
