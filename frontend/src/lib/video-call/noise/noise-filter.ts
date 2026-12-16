import type { NoiseMode } from "./noise-suppressor";
import type { NoiseWorkletMessage, NoiseWorkletOptions } from "./noise-worklet";
import weightsUrl from "./rnnoise/rnnoise.bin?url";
import workletUrl from "./noise-worklet.ts?worker&url";

/** RNNoise knows only this rate; the browser converts the microphone to it. */
const SAMPLE_RATE = 48_000;
/** How long the audio thread may take to come up, or to come back after an interruption. */
const START_MS = 5_000;
const RESUME_MS = 1_500;

let weights: Promise<ArrayBuffer> | null = null;

/** Fetches the model ahead of the call; every later filter uses the same copy. */
export function loadNoiseModel(): Promise<ArrayBuffer> {
  weights ??= fetch(weightsUrl)
    .then((response) => {
      if (!response.ok) throw new Error(`noise model: ${response.status}`);
      return response.arrayBuffer();
    })
    .catch((error: unknown) => {
      weights = null;
      throw error;
    });
  return weights;
}

function within<T>(promise: Promise<T>, ms: number): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("noise filter: timed out")), ms);
    promise.then(resolve, reject).finally(() => clearTimeout(timer));
  });
}

/** Shaped as LiveKit's audio `TrackProcessor`. */
export interface NoiseFilter {
  readonly name: string;
  processedTrack?: MediaStreamTrack;
  setMode(mode: NoiseMode): void;
  init(options: { track: MediaStreamTrack }): Promise<void>;
  restart(options: { track: MediaStreamTrack }): Promise<void>;
  destroy(): Promise<void>;
}

/** `interrupted` may work again later; `broken` will not on this device. */
export type NoiseFilterLoss = "interrupted" | "broken";

export const NOISE_FILTER_NAME = "gmed-noise";

/**
 * Starts the filter completely before any track is given to it, so a filter
 * that cannot run never touches the microphone. It has its own audio context:
 * the room's runs at the rate of the loudspeaker. `onLost` is told once when a
 * running filter stops working; the caller then sends the microphone itself.
 */
export async function startNoiseFilter(mode: NoiseMode, onLost: (reason: NoiseFilterLoss) => void): Promise<NoiseFilter> {
  const model = await loadNoiseModel();
  const context = new AudioContext({ sampleRate: SAMPLE_RATE, latencyHint: "interactive" });
  let node: AudioWorkletNode | null = null;
  let closed = false;
  // Set once the filter is handed out; before that a failure rejects the start.
  let handedOut = false;
  let lost = false;
  let resumeTimer: ReturnType<typeof setTimeout> | undefined;

  const lose = (reason: NoiseFilterLoss) => {
    if (lost || closed || !handedOut) return;
    lost = true;
    onLost(reason);
  };
  const close = async () => {
    if (closed) return;
    closed = true;
    clearTimeout(resumeTimer);
    node?.port.postMessage("close");
    node?.disconnect();
    await context.close().catch(() => undefined);
  };

  try {
    await within(context.audioWorklet.addModule(workletUrl), START_MS);
    const options: NoiseWorkletOptions = { weights: model, mode };
    node = new AudioWorkletNode(context, NOISE_FILTER_NAME, {
      numberOfInputs: 1,
      numberOfOutputs: 1,
      outputChannelCount: [1],
      channelCount: 1,
      channelCountMode: "explicit",
      processorOptions: options,
    });
    const port = node.port;
    const worklet = node;
    await within(
      new Promise<void>((resolve, reject) => {
        worklet.onprocessorerror = () => {
          reject(new Error("noise filter: stopped"));
          lose("broken");
        };
        port.onmessage = ({ data }: MessageEvent<NoiseWorkletMessage>) => {
          if (data.type === "ready") resolve();
          else {
            reject(new Error(`noise filter: ${data.reason}`));
            lose("broken");
          }
        };
      }),
      START_MS,
    );
    // A context that does not run would send silence.
    await within(context.resume(), RESUME_MS);
  } catch (error) {
    closed = true;
    void context.close().catch(() => undefined);
    throw error;
  }

  // A phone call or a lost output device can interrupt it later.
  context.onstatechange = () => {
    clearTimeout(resumeTimer);
    if (closed || context.state === "running") return;
    void context.resume().catch(() => undefined);
    resumeTimer = setTimeout(() => lose("interrupted"), RESUME_MS);
  };

  const input = node;
  const destination = new MediaStreamAudioDestinationNode(context, { channelCount: 1 });
  input.connect(destination);
  let source: MediaStreamAudioSourceNode | null = null;
  const listen = (track: MediaStreamTrack) => {
    source?.disconnect();
    source = context.createMediaStreamSource(new MediaStream([track]));
    source.connect(input);
  };

  const filter: NoiseFilter = {
    name: NOISE_FILTER_NAME,
    setMode: (next) => input.port.postMessage(next),
    async init({ track }) {
      listen(track);
      filter.processedTrack = destination.stream.getAudioTracks()[0];
    },
    // Another microphone, or the same one taken again after a mute.
    async restart({ track }) {
      try {
        listen(track);
      } catch {
        // Throwing here would cost the call its microphone; without a processed track LiveKit sends the plain one.
        filter.processedTrack = undefined;
        setTimeout(() => lose("broken"));
      }
    },
    async destroy() {
      filter.processedTrack?.stop();
      source?.disconnect();
      await close();
    },
  };
  handedOut = true;
  return filter;
}
