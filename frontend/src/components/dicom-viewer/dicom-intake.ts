// Reads what a clinic hands out — a disc folder, loose files or a ZIP — and yields the
// medical images in it one at a time, each with the header fields the server stores.
// Nothing is kept in memory beyond the file being read, so a full disc does not exhaust the tab.

export interface DicomFileMeta {
  studyUid: string;
  studyDate: string | null;
  studyDescription: string | null;
  institution: string | null;
  seriesUid: string;
  seriesNumber: number | null;
  seriesDescription: string | null;
  modality: string | null;
  bodyPart: string | null;
  sopUid: string;
  instanceNumber: number | null;
  patientBirthDate: string | null;
}

export interface DicomIntakeItem {
  blob: Blob;
  meta: DicomFileMeta;
}

export interface DicomIntakeProgress {
  /** Share of the chosen files already read, 0..1. */
  read: number;
  /** Files that are not medical images (viewer programs, indexes, documents). */
  skipped: number;
  /** Images above the size one upload accepts. */
  tooLarge: number;
}

const DICOM_MAGIC_OFFSET = 128;
const ZIP_READ_CHUNK = 1024 * 1024;
const UID_PATTERN = /^[0-9.]{1,64}$/;

function hasDicomMagic(bytes: Uint8Array) {
  return (
    bytes.length >= DICOM_MAGIC_OFFSET + 4 &&
    bytes[DICOM_MAGIC_OFFSET] === 0x44 &&
    bytes[DICOM_MAGIC_OFFSET + 1] === 0x49 &&
    bytes[DICOM_MAGIC_OFFSET + 2] === 0x43 &&
    bytes[DICOM_MAGIC_OFFSET + 3] === 0x4d
  );
}

function isZip(file: File, head: Uint8Array) {
  return (
    head.length >= 4 && head[0] === 0x50 && head[1] === 0x4b && head[2] === 0x03 && head[3] === 0x04
  ) || file.name.toLowerCase().endsWith(".zip");
}

function textEncodingOf(characterSet: string | undefined) {
  const value = (characterSet ?? "").toUpperCase();
  if (value.includes("ISO_IR 192")) return "utf-8";
  if (value.includes("ISO_IR 144")) return "iso-8859-5";
  if (value.includes("ISO_IR 101")) return "iso-8859-2";
  return "windows-1252";
}

type DicomParser = typeof import("dicom-parser");
type DataSet = ReturnType<DicomParser["parseDicom"]>;

function readText(dataSet: DataSet, tag: string, decoder: TextDecoder): string | null {
  const element = dataSet.elements[tag];
  if (!element || element.length <= 0) return null;
  const raw = dataSet.byteArray.subarray(element.dataOffset, element.dataOffset + element.length);
  // eslint-disable-next-line no-control-regex -- DICOM pads text values with NUL or spaces
  const text = decoder.decode(raw).replace(/\u0000/g, "").trim();
  return text || null;
}

function readInteger(dataSet: DataSet, tag: string): number | null {
  const value = Number.parseInt(dataSet.string(tag) ?? "", 10);
  return Number.isFinite(value) && Math.abs(value) < 2_000_000_000 ? value : null;
}

function readUid(dataSet: DataSet, tag: string): string | null {
  const value = (dataSet.string(tag) ?? "").trim();
  return UID_PATTERN.test(value) ? value : null;
}

/** Header of one image, or `null` when the file is not a storable image. */
const PDF_SOP_CLASS = "1.2.840.10008.5.1.4.1.1.104.1";
/** Pixel data, also as floating-point numbers. */
const PIXEL_TAGS = ["x7fe00010", "x7fe00008", "x7fe00009"];

export function readDicomMeta(parser: DicomParser, bytes: Uint8Array): DicomFileMeta | null {
  if (!hasDicomMagic(bytes)) return null;
  let dataSet: DataSet;
  try {
    dataSet = parser.parseDicom(bytes, { untilTag: "x7fe00010" });
  } catch {
    return null;
  }
  const studyUid = readUid(dataSet, "x0020000d");
  const seriesUid = readUid(dataSet, "x0020000e");
  const sopUid = readUid(dataSet, "x00080018");
  // A disc index (DICOMDIR) carries the marker but no examination of its own.
  if (!studyUid || !seriesUid || !sopUid) return null;
  // Discs also carry measurements, print layouts and the like without any picture;
  // of these only a report as PDF can be shown.
  const report = dataSet.string("x00080016")?.trim() === PDF_SOP_CLASS && Boolean(dataSet.elements.x00420011);
  if (!report && !PIXEL_TAGS.some((tag) => dataSet.elements[tag])) return null;
  let decoder: TextDecoder;
  try {
    decoder = new TextDecoder(textEncodingOf(dataSet.string("x00080005")));
  } catch {
    decoder = new TextDecoder("windows-1252");
  }
  return {
    studyUid,
    studyDate: dataSet.string("x00080020")?.trim() || null,
    studyDescription: readText(dataSet, "x00081030", decoder),
    institution: readText(dataSet, "x00080080", decoder),
    seriesUid,
    seriesNumber: readInteger(dataSet, "x00200011"),
    seriesDescription: (report ? readText(dataSet, "x00420010", decoder) : null) ?? readText(dataSet, "x0008103e", decoder),
    modality: report ? "DOC" : dataSet.string("x00080060")?.trim() || null,
    bodyPart: readText(dataSet, "x00180015", decoder),
    sopUid,
    instanceNumber: readInteger(dataSet, "x00200013"),
    patientBirthDate: dataSet.string("x00100030")?.trim() || null,
  };
}

