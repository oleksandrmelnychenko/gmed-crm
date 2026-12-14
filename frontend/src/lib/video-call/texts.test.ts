import { describe, expect, it } from "vitest";

import { fillVideoCallText, videoCallTexts, type VideoCallLang } from "./texts";

const LANGS: VideoCallLang[] = ["de", "ru", "en", "es"];

const KEYS = [
  "call", "call_with_gmed", "answer", "decline", "mic", "camera", "screen", "mic_off", "camera_off",
  "devices", "enable_audio", "expand", "collapse", "leave", "end_for_all", "sharing", "stop_sharing",
  "calling", "waiting_staff", "enter", "retry", "you", "return", "declined", "ended", "staff_left",
  "reconnecting", "device_denied", "camera_missing", "connect_failed", "call_full", "notif_invite", "notif_missed",
];

describe("videoCallTexts", () => {
  it("every_language_has_every_key_and_none_is_empty", () => {
    for (const lang of LANGS) {
      const texts = videoCallTexts(lang) as unknown as Record<string, unknown>;
      expect(Object.keys(texts).sort()).toEqual([...KEYS].sort());
      for (const key of KEYS) {
        const value = texts[key];
        expect(typeof value, `${lang}.${key}`).toBe("string");
        expect((value as string).trim(), `${lang}.${key}`).not.toBe("");
      }
    }
  });

  it("uses the copy table wording and no Ukrainian letters", () => {
    expect(videoCallTexts("ru").mic_off).toBe("Микрофон выключен");
    expect(videoCallTexts("de").end_for_all).toBe("Für alle beenden");
    for (const lang of LANGS) {
      const all = Object.values(videoCallTexts(lang)).join(" ");
      expect(all).not.toMatch(/[іїєґІЇЄҐ]/);
    }
  });

  it("fills the name and caller placeholders in every language", () => {
    for (const lang of LANGS) {
      const texts = videoCallTexts(lang);
      expect(fillVideoCallText(texts.declined, { name: "Probe" })).toContain("Probe");
      expect(fillVideoCallText(texts.notif_invite, { caller: "Testa" })).toContain("Testa");
      expect(fillVideoCallText(texts.notif_missed, { caller: "Testa" })).not.toContain("{caller}");
    }
  });
});
