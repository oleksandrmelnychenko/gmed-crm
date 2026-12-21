import { afterEach, describe, expect, it, vi } from "vitest";

const rooms: FakeRoom[] = [];
const keyProviders: FakeKeyProvider[] = [];
const workers: FakeWorker[] = [];
let e2eeSupported = true;

class FakeKeyProvider {
  options: unknown;
  setKey = vi.fn<(key: string | ArrayBuffer) => Promise<void>>(async () => undefined);
  constructor(options: unknown) {
    this.options = options;
    keyProviders.push(this);
  }
}

class FakeWorker {
  url: unknown;
  options: unknown;
  terminate = vi.fn();
  constructor(url: unknown, options?: unknown) {
    this.url = url;
    this.options = options;
    workers.push(this);
  }
}

class FakeRoom {
  connect = vi.fn<(url: string, token: string, options?: unknown) => Promise<undefined>>(async () => undefined);
  disconnect = vi.fn(async () => undefined);
  setE2EEEnabled = vi.fn<(enabled: boolean) => Promise<void>>(async () => undefined);
  canPlaybackAudio = true;
  remoteParticipants = new Map();
  handlers = new Map<string, (...args: never[]) => void>();
  switchActiveDevice = vi.fn<(kind: string, deviceId: string) => Promise<boolean>>(async () => true);
  localParticipant = {
    identity: "user-1",
    isMicrophoneEnabled: false,
    isCameraEnabled: false,
    isScreenShareEnabled: false,
    setMicrophoneEnabled: vi.fn(async () => undefined),
    setScreenShareEnabled: vi.fn(async () => undefined),
    createTracks: vi.fn<(options?: unknown) => Promise<FakeTrack[]>>(async () => [fakeTrack()]),
    createScreenTracks: vi.fn<(options?: unknown) => Promise<FakeTrack[]>>(async () => [fakeTrack()]),
    getTrackPublication: vi.fn<(source: string) => unknown>(() => undefined),
    publishTrack: vi.fn<(track: FakeTrack, options?: unknown) => Promise<unknown>>(async () => undefined),
  };
  options: unknown;
  constructor(options: unknown) {
    this.options = options;
    rooms.push(this);
  }
  on(name: string, handler: (...args: never[]) => void) {
    this.handlers.set(name, handler);
    return this;
  }
  fire(name: string, ...args: unknown[]) {
    this.handlers.get(name)?.(...(args as never[]));
  }
}

type FakeTrack = { stop: ReturnType<typeof vi.fn> };
const fakeTrack = (): FakeTrack => ({ stop: vi.fn() });
const localAudioTracks: FakeTrack[] = [];

vi.mock("livekit-client", () => ({
  Room: FakeRoom,
  ExternalE2EEKeyProvider: FakeKeyProvider,
  isE2EESupported: () => e2eeSupported,
  Track: { Source: { Camera: "camera", Microphone: "microphone", ScreenShare: "screen_share", ScreenShareAudio: "screen_audio" } },
  DisconnectReason: {},
  createLocalAudioTrack: async () => {
    const track = fakeTrack();
    localAudioTracks.push(track);
    return track;
  },
}));

vi.mock("livekit-client/e2ee-worker?url", () => ({
  default: "/assets/e2ee-worker.mjs",
}));

import { E2EE_UNSUPPORTED_ERROR, canShareScreen, connectOptions, createLivekitRoom } from "./livekit-room";

afterEach(() => {
  rooms.length = 0;
  keyProviders.length = 0;
  workers.length = 0;
  localAudioTracks.length = 0;
  e2eeSupported = true;
  vi.unstubAllGlobals();
});

