import {
  ApiRequestError,
  apiFetch,
  buildApiUrl,
  getAccessToken,
  getAccessTokenExpiresAtMs,
  getAccessTokenSubject,
  refreshAuthSession,
} from "@/lib/api";
import { getPortalPatientId } from "@/lib/portal-patient-context";

import { readDicomFiles, type DicomIntakeItem, type DicomIntakeProgress } from "./dicom-intake";

/** Whose images: a patient opened by staff, or the signed-in patient's own. */
export type ImagingScope = { kind: "staff"; patientId: string } | { kind: "portal" };

export interface ImagingStudy {
  id: string;
  study_date: string | null;
  description: string | null;
  institution: string | null;
  modalities: string[];
  series_count: number;
  instance_count: number;
  total_bytes: number;
  uploaded_by_patient: boolean;
  created_at: string;
  patient_visible?: boolean;
  uploaded_by_name?: string | null;
  /** What the files take on disk once packed; null while stored as uploaded. */
  stored_bytes?: number | null;
  compression_state?: "running" | "done" | "unpacking" | null;
  /** In the archive (or on the way in or out): not opened until unpacked. */
  archived?: boolean;
  /** Set while the study lies in the trash. */
  deleted_at?: string | null;
}

export interface ImagingSeries {
  id: string;
  series_number: number | null;
  modality: string | null;
  description: string | null;
  body_part: string | null;
  instance_ids: string[];
  /** Pictures of each file; more than one in a film. */
  frame_counts?: number[];
}

export interface ImagingStudyDetail {
  id: string;
  study_date: string | null;
  description: string | null;
  institution: string | null;
  series: ImagingSeries[];
}

export interface ImagingUploadState extends DicomIntakeProgress {
  stored: number;
  duplicates: number;
}

// One request stays well under the server's 25 MB limit; one image may not exceed it.
const BATCH_BYTES = 16 * 1024 * 1024;
const BATCH_FILES = 150;
export const IMAGING_MAX_FILE_BYTES = 24 * 1024 * 1024;
const UPLOAD_TIMEOUT_MS = 180_000;

function base(scope: ImagingScope) {
  return scope.kind === "staff"
    ? `/patients/${encodeURIComponent(scope.patientId)}/imaging`
    : "/me/imaging";
}

export async function fetchImagingStudies(scope: ImagingScope, signal?: AbortSignal, trash = false) {
  const result = await apiFetch<{ items: ImagingStudy[] }>(`${base(scope)}/studies${trash ? "?trash=true" : ""}`, {
    signal,
    forceFresh: true,
  });
  return result.items;
}

export function fetchImagingStudy(scope: ImagingScope, studyId: string, signal?: AbortSignal, purpose: "view" | "download" = "view") {
  return apiFetch<ImagingStudyDetail>(`${base(scope)}/studies/${encodeURIComponent(studyId)}${purpose === "download" ? "?purpose=download" : ""}`, {
    signal,
    forceFresh: true,
  });
}

export function setImagingStudyPatientVisible(patientId: string, studyId: string, visible: boolean) {
  return apiFetch<{ patient_visible: boolean }>(
    `/patients/${encodeURIComponent(patientId)}/imaging/studies/${encodeURIComponent(studyId)}/patient-visibility`,
    { method: "POST", body: JSON.stringify({ visible }) },
  );
}

function studyAction<T>(patientId: string, studyId: string, action: string) {
  return apiFetch<T>(
    `/patients/${encodeURIComponent(patientId)}/imaging/studies/${encodeURIComponent(studyId)}/${action}`,
    { method: "POST", body: JSON.stringify({}) },
  );
}

/** For good: the files are removed. */
export function deleteImagingStudy(patientId: string, studyId: string) {
  return studyAction<{ deleted: boolean }>(patientId, studyId, "delete");
}

export function trashImagingStudy(patientId: string, studyId: string) {
  return studyAction<{ in_trash: boolean }>(patientId, studyId, "trash");
}

export function restoreImagingStudy(patientId: string, studyId: string) {
  return studyAction<{ in_trash: boolean }>(patientId, studyId, "restore");
}

/** Takes the study out of the archive again; runs on the server after the answer. */
export function decompressImagingStudy(patientId: string, studyId: string) {
  return studyAction<{ compression_state: "unpacking" }>(patientId, studyId, "decompress");
}

/** Packs the stored files without loss; runs on the server after the answer. */
export function compressImagingStudy(patientId: string, studyId: string) {
  return studyAction<{ compression_state: "running" }>(patientId, studyId, "compress");
}

export function imagingInstanceUrl(instanceId: string) {
  return buildApiUrl(`/imaging/instances/${encodeURIComponent(instanceId)}/file`);
}

