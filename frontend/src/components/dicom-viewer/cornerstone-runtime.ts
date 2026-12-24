// The imaging libraries are large and only needed once a study is opened, so they are
// loaded on demand and initialised exactly once per page.

import { fetchImageFile, pictureOnly, withoutCharacterSet } from "./image-source";
import { rulerScaleOf, type RulerScale } from "./ruler-scale";
import { normalOf, type SlicePlane, type Vector } from "./slice-geometry";

type RequestHeaders = Record<string, string>;
type HeaderProvider = () => Promise<RequestHeaders> | RequestHeaders;

export interface DicomRuntime {
  core: typeof import("@cornerstonejs/core");
  tools: typeof import("@cornerstonejs/tools");
  /** The ruler scale of an image that is loaded. */
  scaleOf: (imageId: string) => RulerScale | null;
  /** Where a loaded slice lies in the body; null for X-rays, photos and the like. */
  planeOf: (imageId: string) => SlicePlane | null;
  infoOf: (imageId: string) => ImageInfo | null;
  /** Drops what was read from the files. */
  forgetImages: () => void;
}

export interface ImageInfo {
  series: number | null;
  image: number | null;
  /** Day and time as the scanner wrote them. */
  taken: string | null;
  position: number | null;
  thickness: number | null;
  /** Milliseconds from one picture of a film to the next. */
  frameTime: number | null;
  rows: number;
  columns: number;
}

const MAX_DECODE_WORKERS = 4;

let headerProvider: HeaderProvider = () => ({});
let runtime: Promise<DicomRuntime> | null = null;

/** Image requests carry the same sign-in headers as every other API call. */
export function setDicomRequestHeaders(provider: HeaderProvider) {
  headerProvider = provider;
}

