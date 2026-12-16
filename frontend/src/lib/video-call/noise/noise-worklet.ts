import { createNoiseSuppressor, type NoiseMode, type NoiseSuppressor } from "./noise-suppressor";
import { createRnnoise, ENGINE_DELAY, FRAME } from "./rnnoise-engine";

/** The audio thread's side of the filter; `noise-filter.ts` is the page's side. */

// TypeScript's DOM library has no types for the worklet scope.
declare class AudioWorkletProcessor {
  readonly port: MessagePort;
}
declare function registerProcessor(
  name: string,
  processor: new (options: { processorOptions: NoiseWorkletOptions }) => AudioWorkletProcessor,
): void;

export interface NoiseWorkletOptions {
  weights: ArrayBuffer;
  mode: NoiseMode;
}
export type NoiseWorkletMessage = { type: "ready" } | { type: "gave_up"; reason: "start" | "error" | "slow" };

registerProcessor(
  "gmed-noise",
  class extends AudioWorkletProcessor {
    private suppressor: NoiseSuppressor | null = null;
    private open = true;

    constructor({ processorOptions }: { processorOptions: NoiseWorkletOptions }) {
      super();
      const tell = (message: NoiseWorkletMessage) => this.port.postMessage(message);
      this.port.onmessage = ({ data }: MessageEvent<NoiseMode | "close">) => {
        if (data === "close") this.open = false;
        else this.suppressor?.setMode(data);
      };
      try {
        this.suppressor = createNoiseSuppressor({
          engine: createRnnoise(processorOptions.weights),
          frame: FRAME,
          engineDelay: ENGINE_DELAY,
          mode: processorOptions.mode,
          now: () => Date.now(),
          onGiveUp: (reason) => tell({ type: "gave_up", reason }),
        });
        tell({ type: "ready" });
      } catch {
        tell({ type: "gave_up", reason: "start" });
      }
    }

    process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
      const input = inputs[0]?.[0];
      const output = outputs[0]?.[0];
      if (input && output) {
        if (this.suppressor) this.suppressor.process(input, output);
        else output.set(input);
      }
      return this.open;
    }
  },
);
