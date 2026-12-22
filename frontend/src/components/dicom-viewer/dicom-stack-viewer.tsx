import { useCallback, useEffect, useRef, useState } from "react";
import { Contrast, FlipHorizontal2, LoaderCircle, Maximize, Move, Pause, Play, RotateCcw, RotateCw, SunMedium, ZoomIn, ZoomOut } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

import { loadDicomRuntime, type DicomRuntime } from "./cornerstone-runtime";
import { preloadStack } from "./stack-preload";

export interface DicomViewerSeries {
  id: string;
  label: string;
  detail?: string;
  imageIds: string[];
  modality?: string | null;
}

export interface DicomViewerText {
  notForDiagnosis: string;
  loading: string;
  failed: string;
  imageFailed: string;
  series: string;
  image: string;
  brightness: string;
  pan: string;
  zoom: string;
  invert: string;
  reset: string;
  zoomIn: string;
  zoomOut: string;
  fit: string;
  rotate: string;
  flip: string;
  play: string;
  pause: string;
  loaded: string;
  window: string;
  windowFile: string;
  windowSoft: string;
  windowLung: string;
  windowBone: string;
  windowBrain: string;
}

type PrimaryTool = "brightness" | "pan" | "zoom";
type StackViewport = InstanceType<DicomRuntime["core"]["StackViewport"]>;

interface ViewerSession {
  runtime: DicomRuntime;
  /** The session's own drawing surface inside the stage. */
  element: HTMLDivElement;
  viewport: StackViewport;
  toolGroupId: string;
  resize: () => void;
  destroy: () => void;
}

function bindPrimaryTool(session: ViewerSession, primary: PrimaryTool) {
  const { tools } = session.runtime;
  const group = tools.ToolGroupManager.getToolGroup(session.toolGroupId);
  if (!group) return;
  const { MouseBindings } = tools.Enums;
  const names = {
    brightness: tools.WindowLevelTool.toolName,
    pan: tools.PanTool.toolName,
    zoom: tools.ZoomTool.toolName,
  };
  // Left button and one finger do the chosen action; the middle and right buttons always
  // pan and zoom, two fingers are handled below. The library adds new bindings to the old ones,
  // so every tool lets go of all of its own first: otherwise the left button keeps doing
  // each action that was ever chosen.
  const bindings: Record<PrimaryTool, { mouseButton?: number; numTouchPoints?: number }[]> = {
    brightness: [],
    pan: [{ mouseButton: MouseBindings.Auxiliary }],
    zoom: [{ mouseButton: MouseBindings.Secondary }],
  };
  bindings[primary].push({ mouseButton: MouseBindings.Primary }, { numTouchPoints: 1 });
  const keys = Object.keys(names) as PrimaryTool[];
  for (const key of keys) group.setToolPassive(names[key], { removeAllBindings: true });
  for (const key of keys) {
    if (bindings[key].length > 0) group.setToolActive(names[key], { bindings: bindings[key] });
  }
}

/** The window the file asks for, drawn smoothly instead of as squares when enlarged. */
function resetLook(session: ViewerSession) {
  session.viewport.resetProperties();
  session.viewport.setProperties({ interpolationType: session.runtime.core.Enums.InterpolationType.LINEAR });
}

const MIN_ZOOM = 0.5;
const MAX_ZOOM = 20;
const ZOOM_STEP = 1.25;

/** Zooms so that the spot under the pointer stays where it is; without one, around the middle. */
function zoomBy(viewport: StackViewport, factor: number, at?: [number, number]) {
  const next = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, viewport.getZoom() * factor));
  const canvas = viewport.getCanvas();
  const point = at ?? [canvas.clientWidth / 2, canvas.clientHeight / 2];
  const before = viewport.canvasToWorld(point);
  viewport.setZoom(next);
  const after = viewport.canvasToWorld(point);
  const { focalPoint, position } = viewport.getCamera();
  if (focalPoint && position) {
    const moved = (from: number[]) => from.map((value, axis) => value + before[axis] - after[axis]) as [number, number, number];
    viewport.setCamera({ focalPoint: moved(focalPoint), position: moved(position) });
  }
  viewport.render();
}