async function initialise(): Promise<DicomRuntime> {
  const [core, tools, loader, { Enums, utilities }, parser] = await Promise.all([
    import("@cornerstonejs/core"),
    import("@cornerstonejs/tools"),
    import("@cornerstonejs/dicom-image-loader"),
    import("@cornerstonejs/metadata"),
    import("dicom-parser"),
  ]);
  await core.init();
  // The loader keeps every file it read, pictures included, until told otherwise.
  const releaseFiles = (imageId?: string) =>
    utilities.clearTypedCacheData(Enums.MetadataModules.NATURALIZED, imageId);
  // Decoded images of one long series; the library's own limit is larger than a phone has.
  core.cache.setMaxCacheSize((navigator.maxTouchPoints > 0 && window.innerWidth < 1024 ? 384 : 1024) * 1024 * 1024);
  loader.init({
    maxWebWorkers: Math.max(1, Math.min(MAX_DECODE_WORKERS, Math.floor((navigator.hardwareConcurrency || 2) / 2))),
    beforeSend: async () => headerProvider(),
  });
  // The files are fetched and prepared here; the library only decodes them.
  const natural = Enums.MetadataModules.NATURALIZED;
  const arriving = new Map<string, Promise<void>>();
  const readFile = async (fileId: string) => {
    const bytes = await fetchImageFile(fileId.slice(fileId.indexOf(":") + 1), headerProvider);
    try {
      await utilities.addDicomPart10Instance(fileId, withoutCharacterSet(parser, bytes));
    } catch (error) {
      const picture = pictureOnly(parser, bytes);
      if (!picture) throw error;
      releaseFiles(fileId);
      await utilities.addDicomPart10Instance(fileId, picture);
    }
  };
  core.imageLoader.registerImageLoader("wadouri", (imageId, options) => {
    // The pictures of a film share one file.
    const fileId = imageId.replace(/[?&]frame=\d+$/, "");
    const promise = (async () => {
      if (!core.metaData.get(natural, imageId)) {
        let file = arriving.get(fileId);
        if (!file) {
          file = readFile(fileId).finally(() => arriving.delete(fileId));
          arriving.set(fileId, file);
        }
        await file;
      }
      return loader.wadouri.loadImageFromNaturalizedMetadata(imageId, options).promise;
    })();
    // The only trace of why a picture stays black; the file itself is never written out.
    promise.catch((error: unknown) => console.warn("Medical image not shown:", error instanceof Error ? error.message : "unreadable file"));
    return { promise: promise as Promise<import("@cornerstonejs/core").Types.IImage> };
  });
  await tools.init();
  // A ruler and an angle, nothing more on purpose: this is no diagnostic program.
  for (const tool of [tools.WindowLevelTool, tools.PanTool, tools.ZoomTool, tools.LengthTool, tools.AngleTool]) {
    tools.addTool(tool);
  }
  const styles = tools.annotation.config.style.getDefaultToolStyles();
  tools.annotation.config.style.setDefaultToolStyles({
    ...styles,
    global: {
      ...styles.global,
      color: "rgb(255, 214, 10)",
      colorHighlighted: "rgb(255, 255, 255)",
      colorSelected: "rgb(255, 214, 10)",
      lineWidth: "2",
      textBoxColor: "rgb(255, 255, 255)",
      textBoxColorHighlighted: "rgb(255, 255, 255)",
      textBoxColorSelected: "rgb(255, 255, 255)",
      textBoxBackground: "rgba(0, 0, 0, 0.7)",
      textBoxFontSize: "14px",
    },
  });
  // The file's own fields; present once the image is loaded.
  const headerOf = (imageId: string) => core.metaData.get("instance", imageId) as Record<string, unknown> | undefined;
  const readScale = (imageId: string) => {
    const header = headerOf(imageId);
    return header ? rulerScaleOf(header) : null;
  };
  const vector = (values: ArrayLike<unknown> | null | undefined): Vector | null => {
    const [x, y, z] = Array.from(values ?? [], Number);
    return [x, y, z].every(Number.isFinite) ? [x, y, z] : null;
  };
  const readPlane = (imageId: string): SlicePlane | null => {
    const plane = core.metaData.get("imagePlaneModule", imageId);
    const origin = vector(plane?.imagePositionPatient);
    const across = vector(plane?.rowCosines);
    const down = vector(plane?.columnCosines);
    if (!origin || !across || !down || !plane.frameOfReferenceUID || plane.usingDefaultValues) return null;
    return {
      frame: plane.frameOfReferenceUID,
      origin,
      across,
      down,
      width: plane.columns * plane.columnPixelSpacing,
      height: plane.rows * plane.rowPixelSpacing,
    };
  };
  const readInfo = (imageId: string): ImageInfo | null => {
    const header = headerOf(imageId);
    if (!header) return null;
    const number = (name: string) => {
      const value = Number.parseFloat(String(header[name] ?? ""));
      return Number.isFinite(value) ? value : null;
    };
    const first = (...names: string[]) => names.map((name) => String(header[name] ?? "").trim()).find(Boolean) ?? "";
    const day = /^(\d{4})(\d{2})(\d{2})/.exec(first("AcquisitionDate", "SeriesDate", "StudyDate"));
    const time = /^(\d{2})(\d{2})/.exec(first("AcquisitionTime", "SeriesTime", "StudyTime"));
    const rate = number("RecommendedDisplayFrameRate") || number("CineRate");
    const plane = readPlane(imageId);
    // Along the axis of the body the series runs through.
    const normal = plane && normalOf(plane).map(Math.abs);
    return {
      series: number("SeriesNumber"),
      image: number("InstanceNumber"),
      taken: day ? `${day[3]}.${day[2]}.${day[1]}${time ? ` ${time[1]}:${time[2]}` : ""}` : null,
      position: number("SliceLocation") ?? (plane && normal ? plane.origin[normal.indexOf(Math.max(...normal))] : null),
      thickness: number("SliceThickness"),
      frameTime: number("FrameTime") ?? (rate ? 1000 / rate : null),
      rows: number("Rows") ?? 0,
      columns: number("Columns") ?? 0,
    };
  };
  // The library lets go of a file's fields while its image is still in use, so
  // the few numbers the viewer needs are kept from the moment the image arrives.
  const facts = new Map<string, { scale: RulerScale | null; plane: SlicePlane | null; info: ImageInfo | null }>();
  const factsOf = (imageId: string) => {
    const known = facts.get(imageId);
    if (known || !headerOf(imageId)) return known;
    const read = { scale: readScale(imageId), plane: readPlane(imageId), info: readInfo(imageId) };
    facts.set(imageId, read);
    return read;
  };
  core.eventTarget.addEventListener(core.Enums.Events.IMAGE_LOADED, (event: Event) => {
    const imageId = (event as CustomEvent<{ image?: { imageId?: string } }>).detail?.image?.imageId;
    if (imageId) factsOf(imageId);
  });
  core.eventTarget.addEventListener(core.Enums.Events.IMAGE_CACHE_IMAGE_REMOVED, (event: Event) => {
    const imageId = (event as CustomEvent<{ imageId?: string }>).detail?.imageId;
    // The pictures of a film share one file.
    if (imageId && !imageId.includes("frame=")) releaseFiles(imageId);
  });
  return {
    core,
    tools,
    scaleOf: (imageId) => factsOf(imageId)?.scale ?? null,
    planeOf: (imageId) => factsOf(imageId)?.plane ?? null,
    infoOf: (imageId) => factsOf(imageId)?.info ?? null,
    forgetImages: () => {
      facts.clear();
      releaseFiles();
    },
  };
}

export function loadDicomRuntime(): Promise<DicomRuntime> {
  runtime ??= initialise().catch((error: unknown) => {
    runtime = null;
    throw error;
  });
  return runtime;
}

/** Image address understood by the loader: a same-origin URL that returns one DICOM file. */
export function dicomImageId(url: string) {
  return `wadouri:${url}`;
}
