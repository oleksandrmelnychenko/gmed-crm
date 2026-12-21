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
  /** The microphone's noise filter: normal / strong / off, and what is said when it cannot run. */
  noise: string;
  noise_normal: string;
  noise_strong: string;
  noise_off: string;
  noise_unavailable: string;
  enable_audio: string;
  expand: string;
  focus_tile: string;
  show_tiles: string;
  more_actions: string;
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
  appointment_changed: string;
  reconnecting: string;
  device_denied: string;
  camera_missing: string;
  /** Five minutes before the server's limit for one call. */
  ending_soon: string;
  connect_failed: string;
  call_full: string;
  appointment_outside_window: string;
  appointment_not_online: string;
  lead_no_portal_access: string;
  online: string;
  join_call_short: string;
  /** `{caller}` */
  notif_invite: string;
  /** `{caller}` */
  notif_missed: string;
  notif_patient_waiting: string;
  /** A participant who said no, next to their name. */
  participant_declined: string;
  participant_left: string;
  busy: string;
  leave_first: string;
  /** A participant rung for more than two minutes without an answer. */
  participant_no_answer: string;
  /** End-to-end encryption badge label. */
  e2ee_active: string;
  /** Shown when a browser does not support mandatory E2EE WebRTC transforms. */
  e2ee_unsupported: string;
  /** Recording controls & § 201 StGB / DSGVO Art. 9 consent prompt. */
  record: string;
  stop_recording: string;
  recording_active: string;
  recording_waiting_consent: string;
  recording_uploading: string;
  recording_saved: string;
  recording_limit: string;
  recording_consent_failed: string;
  recording_failed: string;
  recording_consent_title: string;
  recording_consent_body: string;
  recording_consent_allow: string;
  recording_consent_decline: string;
  recording_withdraw_consent: string;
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
  noise: "Подавление шума",
  noise_normal: "Обычное",
  noise_strong: "Сильное",
  noise_off: "Выключено",
  noise_unavailable: "Не работает на этом устройстве",
  enable_audio: "Включить звук",
  expand: "Развернуть",
  focus_tile: "Увеличить",
  show_tiles: "Показать все видео",
  more_actions: "Ещё",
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
  appointment_changed: "Приём изменён или отменён, звонок завершён",
  reconnecting: "Соединение восстанавливается",
  device_denied: "Браузер не дал доступ к камере или микрофону",
  camera_missing: "Камера не найдена",
  ending_soon: "Звонок скоро завершится: не дольше 4 часов",
  connect_failed: "Не удалось подключиться к звонку",
  call_full: "В звонке уже 6 участников",
  appointment_outside_window: "Звонок доступен за 15 минут до начала и в течение 60 минут после окончания приёма",
  appointment_not_online: "Для этого приёма видеозвонок недоступен",
  lead_no_portal_access: "У лида нет активного входа в кабинет",
  online: "Онлайн",
  join_call_short: "Присоединиться",
  notif_invite: "Приглашение на видеозвонок: {caller}",
  notif_missed: "Пропущенный видеозвонок от {caller}",
  notif_patient_waiting: "Пациент ожидает видеозвонок",
  participant_declined: "Отклонено",
  participant_left: "Вышел из звонка",
  busy: "Занято",
  leave_first: "Сначала выйдите из текущего звонка.",
  participant_no_answer: "Без ответа",
  e2ee_active: "E2EE",
  e2ee_unsupported: "Ваш браузер не поддерживает сквозное шифрование (E2EE) для видеозвонков",
  record: "Запись",
  stop_recording: "Остановить запись",
  recording_active: "Идёт запись",
  recording_waiting_consent: "Ожидаем согласие участников на запись…",
  recording_uploading: "Сохранение зашифрованной записи…",
  recording_saved: "Запись сохранена",
  recording_limit: "Запись остановлена и сохранена. Достигнут лимит размера файла.",
  recording_consent_failed: "Не удалось отправить ответ о согласии. Проверьте соединение и повторите попытку.",
  recording_failed: "Не удалось сохранить запись",
  recording_consent_title: "Запрос на запись звонка",
  recording_consent_body: "Сотрудник GMED запрашивает запись этого звонка (видео и звук). Запись начнётся только при согласии всех участников.",
  recording_consent_allow: "Согласен на запись",
  recording_consent_decline: "Отклонить",
  recording_withdraw_consent: "Отозвать согласие",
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
  noise: "Geräuschunterdrückung",
  noise_normal: "Normal",
  noise_strong: "Stark",
  noise_off: "Aus",
  noise_unavailable: "Funktioniert auf diesem Gerät nicht",
  enable_audio: "Ton einschalten",
  expand: "Vergrößern",
  focus_tile: "Groß anzeigen",
  show_tiles: "Alle Videos anzeigen",
  more_actions: "Mehr",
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
  appointment_changed: "Termin wurde geändert oder abgesagt, Anruf beendet",
  reconnecting: "Verbindung wird wiederhergestellt",
  device_denied: "Der Browser hat keinen Zugriff auf Kamera oder Mikrofon erlaubt",
  camera_missing: "Keine Kamera gefunden",
  ending_soon: "Der Anruf endet bald: höchstens 4 Stunden",
  connect_failed: "Verbindung zum Anruf fehlgeschlagen",
  call_full: "Im Anruf sind bereits 6 Teilnehmer",
  appointment_outside_window: "Der Anruf ist ab 15 Minuten vor Beginn bis 60 Minuten nach Ende des Termins möglich",
  appointment_not_online: "Für diesen Termin ist kein Videoanruf verfügbar",
  lead_no_portal_access: "Der Lead hat keinen aktiven Portalzugang",
  online: "Online",
  join_call_short: "Beitreten",
  notif_invite: "Einladung zum Videoanruf: {caller}",
  notif_missed: "Verpasster Videoanruf von {caller}",
  notif_patient_waiting: "Patient wartet auf den Videoanruf",
  participant_declined: "Abgelehnt",
  participant_left: "Anruf verlassen",
  busy: "Besetzt",
  leave_first: "Verlassen Sie zuerst den aktuellen Anruf.",
  participant_no_answer: "Nicht angenommen",
  e2ee_active: "E2EE",
  e2ee_unsupported: "Ihr Browser unterstützt keine Ende-zu-Ende-Verschlüsselung (E2EE) für Videoanrufe",
  record: "Aufnahme",
  stop_recording: "Aufnahme beenden",
  recording_active: "Aufnahme läuft",
  recording_waiting_consent: "Warte auf Einwilligung aller Teilnehmer …",
  recording_uploading: "Verschlüsselte Aufnahme wird gespeichert …",
  recording_saved: "Aufnahme gespeichert",
  recording_limit: "Aufnahme gestoppt und gespeichert. Die maximale Dateigröße ist erreicht.",
  recording_consent_failed: "Ihre Antwort zur Aufnahme konnte nicht übermittelt werden. Bitte prüfen Sie die Verbindung und versuchen Sie es erneut.",
  recording_failed: "Aufnahme konnte nicht gespeichert werden",
  recording_consent_title: "Anfrage zur Anrufaufnahme",
  recording_consent_body: "GMED bittet um Einwilligung zur Aufnahme dieses Anrufs (Video und Ton). Die Aufnahme startet erst nach Zustimmung aller Teilnehmer.",
  recording_consent_allow: "Einwilligen",
  recording_consent_decline: "Ablehnen",
  recording_withdraw_consent: "Einwilligung widerrufen",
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
  noise: "Noise suppression",
  noise_normal: "Normal",
  noise_strong: "Strong",
  noise_off: "Off",
  noise_unavailable: "Not working on this device",
  enable_audio: "Turn on sound",
  expand: "Enlarge",
  focus_tile: "Enlarge video",
  show_tiles: "Show all videos",
  more_actions: "More",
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
  appointment_changed: "Appointment changed or cancelled, call ended",
  reconnecting: "Reconnecting",
  device_denied: "The browser did not allow access to the camera or microphone",
  camera_missing: "No camera found",
  ending_soon: "The call will end soon: 4 hours at most",
  connect_failed: "Could not connect to the call",
  call_full: "The call already has 6 participants",
  appointment_outside_window: "The call is available from 15 minutes before the start until 60 minutes after the appointment ends",
  appointment_not_online: "Video call is not available for this appointment",
  lead_no_portal_access: "The lead has no active portal access",
  online: "Online",
  join_call_short: "Join",
  notif_invite: "Video call invitation: {caller}",
  notif_missed: "Missed video call from {caller}",
  notif_patient_waiting: "Patient is waiting for the video call",
  participant_declined: "Declined",
  participant_left: "Left the call",
  busy: "Busy",
  leave_first: "Leave the current call first.",
  participant_no_answer: "No answer",
  e2ee_active: "E2EE",
  e2ee_unsupported: "Your browser does not support end-to-end encryption (E2EE) for video calls",
  record: "Record",
  stop_recording: "Stop recording",
  recording_active: "Recording",
  recording_waiting_consent: "Waiting for all participants to consent…",
  recording_uploading: "Saving encrypted recording…",
  recording_saved: "Recording saved",
  recording_limit: "Recording stopped and saved at the file size limit.",
  recording_consent_failed: "Could not send your recording decision. Check your connection and try again.",
  recording_failed: "Could not save recording",
  recording_consent_title: "Call recording request",
  recording_consent_body: "GMED is requesting to record this call (video and audio). Recording starts only after all participants agree.",
  recording_consent_allow: "Consent to recording",
  recording_consent_decline: "Decline",
  recording_withdraw_consent: "Withdraw consent",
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
  noise: "Supresión de ruido",
  noise_normal: "Normal",
  noise_strong: "Alta",
  noise_off: "Desactivada",
  noise_unavailable: "No funciona en este dispositivo",
  enable_audio: "Activar sonido",
  expand: "Ampliar",
  focus_tile: "Ampliar vídeo",
  show_tiles: "Mostrar todos los vídeos",
  more_actions: "Más",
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
  appointment_changed: "Cita modificada o cancelada, llamada finalizada",
  reconnecting: "Restableciendo la conexión",
  device_denied: "El navegador no ha permitido el acceso a la cámara o al micrófono",
  camera_missing: "No se ha encontrado ninguna cámara",
  ending_soon: "La llamada terminará pronto: máximo 4 horas",
  connect_failed: "No se ha podido conectar a la llamada",
  call_full: "La llamada ya tiene 6 participantes",
  appointment_outside_window: "La llamada está disponible desde 15 minutos antes del inicio hasta 60 minutos después del fin de la cita",
  appointment_not_online: "La videollamada no está disponible para esta cita",
  lead_no_portal_access: "El cliente potencial no tiene acceso activo al portal",
  online: "Online",
  join_call_short: "Unirse",
  notif_invite: "Invitación a videollamada: {caller}",
  notif_missed: "Videollamada perdida de {caller}",
  notif_patient_waiting: "El paciente espera la videollamada",
  participant_declined: "Rechazado",
  participant_left: "Salió de la llamada",
  busy: "Ocupado",
  leave_first: "Sal primero de la llamada actual.",
  participant_no_answer: "Sin respuesta",
  e2ee_active: "E2EE",
  e2ee_unsupported: "Su navegador no admite el cifrado de extremo a extremo (E2EE) para videollamadas",
  record: "Grabar",
  stop_recording: "Detener grabación",
  recording_active: "Grabando",
  recording_waiting_consent: "Esperando el consentimiento de todos los participantes…",
  recording_uploading: "Guardando grabación cifrada…",
  recording_saved: "Grabación guardada",
  recording_limit: "Grabación detenida y guardada al alcanzar el límite de tamaño.",
  recording_consent_failed: "No se pudo enviar su respuesta sobre la grabación. Compruebe la conexión y vuelva a intentarlo.",
  recording_failed: "No se pudo guardar la grabación",
  recording_consent_title: "Solicitud de grabación",
  recording_consent_body: "GMED solicita grabar esta llamada (vídeo y audio). La grabación solo comienza si todos los participantes aceptan.",
  recording_consent_allow: "Aceptar grabación",
  recording_consent_decline: "Rechazar",
  recording_withdraw_consent: "Retirar consentimiento",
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
  confirm_end: string;
  end_failed: string;
  join: string;
  start_video_call: string;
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
  /** Video calls CRUD page (filters, details, notes, recordings, delete). */
  my_calls: string;
  all_calls: string;
  filter_all: string;
  filter_with_recording: string;
  search_calls_placeholder: string;
  open_details: string;
  call_again: string;
  delete_call: string;
  delete_call_confirm: string;
  show_more: string;
  call_deleted: string;
  call_details: string;
  call_title: string;
  call_title_placeholder: string;
  call_notes: string;
  call_notes_placeholder: string;
  /** The notes window during a call. */
  notes: string;
  saving: string;
  not_saved: string;
  notes_load_failed: string;
  personal_notes: string;
  /** The notes of a patient call: the selected text goes into a section of the medical record. */
  record_to: string;
  record_added: string;
  record_failed: string;
  record_entries: string;
  patient_card: string;
  record_complaints: string;
  record_anamnese_aktuelle: string;
  record_diagnosis: string;
  record_anamnese_vorgeschichte: string;
  record_anamnese_familie: string;
  record_anamnese_sozial: string;
  record_anamnese_vegetative: string;
  close: string;
  save: string;
  saved: string;
  cancel: string;
  recordings: string;
  no_recordings: string;
  play_recording: string;
  playback_loading: string;
  playback_failed: string;
  delete_recording: string;
  delete_recording_confirm: string;
  recording_deleted: string;
  consent_confirmed: string;
  participants_timeline: string;
  has_recording: string;
  has_notes: string;
  no_download_notice: string;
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
  end_failed: "Не удалось завершить звонок для всех. Попробуйте ещё раз.",
  confirm_end: "Все участники будут отключены. Чат и история сохранятся.",
  join: "Присоединиться",
  start_video_call: "Начать видеозвонок",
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
  my_calls: "Мои звонки",
  all_calls: "Все звонки",
  filter_all: "Все статусы",
  filter_with_recording: "С записью",
  search_calls_placeholder: "Поиск по участнику или теме…",
  open_details: "Открыть",
  call_again: "Перезвонить",
  delete_call: "Удалить звонок",
  delete_call_confirm: "Удалить звонок навсегда вместе с записью, чатом и заметками?",
  show_more: "Показать ещё",
  call_deleted: "Звонок удалён",
  call_details: "Карточка звонка",
  call_title: "Тема звонка",
  call_title_placeholder: "Например: Консультация по документам",
  call_notes: "Заметки по звонку",
  call_notes_placeholder: "Краткие итоги, договорённости…",
  notes: "Заметки",
  saving: "Сохраняется…",
  not_saved: "Не сохранено",
  notes_load_failed: "Не удалось загрузить заметки",
  personal_notes: "Заметки видны только вам",
  record_to: "Выделенное в карту",
  record_added: "Добавлено в карту: {section}",
  record_failed: "Не удалось добавить в карту",
  record_entries: "Записано в карту пациента",
  patient_card: "Карта пациента",
  record_complaints: "Жалобы",
  record_anamnese_aktuelle: "Анамнез",
  record_diagnosis: "Диагноз",
  record_anamnese_vorgeschichte: "Предыстория",
  record_anamnese_familie: "Семейный анамнез",
  record_anamnese_sozial: "Социальный анамнез",
  record_anamnese_vegetative: "Вегетативный анамнез",
  close: "Закрыть",
  save: "Сохранить",
  saved: "Сохранено",
  cancel: "Отмена",
  recordings: "Записи звонка",
  no_recordings: "Записей нет",
  play_recording: "Воспроизвести",
  playback_loading: "Расшифровка и загрузка записи…",
  playback_failed: "Не удалось воспроизвести запись",
  delete_recording: "Удалить запись",
  delete_recording_confirm: "Удалить эту зашифрованную запись навсегда?",
  recording_deleted: "Запись удалена",
  consent_confirmed: "Согласие подтверждено ({count})",
  participants_timeline: "Участники и подключения",
  has_recording: "Запись",
  has_notes: "Заметка",
  no_download_notice: "Запись зашифрована (AES-256-GCM) и доступна только для просмотра внутри GMED",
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
  end_failed: "Der Anruf konnte nicht für alle beendet werden. Bitte erneut versuchen.",
  confirm_end: "Alle Teilnehmenden werden getrennt. Chat und Verlauf bleiben erhalten.",
  join: "Beitreten",
  start_video_call: "Videoanruf starten",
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
  my_calls: "Meine Anrufe",
  all_calls: "Alle Anrufe",
  filter_all: "Alle Status",
  filter_with_recording: "Mit Aufnahme",
  search_calls_placeholder: "Nach Teilnehmer oder Thema suchen …",
  open_details: "Öffnen",
  call_again: "Erneut anrufen",
  delete_call: "Anruf löschen",
  delete_call_confirm: "Anruf mit Aufnahme, Chat und Notizen endgültig löschen?",
  show_more: "Mehr anzeigen",
  call_deleted: "Anruf gelöscht",
  call_details: "Anrufdetails",
  call_title: "Thema des Anrufs",
  call_title_placeholder: "z. B. Besprechung der Unterlagen",
  call_notes: "Notizen zum Anruf",
  call_notes_placeholder: "Zusammenfassung, Vereinbarungen …",
  notes: "Notizen",
  saving: "Wird gespeichert …",
  not_saved: "Nicht gespeichert",
  notes_load_failed: "Notizen konnten nicht geladen werden",
  personal_notes: "Nur Sie sehen Ihre Notizen",
  record_to: "Markiertes in die Akte",
  record_added: "In die Akte übernommen: {section}",
  record_failed: "Übernahme in die Akte fehlgeschlagen",
  record_entries: "In die Patientenakte übernommen",
  patient_card: "Patientenakte",
  record_complaints: "Beschwerden",
  record_anamnese_aktuelle: "Anamnese",
  record_diagnosis: "Diagnose",
  record_anamnese_vorgeschichte: "Vorgeschichte",
  record_anamnese_familie: "Familienanamnese",
  record_anamnese_sozial: "Sozialanamnese",
  record_anamnese_vegetative: "Vegetative Anamnese",
  close: "Schließen",
  save: "Speichern",
  saved: "Gespeichert",
  cancel: "Abbrechen",
  recordings: "Aufnahmen",
  no_recordings: "Keine Aufnahmen vorhanden",
  play_recording: "Abspielen",
  playback_loading: "Aufnahme wird entschlüsselt und geladen …",
  playback_failed: "Aufnahme konnte nicht abgespielt werden",
  delete_recording: "Aufnahme löschen",
  delete_recording_confirm: "Diese verschlüsselte Aufnahme dauerhaft löschen?",
  recording_deleted: "Aufnahme gelöscht",
  consent_confirmed: "Einwilligung bestätigt ({count})",
  participants_timeline: "Teilnehmer und Verbindungen",
  has_recording: "Aufnahme",
  has_notes: "Notiz",
  no_download_notice: "Aufnahme ist verschlüsselt (AES-256-GCM) und nur zur Wiedergabe innerhalb von GMED verfügbar",
};

export function videoCallStaffTexts(lang: "ru" | "de"): VideoCallStaffTexts {
  return lang === "ru" ? STAFF_RU : STAFF_DE;
}

/** Fills `{name}` / `{caller}` placeholders. */
export function fillVideoCallText(template: string, values: Record<string, string>): string {
  return template.replace(/\{(\w+)\}/g, (match, key: string) => values[key] ?? match);
}
