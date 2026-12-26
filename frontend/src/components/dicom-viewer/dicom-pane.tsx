import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { createPortal } from "react-dom";
import { Camera, CircleOff, Contrast, Crosshair, LoaderCircle, Maximize, Move, Pause, Play, RotateCcw, RotateCw, Ruler, TriangleRight, SunMedium, Trash2, TrianglesCenterlineDashedVertical, ZoomIn, ZoomOut } from "lucide-react";

import { Button } from "@/components/ui/button";
import { downloadBlob } from "@/lib/api";
import { cn } from "@/lib/utils";

import { loadDicomRuntime, type DicomRuntime } from "./cornerstone-runtime";
import { lengthInMillimetres, lengthText, scaleBarOf } from "./ruler-scale";
import { crossingOf, distanceTo, sideOf, sliceAfterMove, sliceAtSamePlace, sliceThrough, type Place, type SlicePlane, type Vector } from "./slice-geometry";
import { preloadStack } from "./stack-preload";
import type { DicomViewerSeries, DicomViewerText, PrimaryTool, ShownImage } from "./viewer-types";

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

type LibraryTool = Exclude<PrimaryTool, "point">;

function bindPrimaryTool(session: ViewerSession, primary: PrimaryTool) {
  const { tools } = session.runtime;
  const group = tools.ToolGroupManager.getToolGroup(session.toolGroupId);
  if (!group) return;
  const { MouseBindings } = tools.Enums;
  const names = {
    brightness: tools.WindowLevelTool.toolName,
    pan: tools.PanTool.toolName,
    zoom: tools.ZoomTool.toolName,
    ruler: tools.LengthTool.toolName,
    angle: tools.AngleTool.toolName,
  };
  // Left button and one finger do the chosen action; the middle and right buttons always
  // pan and zoom, two fingers are handled below. The library adds new bindings to the old ones,
  // so every tool lets go of all of its own first: otherwise the left button keeps doing
  // each action that was ever chosen.
  const bindings: Record<LibraryTool, { mouseButton?: number; numTouchPoints?: number }[]> = {
    brightness: [],
    pan: [{ mouseButton: MouseBindings.Auxiliary }],
    zoom: [{ mouseButton: MouseBindings.Secondary }],
    ruler: [],
    angle: [],
  };
  // Showing a place is a plain click, handled by the window itself.
  if (primary !== "point") bindings[primary].push({ mouseButton: MouseBindings.Primary }, { numTouchPoints: 1 });
  const keys = Object.keys(names) as LibraryTool[];
  for (const key of keys) group.setToolPassive(names[key], { removeAllBindings: true });
  for (const key of keys) {
    if (bindings[key].length > 0) group.setToolActive(names[key], { bindings: bindings[key] });
  }
}

function lineEvents({ runtime: { tools } }: ViewerSession) {
  return [tools.Enums.Events.ANNOTATION_COMPLETED, tools.Enums.Events.ANNOTATION_REMOVED];
}

/** The window the file asks for, drawn smoothly instead of as squares when enlarged. */
function resetLook(session: ViewerSession) {
  session.viewport.resetProperties();
  session.viewport.setProperties({ interpolationType: session.runtime.core.Enums.InterpolationType.LINEAR });
}

const MIN_ZOOM = 0.5;
const MAX_ZOOM = 20;
const ZOOM_STEP = 1.25;

/** The library can only mirror through its view settings, not take it back; the camera does both. */
function mirror(viewport: StackViewport, flipHorizontal: boolean) {
  viewport.setCamera({ flipHorizontal });
}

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
let openSessions = 0;
// All windows draw with one engine: closing an engine of its own took the drawing
// surfaces of the others with it.
let engine: InstanceType<DicomRuntime["core"]["RenderingEngine"]> | null = null;

/** Fits the image into its window without turning it back: that would swap left and right. */
function refit(viewport: StackViewport) {
  const { rotation = 0, flipHorizontal = false } = viewport.getViewPresentation();
  viewport.resetCamera();
  mirror(viewport, flipHorizontal);
  viewport.setViewPresentation({ rotation });
}

