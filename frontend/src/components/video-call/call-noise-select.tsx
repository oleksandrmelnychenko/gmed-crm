import { useSyncExternalStore } from "react";

import { SelectField } from "@/components/ui/select-field";
import { NOISE_MODES, noiseSetting } from "@/lib/video-call/noise/noise-setting";
import type { VideoCallTexts } from "@/lib/video-call/texts";

/** «Подавление шума» for the own microphone: what the others hear of this room. */
export function CallNoiseSelect({ texts }: { texts: VideoCallTexts }) {
  const { mode, unavailable } = useSyncExternalStore(noiseSetting.subscribe, noiseSetting.get, noiseSetting.get);
  const words = { normal: texts.noise_normal, strong: texts.noise_strong, off: texts.noise_off };
  return (
    <div className="grid gap-1.5">
      <span className="text-[13px] font-medium text-foreground">{texts.noise}</span>
      <SelectField
        aria-label={texts.noise}
        value={mode}
        options={NOISE_MODES.map((value) => ({ value, label: words[value] }))}
        onValueChange={(next) => {
          const chosen = NOISE_MODES.find((value) => value === next);
          if (chosen) noiseSetting.setMode(chosen);
        }}
      />
      {unavailable && mode !== "off" ? (
        <span role="status" className="text-[13px] text-muted-foreground">
          {texts.noise_unavailable}
        </span>
      ) : null}
    </div>
  );
}
