import { useEffect, useMemo, useRef, useState } from "react";
import { Expand, Link2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

import { loadDicomRuntime } from "./cornerstone-runtime";
import { DicomPane } from "./dicom-pane";
import type { DicomViewerSeries, DicomViewerText, PrimaryTool } from "./viewer-types";

export type { DicomViewerSeries, DicomViewerText } from "./viewer-types";

const MAX_WINDOWS = 3;

/** The middle image of a series, small. */
function SeriesThumbnail({ imageId }: { imageId: string }) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let closed = false;
    void loadDicomRuntime()
      .then(({ core }) => (closed ? undefined : core.utilities.loadImageToCanvas({ canvas, imageId, thumbnail: true, useCPURendering: true })))
      .then(() => {
        // The library fixes the size of the element; the layout decides here.
        canvas.style.width = "";
        canvas.style.height = "";
      })
      .catch(() => undefined);
    return () => {
      closed = true;
    };
  }, [imageId]);
  return <canvas ref={canvasRef} aria-hidden className="size-14 shrink-0 rounded bg-black object-contain" />;
}

export function DicomStackViewer({
  series,
  text,
  measuring = false,
  className,
}: {
  series: DicomViewerSeries[];
  text: DicomViewerText;
  /** Offers the ruler, the comparison and the technical notes. */
  measuring?: boolean;
  className?: string;
}) {
  const rootRef = useRef<HTMLDivElement | null>(null);
  const [toolbar, setToolbar] = useState<HTMLElement | null>(null);
  // The windows next to each other, by the series they show.
  const [windows, setWindows] = useState<string[]>([series[0]?.id ?? ""]);
  const [linked, setLinked] = useState(true);
  const [active, setActive] = useState(0);
  const [primaryTool, setPrimaryTool] = useState<PrimaryTool>("pan");
  const [shown, setShown] = useState<(string | null)[]>([]);
  const showIn = useMemo(() => Array.from({ length: MAX_WINDOWS }, (_, index) => (imageId: string) =>
    setShown((current) => Array.from({ length: MAX_WINDOWS }, (_, at) => (at === index ? imageId : current[at] ?? null)))), []);

  const comparing = windows.length > 1;
  const seriesOf = (id: string) => series.find((item) => item.id === id) ?? series[0];

  /** New windows open with the series that are not on the screen yet. */
  const showWindows = (count: number) => {
    const next = windows.slice(0, count);
    for (const item of series) if (next.length < count && !next.includes(item.id)) next.push(item.id);
    setWindows(next);
    setActive((current) => Math.min(current, next.length - 1));
  };

  const toggleFullscreen = () => {
    if (document.fullscreenElement) void document.exitFullscreen();
    else void rootRef.current?.requestFullscreen().catch(() => undefined);
  };

  if (series.length === 0) return null;

  return (
    <div ref={rootRef} className={cn("flex min-h-0 flex-col gap-2 bg-background lg:flex-row [&:fullscreen]:p-3", className)}>
      {series.length > 1 ? (
        <nav aria-label={text.series} className="flex shrink-0 gap-1 overflow-auto lg:w-60 lg:flex-col">
          {series.map((item) => {
            const here = windows[active] === item.id;
            const beside = !here && windows.includes(item.id);
            return (
              <button
                key={item.id}
                type="button"
                aria-pressed={here}
                onClick={() => setWindows((current) => current.map((id, index) => (index === active ? item.id : id)))}
                className={cn(
                  "flex min-w-52 items-center gap-2 rounded-lg border p-1.5 text-left text-sm transition-colors lg:min-w-0",
                  here
                    ? "border-primary bg-primary/10 text-foreground"
                    : "border-border bg-background text-muted-foreground hover:bg-muted",
                  beside && "border-primary/50",
                )}
              >
                <SeriesThumbnail imageId={item.imageIds[Math.floor(item.imageIds.length / 2)]} />
                <span className="min-w-0">
                  <span className="block truncate font-medium text-foreground">{item.label}</span>
                  {item.detail ? <span className="block truncate text-xs">{item.detail}</span> : null}
                </span>
              </button>
            );
          })}
        </nav>
      ) : null}

      <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-2">
        <div className="flex flex-wrap items-start gap-1">
          <div ref={setToolbar} className="min-w-0 flex-1 max-sm:w-full max-sm:flex-none" />
          {measuring && series.length > 1 ? (
            <div role="group" aria-label={text.compare} title={text.compare} className="flex gap-0.5 rounded-md bg-muted/40 p-0.5 max-md:hidden">
              {Array.from({ length: Math.min(MAX_WINDOWS, series.length) }, (_, index) => index + 1).map((count) => (
                <button
                  key={count}
                  type="button"
                  aria-pressed={windows.length === count}
                  aria-label={`${text.windows}: ${count}`}
                  className={cn(
                    "flex h-7 items-center gap-0.5 rounded px-2 text-muted-foreground transition-colors hover:text-foreground pointer-coarse:h-10",
                    windows.length === count && "bg-card text-foreground shadow-sm",
                  )}
                  onClick={() => showWindows(count)}
                >
                  {Array.from({ length: count }, (_, bar) => <span key={bar} aria-hidden className="h-3.5 w-1.5 rounded-[2px] border border-current" />)}
                </button>
              ))}
            </div>
          ) : null}
          {comparing ? (
            <Button type="button" size="icon-sm" variant={linked ? "default" : "outline"} className="max-md:hidden pointer-coarse:size-10" aria-pressed={linked} aria-label={text.linked} title={text.linked} onClick={() => setLinked((current) => !current)}>
              <Link2 className="size-4" aria-hidden />
            </Button>
          ) : null}
          {document.fullscreenEnabled ? (
            <Button type="button" size="icon-sm" variant="outline" className="max-md:hidden pointer-coarse:size-10" aria-label={text.fullscreen} title={text.fullscreen} onClick={toggleFullscreen}>
              <Expand className="size-4" aria-hidden />
            </Button>
          ) : null}
        </div>
        <div className="flex min-h-0 flex-1 gap-2">
          {windows.map((id, index) => (
            <DicomPane
              key={index}
              series={seriesOf(id)}
              text={text}
              measuring={measuring}
              active={index === active}
              compared={comparing}
              linked={comparing && linked}
              toolbar={toolbar}
              primaryTool={primaryTool}
              otherImageId={index === active ? null : shown[active] ?? null}
              onPrimaryTool={setPrimaryTool}
              onActivate={() => setActive(index)}
              onShown={showIn[index]}
            />
          ))}
        </div>
      </div>
    </div>
  );
}
