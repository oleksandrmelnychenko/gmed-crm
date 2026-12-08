/**
 * Import of an already signed framework contract from its scan: the scan is
 * uploaded as a document, its signature is confirmed, and the contract is set
 * to "signed" — separate requests, any of which may fail.
 */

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
      const uploaded = await steps.upload(patientId, file);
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
