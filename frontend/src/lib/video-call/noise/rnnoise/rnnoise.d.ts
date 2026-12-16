export declare const FRAME: 480;
export interface RnnoiseState {
  /** 480 samples at 48 kHz in the range of 16-bit audio; the output is 960 samples behind. */
  run(input: Float32Array, output: Float32Array): void;
}
export declare function create(weights: ArrayBuffer | Uint8Array): RnnoiseState;