/** The PDF inside a stored report. */
export async function pdfOfDicom(bytes: Uint8Array): Promise<ArrayBuffer | null> {
  const parser = await import("dicom-parser");
  const element = parser.parseDicom(bytes).elements.x00420011;
  if (!element) return null;
  const pdf = bytes.slice(element.dataOffset, element.dataOffset + element.length);
  return String.fromCharCode(...pdf.subarray(0, 4)) === "%PDF" ? pdf.buffer : null;
}

async function* readZip(
  file: File,
  maxFileBytes: number,
  onInput: (bytes: number) => void,
  count: { skipped: number; tooLarge: number },
): AsyncGenerator<Uint8Array> {
  const { Unzip, UnzipInflate } = await import("fflate");
  let ready: Uint8Array[] = [];
  let failure: unknown = null;
  const unzip = new Unzip((entry) => {
    if (entry.name.endsWith("/")) return;
    if ((entry.originalSize ?? 0) > maxFileBytes) {
      count.tooLarge += 1;
      return;
    }
    const parts: Uint8Array[] = [];
    let size = 0;
    let dropped = false;
    entry.ondata = (error, chunk, final) => {
      if (error) {
        failure = error;
        return;
      }
      if (!dropped) {
        size += chunk.length;
        if (size > maxFileBytes) {
          dropped = true;
          parts.length = 0;
          count.tooLarge += 1;
        } else {
          parts.push(chunk);
        }
      }
      if (!final || dropped) return;
      const whole = new Uint8Array(size);
      let offset = 0;
      for (const part of parts) {
        whole.set(part, offset);
        offset += part.length;
      }
      ready.push(whole);
    };
    entry.start();
  });
  unzip.register(UnzipInflate);

  for (let offset = 0; offset < file.size || offset === 0; offset += ZIP_READ_CHUNK) {
    const chunk = new Uint8Array(await file.slice(offset, offset + ZIP_READ_CHUNK).arrayBuffer());
    const last = offset + ZIP_READ_CHUNK >= file.size;
    unzip.push(chunk, last);
    if (failure) throw failure;
    onInput(chunk.length);
    const batch = ready;
    ready = [];
    for (const bytes of batch) yield bytes;
    if (last) break;
  }
}

/**
 * Walks the chosen files and yields every storable image.
 * `progress` is updated in place while the generator runs.
 */
export async function* readDicomFiles(
  files: readonly File[],
  maxFileBytes: number,
  progress: DicomIntakeProgress,
  onProgress: () => void,
): AsyncGenerator<DicomIntakeItem> {
  const parser = await import("dicom-parser");
  const total = files.reduce((sum, file) => sum + file.size, 0) || 1;
  let consumed = 0;
  const advance = (bytes: number) => {
    consumed += bytes;
    progress.read = Math.min(1, consumed / total);
    onProgress();
  };

  for (const file of files) {
    const head = new Uint8Array(await file.slice(0, DICOM_MAGIC_OFFSET + 4).arrayBuffer());
    if (isZip(file, head)) {
      for await (const bytes of readZip(file, maxFileBytes, advance, progress)) {
        const meta = readDicomMeta(parser, bytes);
        if (meta) yield { blob: new Blob([bytes as BlobPart]), meta };
        else progress.skipped += 1;
      }
      continue;
    }
    if (!hasDicomMagic(head)) {
      progress.skipped += 1;
    } else if (file.size > maxFileBytes) {
      progress.tooLarge += 1;
    } else {
      const meta = readDicomMeta(parser, new Uint8Array(await file.arrayBuffer()));
      if (meta) yield { blob: file, meta };
      else progress.skipped += 1;
    }
    advance(file.size);
  }
}

interface FileSystemEntryLike {
  isFile: boolean;
  isDirectory: boolean;
  file?: (resolve: (file: File) => void, reject: (error: unknown) => void) => void;
  createReader?: () => {
    readEntries: (resolve: (entries: FileSystemEntryLike[]) => void, reject: (error: unknown) => void) => void;
  };
}

async function collectEntry(entry: FileSystemEntryLike, into: File[]) {
  if (entry.isFile && entry.file) {
    into.push(await new Promise<File>((resolve, reject) => entry.file?.(resolve, reject)));
    return;
  }
  if (!entry.isDirectory || !entry.createReader) return;
  const reader = entry.createReader();
  for (;;) {
    const batch = await new Promise<FileSystemEntryLike[]>((resolve, reject) => reader.readEntries(resolve, reject));
    if (batch.length === 0) return;
    for (const child of batch) await collectEntry(child, into);
  }
}

/** Files of a drop, including everything inside dropped folders. */
export async function filesFromDrop(transfer: DataTransfer): Promise<File[]> {
  const entries: FileSystemEntryLike[] = [];
  for (const item of Array.from(transfer.items)) {
    const entry = (item as DataTransferItem & { webkitGetAsEntry?: () => FileSystemEntryLike | null }).webkitGetAsEntry?.();
    if (entry) entries.push(entry);
  }
  if (entries.length === 0) return Array.from(transfer.files);
  const files: File[] = [];
  for (const entry of entries) await collectEntry(entry, files);
  return files;
}