/** The usual CT windows (width, centre). */
const CT_WINDOWS = { soft: [400, 40], lung: [1500, -600], bone: [1800, 400], brain: [80, 40] } as const;
type WindowPreset = "file" | keyof typeof CT_WINDOWS;

// Each start gets its own names and its own surface: a remount can begin a new session
// before the previous one has finished closing, and closing one must not switch off the
// mouse handling of the other.
let sessionCounter = 0;

async function startSession(stage: HTMLDivElement): Promise<ViewerSession> {
  const runtime = await loadDicomRuntime();
  const { core, tools } = runtime;
  sessionCounter += 1;
  const element = document.createElement("div");
  element.style.position = "absolute";
  element.style.inset = "0";
  stage.appendChild(element);
  const key = String(sessionCounter);
  const engineId = `gmed-dicom-engine-${key}`;
  const viewportId = `gmed-dicom-viewport-${key}`;
  const toolGroupId = `gmed-dicom-tools-${key}`;

  const engine = new core.RenderingEngine(engineId);
  engine.enableElement({
    viewportId,
    element,
    type: core.Enums.ViewportType.STACK,
    defaultOptions: { background: [0, 0, 0] },
  });
  const group = tools.ToolGroupManager.createToolGroup(toolGroupId);
  if (!group) throw new Error("tool group unavailable");
  group.addTool(tools.WindowLevelTool.toolName);
  group.addTool(tools.PanTool.toolName);
  group.addTool(tools.ZoomTool.toolName, { minZoomScale: MIN_ZOOM, maxZoomScale: MAX_ZOOM });
  group.addViewport(viewportId, engineId);

  const session: ViewerSession = {
    runtime,
    element,
    viewport: engine.getViewport(viewportId) as StackViewport,
    toolGroupId,
    resize: () => engine.resize(true, true),
    destroy: () => {
      tools.ToolGroupManager.destroyToolGroup(toolGroupId);
      engine.destroy();
      element.remove();
      // Decoded images are medical data: do not keep them in memory after closing.
      core.cache.purgeCache();
    },
  };
  bindPrimaryTool(session, "pan");
  return session;
}

