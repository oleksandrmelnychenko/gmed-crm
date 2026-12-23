// Where a slice lies in the body, in the coordinates the scanner wrote into the file
// (millimetres; x to the left, y to the back, z to the head of the patient).

export type Vector = readonly [number, number, number];

export interface SlicePlane {
  /** Slices of different examinations share no coordinates. */
  frame: string;
  /** The first pixel. */
  origin: Vector;
  /** Directions of a line and of a column of the image. */
  across: Vector;
  down: Vector;
  /** Size in millimetres. */
  width: number;
  height: number;
}

const dot = (a: Vector, b: Vector) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const move = (from: Vector, direction: Vector, by: number): Vector =>
  [from[0] + direction[0] * by, from[1] + direction[1] * by, from[2] + direction[2] * by];

export function normalOf({ across: a, down: b }: SlicePlane): Vector {
  return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
}

/** The line in which the slice `other` crosses the slice `shown`, as far as `other` reaches. */
export function crossingOf(shown: SlicePlane, other: SlicePlane): [Vector, Vector] | null {
  if (shown.frame !== other.frame) return null;
  const normal = normalOf(shown);
  // Slices that lie side by side have no line worth drawing.
  if (Math.abs(dot(normal, normalOf(other))) > 0.95) return null;
  const right = move(other.origin, other.across, other.width);
  const corners = [other.origin, right, move(right, other.down, other.height), move(other.origin, other.down, other.height)];
  const level = dot(normal, shown.origin);
  const points: Vector[] = [];
  corners.forEach((from, index) => {
    const to = corners[(index + 1) % corners.length];
    const [a, b] = [dot(normal, from) - level, dot(normal, to) - level];
    if (a === b || (a < 0) === (b < 0)) return;
    const part = a / (a - b);
    points.push([from[0] + (to[0] - from[0]) * part, from[1] + (to[1] - from[1]) * part, from[2] + (to[2] - from[2]) * part]);
  });
  return points.length === 2 ? [points[0], points[1]] : null;
}

/** A slice and how many millimetres it lies from what was looked for. */
export interface FoundSlice {
  index: number;
  distance: number;
}

function nearest(count: number, away: (index: number) => number | null): FoundSlice | null {
  let best: FoundSlice | null = null;
  for (let index = 0; index < count; index += 1) {
    const distance = away(index);
    if (distance !== null && (!best || distance < best.distance)) best = { index, distance };
  }
  return best;
}

/**
 * The slice of a parallel series that lies at the same height. Slices that are not
 * loaded yet are unknown (null): the caller judges by the distance.
 */
export function sliceAtSamePlace(planes: readonly (SlicePlane | null)[], target: SlicePlane): FoundSlice | null {
  const normal = normalOf(target);
  const level = dot(normal, target.origin);
  return nearest(planes.length, (index) => {
    const plane = planes[index];
    if (!plane || plane.frame !== target.frame || Math.abs(dot(normal, normalOf(plane))) < 0.95) return null;
    return Math.abs(dot(normal, plane.origin) - level);
  });
}

/** The side of the body a direction points to, as on every scanner: R L, A P, H F. */
export function sideOf(direction: Vector): string {
  return ([[direction[0], "L", "R"], [direction[1], "P", "A"], [direction[2], "H", "F"]] as const)
    .filter(([value]) => Math.abs(value) > 0.2)
    .sort((a, b) => Math.abs(b[0]) - Math.abs(a[0]))
    .map(([value, positive, negative]) => (value > 0 ? positive : negative))
    .join("");
}

/**
 * After a parallel series moved from one slice to another: the slice of this series
 * that lies as much further from where it was then (`own`). Both starting points stay
 * the same while scrolling, so small steps are not lost to rounding. For examinations of different days, whose coordinates
 * do not match but whose slices run the same way.
 */
export function sliceAfterMove(
  planes: readonly (SlicePlane | null)[],
  own: SlicePlane,
  from: SlicePlane,
  to: SlicePlane,
): FoundSlice | null {
  const normal = normalOf(to);
  if (Math.abs(dot(normal, normalOf(from))) < 0.95 || Math.abs(dot(normal, normalOf(own))) < 0.95) return null;
  const level = dot(normal, own.origin) + dot(normal, to.origin) - dot(normal, from.origin);
  return nearest(planes.length, (index) => {
    const plane = planes[index];
    if (!plane || Math.abs(dot(normal, normalOf(plane))) < 0.95) return null;
    return Math.abs(dot(normal, plane.origin) - level);
  });
}

export interface Place {
  frame: string;
  point: Vector;
}

/** How far the place lies from the slice, or null when it is outside the picture. */
export function distanceTo(plane: SlicePlane, place: Place): number | null {
  if (plane.frame !== place.frame) return null;
  const offset: Vector = [place.point[0] - plane.origin[0], place.point[1] - plane.origin[1], place.point[2] - plane.origin[2]];
  const [x, y] = [dot(offset, plane.across), dot(offset, plane.down)];
  if (x < 0 || y < 0 || x > plane.width || y > plane.height) return null;
  return Math.abs(dot(offset, normalOf(plane)));
}

/** The slice that runs closest to a place in the body. */
export function sliceThrough(planes: readonly (SlicePlane | null)[], place: Place): FoundSlice | null {
  return nearest(planes.length, (index) => {
    const plane = planes[index];
    return plane && distanceTo(plane, place);
  });
}
