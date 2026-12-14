import { apiFetch } from "@/lib/api";

export type MailConnection = {
  provider: "eusend";
  configured: boolean;
  reason_code: string;
  source: "database" | "environment" | "disconnected" | "none";
  sender: string | null;
  reply_to: string | null;
  key_hint: string | null;
  console_url: string | null;
};

export const fetchMailConnection = () =>
  apiFetch<MailConnection>("/mail/connection", { forceFresh: true });

export const saveMailConnection = (body: { api_key: string; sender: string; reply_to: string }) =>
  apiFetch<MailConnection>("/mail/connection", {
    method: "POST",
    body: JSON.stringify({
      ...(body.api_key.trim() ? { api_key: body.api_key.trim() } : {}),
      sender: body.sender.trim(),
      reply_to: body.reply_to.trim() || null,
    }),
  });

export const sendMailConnectionTest = (body: { to: string; language: string }) =>
  apiFetch<{ sent_to: string; message_id: string }>("/mail/connection/test", {
    method: "POST",
    body: JSON.stringify({ to: body.to.trim() || null, language: body.language }),
    timeoutMs: 60_000,
  });

export const disconnectMailConnection = () =>
  apiFetch<MailConnection>("/mail/connection/disconnect", { method: "POST" });