describe("livekit room", () => {
  it("omits both audio and video of a participant without recording consent", async () => {
    const room = await createLivekitRoom();
    await room.connect("wss://gmed.test/livekit", "token-1");
    for (const identity of ["approved", "newcomer"]) {
      rooms[0].remoteParticipants.set(identity, {
        identity,
        getTrackPublication: (source: string) => ({
          isMuted: false,
          track: { mediaStreamTrack: { id: identity + ":" + source } },
        }),
      });
    }
    const tracks = room.getMediaStreams!((id) => id === "approved");
    expect(tracks.audioTracks.map((track) => track.id)).toEqual(["approved:microphone", "approved:screen_audio"]);
    expect(tracks.videoTracks.map((item) => item.userId)).toEqual(["approved", "approved"]);
    await room.disconnect();
  });

  it("keeps a consented picture coming in the background and gives it back", async () => {
    const room = await createLivekitRoom();
    await room.connect("wss://gmed.test/livekit", "token-1");
    const track = () => ({ source: "camera", observeElementInfo: vi.fn(), stopObservingElementInfo: vi.fn() });
    const approved = track();
    const newcomer = track();
    for (const [identity, camera] of [["approved", approved], ["newcomer", newcomer]] as const) {
      rooms[0].remoteParticipants.set(identity, {
        identity,
        getTrackPublication: (source: string) => (source === "camera" ? { track: camera } : undefined),
      });
    }
    room.keepVideoFlowing!((id) => id === "approved");
    room.keepVideoFlowing!((id) => id === "approved");
    expect(approved.observeElementInfo).toHaveBeenCalledTimes(1);
    const info = approved.observeElementInfo.mock.calls[0][0];
    expect(info).toMatchObject({ visible: true, pictureInPicture: true });
    expect(newcomer.observeElementInfo).not.toHaveBeenCalled();
    room.keepVideoFlowing!(() => false);
    expect(approved.stopObservingElementInfo).toHaveBeenCalledExactlyOnceWith(info);
    rooms[0].remoteParticipants.clear();
    await room.disconnect();
  });

  it("publishes native screen detail at up to 30 fps without changing camera defaults", async () => {
    const room = await createLivekitRoom();
    await room.connect("wss://gmed.test/livekit", "token-1");
    const local = rooms[0].localParticipant;
    const share = local.setScreenShareEnabled;
    await room.setScreenShare(true);
    expect(local.createScreenTracks).toHaveBeenCalledWith({
      audio: true, resolution: { width: 0, height: 0 }, contentHint: "detail",
    });
    expect(local.publishTrack).toHaveBeenCalledWith(expect.anything(), {
      screenShareEncoding: { maxBitrate: 8_000_000, maxFramerate: 30, priority: "medium" },
      degradationPreference: "maintain-resolution",
    });
    expect(rooms[0].options).not.toHaveProperty("publishDefaults");
    await room.setScreenShare(false);
    expect(share).toHaveBeenLastCalledWith(false);
    await room.disconnect();
  });

  it("stays connected on beforeunload, when the person may still stay", async () => {
    await createLivekitRoom();
    expect(rooms[0].options).toMatchObject({ disconnectOnPageLeave: false });
  });

  it.each(["camera", "screen"] as const)("a %s that opens after hanging up is stopped at once", async (kind) => {
    const room = await createLivekitRoom();
    await room.connect("wss://gmed.test/livekit", "token-1");
    const local = rooms[0].localParticipant;
    const track = fakeTrack();
    let open: (tracks: FakeTrack[]) => void = () => undefined;
    const asked = new Promise<FakeTrack[]>((resolve) => (open = resolve));
    (kind === "camera" ? local.createTracks : local.createScreenTracks).mockReturnValueOnce(asked);
    const started = kind === "camera" ? room.setCamera(true) : room.setScreenShare(true);
    await room.disconnect();
    open([track]);
    await started;
    expect(track.stop).toHaveBeenCalled();
    expect(local.publishTrack).not.toHaveBeenCalled();
  });

  it("a camera still being published is stopped by hanging up, not by LiveKit's timeout", async () => {
    const room = await createLivekitRoom();
    await room.connect("wss://gmed.test/livekit", "token-1");
    const track = fakeTrack();
    rooms[0].localParticipant.createTracks.mockResolvedValueOnce([track]);
    rooms[0].localParticipant.publishTrack.mockReturnValueOnce(new Promise(() => undefined));
    void room.setCamera(true);
    await Promise.resolve();
    await Promise.resolve();
    await room.disconnect();
    expect(track.stop).toHaveBeenCalled();
  });

  it("a drop while the devices are published fails the connect", async () => {
    const room = await createLivekitRoom();
    await room.setMicrophone(true);
    rooms[0].localParticipant.publishTrack.mockReturnValueOnce(new Promise(() => undefined));
    const connecting = room.connect("wss://gmed.test/livekit", "token-1");
    await vi.waitFor(() => expect(rooms[0].localParticipant.publishTrack).toHaveBeenCalled());
    rooms[0].fire("disconnected", undefined);
    await expect(connecting).rejects.toThrow("room_dropped");
    expect(localAudioTracks[0].stop).toHaveBeenCalled();
  });

  it("a refused switch goes back to the device used before and reports it", async () => {
    const room = await createLivekitRoom();
    await room.connect("wss://gmed.test/livekit", "token-1");
    const live = rooms[0];
    live.localParticipant.isMicrophoneEnabled = true;
    live.localParticipant.getTrackPublication.mockImplementation((source) =>
      source === "microphone"
        ? { isMuted: false, track: { getSourceTrackSettings: () => ({ deviceId: "mic-1" }) } }
        : undefined,
    );
    const events: unknown[] = [];
    room.onEvent((event) => events.push(event));
    live.switchActiveDevice.mockRejectedValueOnce(new Error("NotReadableError"));
    await expect(room.switchDevice("microphone", "mic-2")).rejects.toThrow("NotReadableError");
    expect(live.switchActiveDevice.mock.calls).toEqual([["audioinput", "mic-2"], ["audioinput", "mic-1"]]);
    expect(events.at(-1)).toMatchObject({ type: "local", micOn: true, microphoneId: "mic-1" });
  });

  it("offers screen sharing on a computer only", () => {
    const at = (userAgent: string, maxTouchPoints = 0) => {
      vi.stubGlobal("navigator", { userAgent, maxTouchPoints, mediaDevices: { getDisplayMedia: () => undefined } });
      return canShareScreen();
    };
    expect(at("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/140.0", 10)).toBe(true);
    expect(at("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Version/19.0 Safari/605.1.15")).toBe(true);
    expect(at("Mozilla/5.0 (Linux; Android 15; Pixel) Chrome/140.0 Mobile Safari/537.36", 5)).toBe(false);
    expect(at("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Version/19.0 Safari/605.1.15", 5)).toBe(false);
    vi.stubGlobal("navigator", { userAgent: "iPhone", mediaDevices: {} });
    expect(canShareScreen()).toBe(false);
  });

  it("the_room_connects_with_an_empty_ice_server_list", async () => {
    expect(connectOptions()).toEqual({ rtcConfig: { iceServers: [] } });

    const room = await createLivekitRoom();
    await room.connect("wss://gmed.test/livekit", "token-1");

    expect(rooms).toHaveLength(1);
    expect(rooms[0].connect).toHaveBeenCalledTimes(1);
    expect(rooms[0].connect).toHaveBeenCalledWith("wss://gmed.test/livekit", "token-1", {
      rtcConfig: { iceServers: [] },
    });
  });

  it("enables_e2ee_with_call_key_and_terminates_worker_on_disconnect", async () => {
    vi.stubGlobal("Worker", FakeWorker);
    const room = await createLivekitRoom();
    const events: unknown[] = [];
    room.onEvent((event) => events.push(event));

    // 32 zero bytes base64-encoded
    const keyB64 = btoa(String.fromCharCode(...new Uint8Array(32).fill(7)));
    await room.connect("wss://gmed.test/livekit", "token-1", keyB64);

    expect(workers).toHaveLength(1);
    expect(workers[0].url).toBe("/assets/e2ee-worker.mjs");
    expect(keyProviders).toHaveLength(1);
    expect(keyProviders[0].setKey).toHaveBeenCalledTimes(1);
    const passedKey = keyProviders[0].setKey.mock.calls[0][0];
    expect(passedKey).toBeInstanceOf(ArrayBuffer);
    expect(new Uint8Array(passedKey as ArrayBuffer).every((b) => b === 7)).toBe(true);
    expect(rooms[0].setE2EEEnabled).toHaveBeenCalledWith(true);
    expect(events).toContainEqual({ type: "e2ee", active: true });

    await room.disconnect();
    expect(workers[0].terminate).toHaveBeenCalledTimes(1);
  });

  it("fails_closed_when_browser_lacks_e2ee_and_key_is_required", async () => {
    e2eeSupported = false;
    vi.stubGlobal("window", {});
    vi.stubGlobal("RTCPeerConnection", function RTCPeerConnection() {});
    const room = await createLivekitRoom();

    const keyB64 = btoa(String.fromCharCode(...new Uint8Array(32).fill(3)));
    await expect(room.connect("wss://gmed.test/livekit", "token-1", keyB64)).rejects.toThrow(E2EE_UNSUPPORTED_ERROR);
    expect(rooms[0].connect).not.toHaveBeenCalled();
  });
});
