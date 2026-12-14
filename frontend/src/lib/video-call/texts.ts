/**
 * Every visible word of the video call. The console shows ru or de, the
 * patient portal de, ru, en or es. `{name}` and `{caller}` are filled in with
 * `fillVideoCallText`.
 */
export type VideoCallLang = "de" | "ru" | "en" | "es";

export interface VideoCallTexts {
  call: string;
  call_with_gmed: string;
  answer: string;
  decline: string;
  mic: string;
  camera: string;
  screen: string;
  mic_off: string;
  camera_off: string;
  devices: string;
  enable_audio: string;
  expand: string;
  collapse: string;
  leave: string;
  end_for_all: string;
  sharing: string;
  stop_sharing: string;
  calling: string;
  waiting_staff: string;
  enter: string;
  retry: string;
  you: string;
  return: string;
  /** `{name}` */
  declined: string;
  ended: string;
  staff_left: string;
  reconnecting: string;
  device_denied: string;
  camera_missing: string;
  connect_failed: string;
  call_full: string;
  /** `{caller}` */
  notif_invite: string;
  /** `{caller}` */
  notif_missed: string;
  /** A participant who said no, next to their name. */
  participant_declined: string;
  /** A participant rung for more than two minutes without an answer. */
  participant_no_answer: string;
}

const RU: VideoCallTexts = {
  call: "Видеозвонок",
  call_with_gmed: "Видеозвонок с GMED",
  answer: "Ответить",
  decline: "Отклонить",
  mic: "Микрофон",
  camera: "Камера",
  screen: "Экран",
  mic_off: "Микрофон выключен",
  camera_off: "Камера выключена",
  devices: "Устройства",
  enable_audio: "Включить звук",
  expand: "Развернуть",
  collapse: "Свернуть",
  leave: "Выйти",
  end_for_all: "Завершить для всех",
  sharing: "Вы показываете экран",
  stop_sharing: "Остановить показ",
  calling: "Вызов…",
  waiting_staff: "Ожидаем сотрудника GMED",
  enter: "Войти в звонок",
  retry: "Повторить",
  you: "Вы",
  return: "Вернуться в звонок",
  declined: "{name}: звонок отклонён",
  ended: "Звонок завершён",
  staff_left: "Сотрудник GMED вышел из звонка",
  reconnecting: "Соединение восстанавливается",
  device_denied: "Браузер не дал доступ к камере или микрофону",
  camera_missing: "Камера не найдена",
  connect_failed: "Не удалось подключиться к звонку",
  call_full: "В звонке уже 6 участников",
  notif_invite: "Приглашение на видеозвонок: {caller}",
  notif_missed: "Пропущенный видеозвонок от {caller}",
  participant_declined: "Отклонено",
  participant_no_answer: "Без ответа",
};

const DE: VideoCallTexts = {
  call: "Videoanruf",
  call_with_gmed: "Videoanruf mit GMED",
  answer: "Annehmen",
  decline: "Ablehnen",
  mic: "Mikrofon",
  camera: "Kamera",
  screen: "Bildschirm",
  mic_off: "Mikrofon aus",
  camera_off: "Kamera aus",
  devices: "Geräte",
  enable_audio: "Ton einschalten",
  expand: "Vergrößern",
  collapse: "Verkleinern",
  leave: "Verlassen",
  end_for_all: "Für alle beenden",
  sharing: "Sie teilen Ihren Bildschirm",
  stop_sharing: "Teilen beenden",
  calling: "Wird angerufen …",
  waiting_staff: "Wir warten auf GMED",
  enter: "Anruf beitreten",
  retry: "Erneut versuchen",
  you: "Sie",
  return: "Zum Anruf zurück",
  declined: "{name} hat den Anruf abgelehnt",
  ended: "Anruf beendet",
  staff_left: "GMED hat den Anruf verlassen",
  reconnecting: "Verbindung wird wiederhergestellt",
  device_denied: "Der Browser hat keinen Zugriff auf Kamera oder Mikrofon erlaubt",
  camera_missing: "Keine Kamera gefunden",
  connect_failed: "Verbindung zum Anruf fehlgeschlagen",
  call_full: "Im Anruf sind bereits 6 Teilnehmer",
  notif_invite: "Einladung zum Videoanruf: {caller}",
  notif_missed: "Verpasster Videoanruf von {caller}",
  participant_declined: "Abgelehnt",
  participant_no_answer: "Nicht angenommen",
};

const EN: VideoCallTexts = {
  call: "Video call",
  call_with_gmed: "Video call with GMED",
  answer: "Answer",
  decline: "Decline",
  mic: "Microphone",
  camera: "Camera",
  screen: "Screen",
  mic_off: "Microphone off",
  camera_off: "Camera off",
  devices: "Devices",
  enable_audio: "Turn on sound",
  expand: "Enlarge",
  collapse: "Minimise",
  leave: "Leave",
  end_for_all: "End for everyone",
  sharing: "You are sharing your screen",
  stop_sharing: "Stop sharing",
  calling: "Calling…",
  waiting_staff: "Waiting for GMED",
  enter: "Join call",
  retry: "Try again",
  you: "You",
  return: "Return to call",
  declined: "{name} declined the call",
  ended: "Call ended",
  staff_left: "GMED has left the call",
  reconnecting: "Reconnecting",
  device_denied: "The browser did not allow access to the camera or microphone",
  camera_missing: "No camera found",
  connect_failed: "Could not connect to the call",
  call_full: "The call already has 6 participants",
  notif_invite: "Video call invitation: {caller}",
  notif_missed: "Missed video call from {caller}",
  participant_declined: "Declined",
  participant_no_answer: "No answer",
};

