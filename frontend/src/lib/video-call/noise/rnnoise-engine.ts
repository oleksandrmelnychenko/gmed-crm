import { create, FRAME } from "./rnnoise/rnnoise";

/** RNNoise works on 10 ms at 48 kHz. */
export { FRAME };
/** The result comes out this many samples after its input. */
export const ENGINE_DELAY = 960;
/** RNNoise expects the sample range of 16-bit audio. */
const PCM = 32_768;

/** Cleans one frame of `FRAME` samples in place. */
export type NoiseEngine = (frame: Float32Array) => void;

export function createRnnoise(weights: ArrayBuffer | Uint8Array): NoiseEngine {
  const state = create(weights);
  const input = new Float32Array(FRAME);
  return (frame) => {
    for (let i = 0; i < FRAME; i += 1) input[i] = frame[i] * PCM;
    state.run(input, frame);
    for (let i = 0; i < FRAME; i += 1) frame[i] /= PCM;
  };
}
