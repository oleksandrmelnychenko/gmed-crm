import { apiFetch } from "@/lib/api";

import { normalizeIdentityRecognition } from "../model/identity-recognition-result";

const IDENTITY_RECOGNITION_TIMEOUT_MS = 90_000;

export async function recognizeIdentityDocument(documentId: string) {
  return normalizeIdentityRecognition(
    await apiFetch<unknown>(`/documents/${encodeURIComponent(documentId)}/identity-recognition`, {
      method: "POST",
      timeoutMs: IDENTITY_RECOGNITION_TIMEOUT_MS,
    }),
  );
}