/** Sign-in headers for the viewer's own image requests. */
export async function imagingRequestHeaders(): Promise<Record<string, string>> {
  const expiresAt = getAccessTokenExpiresAtMs();
  if (expiresAt !== null && expiresAt - Date.now() < 60_000) {
    await refreshAuthSession().catch(() => undefined);
  }
  const token = getAccessToken();
  const headers: Record<string, string> = {};
  if (token) headers.Authorization = `Bearer ${token}`;
  const patientId = getPortalPatientId(getAccessTokenSubject(token));
  if (patientId) headers["X-Patient-Id"] = patientId;
  return headers;
}

async function sendBatch(scope: ImagingScope, items: DicomIntakeItem[], signal: AbortSignal) {
  const first = items[0].meta;
  const form = new FormData();
  form.append(
    "meta",
    JSON.stringify({
      study: {
        uid: first.studyUid,
        date: first.studyDate,
        description: first.studyDescription,
        institution: first.institution,
      },
      items: items.map((item, index) => ({
        part: `f${index}`,
        series_uid: item.meta.seriesUid,
        series_number: item.meta.seriesNumber,
        series_description: item.meta.seriesDescription,
        modality: item.meta.modality,
        body_part: item.meta.bodyPart,
        sop_uid: item.meta.sopUid,
        instance_number: item.meta.instanceNumber,
      })),
    }),
  );
  items.forEach((item, index) => form.append(`f${index}`, item.blob, `f${index}`));
  return apiFetch<{ stored: number; duplicates: number }>(`${base(scope)}/upload`, {
    method: "POST",
    body: form,
    signal,
    timeoutMs: UPLOAD_TIMEOUT_MS,
    skipDedupe: true,
  });
}

/** A short break of the connection must not end the upload of a whole disc. */
async function sendBatchPatiently(scope: ImagingScope, items: DicomIntakeItem[], signal: AbortSignal) {
  for (const pause of [1_000, 4_000]) {
    try {
      return await sendBatch(scope, items, signal);
    } catch (error) {
      const status = error instanceof ApiRequestError ? error.status : undefined;
      if (signal.aborted || (status !== undefined && status < 500) || status === 507) throw error;
      await new Promise((resolve) => window.setTimeout(resolve, pause));
      if (signal.aborted) throw error;
    }
  }
  return sendBatch(scope, items, signal);
}

export interface ImagingUploadOptions {
  signal: AbortSignal;
  onState: (state: ImagingUploadState) => void;
  /** Asked before anything of that person is stored, once for every birth date on the disc. */
  confirmBirthDate?: (dicomBirthDate: string) => Promise<boolean>;
}

/**
 * Sends every image found in `files`, one examination batch at a time.
 * Images already stored are counted as duplicates, so a broken upload can simply be repeated.
 */
export async function uploadImagingFiles(
  scope: ImagingScope,
  files: readonly File[],
  { signal, onState, confirmBirthDate }: ImagingUploadOptions,
): Promise<ImagingUploadState> {
  const state: ImagingUploadState = { read: 0, skipped: 0, tooLarge: 0, stored: 0, duplicates: 0 };
  const report = () => onState({ ...state });
  const pending = new Map<string, { items: DicomIntakeItem[]; bytes: number }>();
  const birthDates = new Set<string>();

  const flush = async (studyUid: string) => {
    const batch = pending.get(studyUid);
    if (!batch || batch.items.length === 0) return;
    pending.delete(studyUid);
    const result = await sendBatchPatiently(scope, batch.items, signal);
    state.stored += result.stored;
    state.duplicates += result.duplicates;
    report();
  };

  for await (const item of readDicomFiles(files, IMAGING_MAX_FILE_BYTES, state, report)) {
    if (signal.aborted) throw new DOMException("Upload cancelled", "AbortError");
    if (item.meta.patientBirthDate && !birthDates.has(item.meta.patientBirthDate)) {
      birthDates.add(item.meta.patientBirthDate);
      const accepted = await confirmBirthDate?.(item.meta.patientBirthDate);
      if (accepted === false) throw new DOMException("Upload cancelled", "AbortError");
    }
    const key = item.meta.studyUid;
    const batch = pending.get(key) ?? { items: [], bytes: 0 };
    if (batch.items.length > 0 && batch.bytes + item.blob.size > BATCH_BYTES) {
      await flush(key);
      pending.set(key, { items: [item], bytes: item.blob.size });
    } else {
      batch.items.push(item);
      batch.bytes += item.blob.size;
      pending.set(key, batch);
      if (batch.items.length >= BATCH_FILES) await flush(key);
    }
  }
  for (const key of [...pending.keys()]) await flush(key);
  state.read = 1;
  report();
  return state;
}
