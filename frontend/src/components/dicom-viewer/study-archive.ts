import { fetchImagingStudy, imagingInstanceUrl, imagingRequestHeaders, type ImagingScope } from "./imaging-api";

const PARALLEL = 4;

function safeName(value: string) {
  return value.normalize("NFKD").replace(/[^\p{L}\p{N}]+/gu, "_").replace(/^_+|_+$/g, "").slice(0, 60);
}

/** The original files of a study as one ZIP, as a clinic can open it. */
export async function buildStudyArchive(
  scope: ImagingScope,
  studyId: string,
  title: string,
  signal: AbortSignal,
  onProgress: (share: number) => void,
): Promise<{ blob: Blob; filename: string }> {
  const [{ Zip, ZipPassThrough }, study] = await Promise.all([
    import("fflate"),
    fetchImagingStudy(scope, studyId, signal, "download"),
  ]);
  const files = study.series.flatMap((series, index) => {
    const folder = `${String(index + 1).padStart(2, "0")}_${safeName(series.description ?? series.modality ?? "") || "series"}`;
    return series.instance_ids.map((id, at) => ({ id, name: `${folder}/${String(at + 1).padStart(5, "0")}.dcm` }));
  });
  const parts: BlobPart[] = [];
  let failure: unknown = null;
  const zip = new Zip((error, chunk) => {
    if (error) failure = error;
    else parts.push(chunk as BlobPart);
  });
  for (let start = 0; start < files.length; start += PARALLEL) {
    const headers = await imagingRequestHeaders();
    const batch = await Promise.all(files.slice(start, start + PARALLEL).map(async (file) => {
      const response = await fetch(imagingInstanceUrl(file.id), { headers, signal });
      // One missing image would pass for a complete examination.
      if (!response.ok) throw new Error(`image ${response.status}`);
      return { name: file.name, bytes: new Uint8Array(await response.arrayBuffer()) };
    }));
    for (const { name, bytes } of batch) {
      const entry = new ZipPassThrough(name);
      zip.add(entry);
      entry.push(bytes, true);
    }
    if (failure) throw failure;
    onProgress(Math.min(1, (start + batch.length) / files.length));
  }
  zip.end();
  const name = [study.study_date, safeName(title)].filter(Boolean).join("_") || "study";
  return { blob: new Blob(parts, { type: "application/zip" }), filename: `${name}.zip` };
}
