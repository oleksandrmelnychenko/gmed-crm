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
  localParticipant = {
    identity: "user-1",
    isMicrophoneEnabled: false,
    isCameraEnabled: false,
    isScreenShareEnabled: false,
    setScreenShareEnabled: vi.fn(async () => undefined),
    getTrackPublication: () => undefined,
    publishTrack: vi.fn(async () => undefined),
  };
  options: unknown;
  constructor(options: unknown) {
    this.options = options;
    rooms.push(this);
  }
  on() {
    return this;
  }
}

vi.mock("livekit-client", () => ({
  Room: FakeRoom,
  ExternalE2EEKeyProvider: FakeKeyProvider,
  isE2EESupported: () => e2eeSupported,
  Track: { Source: { Camera: "camera", Microphone: "microphone", ScreenShare: "screen_share", ScreenShareAudio: "screen_audio" } },
  DisconnectReason: {},
}));

vi.mock("livekit-client/e2ee-worker?url", () => ({
  default: "/assets/e2ee-worker.mjs",
}));

import { E2EE_UNSUPPORTED_ERROR, connectOptions, createLivekitRoom } from "./livekit-room";

afterEach(() => {
  rooms.length = 0;
  keyProviders.length = 0;
  workers.length = 0;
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

  it("publishes native screen detail at up to 30 fps without changing camera defaults", async () => {
    const room = await createLivekitRoom();
    await room.connect("wss://gmed.test/livekit", "token-1");
    const share = rooms[0].localParticipant.setScreenShareEnabled;
    await room.setScreenShare(true);
    expect(share).toHaveBeenCalledWith(
      true,
      { audio: true, resolution: { width: 0, height: 0 }, contentHint: "detail" },
      {
        screenShareEncoding: { maxBitrate: 8_000_000, maxFramerate: 30, priority: "medium" },
        degradationPreference: "maintain-resolution",
      },
    );
    expect(rooms[0].options).not.toHaveProperty("publishDefaults");
    await room.setScreenShare(false);
    expect(share).toHaveBeenLastCalledWith(false);
    await room.disconnect();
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
