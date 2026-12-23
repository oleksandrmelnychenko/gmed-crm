// How long a line on an image really is. A wrong number is worse than none, so a
// length is given only where the file states a scale that means something.

type Point = readonly number[];

interface UltrasoundRegion {
  minX: number;
  maxX: number;
  minY: number;
  maxY: number;
  /** Millimetres of one pixel. */
  x: number;
  y: number;
}

export interface RulerScale {
  /** Millimetres of one pixel across and down. */
  x: number;
  y: number;
  /** An X-ray shows the body a little larger than it is. */
  approximate: boolean;
  /** Ultrasound: only inside these areas of the picture. */
  regions?: UltrasoundRegion[];
}

/** The few header fields the scale comes from, under their DICOM names. */
export interface ScaleHeader {
  Modality?: unknown;
  ImageType?: unknown;
  PixelSpacing?: unknown;
  ImagerPixelSpacing?: unknown;
  SequenceOfUltrasoundRegions?: unknown;
}

const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : value == null ? [] : [value]);

const SLICES = new Set(["CT", "MR", "PT", "NM"]);
const PROJECTIONS = new Set(["CR", "DX", "MG", "RF", "XA", "RG", "IO", "PX"]);
const CENTIMETRES = 3;

/** The distance of the rows comes first in the file. */
function spacingOf(value: unknown): [number, number] | null {
  const [rows, columns] = list(value).map(Number);
  return rows > 0 && columns > 0 ? [rows, columns] : null;
}

export function rulerScaleOf(header: ScaleHeader): RulerScale | null {
  const modality = String(header.Modality ?? "").trim();
  const spacing = spacingOf(header.PixelSpacing);
  if (SLICES.has(modality)) {
    if (!spacing) return null;
    // The overview of a CT is an X-ray, not a slice.
    const overview = modality === "CT" && list(header.ImageType).some((part) => String(part).toUpperCase().includes("LOCALIZER"));
    return { x: spacing[1], y: spacing[0], approximate: overview };
  }
  if (PROJECTIONS.has(modality)) {
    const detector = spacing ?? spacingOf(header.ImagerPixelSpacing);
    return detector ? { x: detector[1], y: detector[0], approximate: true } : null;
  }
  if (modality === "US") {
    const regions = list(header.SequenceOfUltrasoundRegions)
      .map((item) => {
        const field = (name: string) => Number((item as Record<string, unknown>)[name]);
        return {
          minX: field("RegionLocationMinX0"),
          maxX: field("RegionLocationMaxX1"),
          minY: field("RegionLocationMinY0"),
          maxY: field("RegionLocationMaxY1"),
          x: Math.abs(field("PhysicalDeltaX")) * 10,
          y: Math.abs(field("PhysicalDeltaY")) * 10,
          centimetres: field("PhysicalUnitsXDirection") === CENTIMETRES && field("PhysicalUnitsYDirection") === CENTIMETRES,
        };
      })
      .filter((region) => region.centimetres && region.x > 0 && region.y > 0);
    return regions.length > 0 ? { x: 0, y: 0, approximate: false, regions } : null;
  }
  // Scans, photos and screen copies carry no scale, or one that means nothing.
  return null;
}

/** Points in pixels of the image. */
export function lengthInMillimetres(scale: RulerScale, from: Point, to: Point): number | null {
  const inside = (region: UltrasoundRegion, [x, y]: Point) =>
    x >= region.minX && x <= region.maxX && y >= region.minY && y <= region.maxY;
  const step = scale.regions ? scale.regions.find((region) => inside(region, from) && inside(region, to)) : scale;
  if (!step) return null;
  return Math.hypot((to[0] - from[0]) * step.x, (to[1] - from[1]) * step.y);
}

export function lengthText(millimetres: number, approximate: boolean, text: { locale: string; millimetres: string }) {
  const digits = approximate ? 0 : 1;
  const value = new Intl.NumberFormat(text.locale, { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(millimetres);
  return `${approximate ? "≈ " : ""}${value} ${text.millimetres}`;
}

const BAR_LENGTHS = [1, 2, 5, 10, 20, 50, 80, 100, 150, 200, 300, 500];

/** The longest round length that fits beside the image. */
export function scaleBarOf(millimetresPerPixel: number, room: number): { millimetres: number; pixels: number } | null {
  if (!(millimetresPerPixel > 0)) return null;
  const millimetres = BAR_LENGTHS.findLast((length) => length / millimetresPerPixel <= room);
  return millimetres ? { millimetres, pixels: millimetres / millimetresPerPixel } : null;
}
