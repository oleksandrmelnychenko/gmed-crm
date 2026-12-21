import type { CallRoom } from "./livekit-room";

/**
 * E2EE-compatible client-side video + audio call recorder.
 *
 * Because LiveKit SFU only sees end-to-end encrypted SFrame RTP packets, server-side
 * Egress cannot record calls. Instead, once every participant grants explicit
 * § 201 StGB / DSGVO Art. 9 consent, the recording staff member's browser mixes the
 * already-decrypted local and remote audio + video tracks locally via Web Audio API
 * and an offscreen Canvas into a WebM/MP4 Blob, then uploads it to GMED's backend
 * where it is immediately sealed with AES-256-GCM at rest.
 */

export interface RecordedCallResult {
  blob: Blob;
  durationSeconds: number;
}

export interface CallRecorderHandle {
  setPaused(paused: boolean): void;
  stop(): Promise<RecordedCallResult | null>;
  abort(): void;
}

const CANVAS_WIDTH = 1280;
const CANVAS_HEIGHT = 720;
const CANVAS_FPS = 20;
const TRACK_SYNC_MS = 1000;

function pickSupportedMimeType(hasVideo: boolean): string | undefined {
  if (typeof MediaRecorder === "undefined" || typeof MediaRecorder.isTypeSupported !== "function") {
    return undefined;
  }
  const candidates = hasVideo
    ? [
        "video/webm;codecs=vp9,opus",
        "video/webm;codecs=vp8,opus",
        "video/webm",
        "video/mp4",
      ]
    : ["audio/webm;codecs=opus", "audio/webm", "audio/ogg;codecs=opus", "audio/mp4"];
  return candidates.find((candidate) => MediaRecorder.isTypeSupported(candidate));
}

export function isRecordingSupported(): boolean {
  return typeof MediaRecorder !== "undefined" && typeof window !== "undefined";
}

