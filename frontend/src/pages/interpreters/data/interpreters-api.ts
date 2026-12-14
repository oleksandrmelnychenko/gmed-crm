import { apiFetch, downloadApiFile } from "@/lib/api";
import {
  buildInterpreterLanguagesPath,
  buildInterpreterListPath,
  buildInterpreterProfileDocumentDownloadPath,
  buildInterpreterProfileDocumentsPath,
  interpreterLanguagesToPayload,
  type InterpreterLanguageForm,
  type InterpreterLanguageRecord,
  type InterpreterListFilters,
} from "@/pages/interpreters.model";

import type {
  CreatedInterpreterUser,
  InterpreterOperations,
  InterpreterProfile,
  InterpreterRecord,
  UploadedProfileDocument,
} from "../model/types";

export async function fetchInterpreters(
  filters: InterpreterListFilters,
): Promise<InterpreterRecord[]> {
  return apiFetch<InterpreterRecord[]>(buildInterpreterListPath(filters));
}

export async function fetchInterpreterOperations(
  interpreterId: string,
): Promise<InterpreterOperations> {
  return apiFetch<InterpreterOperations>(
    `/interpreters/${interpreterId}/profile/operations`,
  );
}

export async function fetchInterpreterLanguages(
  interpreterId: string,
): Promise<InterpreterLanguageRecord[]> {
  return apiFetch<InterpreterLanguageRecord[]>(
    buildInterpreterLanguagesPath(interpreterId),
  );
}

export async function saveInterpreterProfile(
  interpreterId: string,
  profile: Record<string, unknown>,
): Promise<{ profile: InterpreterProfile }> {
  return apiFetch<{ profile: InterpreterProfile }>(
    `/interpreters/${interpreterId}/profile`,
    {
      method: "PUT",
      body: JSON.stringify(profile),
    },
  );
}

export async function saveInterpreterLanguages(
  interpreterId: string,
  languages: InterpreterLanguageForm[],
): Promise<void> {
  await apiFetch(buildInterpreterLanguagesPath(interpreterId), {
    method: "POST",
    body: JSON.stringify({
      languages: interpreterLanguagesToPayload(languages),
    }),
  });
}

export async function uploadInterpreterProfileDocument(
  interpreterId: string,
  documentKind: string,
  file: File,
): Promise<UploadedProfileDocument> {
  const formData = new FormData();
  formData.append("documentKind", documentKind);
  formData.append("file", file);
  return apiFetch<UploadedProfileDocument>(
    buildInterpreterProfileDocumentsPath(interpreterId),
    {
      method: "POST",
      body: formData,
      timeoutMs: 60_000,
    },
  );
}

export async function downloadInterpreterProfileDocument(
  interpreterId: string,
  documentId: string,
  fallbackName: string,
): Promise<void> {
  await downloadApiFile(
    buildInterpreterProfileDocumentDownloadPath(interpreterId, documentId),
    fallbackName || "interpreter-profile-document",
    { timeoutMs: 60_000 },
  );
}

export async function createStandaloneInterpreter(payload: {
  name: string;
  email: string | null;
  profile: Record<string, unknown>;
}): Promise<InterpreterRecord> {
  return apiFetch<InterpreterRecord>("/interpreters", {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

export async function createInterpreterUserAccount(payload: {
  name: string;
  email: string;
  password: string;
  role: "interpreter" | "teamlead_interpreter";
  profile: Record<string, unknown>;
}): Promise<InterpreterRecord> {
  const created = await apiFetch<CreatedInterpreterUser>("/users", {
    method: "POST",
    body: JSON.stringify({
      name: payload.name,
      email: payload.email,
      password: payload.password,
      role: payload.role,
    }),
  });
  const result = await saveInterpreterProfile(created.id, payload.profile);
  return {
    id: created.id,
    name: created.name,
    email: created.email,
    role: created.role,
    is_active: created.is_active,
    profile_source: "user",
    profile: result.profile,
    profile_updated_at: null,
  };
}
