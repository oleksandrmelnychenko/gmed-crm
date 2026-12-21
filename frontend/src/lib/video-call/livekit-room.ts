import type {
  ExternalE2EEKeyProvider,
  LocalAudioTrack,
  LocalTrack,
  LocalVideoTrack,
  Participant,
  RemoteTrack,
  RemoteVideoTrack,
  Room,
  Track,
  TrackPublishOptions,
} from "livekit-client";

import { createMicNoise } from "./noise/mic-noise";

/**
 * The only place that touches LiveKit objects and the browser's media APIs.
 * The call store sees a `CallRoom` and plain events, never a LiveKit type;
 * `livekit-client` is loaded with a dynamic `import()` so it stays out of the
 * main bundle.
 */

/** A picture tile as the room knows it; the store adds name and role from the call. */
export interface RoomTile {
  /** `<user id>:camera` or `<user id>:screen`; what `attach` takes. */
  key: string;
  userId: string;
  isLocal: boolean;
  kind: "camera" | "screen";
  micOn: boolean;
  camOn: boolean;
}

export interface RoomMediaStreams {
  audioTracks: MediaStreamTrack[];
  videoTracks: { key: string; userId: string; track: MediaStreamTrack; isScreen: boolean }[];
}

export type CallRoomEvent =
  | { type: "tracks"; tiles: RoomTile[] }
  | {
      type: "connection";
      state: "connected" | "reconnecting" | "disconnected";
      /** For `disconnected`: `taken_over`, `removed`, or another LiveKit `DisconnectReason` name. */
      reason?: string;
    }
  | {
      type: "local";
      micOn: boolean;
      camOn: boolean;
      sharing: boolean;
      /** The devices really in use; absent while that device is not taken. */
      cameraId?: string;
      microphoneId?: string;
    }
  /** Who is speaking now, the loudest first. */
  | { type: "speakers"; userIds: string[] }
  /** The browser blocks sound until the person interacts (`startAudio`). */
  | { type: "audio"; blocked: boolean }
  /** Browser-to-browser E2EE media encryption state. */
  | { type: "e2ee"; active: boolean };

export interface CallRoom {
  connect(url: string, token: string, e2eeKey?: string): Promise<void>;
  /** Stops every local track, also one taken before `connect`. */
  disconnect(): Promise<void>;
  /** Before `connect`: takes (or drops) the device, rejecting when it is refused. */
  setMicrophone(on: boolean, deviceId?: string): Promise<void>;
  /** Off unpublishes and stops the camera track, so the device light goes out. */
  setCamera(on: boolean, deviceId?: string): Promise<void>;
  setScreenShare(on: boolean): Promise<void>;
  switchDevice(kind: "camera" | "microphone", deviceId: string): Promise<void>;
  startAudio(): Promise<void>;
  onEvent(listener: (event: CallRoomEvent) => void): () => void;
  /** Shows the tile's track in `element` (re-bound when the track changes); returns the detach. */
  attach(trackKey: string, element: HTMLMediaElement): () => void;
  /** Live decrypted local + remote media tracks for consented client-side recording. */
  getMediaStreams?(allowed: (userId: string) => boolean): RoomMediaStreams;
  /**
   * While recording: the pictures of these people keep coming although their
   * tiles are hidden, collapsed or in a background tab. Called again whenever
   * tracks may have changed; `() => false` gives everything back.
   */
  keepVideoFlowing?(wanted: (userId: string) => boolean): void;
}

export type CallDevice = { id: string; label: string };

/**
 * No public STUN/TURN server may ever be contacted: an empty (but present)
 * list also keeps LiveKit from using ICE servers the media server sends.
 */
export function connectOptions(): { rtcConfig: { iceServers: [] } } {
  return { rtcConfig: { iceServers: [] } };
}

type LivekitModule = typeof import("livekit-client");

/**
 * The stable reasons the store acts on: `taken_over` (the same person joined
 * from another device or tab) and `removed` (the server removed the
 * participant, e.g. access revoked). Other reasons pass through as LiveKit names.
 */
export const DISCONNECT_TAKEN_OVER = "taken_over";
export const DISCONNECT_REMOVED = "removed";

