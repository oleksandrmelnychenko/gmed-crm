import { useEffect, useMemo, useRef, useState } from "react";
import { Expand, FileText, Link2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { cn } from "@/lib/utils";

import { loadDicomRuntime } from "./cornerstone-runtime";
import { DicomDocument } from "./dicom-document";
import { DicomPane } from "./dicom-pane";
import type { Place } from "./slice-geometry";
import type { DicomViewerSeries, DicomViewerStudy, DicomViewerText, PrimaryTool, ShownImage } from "./viewer-types";

export type { DicomViewerSeries, DicomViewerText } from "./viewer-types";

const MAX_WINDOWS = 3;

const THUMBNAIL = 112;

interface ThumbnailSource {
  rows: number;
  columns: number;
  slope: number;
  intercept: number;
  windowCenter: number | number[];
  windowWidth: number | number[];
  invert: boolean;
  getPixelData: () => ArrayLike<number>;
}

/** Drawn here from the loaded image: the library's own way changes the image for the viewer. */
function drawThumbnail(canvas: HTMLCanvasElement, image: ThumbnailSource) {
  const context = canvas.getContext("2d");
  if (!context) return;
  const pixels = image.getPixelData();
  const samples = Math.max(1, Math.round(pixels.length / (image.rows * image.columns)));
  const first = (value: number | number[]) => (Array.isArray(value) ? value[0] : value);
  const width = first(image.windowWidth) || 256;
  const low = (first(image.windowCenter) ?? 128) - width / 2;
  const picture = context.createImageData(THUMBNAIL, THUMBNAIL);
  const step = Math.max(image.rows, image.columns) / THUMBNAIL;
  const [left, top] = [(THUMBNAIL - image.columns / step) / 2, (THUMBNAIL - image.rows / step) / 2];
  for (let y = 0; y < THUMBNAIL; y += 1) {
    for (let x = 0; x < THUMBNAIL; x += 1) {
      const [column, row] = [Math.floor((x - left) * step), Math.floor((y - top) * step)];
      const to = (y * THUMBNAIL + x) * 4;
      picture.data[to + 3] = 255;
      if (column < 0 || row < 0 || column >= image.columns || row >= image.rows) continue;
      const from = (row * image.columns + column) * samples;
      for (let channel = 0; channel < 3; channel += 1) {
        const value = samples >= 3
          ? pixels[from + channel]
          : ((pixels[from] * image.slope + image.intercept - low) / width) * 255;
        picture.data[to + channel] = image.invert ? 255 - value : value;
      }
    }
  }
  context.putImageData(picture, 0, 0);
}

/** The middle image of a series, small. */
function SeriesThumbnail({ imageId }: { imageId: string }) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let closed = false;
    void loadDicomRuntime()
      .then(({ core }) => core.imageLoader.loadAndCacheImage(imageId))
      .then((image) => {
        if (!closed) drawThumbnail(canvas, image);
      })
      .catch(() => undefined);
    return () => {
      closed = true;
    };
  }, [imageId]);
  return <canvas ref={canvasRef} aria-hidden width={THUMBNAIL} height={THUMBNAIL} className="size-14 shrink-0 rounded bg-black" />;
}