const ES: VideoCallTexts = {
  call: "Videollamada",
  call_with_gmed: "Videollamada con GMED",
  answer: "Responder",
  decline: "Rechazar",
  mic: "Micrófono",
  camera: "Cámara",
  screen: "Pantalla",
  mic_off: "Micrófono desactivado",
  camera_off: "Cámara desactivada",
  devices: "Dispositivos",
  enable_audio: "Activar sonido",
  expand: "Ampliar",
  collapse: "Reducir",
  leave: "Salir",
  end_for_all: "Finalizar para todos",
  sharing: "Está compartiendo su pantalla",
  stop_sharing: "Dejar de compartir",
  calling: "Llamando…",
  waiting_staff: "Esperando a GMED",
  enter: "Unirse a la llamada",
  retry: "Reintentar",
  you: "Usted",
  return: "Volver a la llamada",
  declined: "{name} ha rechazado la llamada",
  ended: "Llamada finalizada",
  staff_left: "GMED ha salido de la llamada",
  reconnecting: "Restableciendo la conexión",
  device_denied: "El navegador no ha permitido el acceso a la cámara o al micrófono",
  camera_missing: "No se ha encontrado ninguna cámara",
  connect_failed: "No se ha podido conectar a la llamada",
  call_full: "La llamada ya tiene 6 participantes",
  notif_invite: "Invitación a videollamada: {caller}",
  notif_missed: "Videollamada perdida de {caller}",
  participant_declined: "Rechazado",
  participant_no_answer: "Sin respuesta",
};

const TEXTS: Record<VideoCallLang, VideoCallTexts> = { ru: RU, de: DE, en: EN, es: ES };

export function videoCallTexts(lang: VideoCallLang): VideoCallTexts {
  return TEXTS[lang] ?? TEXTS.de;
}

/** The words of the «Видеозвонки» page and the add dialog: staff only, so ru and de. */
export interface VideoCallStaffTexts {
  new_call: string;
  call_people: string;
  search: string;
  patient: string;
  not_allowed: string;
  one_patient_only: string;
  running_now: string;
  in_call: string;
  join: string;
  recent: string;
  no_calls: string;
  outgoing: string;
  incoming: string;
  outcome_open: string;
  outcome_missed: string;
  outcome_unanswered: string;
  outcome_declined: string;
  /** An answered call without a length. */
  outcome_answered: string;
  add_participant: string;
  add: string;
  too_many_people: string;
  already_invited: string;
  not_present: string;
  /** `{names}`: people already in the call who block the add. */
  cannot_add: string;
  /** «Позвонить ещё раз» next to a person who declined or did not answer. */
  ring_again: string;
}

const STAFF_RU: VideoCallStaffTexts = {
  new_call: "Новый звонок",
  call_people: "Позвонить",
  search: "Поиск",
  patient: "Пациент",
  not_allowed: "Нельзя позвонить",
  one_patient_only: "В звонке может быть только один пациент",
  running_now: "Сейчас идёт",
  in_call: "Вы в звонке",
  join: "Присоединиться",
  recent: "Последние звонки",
  no_calls: "Звонков пока нет",
  outgoing: "Исходящий",
  incoming: "Входящий",
  outcome_open: "Идёт",
  outcome_missed: "Пропущен",
  outcome_unanswered: "Без ответа",
  outcome_declined: "Отклонён",
  outcome_answered: "Состоялся",
  add_participant: "Добавить участника",
  add: "Добавить",
  too_many_people: "Не больше пяти человек",
  already_invited: "Уже в звонке",
  not_present: "Сначала войдите в звонок",
  cannot_add: "Нельзя добавить, пока в звонке: {names}",
  ring_again: "Позвонить ещё раз",
};

const STAFF_DE: VideoCallStaffTexts = {
  new_call: "Neuer Anruf",
  call_people: "Anrufen",
  search: "Suche",
  patient: "Patient",
  not_allowed: "Anruf nicht möglich",
  one_patient_only: "Im Anruf kann nur ein Patient sein",
  running_now: "Läuft gerade",
  in_call: "Sie sind im Anruf",
  join: "Beitreten",
  recent: "Letzte Anrufe",
  no_calls: "Noch keine Anrufe",
  outgoing: "Ausgehend",
  incoming: "Eingehend",
  outcome_open: "Läuft",
  outcome_missed: "Verpasst",
  outcome_unanswered: "Nicht angenommen",
  outcome_declined: "Abgelehnt",
  outcome_answered: "Stattgefunden",
  add_participant: "Teilnehmer hinzufügen",
  add: "Hinzufügen",
  too_many_people: "Höchstens fünf Personen",
  already_invited: "Bereits im Anruf",
  not_present: "Treten Sie zuerst dem Anruf bei",
  cannot_add: "Nicht möglich, solange im Anruf: {names}",
  ring_again: "Erneut anrufen",
};

export function videoCallStaffTexts(lang: "ru" | "de"): VideoCallStaffTexts {
  return lang === "ru" ? STAFF_RU : STAFF_DE;
}

/** Fills `{name}` / `{caller}` placeholders. */
export function fillVideoCallText(template: string, values: Record<string, string>): string {
  return template.replace(/\{(\w+)\}/g, (match, key: string) => values[key] ?? match);
}