/** An image that filled its window fills the new size too; an enlarged one stays as it is. */
function resizeWindows() {
  if (!engine) return;
  const fitted = (engine.getViewports() as StackViewport[]).filter((viewport) => Math.abs(viewport.getZoom() - 1) < 0.01);
  engine.resize(true, true);
  for (const viewport of fitted) {
    refit(viewport);
    viewport.render();
  }
}

type ImageData = NonNullable<NonNullable<ReturnType<StackViewport["getImageData"]>>["imageData"]>;

/** The place on the image, in its pixels. */
function pixelOf(image: ImageData, world: [number, number, number]): number[] {
  return Array.from(image.worldToIndex?.(world) ?? [Number.NaN, Number.NaN]);
}

interface ScaleBar {
  label: string;
  pixels: number;
}

/** The bar at the left edge: how large the image is at the present zoom. */
function scaleBarFor({ runtime, viewport, element }: ViewerSession, text: DicomViewerText): ScaleBar | null {
  const scale = runtime.scaleOf(viewport.getCurrentImageId());
  const image = viewport.getImageData()?.imageData;
  // Ultrasound has a scale in parts of the picture only.
  if (!scale || scale.regions || !image) return null;
  const [top, bottom] = ([[0, 0], [0, 100]] as [number, number][]).map((point) => pixelOf(image, viewport.canvasToWorld(point)));
  const length = lengthInMillimetres(scale, top, bottom);
  const bar = length === null ? null : scaleBarOf(length / 100, element.clientHeight * 0.45);
  if (!bar) return null;
  return { label: `${scale.approximate ? "≈ " : ""}${bar.millimetres} ${text.millimetres}`, pixels: bar.pixels };
}

interface Marks {
  bar: ScaleBar | null;
  /** The sides of the body at the right and at the lower edge. */
  sides: { right: string; bottom: string } | null;
  /** Where the slice of the other window runs through this one. */
  crossing: { x1: number; y1: number; x2: number; y2: number } | null;
  /** The place pointed at, while the slice shown runs through it. */
  place: { x: number; y: number } | null;
}

const NO_MARKS: Marks = { bar: null, sides: null, crossing: null, place: null };

function marksFor(session: ViewerSession, text: DicomViewerText, otherImageId: string | null, place: Place | null): Marks {
  const { runtime, viewport, element } = session;
  if (!viewport.getImageData()) return NO_MARKS;
  const shown = runtime.planeOf(viewport.getCurrentImageId());
  const other = otherImageId ? runtime.planeOf(otherImageId) : null;
  const line = shown && other ? crossingOf(shown, other) : null;
  const [from, to] = line ? line.map((point) => viewport.worldToCanvas([...point])) : [];
  const away = shown && place ? distanceTo(shown, place) : null;
  const near = away !== null && away <= Math.max(3, (runtime.infoOf(viewport.getCurrentImageId())?.thickness ?? 0) * 0.75);
  const spot = place && near ? viewport.worldToCanvas([...place.point]) : null;
  const direction = (x: number, y: number): Vector => {
    const [a, b] = ([[0, 0], [x, y]] as [number, number][]).map((point) => viewport.canvasToWorld(point));
    const length = Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]) || 1;
    return [(b[0] - a[0]) / length, (b[1] - a[1]) / length, (b[2] - a[2]) / length];
  };
  return {
    bar: scaleBarFor({ runtime, viewport, element } as ViewerSession, text),
    sides: shown ? { right: sideOf(direction(100, 0)), bottom: sideOf(direction(0, 100)) } : null,
    place: spot ? { x: spot[0], y: spot[1] } : null,
    crossing: from && to ? { x1: from[0], y1: from[1], x2: to[0], y2: to[1] } : null,
  };
}

/** The lines drawn on the image on the screen, oldest first. */
function linesOf({ runtime: { tools }, viewport, element }: ViewerSession) {
  const imageId = viewport.getCurrentImageId();
  return [tools.LengthTool.toolName, tools.AngleTool.toolName]
    .flatMap((name) => tools.annotation.state.getAnnotations(name, element) ?? [])
    .filter((line) => line.metadata?.referencedImageId === imageId);
}

