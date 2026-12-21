import { describe, expect, it } from "vitest";

import { fillVideoCallText, videoCallStaffTexts, videoCallTexts, type VideoCallLang } from "./texts";

const LANGS: VideoCallLang[] = ["de", "ru", "en", "es"];

const KEYS = [
  "call", "call_with_gmed", "answer", "decline", "mic", "camera", "screen", "mic_off", "camera_off",
  "devices", "noise", "noise_normal", "noise_strong", "noise_off", "noise_unavailable",
  "enable_audio", "expand", "focus_tile", "show_tiles", "more_actions", "collapse", "leave", "end_for_all", "sharing", "stop_sharing",
  "calling", "waiting_staff", "enter", "retry", "you", "return", "declined", "ended", "staff_left",
  "appointment_changed", "reconnecting", "device_denied", "camera_missing", "ending_soon", "connect_failed", "call_full",
  "appointment_outside_window", "appointment_not_online", "lead_no_portal_access", "online", "join_call_short",
  "notif_invite", "notif_missed", "notif_patient_waiting", "participant_declined", "participant_left", "busy", "leave_first", "participant_no_answer",
  "e2ee_active", "e2ee_unsupported", "record", "stop_recording", "recording_waiting_consent",
  "recording_active", "recording_uploading", "recording_consent_title", "recording_consent_body",
  "recording_consent_allow", "recording_consent_decline", "recording_withdraw_consent",
  "recording_saved", "recording_limit", "recording_consent_failed", "recording_failed",
];

const STAFF_KEYS = [
  "new_call", "call_people", "search", "patient", "not_allowed", "one_patient_only", "running_now",
  "in_call", "confirm_end", "end_failed", "join", "start_video_call", "recent", "no_calls", "outgoing", "incoming", "outcome_open", "outcome_missed",
  "outcome_unanswered", "outcome_declined", "outcome_answered", "add_participant", "add",
  "too_many_people", "already_invited", "not_present", "cannot_add", "ring_again",
  "my_calls", "all_calls", "search_calls_placeholder", "show_more", "filter_all", "filter_with_recording",
  "call_details", "call_title", "call_title_placeholder", "call_notes", "call_notes_placeholder",
  "notes", "saving", "not_saved", "notes_load_failed", "personal_notes", "close",
  "record_to", "record_added", "record_failed", "record_entries", "patient_card", "record_complaints", "record_anamnese_aktuelle", "record_diagnosis", "record_anamnese_vorgeschichte", "record_anamnese_familie", "record_anamnese_sozial", "record_anamnese_vegetative",
  "save", "saved", "cancel", "delete_call", "delete_call_confirm", "call_deleted",
  "recordings", "no_recordings", "play_recording", "playback_loading", "playback_failed",
  "delete_recording", "delete_recording_confirm", "recording_deleted", "consent_confirmed",
  "no_download_notice", "participants_timeline", "call_again", "open_details",
  "has_recording", "has_notes",
];

describe("videoCallStaffTexts", () => {
  it("staff_texts_exist_in_ru_and_de_and_none_is_empty", () => {
    for (const lang of ["ru", "de"] as const) {
      const texts = videoCallStaffTexts(lang) as unknown as Record<string, unknown>;
      expect(Object.keys(texts).sort()).toEqual([...STAFF_KEYS].sort());
      for (const key of STAFF_KEYS) {
        const value = texts[key];
        expect(typeof value, `${lang}.${key}`).toBe("string");
        expect((value as string).trim(), `${lang}.${key}`).not.toBe("");
      }
      expect(Object.values(texts).join(" ")).not.toMatch(/[іїєґІЇЄҐ]/);
    }
    expect(videoCallStaffTexts("ru").add_participant).toBe("Добавить участника");
    expect(videoCallStaffTexts("de").add_participant).toBe("Teilnehmer hinzufügen");
    expect(videoCallStaffTexts("ru").one_patient_only).toBe("В звонке может быть только один пациент");
    expect(videoCallStaffTexts("de").outcome_unanswered).toBe("Nicht angenommen");
    expect(videoCallStaffTexts("ru").cannot_add).toBe("Нельзя добавить, пока в звонке: {names}");
    expect(videoCallStaffTexts("de").cannot_add).toBe("Nicht möglich, solange im Anruf: {names}");
    expect(videoCallStaffTexts("ru").ring_again).toBe("Позвонить ещё раз");
    expect(videoCallStaffTexts("de").ring_again).toBe("Erneut anrufen");
    expect(videoCallStaffTexts("ru").start_video_call).toBe("Начать видеозвонок");
    expect(videoCallStaffTexts("de").start_video_call).toBe("Videoanruf starten");
  });

  it("includes online appointment and lead call wordings", () => {
    expect(videoCallTexts("ru").appointment_changed).toBe("Приём изменён или отменён, звонок завершён");
    expect(videoCallTexts("de").appointment_changed).toBe("Termin wurde geändert oder abgesagt, Anruf beendet");
    expect(videoCallTexts("en").appointment_changed).toBe("Appointment changed or cancelled, call ended");
    expect(videoCallTexts("es").appointment_changed).toBe("Cita modificada o cancelada, llamada finalizada");
    expect(videoCallTexts("ru").notif_patient_waiting).toBe("Пациент ожидает видеозвонок");
    expect(videoCallTexts("de").notif_patient_waiting).toBe("Patient wartet auf den Videoanruf");
    expect(videoCallTexts("ru").online).toBe("Онлайн");
    expect(videoCallTexts("de").online).toBe("Online");
    expect(videoCallTexts("en").join_call_short).toBe("Join");
    expect(videoCallTexts("es").join_call_short).toBe("Unirse");
  });

  it("the declined participant word follows the copy table", () => {
    expect(videoCallTexts("ru").participant_declined).toBe("Отклонено");
    expect(videoCallTexts("de").participant_declined).toBe("Abgelehnt");
    expect(videoCallTexts("en").participant_declined).toBe("Declined");
    expect(videoCallTexts("es").participant_declined).toBe("Rechazado");
  });
});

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
