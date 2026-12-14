export const PORTAL_UPLOAD_EXTENSIONS = [
  "pdf",
  "png",
  "jpg",
  "jpeg",
  "gif",
  "webp",
  "heic",
  "heif",
  "txt",
  "csv",
  "doc",
  "docx",
  "xls",
  "xlsx",
  "dcm",
] as const;

export const PORTAL_UPLOAD_MIME_TYPES = [
  "application/pdf",
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
  "image/heic",
  "image/heif",
  "text/plain",
  "text/csv",
  "application/msword",
  "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  "application/vnd.ms-excel",
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  "application/dicom",
] as const;

export const PORTAL_UPLOAD_ACCEPT = [
  ...PORTAL_UPLOAD_MIME_TYPES,
  ...PORTAL_UPLOAD_EXTENSIONS.map((extension) => `.${extension}`),
].join(",");

export const PORTAL_UPLOAD_MAX_BYTES = 25 * 1024 * 1024;

export type PortalUploadProblem = "type" | "empty" | "size";

export function portalUploadProblem(
  file: Pick<File, "name" | "size"> & { type?: string },
): PortalUploadProblem | null {
  const dot = file.name.lastIndexOf(".");
  const extension = dot > 0 ? file.name.slice(dot + 1).trim().toLowerCase() : "";
  const normalizedMime = file.type?.split(";")[0]?.trim().toLowerCase() ?? "";
  const allowedByExtension =
    extension !== "" && (PORTAL_UPLOAD_EXTENSIONS as readonly string[]).includes(extension);
  const allowedByMimeFallback =
    dot < 0 &&
    normalizedMime !== "" &&
    (PORTAL_UPLOAD_MIME_TYPES as readonly string[]).includes(normalizedMime);
  if (!allowedByExtension && !allowedByMimeFallback) return "type";
  if (file.size <= 0) return "empty";
  if (file.size > PORTAL_UPLOAD_MAX_BYTES) return "size";
  return null;
}

export const PORTAL_UPLOAD_PROBLEM_KEYS: Record<PortalUploadProblem, string> = {
  type: "portal_upload_type_not_allowed",
  empty: "portal_upload_empty_file",
  size: "portal_upload_too_large",
};