export function DicomStackViewer({
  series: ownSeries,
  studies = [],
  loadStudy,
  text,
  measuring = false,
  className,
}: {
  series: DicomViewerSeries[];
  /** Other examinations of the patient, to put beside this one. */
  studies?: DicomViewerStudy[];
  loadStudy?: (studyId: string) => Promise<DicomViewerSeries[]>;
  text: DicomViewerText;
  /** Offers the ruler, the comparison and the technical notes. */
  measuring?: boolean;
  className?: string;
}) {
  const [toolbar, setToolbar] = useState<HTMLElement | null>(null);
  const [added, setAdded] = useState<{ study: DicomViewerStudy; series: DicomViewerSeries[] }[]>([]);
  const [adding, setAdding] = useState(false);
  const [addFailed, setAddFailed] = useState(false);
  const [place, setPlace] = useState<Place | null>(null);
  const series = useMemo(() => [...ownSeries, ...added.flatMap((item) => item.series)], [added, ownSeries]);
  // The windows next to each other, by the series they show.
  const [windows, setWindows] = useState<string[]>([(ownSeries.find((item) => !item.documentUrl) ?? ownSeries[0])?.id ?? ""]);
  const [linked, setLinked] = useState(true);
  const [active, setActive] = useState(0);
  const [primaryTool, setPrimaryTool] = useState<PrimaryTool>("pan");
  const [shown, setShown] = useState<(ShownImage | null)[]>([]);
  const showIn = useMemo(() => Array.from({ length: MAX_WINDOWS }, (_, index) => (image: ShownImage) =>
    setShown((current) => Array.from({ length: MAX_WINDOWS }, (_, at) => (at === index ? image : current[at] ?? null)))), []);

  const comparing = windows.length > 1;
  const seriesOf = (id: string) => series.find((item) => item.id === id) ?? series[0];

  /** New windows open with the series that are not on the screen yet. */
  const showWindows = (count: number) => {
    const next = windows.slice(0, count);
    for (const item of series) if (next.length < count && !next.includes(item.id)) next.push(item.id);
    setWindows(next);
    setActive((current) => Math.min(current, next.length - 1));
  };

  const addStudy = async (studyId: string) => {
    const study = studies.find((item) => item.id === studyId);
    if (!study || !loadStudy || adding) return;
    setAdding(true);
    setAddFailed(false);
    try {
      const more = await loadStudy(studyId);
      setAdded((current) => [...current, { study, series: more }]);
      // The same kind of series is what one wants to compare first.
      const shownNow = seriesOf(windows[active]);
      const images = more.filter((item) => !item.documentUrl);
      const match = images.find((item) => item.modality === shownNow.modality && item.label === shownNow.label)
        ?? images.find((item) => item.modality === shownNow.modality) ?? images[0] ?? more[0];
      if (match) {
        setWindows((current) => (current.length > 1 ? current.map((id, index) => (index === current.length - 1 ? match.id : id)) : [...current, match.id]));
      }
    } catch {
      setAddFailed(true);
    } finally {
      setAdding(false);
    }
  };

  const toggleFullscreen = () => {
    if (document.fullscreenElement) void document.exitFullscreen();
    else void document.documentElement.requestFullscreen().catch(() => undefined);
  };

  if (series.length === 0) return null;

  return (
    <div className={cn("flex min-h-0 flex-col gap-2 bg-background lg:flex-row", className)}>
      {series.length > 1 || studies.length > 0 ? (
        <nav aria-label={text.series} className="flex shrink-0 gap-1 overflow-auto lg:w-60 lg:flex-col">
          {[{ study: null, series: ownSeries }, ...added].map((group) => [
            group.study ? <p key={group.study.id} className="shrink-0 self-center px-1 pt-1 text-xs font-medium text-muted-foreground lg:self-start">{group.study.label}</p> : null,
            ...group.series.map((item) => {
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
                {item.documentUrl
                  ? <span className="flex size-14 shrink-0 items-center justify-center rounded bg-muted"><FileText className="size-6 text-muted-foreground" aria-hidden /></span>
                  : <SeriesThumbnail imageId={item.imageIds[Math.floor(item.imageIds.length / 2)]} />}
                <span className="min-w-0">
                  <span className="block truncate font-medium text-foreground">{item.label}</span>
                  {item.detail ? <span className="block truncate text-xs">{item.detail}</span> : null}
                </span>
              </button>
            );
            }),
          ])}
          {loadStudy && studies.some((study) => !added.some((item) => item.study.id === study.id)) ? (
            <NativeComboboxSelect
              aria-label={text.otherStudy}
              className="h-9 w-52 shrink-0 self-center text-sm lg:w-full lg:self-stretch"
              value=""
              disabled={adding}
              onChange={(event) => void addStudy(event.target.value)}
            >
              <option value="">{adding ? text.loading : text.otherStudy}</option>
              {studies.filter((study) => !added.some((item) => item.study.id === study.id)).map((study) => (
                <option key={study.id} value={study.id}>{study.label}</option>
              ))}
            </NativeComboboxSelect>
          ) : null}
          {addFailed ? <p role="alert" className="px-1 text-xs text-destructive">{text.otherStudyFailed}</p> : null}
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
          {windows.map((id, index) => (seriesOf(id).documentUrl ? (
            <DicomDocument
              key={index}
              url={seriesOf(id).documentUrl ?? ""}
              text={text}
              highlighted={comparing && index === active}
              onActivate={() => setActive(index)}
            />
          ) : (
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
              other={index !== active && shown[active]?.seriesId === windows[active] ? shown[active] : null}
              place={place}
              onPlace={setPlace}
              onPrimaryTool={setPrimaryTool}
              onActivate={() => setActive(index)}
              onShown={showIn[index]}
            />
          )))}
        </div>
      </div>
    </div>
  );
}