export function DicomStackViewer({
  series,
  text,
  className,
}: {
  series: DicomViewerSeries[];
  text: DicomViewerText;
  className?: string;
}) {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const sessionRef = useRef<ViewerSession | null>(null);
  const [status, setStatus] = useState<"loading" | "ready" | "failed">("loading");
  const [activeSeriesId, setActiveSeriesId] = useState(series[0]?.id ?? "");
  const [imageIndex, setImageIndex] = useState(0);
  const [imageFailed, setImageFailed] = useState(false);
  const [primaryTool, setPrimaryTool] = useState<PrimaryTool>("pan");
  const [inverted, setInverted] = useState(false);
  const [windowing, setWindowing] = useState<{ width: number; center: number } | null>(null);
  const [preset, setPreset] = useState<WindowPreset | null>("file");
  const [zoom, setZoom] = useState(1);
  const [loadedCount, setLoadedCount] = useState(0);
  const [waiting, setWaiting] = useState(false);
  const [playing, setPlaying] = useState(false);
  // The newest image asked for: while one is loading, the ones passed over are not queued.
  const targetRef = useRef(0);
  const movingRef = useRef(false);

  const activeSeries = series.find((item) => item.id === activeSeriesId) ?? series[0];
  const imageCount = activeSeries?.imageIds.length ?? 0;

  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    let disposed = false;
    let observer: ResizeObserver | null = null;
    let session: ViewerSession | null = null;

    const onNewImage = (event: Event) => {
      const detail = (event as CustomEvent<{ imageIdIndex?: number }>).detail;
      if (typeof detail?.imageIdIndex === "number") setImageIndex(detail.imageIdIndex);
      setImageFailed(false);
    };
    const onWindowing = (event: Event) => {
      const range = (event as CustomEvent<{ range?: { lower: number; upper: number } }>).detail?.range;
      const current = sessionRef.current;
      if (!range || !current) return;
      const { windowWidth, windowCenter } = current.runtime.core.utilities.windowLevel.toWindowLevel(range.lower, range.upper);
      setWindowing({ width: windowWidth, center: windowCenter });
    };
    // Images fetched ahead may fail too; only the one on the screen is worth a message.
    const onLoadError = (event: Event) => {
      const imageId = (event as CustomEvent<{ imageId?: string }>).detail?.imageId;
      const current = sessionRef.current?.viewport;
      if (!imageId || imageId === current?.getImageIds()[current.getCurrentImageIdIndex()]) setImageFailed(true);
    };
    const onCamera = () => {
      const current = sessionRef.current?.viewport;
      if (current) setZoom(current.getZoom());
    };
    const blockMenu = (event: Event) => event.preventDefault();

    void startSession(stage).then(
      (started) => {
        if (disposed) {
          started.destroy();
          return;
        }
        session = started;
        sessionRef.current = started;
        const { Events } = started.runtime.core.Enums;
        started.element.addEventListener(Events.STACK_NEW_IMAGE, onNewImage);
        started.element.addEventListener(Events.VOI_MODIFIED, onWindowing);
        started.element.addEventListener(Events.CAMERA_MODIFIED, onCamera);
        started.runtime.core.eventTarget.addEventListener(Events.IMAGE_LOAD_ERROR, onLoadError);
        stage.addEventListener("contextmenu", blockMenu);
        observer = new ResizeObserver(() => started.resize());
        observer.observe(stage);
        setStatus("ready");
        stage.focus({ preventScroll: true });
      },
      () => {
        if (!disposed) setStatus("failed");
      },
    );

    return () => {
      disposed = true;
      observer?.disconnect();
      stage.removeEventListener("contextmenu", blockMenu);
      if (session) {
        const { Events } = session.runtime.core.Enums;
        session.element.removeEventListener(Events.STACK_NEW_IMAGE, onNewImage);
        session.element.removeEventListener(Events.VOI_MODIFIED, onWindowing);
        session.element.removeEventListener(Events.CAMERA_MODIFIED, onCamera);
        session.runtime.core.eventTarget.removeEventListener(Events.IMAGE_LOAD_ERROR, onLoadError);
        session.destroy();
      }
      sessionRef.current = null;
    };
  }, []);

  const activeImageIds = activeSeries?.imageIds;
  useEffect(() => {
    const session = sessionRef.current;
    if (status !== "ready" || !session || !activeImageIds || activeImageIds.length === 0) return;
    let cancelled = false;
    let stopPreload = () => {};
    targetRef.current = 0;
    setImageFailed(false);
    setImageIndex(0);
    setInverted(false);
    setWindowing(null);
    setPreset("file");
    setPlaying(false);
    setLoadedCount(0);
    setWaiting(true);
    session.viewport.setStack(activeImageIds, 0).then(
      () => {
        if (cancelled) return;
        setWaiting(false);
        session.viewport.setViewPresentation({ rotation: 0, flipHorizontal: false });
        session.viewport.resetCamera();
        resetLook(session);
        session.viewport.render();
        setZoom(session.viewport.getZoom());
        stopPreload = preloadStack(session.runtime.core, activeImageIds, () => targetRef.current, setLoadedCount);
      },
      () => {
        if (cancelled) return;
        setWaiting(false);
        setImageFailed(true);
      },
    );
    return () => {
      cancelled = true;
      stopPreload();
    };
  }, [status, activeImageIds]);

  useEffect(() => {
    const session = sessionRef.current;
    if (status === "ready" && session) bindPrimaryTool(session, primaryTool);
  }, [status, primaryTool]);

  const showImage = useCallback(async (index: number) => {
    const session = sessionRef.current;
    if (!session || imageCount === 0) return;
    const next = Math.max(0, Math.min(imageCount - 1, index));
    targetRef.current = next;
    setImageIndex(next);
    if (movingRef.current) return;
    movingRef.current = true;
    const spinner = window.setTimeout(() => setWaiting(true), 200);
    try {
      let shown = -1;
      while (shown !== targetRef.current && sessionRef.current === session) {
        shown = targetRef.current;
        await session.viewport.setImageIdIndex(shown).catch(() => undefined);
      }
    } finally {
      window.clearTimeout(spinner);
      movingRef.current = false;
      setWaiting(false);
    }
  }, [imageCount]);

  // The wheel turns the pages of a series; with Ctrl, with the zoom tool or on a single
  // image it zooms towards the pointer.
  const wheelZooms = primaryTool === "zoom" || imageCount <= 1;
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage || status !== "ready") return;
    let travelled = 0;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      event.stopPropagation();
      const session = sessionRef.current;
      if (!session) return;
      const pixels = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? event.deltaY * 33 : event.deltaY;
      if (wheelZooms || event.ctrlKey || event.metaKey) {
        const box = stage.getBoundingClientRect();
        const step = Math.max(-120, Math.min(120, event.ctrlKey && Math.abs(pixels) < 40 ? pixels * 4 : pixels));
        zoomBy(session.viewport, Math.exp(-step * 0.002), [event.clientX - box.left, event.clientY - box.top]);
        return;
      }
      // A touchpad sends many small steps: they add up to one image each.
      travelled += pixels;
      const images = Math.trunc(travelled / 50);
      if (images === 0) return;
      travelled -= images * 50;
      setPlaying(false);
      void showImage(targetRef.current + Math.max(-3, Math.min(3, images)));
    };
    stage.addEventListener("wheel", onWheel, { passive: false, capture: true });
    return () => stage.removeEventListener("wheel", onWheel, { capture: true });
  }, [showImage, status, wheelZooms]);

  // Two fingers: the image grows as far as the fingers part and follows them.
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage || status !== "ready") return;
    let last: { distance: number; x: number; y: number } | null = null;
    const measure = (event: TouchEvent) => {
      const [first, second] = [event.touches[0], event.touches[1]];
      const box = stage.getBoundingClientRect();
      return {
        distance: Math.max(1, Math.hypot(first.clientX - second.clientX, first.clientY - second.clientY)),
        x: (first.clientX + second.clientX) / 2 - box.left,
        y: (first.clientY + second.clientY) / 2 - box.top,
      };
    };
    const onStart = (event: TouchEvent) => {
      if (event.touches.length !== 2) return;
      event.stopPropagation();
      last = measure(event);
    };
    const onMove = (event: TouchEvent) => {
      const session = sessionRef.current;
      if (!last || !session || event.touches.length !== 2) return;
      event.preventDefault();
      event.stopPropagation();
      const now = measure(event);
      const [panX, panY] = session.viewport.getPan();
      session.viewport.setPan([panX + now.x - last.x, panY + now.y - last.y]);
      zoomBy(session.viewport, now.distance / last.distance, [now.x, now.y]);
      last = now;
    };
    const onEnd = () => {
      last = null;
    };
    stage.addEventListener("touchstart", onStart, { capture: true });
    stage.addEventListener("touchmove", onMove, { capture: true, passive: false });
    stage.addEventListener("touchend", onEnd, { capture: true });
    stage.addEventListener("touchcancel", onEnd, { capture: true });
    return () => {
      stage.removeEventListener("touchstart", onStart, { capture: true });
      stage.removeEventListener("touchmove", onMove, { capture: true });
      stage.removeEventListener("touchend", onEnd, { capture: true });
      stage.removeEventListener("touchcancel", onEnd, { capture: true });
    };
  }, [status]);

  useEffect(() => {
    if (!playing || imageCount < 2) return;
    const timer = window.setInterval(() => {
      // Waits for a slow image instead of running past it.
      if (!movingRef.current) void showImage((targetRef.current + 1) % imageCount);
    }, 100);
    return () => window.clearInterval(timer);
  }, [imageCount, playing, showImage]);

  const withViewport = (action: (viewport: StackViewport, session: ViewerSession) => void) => {
    const session = sessionRef.current;
    if (!session || status !== "ready") return;
    action(session.viewport, session);
    session.viewport.render();
  };

  // Some X-rays are stored inverted: the button turns what is on the screen.
  const toggleInvert = () => withViewport((viewport) => {
    viewport.setProperties({ invert: !viewport.getProperties().invert });
    setInverted((current) => !current);
  });

  const turn = () => withViewport((viewport) => {
    const { rotation = 0 } = viewport.getViewPresentation();
    viewport.setViewPresentation({ rotation: (rotation + 90) % 360 });
  });

  const flip = () => withViewport((viewport) => {
    const { flipHorizontal = false } = viewport.getViewPresentation();
    viewport.setViewPresentation({ flipHorizontal: !flipHorizontal });
  });

  const fit = () => withViewport((viewport) => viewport.resetCamera());

  const choosePreset = (next: WindowPreset) => withViewport((viewport, session) => {
    const { invert } = viewport.getProperties();
    if (next === "file") {
      resetLook(session);
      viewport.setProperties({ invert });
    } else {
      const [width, center] = CT_WINDOWS[next];
      viewport.setProperties({ voiRange: session.runtime.core.utilities.windowLevel.toLowHighRange(width, center) });
    }
    setPreset(next);
  });

  const reset = () => withViewport((viewport, session) => {
    viewport.setViewPresentation({ rotation: 0, flipHorizontal: false });
    viewport.resetCamera();
    resetLook(session);
    setInverted(false);
    setPreset("file");
  });

  const toolButtons: { tool: PrimaryTool; label: string; icon: typeof Move }[] = [
    { tool: "pan", label: text.pan, icon: Move },
    { tool: "zoom", label: text.zoom, icon: ZoomIn },
    { tool: "brightness", label: text.brightness, icon: SunMedium },
  ];
  const presets: [WindowPreset, string][] = activeSeries?.modality === "CT"
    ? [["file", text.windowFile], ["soft", text.windowSoft], ["lung", text.windowLung], ["bone", text.windowBone], ["brain", text.windowBrain]]
    : [];

  return (
    <div className={cn("flex min-h-0 flex-col gap-2 lg:flex-row", className)}>
      {series.length > 1 ? (
        <nav
          aria-label={text.series}
          className="flex shrink-0 gap-1 overflow-auto lg:w-56 lg:flex-col"
        >
          {series.map((item) => (
            <button
              key={item.id}
              type="button"
              aria-pressed={item.id === activeSeries?.id}
              onClick={() => setActiveSeriesId(item.id)}
              className={cn(
                "min-w-40 rounded-lg border px-3 py-2 text-left text-sm transition-colors lg:min-w-0",
                item.id === activeSeries?.id
                  ? "border-primary bg-primary/10 text-foreground"
                  : "border-border bg-background text-muted-foreground hover:bg-muted",
              )}
            >
              <span className="block truncate font-medium text-foreground">{item.label}</span>
              {item.detail ? <span className="block truncate text-xs">{item.detail}</span> : null}
            </button>
          ))}
        </nav>
      ) : null}

      <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-2">
        <div className="flex flex-wrap items-center gap-1 max-sm:grid max-sm:grid-cols-8">
          {toolButtons.map(({ tool, label, icon: Icon }) => (
            <Button
              key={tool}
              type="button"
              size="sm"
              variant={primaryTool === tool ? "default" : "outline"}
              aria-pressed={primaryTool === tool}
              aria-label={label}
              title={label}
              className="max-sm:w-full max-sm:px-0 pointer-coarse:h-10"
              onClick={() => setPrimaryTool(tool)}
            >
              <Icon className="size-4" aria-hidden />
              <span className="max-sm:hidden">{label}</span>
            </Button>
          ))}
          <span className="mx-1 h-6 w-px bg-border max-sm:hidden" aria-hidden />
          <Button type="button" size="icon-sm" variant="outline" className="max-sm:hidden pointer-coarse:size-10" aria-label={text.zoomOut} title={text.zoomOut} onClick={() => withViewport((viewport) => zoomBy(viewport, 1 / ZOOM_STEP))}>
            <ZoomOut className="size-4" aria-hidden />
          </Button>
          <span className="w-12 text-center max-sm:hidden font-mono text-xs tabular-nums text-muted-foreground" data-testid="dicom-zoom">{Math.round(zoom * 100)} %</span>
          <Button type="button" size="icon-sm" variant="outline" className="max-sm:hidden pointer-coarse:size-10" aria-label={text.zoomIn} title={text.zoomIn} onClick={() => withViewport((viewport) => zoomBy(viewport, ZOOM_STEP))}>
            <ZoomIn className="size-4" aria-hidden />
          </Button>
          <Button type="button" size="icon-sm" variant="outline" className="max-sm:h-10 max-sm:w-full pointer-coarse:size-10" aria-label={text.fit} title={text.fit} onClick={fit}>
            <Maximize className="size-4" aria-hidden />
          </Button>
          <span className="mx-1 h-6 w-px bg-border max-sm:hidden" aria-hidden />
          <Button type="button" size="icon-sm" variant="outline" className="max-sm:h-10 max-sm:w-full pointer-coarse:size-10" aria-label={text.rotate} title={text.rotate} onClick={turn}>
            <RotateCw className="size-4" aria-hidden />
          </Button>
          <Button type="button" size="icon-sm" variant="outline" className="max-sm:h-10 max-sm:w-full pointer-coarse:size-10" aria-label={text.flip} title={text.flip} onClick={flip}>
            <FlipHorizontal2 className="size-4" aria-hidden />
          </Button>
          <Button type="button" size="icon-sm" variant={inverted ? "default" : "outline"} className="max-sm:h-10 max-sm:w-full pointer-coarse:size-10" aria-label={text.invert} title={text.invert} aria-pressed={inverted} onClick={toggleInvert}>
            <Contrast className="size-4" aria-hidden />
          </Button>
          <Button type="button" size="sm" variant="outline" className="max-sm:w-full max-sm:px-0 pointer-coarse:h-10" aria-label={text.reset} title={text.reset} onClick={reset}>
            <RotateCcw className="size-4" aria-hidden />
            <span className="max-sm:hidden">{text.reset}</span>
          </Button>
          {presets.length > 0 ? (
            <div role="group" aria-label={text.window} className="flex max-w-full gap-0.5 overflow-x-auto rounded-md bg-muted/40 p-0.5 max-sm:col-span-8 sm:ml-auto">
              {presets.map(([value, label]) => (
                <button
                  key={value}
                  type="button"
                  aria-pressed={preset === value}
                  className={cn(
                    "min-h-7 shrink-0 rounded px-2.5 text-xs text-muted-foreground transition-colors hover:text-foreground pointer-coarse:min-h-10",
                    preset === value && "bg-card font-medium text-foreground shadow-sm",
                  )}
                  onClick={() => choosePreset(value)}
                >
                  {label}
                </button>
              ))}
            </div>
          ) : null}
        </div>

        <div className="relative min-h-[320px] flex-1 overflow-hidden rounded-lg bg-black">
          <div
            ref={stageRef}
            tabIndex={0}
            role="img"
            aria-label={activeSeries?.label}
            className="absolute inset-0 touch-none outline-none"
            onPointerUp={() => {
              // Dragging the brightness leaves the chosen window.
              if (primaryTool === "brightness") setPreset(null);
            }}
            onDoubleClick={(event) => {
              const box = event.currentTarget.getBoundingClientRect();
              if (zoom > 1.05) fit();
              else withViewport((viewport) => zoomBy(viewport, 2, [event.clientX - box.left, event.clientY - box.top]));
            }}
            onKeyDown={(event) => {
              const steps: Record<string, number> = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1, PageDown: 10, PageUp: -10, Home: -imageCount, End: imageCount };
              if (event.key in steps) {
                event.preventDefault();
                setPlaying(false);
                void showImage(targetRef.current + steps[event.key]);
              } else if (event.key === "+" || event.key === "=") {
                event.preventDefault();
                withViewport((viewport) => zoomBy(viewport, ZOOM_STEP));
              } else if (event.key === "-") {
                event.preventDefault();
                withViewport((viewport) => zoomBy(viewport, 1 / ZOOM_STEP));
              } else if (event.key === "0") {
                event.preventDefault();
                fit();
              }
            }}
          />
          <p className="pointer-events-none absolute top-2 left-1/2 -translate-x-1/2 rounded bg-amber-400 px-2 py-0.5 text-xs font-semibold text-black">
            {text.notForDiagnosis}
          </p>
          {status === "ready" && imageCount > 0 ? (
            <p className="pointer-events-none absolute bottom-2 left-2 rounded bg-black/60 px-1.5 py-0.5 font-mono text-xs text-white tabular-nums">
              {text.image} {imageIndex + 1} / {imageCount}
              {Math.abs(zoom - 1) > 0.005 ? `  ·  ${Math.round(zoom * 100)} %` : ""}
              {windowing ? `  ·  W ${Math.round(windowing.width)}  L ${Math.round(windowing.center)}` : ""}
            </p>
          ) : null}
          {status === "ready" && waiting ? (
            <LoaderCircle className="pointer-events-none absolute top-3 right-3 size-6 animate-spin rounded-full bg-black/60 p-1 text-white" aria-label={text.loading} />
          ) : null}
          {status === "loading" ? (
            <p className="absolute inset-0 flex items-center justify-center gap-2 text-sm text-white/80">
              <LoaderCircle className="size-4 animate-spin" aria-hidden />
              {text.loading}
            </p>
          ) : null}
          {status === "failed" || imageFailed ? (
            <p role="alert" className="absolute inset-x-0 bottom-10 mx-auto w-fit rounded bg-black/80 px-3 py-1.5 text-sm text-white">
              {status === "failed" ? text.failed : text.imageFailed}
            </p>
          ) : null}
        </div>

        {imageCount > 1 ? (
          <div className="flex items-center gap-2">
            <Button type="button" size="icon-sm" className="pointer-coarse:size-10" aria-label={playing ? text.pause : text.play} title={playing ? text.pause : text.play} onClick={() => setPlaying((current) => !current)}>
              {playing ? <Pause className="size-4" aria-hidden /> : <Play className="size-4" aria-hidden />}
            </Button>
            <input
              type="range"
              aria-label={text.image}
              min={0}
              max={imageCount - 1}
              step={1}
              value={imageIndex}
              onChange={(event) => {
                setPlaying(false);
                void showImage(Number(event.target.value));
              }}
              className="h-8 min-w-0 flex-1 accent-primary"
            />
            {loadedCount < imageCount ? (
              <span className="shrink-0 font-mono text-xs tabular-nums text-muted-foreground">{text.loaded} {loadedCount} / {imageCount}</span>
            ) : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}
