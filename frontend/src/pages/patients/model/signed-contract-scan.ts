/**
 * Import of an already signed framework contract from its scan: the scan is
 * uploaded as a document, its signature is confirmed, and the contract is set
 * to "signed" — separate requests, any of which may fail.
 */

import { isLocalizedApiError } from "@/lib/api";

/** The file types the scan field offers (`accept` of the picker). */
export const SIGNED_CONTRACT_SCAN_ACCEPT = "application/pdf,image/jpeg,image/png,image/webp";
const SIGNED_CONTRACT_SCAN_TYPES = SIGNED_CONTRACT_SCAN_ACCEPT.split(",");
const SIGNED_CONTRACT_SCAN_EXTENSIONS = [".pdf", ".jpg", ".jpeg", ".png", ".webp"];

/**
 * Whether a picked file is one the scan field offers (QA T6-05): checked
 * before anything is created, so a refused file leaves no draft contract.
 * A file the browser gives no type keeps the check by its extension.
 */
export function isAcceptedSignedContractScan(file: { name: string; type: string }): boolean {
  const type = file.type.trim().toLowerCase();
  if (type) return SIGNED_CONTRACT_SCAN_TYPES.includes(type);
  const name = file.name.trim().toLowerCase();
  return SIGNED_CONTRACT_SCAN_EXTENSIONS.some((extension) => name.endsWith(extension));
}

type ScanKind = "pdf" | "png" | "jpeg" | "webp";

/** The kind a file's type (else its extension) promises, as the server reads it. */
function expectedScanKind(file: { name: string; type: string }): ScanKind | null {
  const type = file.type.trim().toLowerCase();
  const name = file.name.trim().toLowerCase();
  if (type === "application/pdf" || name.endsWith(".pdf")) return "pdf";
  if (type === "image/png" || name.endsWith(".png")) return "png";
  if (type === "image/jpeg" || name.endsWith(".jpg") || name.endsWith(".jpeg")) return "jpeg";
  if (type === "image/webp" || name.endsWith(".webp")) return "webp";
  return null;
}

/** The kind the first bytes show (the server's `sniff_magic_kind`, file_sniff.rs). */
function sniffScanKind(bytes: Uint8Array): ScanKind | null {
  const ascii = (from: number, to: number) => String.fromCharCode(...bytes.slice(from, to));
  if (bytes.length >= 5 && ascii(0, 5) === "%PDF-") return "pdf";
  const png = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  if (bytes.length >= 8 && png.every((byte, index) => bytes[index] === byte)) return "png";
  if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return "jpeg";
  if (bytes.length >= 12 && ascii(0, 4) === "RIFF" && ascii(8, 12) === "WEBP") return "webp";
  return null;
}

/**
 * Whether the file's content is what its name and type say (QA T6-05): the
 * server refuses a renamed file ("content does not match"), and the check
 * runs before the draft contract is created, so such a file leaves none.
 */
export async function signedContractScanContentMatches(file: Blob & { name: string }): Promise<boolean> {
  const expected = expectedScanKind(file);
  if (!expected) return false;
  try {
    const head = new Uint8Array(await file.slice(0, 12).arrayBuffer());
    return sniffScanKind(head) === expected;
  } catch {
    return false;
  }
}

/** The upload of the scan failed; `reason` is the error of the request. */
export class SignedContractScanUploadError extends Error {
  readonly reason: unknown;

  constructor(reason: unknown) {
    super(reason instanceof Error ? reason.message : "Scan upload failed");
    this.name = "SignedContractScanUploadError";
    this.reason = reason;
  }
}

/**
 * The text for a scan the server did not take: its translated reason, the
 * scan's own text for a refused file (422/415, the server names it in
 * English), or `null` for any other failure.
 */
export function signedContractScanRefusalText(reason: unknown, refusedFile: string): string | null {
  if (isLocalizedApiError(reason) && reason.message.trim()) return reason.message.trim();
  const status =
    reason && typeof reason === "object" && "status" in reason
      ? (reason as { status?: unknown }).status
      : undefined;
  return status === 422 || status === 415 ? refusedFile : null;
}

type SavedScan = { documentId: string; signed: boolean };

export type SignedContractScanSteps = {
  upload: (patientId: string, file: File) => Promise<{ id: string }>;
  markSigned: (documentId: string, signedAtIso: string | null) => Promise<unknown>;
};

/**
 * Saves the scan of a signed contract: uploads it once and confirms its
 * signature once. A retry with the same picked file after a later step
 * failed continues where it stopped instead of uploading the scan again.
 */
export function createSignedContractScanSaver(steps: SignedContractScanSteps) {
  const saved = new WeakMap<File, SavedScan>();
  return async function saveSignedContractScan(
    patientId: string,
    file: File,
    signedAtIso: string | null,
  ): Promise<string> {
    let scan = saved.get(file);
    if (!scan) {
      let uploaded: { id: string };
      try {
        uploaded = await steps.upload(patientId, file);
      } catch (error) {
        throw new SignedContractScanUploadError(error);
      }
      scan = { documentId: uploaded.id, signed: false };
      saved.set(file, scan);
    }
    if (!scan.signed) {
      await steps.markSigned(scan.documentId, signedAtIso);
      scan.signed = true;
    }
    return scan.documentId;
  };
}

/** The instant itself, or now when it lies ahead: nothing was signed in the future. */
export function notLaterThanNow(iso: string | null, now: Date = new Date()): string | null {
  if (!iso) return iso;
  return new Date(iso).getTime() > now.getTime() ? now.toISOString() : iso;
}

/**
 * Whether a typed signature instant lies ahead (QA T6-04). The server refuses
 * it as well (`signed_at_in_future`) and grants a clock five minutes ahead.
 */
export function isSignedAtInFuture(iso: string | null, now: Date = new Date()): boolean {
  if (!iso) return false;
  const at = new Date(iso).getTime();
  return Number.isFinite(at) && at > now.getTime() + 5 * 60 * 1000;
}

/**
 * Confirming the signature of an uploaded scan is the CEO's and the patient
 * manager's (the server's `mark-signed` rule): nobody else gets the scan field.
 */
export function canImportSignedContractScan(role: string | null | undefined): boolean {
  return role === "ceo" || role === "patient_manager";
}
