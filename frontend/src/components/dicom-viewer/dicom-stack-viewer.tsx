import { useEffect, useRef, useState } from "react";
import { Contrast, LoaderCircle, Move, RotateCcw, SunMedium, ZoomIn } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

import { loadDicomRuntime, type DicomRuntime } from "./cornerstone-runtime";

export interface DicomViewerSeries {
  id: string;
  label: string;
  detail?: string;
  imageIds: string[];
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
  // Left button does the chosen action; the middle and right buttons always pan and zoom.
  const fixed: Record<PrimaryTool, number[]> = {
    brightness: [],
    pan: [MouseBindings.Auxiliary],
    zoom: [MouseBindings.Secondary],
  };
  for (const key of Object.keys(names) as PrimaryTool[]) {
    const buttons = key === primary ? [MouseBindings.Primary, ...fixed[key]] : fixed[key];
    if (buttons.length === 0) group.setToolPassive(names[key]);
    else group.setToolActive(names[key], { bindings: buttons.map((mouseButton) => ({ mouseButton })) });
  }
}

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
  for (const tool of [tools.WindowLevelTool, tools.PanTool, tools.ZoomTool, tools.StackScrollTool]) {
    group.addTool(tool.toolName);
  }
  group.addViewport(viewportId, engineId);
  group.setToolActive(tools.StackScrollTool.toolName, {
    bindings: [{ mouseButton: tools.Enums.MouseBindings.Wheel }],
  });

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
  bindPrimaryTool(session, "brightness");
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
  const [primaryTool, setPrimaryTool] = useState<PrimaryTool>("brightness");
  const [inverted, setInverted] = useState(false);
  const [windowing, setWindowing] = useState<{ width: number; center: number } | null>(null);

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
      if (range) setWindowing({ width: range.upper - range.lower, center: (range.upper + range.lower) / 2 });
    };
    const onLoadError = () => setImageFailed(true);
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
        started.runtime.core.eventTarget.addEventListener(Events.IMAGE_LOAD_ERROR, onLoadError);
        stage.addEventListener("contextmenu", blockMenu);
        observer = new ResizeObserver(() => started.resize());
        observer.observe(stage);
        setStatus("ready");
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
    setImageFailed(false);
    setImageIndex(0);
    setInverted(false);
    setWindowing(null);
    session.viewport.setStack(activeImageIds, 0).then(
      () => {
        if (cancelled) return;
        session.viewport.resetProperties();
        session.viewport.render();
      },
      () => {
        if (!cancelled) setImageFailed(true);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [status, activeImageIds]);

  useEffect(() => {
    const session = sessionRef.current;
    if (status === "ready" && session) bindPrimaryTool(session, primaryTool);
  }, [status, primaryTool]);

  const showImage = (index: number) => {
    const session = sessionRef.current;
    if (!session || imageCount === 0) return;
    const next = Math.max(0, Math.min(imageCount - 1, index));
    setImageIndex(next);
    void session.viewport.setImageIdIndex(next);
  };

  const toggleInvert = () => {
    const session = sessionRef.current;
    if (!session) return;
    const next = !inverted;
    session.viewport.setProperties({ invert: next });
    session.viewport.render();
    setInverted(next);
  };

  const reset = () => {
    const session = sessionRef.current;
    if (!session) return;
    session.viewport.resetCamera();
    session.viewport.resetProperties();
    session.viewport.render();
    setInverted(false);
  };

  const toolButtons: { tool: PrimaryTool; label: string; icon: typeof Move }[] = [
    { tool: "brightness", label: text.brightness, icon: SunMedium },
    { tool: "pan", label: text.pan, icon: Move },
    { tool: "zoom", label: text.zoom, icon: ZoomIn },
  ];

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
        <div className="flex flex-wrap items-center gap-1">
          {toolButtons.map(({ tool, label, icon: Icon }) => (
            <Button
              key={tool}
              type="button"
              size="sm"
              variant={primaryTool === tool ? "default" : "outline"}
              aria-pressed={primaryTool === tool}
              onClick={() => setPrimaryTool(tool)}
            >
              <Icon className="size-4" aria-hidden />
              {label}
            </Button>
          ))}
          <Button type="button" size="sm" variant={inverted ? "default" : "outline"} aria-pressed={inverted} onClick={toggleInvert}>
            <Contrast className="size-4" aria-hidden />
            {text.invert}
          </Button>
          <Button type="button" size="sm" variant="outline" onClick={reset}>
            <RotateCcw className="size-4" aria-hidden />
            {text.reset}
          </Button>
        </div>

        <div className="relative min-h-[320px] flex-1 overflow-hidden rounded-lg bg-black">
          <div
            ref={stageRef}
            tabIndex={0}
            role="img"
            aria-label={activeSeries?.label}
            className="absolute inset-0 outline-none"
            onKeyDown={(event) => {
              if (event.key === "ArrowDown" || event.key === "ArrowRight") {
                event.preventDefault();
                showImage(imageIndex + 1);
              } else if (event.key === "ArrowUp" || event.key === "ArrowLeft") {
                event.preventDefault();
                showImage(imageIndex - 1);
              }
            }}
          />
          <p className="pointer-events-none absolute top-2 left-1/2 -translate-x-1/2 rounded bg-amber-400 px-2 py-0.5 text-xs font-semibold text-black">
            {text.notForDiagnosis}
          </p>
          {status === "ready" && imageCount > 0 ? (
            <p className="pointer-events-none absolute bottom-2 left-2 font-mono text-xs text-white/90 tabular-nums">
              {text.image} {imageIndex + 1} / {imageCount}
              {windowing ? `  ·  W ${Math.round(windowing.width)}  L ${Math.round(windowing.center)}` : ""}
            </p>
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
          <input
            type="range"
            aria-label={text.image}
            min={0}
            max={imageCount - 1}
            step={1}
            value={imageIndex}
            onChange={(event) => showImage(Number(event.target.value))}
            className="w-full accent-primary"
          />
        ) : null}
      </div>
    </div>
  );
}
