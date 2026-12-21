import { Video } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { SelectField, type SelectFieldOption } from "@/components/ui/select-field";
import { Banner } from "@/components/ui-shell";
import type { EnterChoice } from "@/lib/video-call/call-store";
import { openCameraPreview } from "@/lib/video-call/livekit-room";
import { initialsOf, otherPartyLabel, type CallScreen } from "@/lib/video-call/view-model";

import { useCallScreen } from "./use-call-screen";

/** `""` = the browser's default device, `"off"` = enter without it. */
export interface PrejoinChoice {
  camera: string;
  microphone: string;
}

const OFF = "off";

function deviceOptions(
  devices: { id: string; label: string }[],
  word: string,
  offWord: string,
): SelectFieldOption[] {
  const listed = devices.map((device, index) => ({ value: device.id, label: device.label || `${word} ${index + 1}` }));
  return [...(listed.length > 0 ? listed : [{ value: "", label: word }]), { value: OFF, label: offWord }];
}

/** The device shown as chosen: for the default the one the preview got, else the first listed. */
function shownDevice(choice: string, devices: { id: string }[], inUse?: string): string {
  if (choice !== "") return choice;
  return devices.find((device) => device.id === inUse)?.id ?? devices[0]?.id ?? "";
}

/** A chosen device that was unplugged meanwhile: back to the default. */
function stillThere(choice: string, devices: { id: string }[]): string {
  if (choice === "" || choice === OFF || devices.length === 0) return choice;
  return devices.some((device) => device.id === choice) ? choice : "";
}

export function enterChoiceOf(choice: PrejoinChoice): EnterChoice {
  const id = (value: string) => (value === "" || value === OFF ? undefined : value);
  return {
    mic: choice.microphone !== OFF,
    cam: choice.camera !== OFF,
    micDeviceId: id(choice.microphone),
    camDeviceId: id(choice.camera),
  };
}

/**
 * Before entering: the own picture, camera and microphone, «Войти в звонок».
 * A patient waits here until a GMED staff member is in. Closing the dialog
 * before entering cancels the pre-join; while connecting it cannot be closed.
 */
