import { apiFetch, apiFetchFile } from "@/lib/api";
import type { VideoCall } from "./api";
import type { VideoCallLang } from "./texts";

export type ConferenceThread = {
  id: string;
  created_at: string;
  updated_at: string;
  members: { id: string; name: string }[];
  unread: number;
};

export type ConferenceMessage = {
  seq: number; sender_id: string; text: string; created_at: string;
  attachment_filename?: string | null; attachment_size?: number | null;
};
export type ConferencePage = { thread: ConferenceThread; messages: ConferenceMessage[]; more: boolean };

export function hasConferenceChat(call: VideoCall) {
  return call.kind === "group" || (call.kind === "appointment" && call.participants.length > 2);
}

export function listConferences(offset = 0, signal?: AbortSignal, callId?: string) {
  return apiFetch<{ items: ConferenceThread[]; next: number | null }>(
    "/video-calls/chats?offset=" + offset + (callId ? "&call_id=" + encodeURIComponent(callId) : ""), { cache: "no-store", signal },
  );
}

function chatPath(id: string) {
  return "/video-calls/" + encodeURIComponent(id) + "/chat";
}

export function loadConference(id: string, cursor: { before?: number; after?: number }, signal?: AbortSignal) {
  const query = cursor.before ? "?before=" + cursor.before : cursor.after !== undefined ? "?after=" + cursor.after : "";
  return apiFetch<ConferencePage>(chatPath(id) + query, { cache: "no-store", signal });
}

export function sendConferenceMessage(id: string, text: string, clientId: string) {
  return apiFetch(chatPath(id), { method: "POST", body: JSON.stringify({ text, client_id: clientId }) });
}

export function sendConferenceFile(id: string, file: File, text: string, clientId: string) {
  const form = new FormData();
  form.append("message", JSON.stringify({ text, client_id: clientId }));
  form.append("file", file, file.name);
  return apiFetch(chatPath(id) + "/attachments", { method: "POST", body: form, timeoutMs: 120_000 });
}

export async function loadConferenceFile(id: string, seq: number) {
  const { blob } = await apiFetchFile(chatPath(id) + "/attachments/" + seq, { timeoutMs: 120_000, cache: "no-store" });
  return blob;
}

export function readConference(id: string, seq: number) {
  return apiFetch<void>(chatPath(id) + "/read", { method: "POST", body: JSON.stringify({ seq }) });
}

export function mergeConferenceMessages(current: ConferenceMessage[], page: ConferenceMessage[]) {
  if (!page.length) return current;
  const bySeq = new Map(current.map((m) => [m.seq, m]));
  for (const message of page) bySeq.set(message.seq, message);
  return Array.from(bySeq.values()).sort((a, b) => a.seq - b.seq);
}

const strings = {
  ru: {
    attach: "Прикрепить файл", limit: "До 10 файлов, не более 20 МБ каждый.", invalid: "Проверьте название и формат файла.", uploading: "Загрузка…",
    label: "Чат конференции", groups: "Конференции", hint: "Всем участникам группы", saved: "Переписка останется в чате после звонка.", send: "Отправить",
    empty: "Здесь можно продолжить разговор и после звонка.", close: "Закрыть чат", more: "Показать ещё",
    loading: "Открываем чат…", failed: "Не удалось обновить чат", retry: "Повторить", unavailable: "Чат доступен только после входа в конференцию.",
    unsent: "Сообщение не отправлено", newMessages: "Новые сообщения", you: "Вы",
  },
  de: {
    attach: "Datei anhängen", limit: "Bis zu 10 Dateien, jeweils maximal 20 MB.", invalid: "Dateinamen und Format prüfen.", uploading: "Wird hochgeladen…",
    label: "Konferenzchat", groups: "Konferenzen", hint: "An alle Gruppenmitglieder", saved: "Der Chat bleibt nach dem Anruf erhalten.", send: "Senden",
    empty: "Sie können hier auch nach dem Anruf weiterschreiben.", close: "Chat schließen", more: "Mehr anzeigen",
    loading: "Chat wird geöffnet…", failed: "Chat konnte nicht aktualisiert werden", retry: "Erneut versuchen", unavailable: "Der Chat ist erst nach dem Beitritt verfügbar.",
    unsent: "Nachricht nicht gesendet", newMessages: "Neue Nachrichten", you: "Sie",
  },
  en: {
    attach: "Attach file", limit: "Up to 10 files, 20 MB each.", invalid: "Check the file name and format.", uploading: "Uploading…",
    label: "Conference chat", groups: "Conferences", hint: "Message everyone in the group", saved: "Messages stay in the group after the call.", send: "Send",
    empty: "You can keep chatting here after the call.", close: "Close chat", more: "Show more",
    loading: "Opening chat…", failed: "Could not refresh chat", retry: "Retry", unavailable: "Chat is only available after joining the call.",
    unsent: "Message not sent", newMessages: "New messages", you: "You",
  },
  es: {
    attach: "Adjuntar archivo", limit: "Hasta 10 archivos de 20 MB cada uno.", invalid: "Comprueba el nombre y el formato del archivo.", uploading: "Subiendo…",
    label: "Chat de la conferencia", groups: "Conferencias", hint: "Mensaje para todo el grupo", saved: "Los mensajes se conservan después de la llamada.", send: "Enviar",
    empty: "Puedes seguir escribiendo aquí después de la llamada.", close: "Cerrar chat", more: "Mostrar más",
    loading: "Abriendo el chat…", failed: "No se pudo actualizar el chat", retry: "Reintentar", unavailable: "El chat solo está disponible después de unirse a la conferencia.",
    unsent: "Mensaje no enviado", newMessages: "Mensajes nuevos", you: "Tú",
  },
};

export function conferenceTexts(lang: VideoCallLang) {
  return strings[lang];
}
