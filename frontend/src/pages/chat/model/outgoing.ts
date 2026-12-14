import { chatAttachmentMime } from "./attachments";

export function buildTextMessagePayload(
  text: string,
  clientMessageId: string,
  expiresInSeconds?: number,
  patientId?: string | null,
) {
  return {
    message: text,
    client_message_id: clientMessageId,
    ...(expiresInSeconds ? { expires_in_seconds: expiresInSeconds } : {}),
    ...(patientId ? { patient_id: patientId } : {}),
  };
}

export function buildAttachmentFormData(input: {
  file: File;
  caption: string;
  clientMessageId: string;
  expiresInSeconds?: number;
  patientId?: string | null;
}) {
  const formData = new FormData();
  formData.append("client_message_id", input.clientMessageId);
  if (input.expiresInSeconds) formData.append("expires_in_seconds", String(input.expiresInSeconds));
  if (input.patientId) formData.append("patient_id", input.patientId);
  if (input.caption) formData.append("message", input.caption);
  formData.append(
    "file",
    new Blob([input.file], { type: chatAttachmentMime(input.file.name) }),
    input.file.name,
  );
  return formData;
}
