import type { NoiseMode } from "./noise-suppressor";

/** The microphone noise setting of this device, shared by every call in this tab. */
export interface NoiseSetting {
  mode: NoiseMode;
  /** The filter could not run in this call: the microphone is sent as it is. */
  unavailable: boolean;
}

export const NOISE_MODES: readonly NoiseMode[] = ["normal", "strong", "off"];

const STORAGE_KEY = "gmed_call_noise_mode";

function readMode(): NoiseMode {
  try {
    const stored = window.localStorage.getItem(STORAGE_KEY);
    return NOISE_MODES.find((mode) => mode === stored) ?? "normal";
  } catch {
    return "normal";
  }
}

let current: NoiseSetting | null = null;
const listeners = new Set<() => void>();

function publish(next: NoiseSetting) {
  current = next;
  for (const listener of listeners) listener();
}

export const noiseSetting = {
  get(): NoiseSetting {
    current ??= { mode: readMode(), unavailable: false };
    return current;
  },
  setMode(mode: NoiseMode) {
    try {
      window.localStorage.setItem(STORAGE_KEY, mode);
    } catch {
      // Storage blocked: the choice lasts until the page is closed.
    }
    publish({ mode, unavailable: false });
  },
  setUnavailable(unavailable: boolean) {
    if (noiseSetting.get().unavailable !== unavailable) publish({ ...noiseSetting.get(), unavailable });
  },
  subscribe(listener: () => void): () => void {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
};
