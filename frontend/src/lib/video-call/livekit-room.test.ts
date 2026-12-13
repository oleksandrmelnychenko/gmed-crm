import { describe, expect, it, vi } from "vitest";

const rooms: FakeRoom[] = [];

class FakeRoom {
  connect = vi.fn<(url: string, token: string, options?: unknown) => Promise<undefined>>(async () => undefined);
  disconnect = vi.fn(async () => undefined);
  canPlaybackAudio = true;
  remoteParticipants = new Map();
  localParticipant = {
    identity: "user-1",
    isMicrophoneEnabled: false,
    isCameraEnabled: false,
    isScreenShareEnabled: false,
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
  Track: { Source: { Camera: "camera", Microphone: "microphone", ScreenShare: "screen_share" } },
  DisconnectReason: {},
}));

import { connectOptions, createLivekitRoom } from "./livekit-room";

describe("livekit room", () => {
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
});