export function startCallRecorder(
  room: CallRoom,
  labelForUser: (userId: string) => string,
  allowed: (userId: string) => boolean,
  onFinish: (reason: "limit" | "error") => void,
): CallRecorderHandle | null {
  if (!isRecordingSupported() || !room.getMediaStreams) return null;

  const AudioCtx =
    window.AudioContext ??
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  let audioCtx: AudioContext | null = null;
  let audioDest: MediaStreamAudioDestinationNode | null = null;
  const connectedAudioSources = new Map<string, MediaStreamAudioSourceNode>();

  const canvas = document.createElement("canvas");
  canvas.width = CANVAS_WIDTH;
  canvas.height = CANVAS_HEIGHT;
  const ctx = canvas.getContext("2d");

  const videoFeeds = new Map<
    string,
    { trackId: string; element: HTMLVideoElement; userId: string; isScreen: boolean }
  >();

  const syncTracks = () => {
    room.keepVideoFlowing?.(allowed);
    const media = room.getMediaStreams?.(allowed);
    if (!media) return;

    // 1. Mix all active local + remote audio tracks into the AudioContext destination.
    if (audioCtx && audioDest) {
      const currentAudioIds = new Set<string>();
      for (const track of media.audioTracks) {
        if (track.readyState !== "live") continue;
        currentAudioIds.add(track.id);
        if (!connectedAudioSources.has(track.id)) {
          try {
            const source = audioCtx.createMediaStreamSource(new MediaStream([track]));
            source.connect(audioDest);
            connectedAudioSources.set(track.id, source);
          } catch {
            /* Track unavailable for Web Audio mixing. */
          }
        }
      }
      for (const [id, source] of [...connectedAudioSources.entries()]) {
        if (!currentAudioIds.has(id)) {
          try {
            source.disconnect();
          } catch {
            /* Already disconnected. */
          }
          connectedAudioSources.delete(id);
        }
      }
    }

    // 2. Keep hidden <video> elements attached to live camera/screen tracks for canvas drawing.
    const activeKeys = new Set<string>();
    for (const item of media.videoTracks) {
      if (item.track.readyState !== "live") continue;
      activeKeys.add(item.key);
      const existing = videoFeeds.get(item.key);
      if (existing && existing.trackId === item.track.id) continue;
      if (existing) {
        existing.element.srcObject = null;
      }
      const element = document.createElement("video");
      element.muted = true;
      element.playsInline = true;
      element.autoplay = true;
      element.srcObject = new MediaStream([item.track]);
      void element.play().catch(() => undefined);
      videoFeeds.set(item.key, {
        trackId: item.track.id,
        element,
        userId: item.userId,
        isScreen: item.isScreen,
      });
    }
    for (const [key, feed] of [...videoFeeds.entries()]) {
      if (!activeKeys.has(key)) {
        feed.element.srcObject = null;
        videoFeeds.delete(key);
      }
    }
  };

  const drawFrame = () => {
    if (!ctx) return;
    ctx.fillStyle = "#0f172a";
    ctx.fillRect(0, 0, CANVAS_WIDTH, CANVAS_HEIGHT);

    const feeds = [...videoFeeds.values()].sort((a, b) => Number(b.isScreen) - Number(a.isScreen));
    if (feeds.length === 0) {
      ctx.fillStyle = "#94a3b8";
      ctx.font = "600 28px system-ui, -apple-system, sans-serif";
      ctx.textAlign = "center";
      ctx.fillText("GMED Video Call (Audio)", CANVAS_WIDTH / 2, CANVAS_HEIGHT / 2);
      return;
    }

    const count = feeds.length;
    const cols = count <= 1 ? 1 : count <= 4 ? 2 : 3;
    const rows = Math.ceil(count / cols);
    const pad = 8;
    const cellW = Math.floor((CANVAS_WIDTH - pad * (cols + 1)) / cols);
    const cellH = Math.floor((CANVAS_HEIGHT - pad * (rows + 1)) / rows);

    feeds.forEach((feed, index) => {
      const col = index % cols;
      const row = Math.floor(index / cols);
      const x = pad + col * (cellW + pad);
      const y = pad + row * (cellH + pad);
      ctx.fillStyle = "#1e293b";
      ctx.fillRect(x, y, cellW, cellH);

      const video = feed.element;
      if (video.readyState >= 2 && video.videoWidth > 0 && video.videoHeight > 0) {
        const scale = feed.isScreen
          ? Math.min(cellW / video.videoWidth, cellH / video.videoHeight)
          : Math.max(cellW / video.videoWidth, cellH / video.videoHeight);
        const drawW = video.videoWidth * scale;
        const drawH = video.videoHeight * scale;
        const dx = x + (cellW - drawW) / 2;
        const dy = y + (cellH - drawH) / 2;
        ctx.save();
        ctx.beginPath();
        ctx.rect(x, y, cellW, cellH);
        ctx.clip();
        ctx.drawImage(video, dx, dy, drawW, drawH);
        ctx.restore();
      }

      const label = labelForUser(feed.userId);
      if (label) {
        ctx.fillStyle = "rgba(0, 0, 0, 0.55)";
        ctx.fillRect(x, y + cellH - 34, cellW, 34);
        ctx.fillStyle = "#ffffff";
        ctx.font = "500 16px system-ui, -apple-system, sans-serif";
        ctx.textAlign = "left";
        ctx.fillText(label.slice(0, 48), x + 12, y + cellH - 12);
      }
    });
  };

  // Only stop tracks created by the mixer. The LiveKit tracks belong to the call.
  const combinedTracks: MediaStreamTrack[] = [];
  const releaseMedia = () => {
    room.keepVideoFlowing?.(() => false);
    for (const source of connectedAudioSources.values()) {
      try {
        source.disconnect();
      } catch {
        /* Already disconnected. */
      }
    }
    connectedAudioSources.clear();
    for (const feed of videoFeeds.values()) feed.element.srcObject = null;
    videoFeeds.clear();
    for (const track of combinedTracks) track.stop();
    void audioCtx?.close().catch(() => undefined);
  };

  let recorder: MediaRecorder;
  let mimeType: string | undefined;
  try {
    if (AudioCtx) {
      audioCtx = new AudioCtx();
      audioDest = audioCtx.createMediaStreamDestination();
    }
    syncTracks();
    drawFrame();
    const canvasStream = canvas.captureStream?.(CANVAS_FPS);
    if (canvasStream) combinedTracks.push(...canvasStream.getVideoTracks());
    if (audioDest) combinedTracks.push(...audioDest.stream.getAudioTracks());
    if (!combinedTracks.length) {
      releaseMedia();
      return null;
    }
    mimeType = pickSupportedMimeType(combinedTracks.some((track) => track.kind === "video"));
    recorder = new MediaRecorder(
      new MediaStream(combinedTracks),
      mimeType ? { mimeType, videoBitsPerSecond: 1_200_000, audioBitsPerSecond: 96_000 } : undefined,
    );
  } catch {
    releaseMedia();
    return null;
  }

  const chunks: Blob[] = [];
  const startedAt = Date.now();
  let stopped = false;
  let bytes = 0;
  let pausedAt: number | null = null;
  let pausedMs = 0;

  recorder.ondataavailable = (event) => {
    if (!event.data?.size) return;
    chunks.push(event.data);
    bytes += event.data.size;
    // Leave room for the final dataavailable event below the 150 MiB upload limit.
    if (!stopped && bytes >= 140 * 1024 * 1024) onFinish("limit");
  };

  const drawTimer = window.setInterval(drawFrame, Math.round(1000 / CANVAS_FPS));
  const syncTimer = window.setInterval(syncTracks, TRACK_SYNC_MS);

  const cleanup = () => {
    recorder.ondataavailable = null;
    recorder.onstop = null;
    recorder.onerror = null;
    window.clearInterval(drawTimer);
    window.clearInterval(syncTimer);
    releaseMedia();
  };

  // An encoder failure can emit error, one last chunk and stop, in that order.
  const unexpectedStop = () => {
    if (stopped) return;
    stopped = true;
    chunks.length = 0;
    cleanup();
    onFinish("error");
  };
  recorder.onerror = unexpectedStop;
  recorder.onstop = unexpectedStop;

  try {
    recorder.start(1000);
  } catch {
    cleanup();
    return null;
  }

  return {
    setPaused(paused) {
      if (stopped) return;
      if (paused && recorder.state === "recording") {
        recorder.pause();
        pausedAt = Date.now();
      } else if (!paused && recorder.state === "paused") {
        syncTracks();
        recorder.resume();
        if (pausedAt !== null) pausedMs += Date.now() - pausedAt;
        pausedAt = null;
      }
    },
    stop() {
      if (stopped) return Promise.resolve(null);
      stopped = true;
      return new Promise<RecordedCallResult | null>((resolve) => {
        const finalize = () => {
          cleanup();
          if (chunks.length === 0) {
            resolve(null);
            return;
          }
          const finalMime = recorder.mimeType || mimeType || "video/webm";
          const blob = new Blob(chunks, { type: finalMime });
          const durationSeconds = Math.max(1, Math.round(((pausedAt ?? Date.now()) - startedAt - pausedMs) / 1000));
          resolve(blob.size > 0 ? { blob, durationSeconds } : null);
        };
        if (recorder.state === "inactive") {
          finalize();
          return;
        }
        recorder.onstop = finalize;
        recorder.onerror = () => {
          cleanup();
          resolve(null);
        };
        try {
          recorder.stop();
        } catch {
          cleanup();
          resolve(null);
        }
      });
    },
    abort() {
      if (stopped) return;
      stopped = true;
      chunks.length = 0;
      recorder.ondataavailable = null;
      try {
        if (recorder.state !== "inactive") recorder.stop();
      } catch {
        /* Ignore. */
      }
      cleanup();
    },
  };
}