function disconnectReason(lk: LivekitModule, reason: number | undefined): string | undefined {
  if (reason === undefined) return undefined;
  if (reason === lk.DisconnectReason.DUPLICATE_IDENTITY) return DISCONNECT_TAKEN_OVER;
  if (reason === lk.DisconnectReason.PARTICIPANT_REMOVED) return DISCONNECT_REMOVED;
  return lk.DisconnectReason[reason] ?? String(reason);
}

export const E2EE_UNSUPPORTED_ERROR = "e2ee_unsupported";

function decodeBase64ToArrayBuffer(encoded: string): ArrayBuffer {
  const binary = atob(encoded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes.buffer;
}

interface E2eeContext {
  keyProvider: ExternalE2EEKeyProvider;
  worker: Worker;
}

export async function createLivekitRoom(): Promise<CallRoom> {
  const lk = await import("livekit-client");
  let e2ee: E2eeContext | null = null;
  const canTryE2ee =
    typeof Worker === "function" &&
    typeof lk.ExternalE2EEKeyProvider === "function" &&
    (typeof lk.isE2EESupported !== "function" || lk.isE2EESupported());

  if (canTryE2ee) {
    try {
      const workerModule = await import("livekit-client/e2ee-worker?url");
      const worker = new Worker(workerModule.default, { type: "module" });
      const keyProvider = new lk.ExternalE2EEKeyProvider({ keySize: 256 });
      e2ee = { keyProvider, worker };
    } catch {
      e2ee = null;
    }
  }

  const roomOptions: ConstructorParameters<typeof lk.Room>[0] = {
    adaptiveStream: true,
    dynacast: true,
    stopLocalTrackOnUnpublish: true,
    // LiveKit would hang up on `beforeunload` already, also when the person
    // then chooses to stay; the provider leaves on `pagehide` instead.
    disconnectOnPageLeave: false,
    ...(e2ee ? { e2ee } : {}),
  };
  const room = new lk.Room(roomOptions);
  return wrapRoom(lk, room, e2ee);
}

function wrapRoom(lk: LivekitModule, room: Room, e2ee: E2eeContext | null): CallRoom {
  const Source = lk.Track.Source;
  const listeners = new Set<(event: CallRoomEvent) => void>();
  const attached = new Map<string, Set<HTMLMediaElement>>();
  const bound = new Map<HTMLMediaElement, Track>();
  const audioElements = new Map<RemoteTrack, HTMLMediaElement[]>();
  /** The viewers `keepVideoFlowing` added to remote pictures. */
  const heldVideo = new Map<RemoteVideoTrack, Parameters<RemoteVideoTrack["observeElementInfo"]>[0]>();
  let audioBox: HTMLDivElement | null = null;
  let connected = false;
  let closed = false;
  // Devices taken before `connect`; published once the room is connected.
  let heldMic: LocalAudioTrack | null = null;
  let heldCam: LocalVideoTrack | null = null;
  /** Own tracks being published: LiveKit does not stop these on a disconnect. */
  const publishing = new Set<LocalTrack>();
  /** Ends the wait for a publication when the room goes away meanwhile. */
  let roomGone: () => void = () => undefined;
  /** The device chosen in this call, for a muted microphone that has not moved to it yet. */
  let wantedMic: string | undefined;

  const micNoise = createMicNoise(() => {
    if (closed) return undefined;
    const track = room.localParticipant.getTrackPublication(Source.Microphone)?.track;
    return track as LocalAudioTrack | undefined;
  });

  const emit = (event: CallRoomEvent) => {
    for (const listener of listeners) listener(event);
  };

  const trackFor = (key: string): Track | undefined => {
    const split = key.lastIndexOf(":");
    const identity = key.slice(0, split);
    const kind = key.slice(split + 1);
    const participant: Participant | undefined =
      room.localParticipant.identity === identity
        ? room.localParticipant
        : room.remoteParticipants.get(identity);
    const publication = participant?.getTrackPublication(kind === "screen" ? Source.ScreenShare : Source.Camera);
    return publication?.track ?? undefined;
  };

  const rebind = () => {
    for (const [key, elements] of attached) {
      const track = trackFor(key);
      for (const element of elements) {
        const current = bound.get(element);
        if (current === track) continue;
        current?.detach(element);
        if (track) {
          track.attach(element);
          bound.set(element, track);
        } else {
          bound.delete(element);
        }
      }
    }
  };

  const tiles = (): RoomTile[] => {
    const list: RoomTile[] = [];
    const add = (participant: Participant, isLocal: boolean) => {
      const camera = participant.getTrackPublication(Source.Camera);
      const microphone = participant.getTrackPublication(Source.Microphone);
      const screen = participant.getTrackPublication(Source.ScreenShare);
      const micOn = Boolean(microphone && !microphone.isMuted);
      list.push({
        key: `${participant.identity}:camera`,
        userId: participant.identity,
        isLocal,
        kind: "camera",
        micOn,
        camOn: Boolean(camera?.track && !camera.isMuted),
      });
      if (screen?.track) {
        list.push({
          key: `${participant.identity}:screen`,
          userId: participant.identity,
          isLocal,
          kind: "screen",
          micOn,
          camOn: true,
        });
      }
    };
    add(room.localParticipant, true);
    for (const participant of room.remoteParticipants.values()) add(participant, false);
    return list;
  };

  /** The device behind the own track (the track itself may be the noise filter's output). */
  const deviceOf = (source: Track.Source): string | undefined => {
    const track = room.localParticipant.getTrackPublication(source)?.track as LocalTrack | undefined;
    return track?.getSourceTrackSettings?.().deviceId || undefined;
  };

  const localState = () => {
    const local = room.localParticipant;
    const micOn = local.isMicrophoneEnabled;
    const cameraId = deviceOf(Source.Camera);
    const microphoneId = micOn ? deviceOf(Source.Microphone) : (wantedMic ?? deviceOf(Source.Microphone));
    return {
      micOn,
      camOn: Boolean(local.getTrackPublication(Source.Camera)?.track) && local.isCameraEnabled,
      sharing: local.isScreenShareEnabled,
      ...(cameraId ? { cameraId } : {}),
      ...(microphoneId ? { microphoneId } : {}),
    };
  };

  const sync = () => {
    if (closed || !connected) return;
    rebind();
    emit({ type: "tracks", tiles: tiles() });
    emit({ type: "local", ...localState() });
  };

  const emitAudio = () => emit({ type: "audio", blocked: !room.canPlaybackAudio });

  // Remote sound plays from hidden elements owned here, so it goes on while
  // no view of the call is mounted (an error boundary, `/legal`).
  const playAudio = (track: RemoteTrack) => {
    if (track.kind !== "audio" || audioElements.has(track) || typeof document === "undefined") return;
    if (!audioBox) {
      audioBox = document.createElement("div");
      audioBox.hidden = true;
      document.body.appendChild(audioBox);
    }
    const element = track.attach();
    audioBox.appendChild(element);
    audioElements.set(track, [element]);
  };
  const stopAudio = (track: RemoteTrack) => {
    const elements = audioElements.get(track);
    if (!elements) return;
    audioElements.delete(track);
    for (const element of elements) {
      track.detach(element);
      element.remove();
    }
  };

  room
    .on("participantConnected", sync)
    .on("participantDisconnected", sync)
    .on("trackPublished", sync)
    .on("trackUnpublished", sync)
    .on("trackSubscribed", (track) => {
      playAudio(track);
      sync();
    })
    .on("trackUnsubscribed", (track) => {
      stopAudio(track);
      sync();
    })
    .on("trackMuted", sync)
    .on("trackUnmuted", sync)
    .on("localTrackPublished", () => {
      micNoise.refresh();
      sync();
    })
    .on("localTrackUnpublished", sync)
    // Also when LiveKit falls back to another device (the chosen one was unplugged).
    .on("activeDeviceChanged", (kind, deviceId) => {
      if (kind === "audioinput") wantedMic = deviceId;
      sync();
    })
    .on("activeSpeakersChanged", (speakers) => {
      if (!closed) emit({ type: "speakers", userIds: speakers.map((speaker) => speaker.identity) });
    })
    .on("audioPlaybackChanged", emitAudio)
    .on("reconnecting", () => emit({ type: "connection", state: "reconnecting" }))
    .on("signalReconnecting", () => emit({ type: "connection", state: "reconnecting" }))
    .on("reconnected", () => {
      emit({ type: "connection", state: "connected" });
      micNoise.refresh();
      sync();
    })
    .on("disconnected", (reason) => {
      if (closed) return;
      connected = false;
      roomGone();
      emit({ type: "connection", state: "disconnected", reason: disconnectReason(lk, reason) });
    });

  const stopHeld = () => {
    heldMic?.stop();
    heldCam?.stop();
    heldMic = null;
    heldCam = null;
  };

  /** Publishes an own track; one that is not wanted any more releases its device at once. */
  const publishOwn = async (track: LocalTrack, options?: TrackPublishOptions) => {
    if (closed) {
      track.stop();
      return;
    }
    publishing.add(track);
    try {
      await room.localParticipant.publishTrack(track, options);
      if (closed) track.stop();
    } catch (error) {
      track.stop();
      throw error;
    } finally {
      publishing.delete(track);
    }
  };

  const isConnected = () => connected;

  /** After a refused switch: the device used before, or shown as off when it is gone too. */
  const returnToDevice = async (
    kind: "camera" | "microphone",
    mediaKind: MediaDeviceKind,
    previous: string | undefined,
  ) => {
    if (!isConnected()) return;
    const local = room.localParticipant;
    try {
      if (!previous) throw new Error("no_previous_device");
      await room.switchActiveDevice(mediaKind, previous);
    } catch {
      const camera = local.getTrackPublication(Source.Camera)?.track;
      if (kind === "microphone") await local.setMicrophoneEnabled(false).catch(() => undefined);
      else if (camera) await local.unpublishTrack(camera as LocalVideoTrack, true).catch(() => undefined);
    }
  };

  return {
    async connect(url, token, e2eeKey) {
      let e2eeActive = false;
      if (e2eeKey) {
        if (e2ee) {
          await e2ee.keyProvider.setKey(decodeBase64ToArrayBuffer(e2eeKey));
          if (typeof room.setE2EEEnabled === "function") {
            await room.setE2EEEnabled(true);
          }
          e2eeActive = true;
        } else if (
          typeof window !== "undefined" &&
          typeof RTCPeerConnection !== "undefined" &&
          typeof lk.isE2EESupported === "function"
        ) {
          throw new Error(E2EE_UNSUPPORTED_ERROR);
        }
      }
      await room.connect(url, token, connectOptions());
      if (closed) return;
      connected = true;
      emit({ type: "e2ee", active: e2eeActive });
      const held = [heldMic, heldCam].filter((track): track is LocalAudioTrack | LocalVideoTrack => track !== null);
      heldMic = null;
      heldCam = null;
      const gone = new Promise<void>((resolve) => {
        roomGone = resolve;
      });
      for (const track of held) {
        // The room went away meanwhile: the device must not stay open.
        if (!isConnected()) {
          track.stop();
          continue;
        }
        await Promise.race([publishOwn(track).catch(() => undefined), gone]);
        if (!isConnected()) track.stop();
      }
      roomGone = () => undefined;
      if (closed) return;
      if (!isConnected()) throw new Error("room_dropped");
      emit({ type: "connection", state: "connected" });
      emitAudio();
      sync();
    },

    async disconnect() {
      closed = true;
      connected = false;
      roomGone();
      micNoise.close();
      stopHeld();
      for (const track of publishing) track.stop();
      for (const [element, track] of bound) track.detach(element);
      bound.clear();
      attached.clear();
      for (const track of [...audioElements.keys()]) stopAudio(track);
      audioBox?.remove();
      audioBox = null;
      try {
        await room.disconnect(true);
      } finally {
        try {
          e2ee?.worker.terminate();
        } catch {
          /* Ignore worker termination errors. */
        }
        listeners.clear();
      }
    },

    async setMicrophone(on, deviceId) {
      if (closed) return;
      if (!connected) {
        heldMic?.stop();
        heldMic = null;
        if (!on) return;
        const track = await lk.createLocalAudioTrack(deviceId ? { deviceId } : undefined);
        // Disconnected while the browser was asking: the device must not stay open.
        if (closed) track.stop();
        else heldMic = track;
        return;
      }
      await room.localParticipant.setMicrophoneEnabled(on, deviceId ? { deviceId } : undefined);
      micNoise.refresh();
      sync();
    },

    async setCamera(on, deviceId) {
      if (closed) return;
      if (!connected) {
        heldCam?.stop();
        heldCam = null;
        if (!on) return;
        const track = await lk.createLocalVideoTrack(deviceId ? { deviceId } : undefined);
        if (closed) track.stop();
        else heldCam = track;
        return;
      }
      const local = room.localParticipant;
      if (on) {
        if (local.getTrackPublication(Source.Camera)?.track) {
          await local.setCameraEnabled(true, deviceId ? { deviceId } : undefined);
        } else {
          // Taken first, published second: hung up in between, it is stopped here.
          const tracks = await local.createTracks({ video: deviceId ? { deviceId } : true });
          await Promise.all(tracks.map((track) => publishOwn(track)));
        }
      } else {
        // Muting would keep the device open; unpublishing with stop turns the light off.
        const track = local.getTrackPublication(Source.Camera)?.track;
        if (track) await local.unpublishTrack(track, true);
      }
      sync();
    },

    async setScreenShare(on) {
      if (closed || !connected) return;
      if (!on) {
        await room.localParticipant.setScreenShareEnabled(false);
      } else {
        // LiveKit treats 0 × 0 as the native surface size. Avoid downscaling
        // text before encoding, including a high-DPI window or a portrait display.
        const tracks = await room.localParticipant.createScreenTracks({
          audio: true,
          resolution: { width: 0, height: 0 },
          contentHint: "detail",
        });
        // Hung up while the picker was open: `publishOwn` stops what was picked.
        const results = await Promise.allSettled(
          tracks.map((track) =>
            publishOwn(track, {
              screenShareEncoding: { maxBitrate: 8_000_000, maxFramerate: 30, priority: "medium" },
              degradationPreference: "maintain-resolution",
            }),
          ),
        );
        const failed = results.find((result) => result.status === "rejected");
        if (failed) {
          for (const track of tracks) track.stop();
          if (isConnected()) await room.localParticipant.setScreenShareEnabled(false).catch(() => undefined);
          sync();
          throw failed.reason;
        }
      }
      sync();
    },

    async switchDevice(kind, deviceId) {
      if (closed) return;
      if (!connected) {
        const held = kind === "camera" ? heldCam : heldMic;
        await held?.setDeviceId(deviceId);
        return;
      }
      const mediaKind = kind === "camera" ? "videoinput" : "audioinput";
      const previous = deviceOf(kind === "camera" ? Source.Camera : Source.Microphone);
      try {
        let switched: boolean;
        try {
          switched = await room.switchActiveDevice(mediaKind, deviceId);
        } catch (error) {
          // LiveKit stopped the old device before it asked for the new one.
          await returnToDevice(kind, mediaKind, previous);
          throw error;
        }
        if (!switched) throw new Error("device_not_switched");
        if (kind === "microphone") wantedMic = deviceId;
      } finally {
        // The device in use is reported either way, also after a refusal.
        sync();
      }
    },

    async startAudio() {
      await room.startAudio();
      micNoise.refresh();
      emitAudio();
    },

    onEvent(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },

    attach(trackKey, element) {
      if (closed) return () => undefined;
      let elements = attached.get(trackKey);
      if (!elements) {
        elements = new Set();
        attached.set(trackKey, elements);
      }
      elements.add(element);
      rebind();
      return () => {
        const set = attached.get(trackKey);
        set?.delete(element);
        if (set?.size === 0) attached.delete(trackKey);
        bound.get(element)?.detach(element);
        bound.delete(element);
      };
    },

    keepVideoFlowing(wanted) {
      const current = new Set<RemoteVideoTrack>();
      if (connected && !closed) {
        for (const participant of room.remoteParticipants.values()) {
          if (!wanted(participant.identity)) continue;
          for (const source of [Source.Camera, Source.ScreenShare]) {
            const track = participant.getTrackPublication(source)?.track;
            if (track && "observeElementInfo" in track) current.add(track as RemoteVideoTrack);
          }
        }
      }
      for (const [track, info] of heldVideo) {
        if (current.has(track)) continue;
        track.stopObservingElementInfo(info);
        heldVideo.delete(track);
      }
      for (const track of current) {
        if (heldVideo.has(track)) continue;
        // A viewer LiveKit counts like one more video element. Only picture-in-picture
        // also counts in a background tab, where every other element is paused.
        const screen = track.source === Source.ScreenShare;
        const info: Parameters<RemoteVideoTrack["observeElementInfo"]>[0] = {
          element: {},
          width: () => (screen ? 1280 : 640),
          height: () => (screen ? 720 : 360),
          visible: true,
          pictureInPicture: true,
          visibilityChangedAt: undefined,
          observe: () => undefined,
          stopObserving: () => undefined,
        };
        heldVideo.set(track, info);
        track.observeElementInfo(info);
      }
    },

    getMediaStreams(allowed) {
      const audioTracks: MediaStreamTrack[] = [];
      const videoTracks: RoomMediaStreams["videoTracks"] = [];
      const collect = (participant: Participant) => {
        // A LiveKit subscription can arrive before the next server call view.
        if (!allowed(participant.identity)) return;
        const mic = participant.getTrackPublication(Source.Microphone);
        if (mic?.track?.mediaStreamTrack && !mic.isMuted) {
          audioTracks.push(mic.track.mediaStreamTrack);
        }
        const screenAudio = participant.getTrackPublication(Source.ScreenShareAudio);
        if (screenAudio?.track?.mediaStreamTrack && !screenAudio.isMuted) {
          audioTracks.push(screenAudio.track.mediaStreamTrack);
        }
        const cam = participant.getTrackPublication(Source.Camera);
        if (cam?.track?.mediaStreamTrack && !cam.isMuted) {
          videoTracks.push({
            key: `${participant.identity}:camera`,
            userId: participant.identity,
            track: cam.track.mediaStreamTrack,
            isScreen: false,
          });
        }
        const screen = participant.getTrackPublication(Source.ScreenShare);
        if (screen?.track?.mediaStreamTrack && !screen.isMuted) {
          videoTracks.push({
            key: `${participant.identity}:screen`,
            userId: participant.identity,
            track: screen.track.mediaStreamTrack,
            isScreen: true,
          });
        }
      };
      if (connected && !closed) {
        collect(room.localParticipant);
        for (const participant of room.remoteParticipants.values()) collect(participant);
      }
      return { audioTracks, videoTracks };
    },
  };
}

// ---------------------------------------------------------------------------
// Outside a room: the pre-join screen.

export async function listCallDevices(): Promise<{ cameras: CallDevice[]; microphones: CallDevice[] }> {
  const media = typeof navigator === "undefined" ? undefined : navigator.mediaDevices;
  if (!media?.enumerateDevices) return { cameras: [], microphones: [] };
  const devices = await media.enumerateDevices();
  const pick = (kind: MediaDeviceKind) =>
    devices
      .filter((device) => device.kind === kind && device.deviceId !== "")
      .map((device) => ({ id: device.deviceId, label: device.label }));
  return { cameras: pick("videoinput"), microphones: pick("audioinput") };
}

/** The own picture before any room exists; `stop` releases the camera. */
export async function openCameraPreview(
  deviceId?: string,
): Promise<{ deviceId?: string; attach(element: HTMLVideoElement): () => void; stop(): void }> {
  const stream = await navigator.mediaDevices.getUserMedia({
    video: deviceId ? { deviceId: { exact: deviceId } } : true,
    audio: false,
  });
  return {
    deviceId: stream.getVideoTracks?.()[0]?.getSettings?.().deviceId,
    attach(element) {
      element.muted = true;
      element.srcObject = stream;
      void element.play().catch(() => undefined);
      return () => {
        if (element.srcObject === stream) element.srcObject = null;
      };
    },
    stop() {
      for (const track of stream.getTracks()) track.stop();
    },
  };
}

/**
 * False where the browser cannot capture the screen. Phones and tablets are
 * excluded by name: Chrome on Android has `getDisplayMedia` but always
 * refuses, and an iPad calls itself a Mac (told apart by its touch screen).
 */
export function canShareScreen(): boolean {
  if (typeof navigator === "undefined" || typeof navigator.mediaDevices?.getDisplayMedia !== "function") return false;
  const { userAgentData } = navigator as Navigator & { userAgentData?: { mobile?: boolean } };
  const agent = navigator.userAgent ?? "";
  if (userAgentData?.mobile || /Android|iPhone|iPad|iPod|Mobile/i.test(agent)) return false;
  return !(/Macintosh/i.test(agent) && navigator.maxTouchPoints > 1);
}