/** Two fingers move the image: a line the first one began is not meant. */
function dropUnfinishedLine({ runtime: { tools }, toolGroupId, element, viewport }: ViewerSession) {
  const group = tools.ToolGroupManager.getToolGroup(toolGroupId);
  for (const name of [tools.LengthTool.toolName, tools.AngleTool.toolName]) {
    const tool = group?.getToolInstance(name) as InstanceType<typeof tools.LengthTool> | undefined;
    const edited = tool?.editData;
    if (!tool || !edited?.newAnnotation) continue;
    tool.isDrawing = true;
    tool.cancel(element);
    tools.annotation.state.removeAnnotation(edited.annotation.annotationUID as string);
    viewport.render();
  }
}

async function startSession(stage: HTMLDivElement, text: DicomViewerText): Promise<ViewerSession> {
  const runtime = await loadDicomRuntime();
  const { core, tools } = runtime;
  sessionCounter += 1;
  const element = document.createElement("div");
  element.style.position = "absolute";
  element.style.inset = "0";
  stage.appendChild(element);
  const key = String(sessionCounter);
  const viewportId = `gmed-dicom-viewport-${key}`;
  const toolGroupId = `gmed-dicom-tools-${key}`;

  const drawing = engine ?? new core.RenderingEngine("gmed-dicom-engine");
  engine = drawing;
  drawing.enableElement({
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
  group.addTool(tools.LengthTool.toolName, {
    getTextLines: (data: { handles: { points: [number, number, number][] } }) => {
      const viewport = drawing.getViewport(viewportId) as StackViewport;
      const scale = runtime.scaleOf(viewport.getCurrentImageId());
      const image = viewport.getImageData()?.imageData;
      if (!scale || !image) return [];
      const [from, to] = data.handles.points.map((point) => pixelOf(image, point));
      const length = lengthInMillimetres(scale, from, to);
      return length === null ? [] : [lengthText(length, scale.approximate, text)];
    },
  });
  group.addTool(tools.AngleTool.toolName, {
    getTextLines: (data: { cachedStats?: Record<string, { angle?: number }> }) => {
      const angle = Object.values(data.cachedStats ?? {})[0]?.angle;
      return angle === undefined || !Number.isFinite(angle) ? [] : [`${new Intl.NumberFormat(text.locale, { maximumFractionDigits: 1 }).format(angle)}°`];
    },
  });
  group.addViewport(viewportId, drawing.id);

  const session: ViewerSession = {
    runtime,
    element,
    viewport: drawing.getViewport(viewportId) as StackViewport,
    toolGroupId,
    resize: resizeWindows,
    destroy: () => {
      tools.ToolGroupManager.destroyToolGroup(toolGroupId);
      drawing.disableElement(viewportId);
      element.remove();
      openSessions -= 1;
      // The other half of a comparison still uses both.
      if (openSessions > 0) return;
      drawing.destroy();
      engine = null;
      // Lines are a pointing aid of this moment: nothing of them is kept.
      tools.annotation.state.removeAllAnnotations();
      // Decoded images are medical data: do not keep them in memory after closing.
      const release = () => {
        if (openSessions > 0) return;
        core.cache.purgeCache();
        runtime.forgetImages();
      };
      release();
      // Images that were still on their way arrive after closing.
      window.setTimeout(release, 5_000);
    },
  };
  bindPrimaryTool(session, "pan");
  openSessions += 1;
  return session;
}

/** One image window: a series, its slider and, while it is the chosen one, the tools. */
export function DicomPane({
  series: activeSeries,
  text,
  active,
  compared,
  linked,
  toolbar,
  primaryTool,
  other,
  place,
  onPlace,
  onPrimaryTool,
  onActivate,
  onShown,
}: {
  series: DicomViewerSeries;
  text: DicomViewerText;
  /** Offers the ruler and shows the technical notes. */
  active: boolean;
  /** A second window is open beside this one. */
  compared: boolean;
  /** Follows the other window to the same place in the body. */
  linked: boolean;
  /** Where the tools of the chosen window are shown. */
  toolbar: HTMLElement | null;
  primaryTool: PrimaryTool;
  /** What the chosen window shows, for the ones beside it. */
  other: ShownImage | null;
  place: Place | null;
  onPlace: (place: Place | null) => void;
  onPrimaryTool: (tool: PrimaryTool) => void;
  onActivate: () => void;
  onShown: (shown: ShownImage) => void;
}) {
  const otherImageId = other?.imageId ?? null;
  const otherSeriesId = other?.seriesId ?? null;
  const stageRef = useRef<HTMLDivElement | null>(null);
  const sessionRef = useRef<ViewerSession | null>(null);
  const [status, setStatus] = useState<"loading" | "ready" | "failed">("loading");
  const [imageIndex, setImageIndex] = useState(0);
  const [imageFailed, setImageFailed] = useState(false);
  const [inverted, setInverted] = useState(false);
  const [flipped, setFlipped] = useState(false);
  const [windowing, setWindowing] = useState<{ width: number; center: number } | null>(null);
  const [preset, setPreset] = useState<WindowPreset | null>("file");
  const [zoom, setZoom] = useState(1);
  const [loadedCount, setLoadedCount] = useState(0);
  const [waiting, setWaiting] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [hasScale, setHasScale] = useState(false);
  const [lineCount, setLineCount] = useState(0);
  const [marks, setMarks] = useState<Marks>(NO_MARKS);
  const [info, setInfo] = useState<ReturnType<DicomRuntime["infoOf"]>>(null);
  const textRef = useRef(text);
  const otherRef = useRef(otherImageId);
  const placeRef = useRef(place);
  const seriesRef = useRef(activeSeries);
  useEffect(() => {
    seriesRef.current = activeSeries;
  }, [activeSeries]);
  const onShownRef = useRef(onShown);
  useEffect(() => {
    onShownRef.current = onShown;
  }, [onShown]);

  const refreshMarks = useCallback(() => {
    const session = sessionRef.current;
    if (session) setMarks(marksFor(session, textRef.current, otherRef.current, placeRef.current));
  }, []);

  /** Another image is on the screen. */
  const imageShown = useCallback(() => {
    const session = sessionRef.current;
    if (!session) return;
    const imageId = session.viewport.getCurrentImageId();
    // The last picture of the series before may still arrive.
    if (!imageId || !seriesRef.current.imageIds.includes(imageId)) return;
    setHasScale(session.runtime.scaleOf(imageId) !== null);
    setLineCount(linesOf(session).length);
    setInfo(session.runtime.infoOf(imageId));
    refreshMarks();
    onShownRef.current({ seriesId: seriesRef.current.id, imageId });
  }, [refreshMarks]);

  useEffect(() => {
    otherRef.current = otherImageId;
    placeRef.current = place;
    refreshMarks();
  }, [otherImageId, place, refreshMarks]);
  // The newest image asked for: while one is loading, the ones passed over are not queued.
  const targetRef = useRef(0);
  const movingRef = useRef(false);
  // Where both windows stood when they were linked, for series without common coordinates.
  const anchorRef = useRef<{ leader: string; from: SlicePlane; own: SlicePlane } | null>(null);
  const handledPlaceRef = useRef<Place | null>(null);

  // An image without a scale cannot be measured: the ruler rests there.
  const activeTool = (primaryTool === "ruler" && !hasScale) || (primaryTool === "point" && !compared) ? "pan" : primaryTool;
  const imageCount = activeSeries.imageIds.length;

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
      imageShown();
    };
    const onLines = () => {
      const current = sessionRef.current;
      if (current) setLineCount(linesOf(current).length);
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
      refreshMarks();
    };
    const blockMenu = (event: Event) => event.preventDefault();

    void startSession(stage, textRef.current).then(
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
        for (const name of lineEvents(started)) started.runtime.core.eventTarget.addEventListener(name, onLines);
        stage.addEventListener("contextmenu", blockMenu);
        observer = new ResizeObserver(() => {
          started.resize();
          refreshMarks();
        });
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
        for (const name of lineEvents(session)) session.runtime.core.eventTarget.removeEventListener(name, onLines);
        session.destroy();
      }
      sessionRef.current = null;
    };
  }, [imageShown, refreshMarks]);

  const { film, imageIds: activeImageIds } = activeSeries;
  useEffect(() => {
    const session = sessionRef.current;
    if (status !== "ready" || !session || !activeImageIds || activeImageIds.length === 0) return;
    let cancelled = false;
    let stopPreload = () => {};
    targetRef.current = 0;
    setImageFailed(false);
    setImageIndex(0);
    setInverted(false);
    setFlipped(false);
    setWindowing(null);
    setPreset("file");
    setPlaying(Boolean(film));
    setLoadedCount(0);
    setWaiting(true);
    session.viewport.setStack(activeImageIds, 0).then(
      () => {
        if (cancelled) return;
        setWaiting(false);
        if (session.viewport.getImageData()) {
          mirror(session.viewport, false);
          session.viewport.setViewPresentation({ rotation: 0 });
          session.viewport.resetCamera();
          resetLook(session);
          session.viewport.render();
          setZoom(session.viewport.getZoom());
        }
        if (session.runtime.core.cache.getImage(activeImageIds[0])) imageShown();
        else setImageFailed(true);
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
  }, [status, activeImageIds, film, imageShown]);

  useEffect(() => {
    const session = sessionRef.current;
    if (status === "ready" && session) bindPrimaryTool(session, activeTool);
  }, [activeTool, status]);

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
        // The library keeps the picture before when one cannot be loaded.
        if (shown === targetRef.current) setImageFailed(!session.runtime.core.cache.getImage(seriesRef.current.imageIds[shown]));
      }
    } finally {
      window.clearTimeout(spinner);
      movingRef.current = false;
      setWaiting(false);
    }
  }, [imageCount]);

  // While slices are still loading only a sure match counts; afterwards the nearest one
  // does, unless this series does not reach there at all.
  const thickness = info?.thickness ?? 4;
  const reach = loadedCount >= imageCount ? Math.max(10, thickness * 1.5) : thickness * 0.6;

  // The window that is not being used goes to the same place in the body.
  useEffect(() => {
    const session = sessionRef.current;
    if (!linked || active || !otherImageId || !session || status !== "ready") return;
    const there = session.runtime.planeOf(otherImageId);
    if (!there || !otherSeriesId) return;
    const planes = activeImageIds.map((id) => session.runtime.planeOf(id));
    let found = sliceAtSamePlace(planes, there);
    if (!found) {
      const own = planes[targetRef.current];
      const anchor = anchorRef.current;
      if (!anchor || anchor.leader !== otherSeriesId) {
        anchorRef.current = own ? { leader: otherSeriesId, from: there, own } : null;
        return;
      }
      found = sliceAfterMove(planes, anchor.own, anchor.from, there);
    }
    if (found && found.distance <= reach && found.index !== targetRef.current) void showImage(found.index);
  }, [active, activeImageIds, linked, loadedCount, otherImageId, otherSeriesId, reach, showImage, status]);
  useEffect(() => {
    anchorRef.current = null;
  }, [active, activeImageIds, linked]);

  // Somebody points at a place in another window: this one opens the slice through it.
  useEffect(() => {
    const session = sessionRef.current;
    if (!place || !session || status !== "ready" || handledPlaceRef.current === place) return;
    const found = active ? null : sliceThrough(activeImageIds.map((id) => session.runtime.planeOf(id)), place);
    // A place is opened once: later scrolling is not taken back to it.
    if (active || loadedCount >= imageCount || (found && found.distance <= reach)) handledPlaceRef.current = place;
    if (found && found.distance <= reach && found.index !== targetRef.current) void showImage(found.index);
  }, [active, activeImageIds, imageCount, loadedCount, place, reach, showImage, status]);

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
      // One notch of a wheel is one image; the many small steps of a touchpad add up.
      travelled += pixels;
      const images = Math.trunc(travelled / 100);
      if (images === 0) return;
      travelled -= images * 100;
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
      if (sessionRef.current) dropUnfinishedLine(sessionRef.current);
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

  const frameTime = activeSeries.film ? Math.min(500, Math.max(20, info?.frameTime ?? 40)) : 100;
  useEffect(() => {
    if (!playing || imageCount < 2) return;
    const timer = window.setInterval(() => {
      // Waits for a slow image instead of running past it.
      if (!movingRef.current) void showImage((targetRef.current + 1) % imageCount);
    }, frameTime);
    return () => window.clearInterval(timer);
  }, [frameTime, imageCount, playing, showImage]);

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
    mirror(viewport, !flipHorizontal);
    setFlipped(!flipHorizontal);
  });

  const fit = () => withViewport(refit);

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

  const pointAt = (event: ReactPointerEvent<HTMLDivElement>) => {
    const session = sessionRef.current;
    const plane = session?.runtime.planeOf(session.viewport.getCurrentImageId());
    if (!session || !plane) return;
    const box = event.currentTarget.getBoundingClientRect();
    const [x, y, z] = session.viewport.canvasToWorld([event.clientX - box.left, event.clientY - box.top]);
    onPlace({ frame: plane.frame, point: [x, y, z] });
  };

  /** What is on the screen, with the lines drawn on it, as a picture file. */
  const savePicture = async () => {
    const session = sessionRef.current;
    if (!session || status !== "ready" || imageFailed) return;
    const source = session.viewport.getCanvas();
    const picture = document.createElement("canvas");
    picture.width = source.width;
    picture.height = source.height;
    const context = picture.getContext("2d");
    if (!context) return;
    context.drawImage(source, 0, 0);
    const lines = session.element.querySelector("svg.svg-layer");
    if (lines) {
      const copy = lines.cloneNode(true) as SVGElement;
      copy.setAttribute("xmlns", "http://www.w3.org/2000/svg");
      copy.setAttribute("width", String(source.clientWidth));
      copy.setAttribute("height", String(source.clientHeight));
      const drawn = new Image();
      drawn.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(new XMLSerializer().serializeToString(copy))}`;
      await drawn.decode().then(() => context.drawImage(drawn, 0, 0, picture.width, picture.height), () => undefined);
    }
    const ratio = source.width / Math.max(1, source.clientWidth);
    context.font = `${13 * ratio}px sans-serif`;
    context.fillStyle = "rgb(255, 214, 10)";
    context.fillText([activeSeries.modality, activeSeries.label, info?.taken, `${text.image} ${imageIndex + 1} / ${imageCount}`].filter(Boolean).join(" · "), 10 * ratio, picture.height - 12 * ratio);
    context.fillText(text.notForDiagnosis, 10 * ratio, 20 * ratio);
    picture.toBlob((blob) => {
      if (blob) downloadBlob(blob, `${activeSeries.label.replace(/[^\p{L}\p{N}]+/gu, "_")}_${imageIndex + 1}.png`);
    }, "image/png");
  };

  // The chosen line, otherwise the last one drawn.
  const removeLine = () => withViewport((_, session) => {
    const { annotation } = session.runtime.tools;
    const lines = linesOf(session);
    const line = lines.find((item) => item.annotationUID && annotation.selection.isAnnotationSelected(item.annotationUID)) ?? lines.at(-1);
    if (line?.annotationUID) annotation.state.removeAnnotation(line.annotationUID);
  });

  const reset = () => withViewport((viewport, session) => {
    mirror(viewport, false);
    viewport.setViewPresentation({ rotation: 0 });
    viewport.resetCamera();
    resetLook(session);
    setInverted(false);
    setFlipped(false);
    setPreset("file");
  });

  const toolButtons: { tool: PrimaryTool; label: string; icon: typeof Move }[] = [
    { tool: "pan", label: text.pan, icon: Move },
    { tool: "zoom", label: text.zoom, icon: ZoomIn },
    { tool: "brightness", label: text.brightness, icon: SunMedium },
    { tool: "ruler", label: text.ruler, icon: Ruler },
    { tool: "angle", label: text.angle, icon: TriangleRight },
    ...(compared && marks.sides ? [{ tool: "point" as const, label: text.point, icon: Crosshair }] : []),
  ];
  const presets: [WindowPreset, string][] = activeSeries.modality === "CT"
    ? [["file", text.windowFile], ["soft", text.windowSoft], ["lung", text.windowLung], ["bone", text.windowBone], ["brain", text.windowBrain]]
    : [];

  const tools = (
    <div className="flex flex-wrap items-center gap-1 max-sm:grid max-sm:grid-cols-8">
      {toolButtons.map(({ tool, label, icon: Icon }) => (
        <Button
          key={tool}
          type="button"
          size="sm"
          variant={activeTool === tool ? "default" : "outline"}
          aria-pressed={activeTool === tool}
          disabled={tool === "ruler" && !hasScale}
          aria-label={label}
          title={tool === "ruler" && !hasScale ? text.rulerNoScale : label}
          className="max-sm:w-full max-sm:px-0 pointer-coarse:h-10"
          onClick={() => onPrimaryTool(tool)}
        >
          <Icon className="size-4" aria-hidden />
          <span className="max-sm:hidden">{label}</span>
        </Button>
      ))}
      {compared && place ? (
        <Button type="button" size="icon-sm" variant="outline" className="max-sm:h-10 max-sm:w-full pointer-coarse:size-10" aria-label={text.removePoint} title={text.removePoint} data-testid="dicom-remove-point" onClick={() => onPlace(null)}>
          <CircleOff className="size-4" aria-hidden />
        </Button>
      ) : null}
      {lineCount > 0 ? (
        <Button type="button" size="icon-sm" variant="outline" className="max-sm:h-10 max-sm:w-full pointer-coarse:size-10" aria-label={text.removeLine} title={text.removeLine} onClick={removeLine}>
          <Trash2 className="size-4" aria-hidden />
        </Button>
      ) : null}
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
      <Button type="button" size="icon-sm" variant={flipped ? "default" : "outline"} className="max-sm:h-10 max-sm:w-full pointer-coarse:size-10" aria-label={text.flip} title={text.flip} aria-pressed={flipped} onClick={flip}>
        <TrianglesCenterlineDashedVertical className="size-4" aria-hidden />
      </Button>
      <Button type="button" size="icon-sm" variant={inverted ? "default" : "outline"} className="max-sm:h-10 max-sm:w-full pointer-coarse:size-10" aria-label={text.invert} title={text.invert} aria-pressed={inverted} onClick={toggleInvert}>
        <Contrast className="size-4" aria-hidden />
      </Button>
      <Button type="button" size="sm" variant="outline" className="max-sm:w-full max-sm:px-0 pointer-coarse:h-10" aria-label={text.reset} title={text.reset} onClick={reset}>
        <RotateCcw className="size-4" aria-hidden />
        <span className="max-sm:hidden">{text.reset}</span>
      </Button>
      <Button type="button" size="icon-sm" variant="outline" className="max-sm:h-10 max-sm:w-full pointer-coarse:size-10" aria-label={text.savePicture} title={text.savePicture} onClick={() => void savePicture()}>
        <Camera className="size-4" aria-hidden />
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
  );

  return (
      <div
        className="flex min-h-0 min-w-0 flex-1 flex-col gap-2"
        data-testid="dicom-pane"
        onPointerDownCapture={active ? undefined : onActivate}
        onWheelCapture={active ? undefined : onActivate}
      >
        {active && toolbar ? createPortal(tools, toolbar) : null}
        <div className={cn("relative min-h-[320px] flex-1 overflow-hidden rounded-lg bg-black", compared && active && "ring-2 ring-primary")}>
          <div
            ref={stageRef}
            tabIndex={0}
            role="img"
            aria-label={activeSeries.label}
            className="absolute inset-0 touch-none outline-none"
            onPointerDown={(event) => {
              if (activeTool === "point" && event.button === 0) pointAt(event);
            }}
            onPointerMove={(event) => {
              if (activeTool === "point" && event.buttons === 1) pointAt(event);
            }}
            onPointerUp={() => {
              // Dragging the brightness leaves the chosen window.
              if (primaryTool === "brightness") setPreset(null);
            }}
            onDoubleClick={(event) => {
              if (activeTool === "ruler" || activeTool === "angle" || activeTool === "point") return;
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
              } else if (event.key === " " && imageCount > 1) {
                event.preventDefault();
                setPlaying((current) => !current);
              } else if (event.key === "+" || event.key === "=") {
                event.preventDefault();
                withViewport((viewport) => zoomBy(viewport, ZOOM_STEP));
              } else if (event.key === "-") {
                event.preventDefault();
                withViewport((viewport) => zoomBy(viewport, 1 / ZOOM_STEP));
              } else if ((event.key === "Delete" || event.key === "Backspace") && lineCount > 0) {
                event.preventDefault();
                removeLine();
              } else if ((event.key === "Delete" || event.key === "Backspace") && compared && place) {
                event.preventDefault();
                onPlace(null);
              } else if (event.key === "0") {
                event.preventDefault();
                fit();
              }
            }}
          />
          {/* Never the picture before under the name of this one. */}
          {imageFailed ? <div className="pointer-events-none absolute inset-0 bg-black" data-testid="dicom-image-missing" /> : null}
          <p className="pointer-events-none absolute top-2 left-1/2 -translate-x-1/2 rounded bg-amber-400 px-2 py-0.5 text-xs font-semibold text-black">
            {text.notForDiagnosis}
          </p>
          {marks.crossing ? (
            <svg className="pointer-events-none absolute inset-0 size-full" aria-hidden data-testid="dicom-crossing">
              <line {...marks.crossing} className="stroke-red-500" strokeWidth={1.5} />
            </svg>
          ) : null}
          {compared && marks.place ? (
            <Crosshair aria-hidden data-testid="dicom-place" className="pointer-events-none absolute size-7 -translate-x-1/2 -translate-y-1/2 text-red-500" style={{ left: marks.place.x, top: marks.place.y }} />
          ) : null}
          {marks.sides ? (
            <>
              <span className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 font-mono text-sm text-amber-300" data-testid="dicom-side-right">{marks.sides.right}</span>
              <span className="pointer-events-none absolute bottom-8 left-1/2 -translate-x-1/2 font-mono text-sm text-amber-300 max-sm:hidden" data-testid="dicom-side-bottom">{marks.sides.bottom}</span>
            </>
          ) : null}
          {info && !imageFailed ? (
            <>
              <p className="pointer-events-none absolute top-2 right-2 max-w-[45%] text-right font-mono text-xs leading-5 text-amber-300 tabular-nums max-sm:hidden" data-testid="dicom-info">
                <span className="block truncate">{[activeSeries.modality, activeSeries.label].filter(Boolean).join(" ")}</span>
                {info.taken ? <span className="block">{info.taken}</span> : null}
                <span className="block">{text.seriesShort} {info.series ?? "—"} · {text.image} {info.image ?? imageIndex + 1}</span>
                {info.position !== null ? <span className="block">{text.position} {new Intl.NumberFormat(text.locale, { maximumFractionDigits: 1 }).format(info.position)}</span> : null}
              </p>
              <p className="pointer-events-none absolute right-2 bottom-2 text-right font-mono text-xs leading-5 text-amber-300 tabular-nums max-sm:hidden">
                {info.thickness ? <span className="block">{new Intl.NumberFormat(text.locale, { maximumFractionDigits: 2 }).format(info.thickness)} {text.millimetres}</span> : null}
                <span className="block">{info.columns}×{info.rows}</span>
              </p>
            </>
          ) : null}
          {marks.bar ? (
            <div className="pointer-events-none absolute top-1/2 left-2 flex -translate-y-1/2 flex-col gap-1" data-testid="dicom-scale-bar">
              <span className="font-mono text-xs text-amber-300 tabular-nums">{marks.bar.label}</span>
              <span className="relative w-2 border-y-2 border-l-2 border-amber-300" style={{ height: marks.bar.pixels }}>
                <span className="absolute top-1/2 left-0 w-1.5 border-t-2 border-amber-300" />
              </span>
            </div>
          ) : null}
          {status === "ready" && imageCount > 0 ? (
            <p className="pointer-events-none absolute bottom-2 left-2 rounded bg-black/60 px-1.5 py-0.5 font-mono text-xs text-white tabular-nums">
              {text.image} {imageIndex + 1} / {imageCount}
              {Math.abs(zoom - 1) > 0.005 ? `  ·  ${Math.round(zoom * 100)} %` : ""}
              {windowing ? `  ·  W ${Math.round(windowing.width)}  L ${Math.round(windowing.center)}` : ""}
            </p>
          ) : null}
          {status === "ready" && waiting ? (
            <LoaderCircle className="pointer-events-none absolute top-3 left-3 size-6 animate-spin rounded-full bg-black/60 p-1 text-white" aria-label={text.loading} />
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
  );
}