export function VideoCallPrejoinView({
  screen,
  choice,
  previewDenied,
  previewMissing = false,
  previewDeviceId,
  entering = false,
  previewRef,
  onChoiceChange,
  onEnter,
  onRetry,
  onCancel,
  onLeave,
}: {
  screen: CallScreen;
  choice: PrejoinChoice;
  previewDenied: boolean;
  /** No camera on this device: not a refusal, the call goes on with the microphone. */
  previewMissing?: boolean;
  /** The camera the preview shows. */
  previewDeviceId?: string;
  /** The enter request is out (before the store says «connecting»): devices are fixed. */
  entering?: boolean;
  previewRef: (element: HTMLVideoElement | null) => void;
  onChoiceChange: (choice: PrejoinChoice) => void;
  onEnter: () => void;
  onRetry: () => void;
  onCancel: () => void;
  onLeave: () => void;
}) {
  const { snapshot, texts } = screen;
  const call = snapshot.call;
  const connecting = snapshot.phase === "connecting";
  const busy = connecting || entering;
  const open = Boolean(call) && (snapshot.phase === "prejoin" || connecting);
  if (!call) return null;

  const waiting = snapshot.waitingForStaff && !screen.isStaff;
  const cameraOff = choice.camera === OFF;
  const showPreview = snapshot.phase === "prejoin" && !entering && !waiting && !cameraOff && !previewDenied && !previewMissing;
  const name = otherPartyLabel(call, screen.meId);
  const denied = snapshot.error === "device_denied" || previewDenied;
  const errorText =
    snapshot.error === "call_full"
      ? texts.call_full
      : snapshot.error === "e2ee_unsupported"
        ? texts.e2ee_unsupported
        : snapshot.error === "appointment_outside_window"
          ? texts.appointment_outside_window
          : snapshot.error === "appointment_not_online"
            ? texts.appointment_not_online
            : snapshot.error === "lead_no_portal_access"
              ? texts.lead_no_portal_access
              : snapshot.error === "connect_failed"
                ? texts.connect_failed
                : denied
                  ? texts.device_denied
                  : previewMissing && !cameraOff
                    ? texts.camera_missing
                    : null;
  const { cameras, microphones } = snapshot.devices;

  return (
    <Dialog
      open={open}
      allowImplicitDismissal
      onOpenChange={(next, details) => {
        // The X and Escape cancel; a stray click beside the dialog does not
        // (an answered call would stop ringing here).
        if (next || connecting) return;
        if (details?.reason === "outside-press") {
          details.cancel();
          return;
        }
        onCancel();
      }}
    >
      <DialogContent
        data-testid="video-call-prejoin"
        showCloseButton={!connecting}
        closeLabel={texts.leave}
        className="sm:max-w-md"
      >
        <DialogHeader>
          <DialogTitle>
            <SectionHeading icon={Video}>{screen.isStaff ? texts.call : texts.call_with_gmed}</SectionHeading>
          </DialogTitle>
          {name ? <DialogDescription>{name}</DialogDescription> : null}
        </DialogHeader>

        <div className="relative flex aspect-video items-center justify-center overflow-hidden rounded-xl border border-border/70 bg-muted/40">
          {showPreview ? (
            <video ref={previewRef} autoPlay playsInline muted className="size-full -scale-x-100 object-cover" />
          ) : (
            <span aria-hidden="true" className="flex size-16 items-center justify-center rounded-full bg-primary/10 text-xl font-semibold text-primary">
              {initialsOf(name || texts.you)}
            </span>
          )}
        </div>

        <div className="grid gap-3 sm:grid-cols-2">
          <label className="grid gap-1.5">
            <span className="text-[13px] font-medium text-foreground">{texts.camera}</span>
            <SelectField
              aria-label={texts.camera}
              value={shownDevice(choice.camera, cameras, previewDeviceId)}
              options={deviceOptions(cameras, texts.camera, texts.camera_off)}
              disabled={busy}
              onValueChange={(camera) => onChoiceChange({ ...choice, camera })}
            />
          </label>
          <label className="grid gap-1.5">
            <span className="text-[13px] font-medium text-foreground">{texts.mic}</span>
            <SelectField
              aria-label={texts.mic}
              value={shownDevice(choice.microphone, microphones)}
              options={deviceOptions(microphones, texts.mic, texts.mic_off)}
              disabled={busy}
              onValueChange={(microphone) => onChoiceChange({ ...choice, microphone })}
            />
          </label>
        </div>

        {waiting ? (
          <p role="status" className="text-sm text-muted-foreground">
            {texts.waiting_staff}
          </p>
        ) : null}
        {errorText ? (
          <Banner tone="error" withIcon>
            {errorText}
          </Banner>
        ) : null}

        <DialogFooter>
          {connecting ? (
            // The join is under way: the call's own «Выйти» is the way out.
            <Button type="button" variant="outline" aria-label={texts.leave} onClick={onLeave}>
              {texts.leave}
            </Button>
          ) : null}
          {denied ? (
            <Button type="button" variant="outline" aria-label={texts.retry} onClick={onRetry} disabled={busy}>
              {texts.retry}
            </Button>
          ) : null}
          <Button
            type="button"
            aria-label={texts.enter}
            onClick={onEnter}
            disabled={waiting || busy}
          >
            {texts.enter}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** The own camera picture while the pre-join is open; released on every way out. */
function useCameraPreview(active: boolean, deviceId: string, attempt: number, onGranted: () => void) {
  const [denied, setDenied] = useState(false);
  const [missing, setMissing] = useState(false);
  const [usedId, setUsedId] = useState<string | undefined>(undefined);
  const [element, setElement] = useState<HTMLVideoElement | null>(null);
  const previewRef = useRef<{ stop(): void } | null>(null);
  const grantedRef = useRef(onGranted);
  useEffect(() => {
    grantedRef.current = onGranted;
  }, [onGranted]);

  const stop = useCallback(() => {
    previewRef.current?.stop();
    previewRef.current = null;
  }, []);

  useEffect(() => {
    if (!active || !element) return undefined;
    let cancelled = false;
    let detach: (() => void) | null = null;
    void openCameraPreview(deviceId || undefined).then(
      (preview) => {
        if (cancelled) {
          preview.stop();
          return;
        }
        previewRef.current = preview;
        detach = preview.attach(element);
        setUsedId(preview.deviceId);
        setDenied(false);
        setMissing(false);
        grantedRef.current();
      },
      (error: unknown) => {
        if (cancelled) return;
        // A device without a camera is not a refusal.
        const name = error instanceof Error ? error.name : "";
        const noCamera = name === "NotFoundError" || name === "OverconstrainedError";
        setMissing(noCamera);
        setDenied(!noCamera);
      },
    );
    return () => {
      cancelled = true;
      detach?.();
      stop();
    };
  }, [active, attempt, deviceId, element, stop]);

  return { denied, missing, usedId, setElement, stop, setDenied };
}

export function VideoCallPrejoin() {
  const screen = useCallScreen();
  const [picked, setChoice] = useState<PrejoinChoice>({ camera: "", microphone: "" });
  const [attempt, setAttempt] = useState(0);
  const [entering, setEntering] = useState(false);
  const snapshot = screen?.snapshot;
  const actions = screen?.actions;
  const choice: PrejoinChoice = {
    camera: stillThere(picked.camera, snapshot?.devices.cameras ?? []),
    microphone: stillThere(picked.microphone, snapshot?.devices.microphones ?? []),
  };
  const prejoinOpen = snapshot?.phase === "prejoin";
  const waiting = Boolean(snapshot?.waitingForStaff) && !screen?.isStaff;
  const loadDevices = useCallback(() => void actions?.loadDevices(), [actions]);

  const preview = useCameraPreview(
    // Never while entering: the room asks for the camera then, once.
    Boolean(prejoinOpen && !waiting && !entering && choice.camera !== OFF),
    choice.camera,
    attempt,
    loadDevices,
  );

  const callId = snapshot?.call?.id ?? null;
  useEffect(() => {
    if (prejoinOpen && callId) loadDevices();
  }, [callId, loadDevices, prejoinOpen]);

  if (!screen || !snapshot || !actions) return null;

  const enter = () => {
    // The preview holds the camera; the room takes it anew.
    preview.stop();
    setEntering(true);
    void actions.enter(enterChoiceOf(choice)).finally(() => setEntering(false));
  };

  return (
    <VideoCallPrejoinView
      screen={screen}
      choice={choice}
      previewDenied={preview.denied}
      previewMissing={preview.missing}
      previewDeviceId={preview.usedId}
      entering={entering}
      previewRef={preview.setElement}
      onChoiceChange={setChoice}
      onEnter={enter}
      onRetry={() => {
        preview.setDenied(false);
        // The room was refused the devices: enter again, without re-opening
        // the preview in the same click (the camera is asked for once).
        if (snapshot.error === "device_denied") enter();
        else setAttempt((value) => value + 1);
      }}
      onLeave={() => void actions.leave()}
      onCancel={() => {
        // Before entering, «leave» drops the pre-join: for a call I was rung
        // for and never entered, cancelling (X or Escape) declines it on the
        // server; for my own never-rung call it sends a leave so the server
        // closes it at once.
        if (snapshot.phase === "prejoin") void actions.leave();
      }}
    />
  );
}
