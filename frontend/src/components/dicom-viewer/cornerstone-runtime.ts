// The imaging libraries are large and only needed once a study is opened, so they are
// loaded on demand and initialised exactly once per page.

type RequestHeaders = Record<string, string>;
type HeaderProvider = () => Promise<RequestHeaders> | RequestHeaders;

export interface DicomRuntime {
  core: typeof import("@cornerstonejs/core");
  tools: typeof import("@cornerstonejs/tools");
}

const MAX_DECODE_WORKERS = 4;

let headerProvider: HeaderProvider = () => ({});
let runtime: Promise<DicomRuntime> | null = null;

/** Image requests carry the same sign-in headers as every other API call. */
export function setDicomRequestHeaders(provider: HeaderProvider) {
  headerProvider = provider;
}

async function initialise(): Promise<DicomRuntime> {
  const [core, tools, loader] = await Promise.all([
    import("@cornerstonejs/core"),
    import("@cornerstonejs/tools"),
    import("@cornerstonejs/dicom-image-loader"),
  ]);
  await core.init();
  // Decoded images of one long series; the library's own limit is larger than a phone has.
  core.cache.setMaxCacheSize((navigator.maxTouchPoints > 0 && window.innerWidth < 1024 ? 384 : 1024) * 1024 * 1024);
  loader.init({
    maxWebWorkers: Math.max(1, Math.min(MAX_DECODE_WORKERS, Math.floor((navigator.hardwareConcurrency || 2) / 2))),
    beforeSend: async () => headerProvider(),
  });
  await tools.init();
  // Viewing only: no measuring or annotation tools are registered on purpose.
  for (const tool of [tools.WindowLevelTool, tools.PanTool, tools.ZoomTool]) {
    tools.addTool(tool);
  }
  return { core, tools };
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
