/** For every base line the index of its counterpart in `other`, or -1 (longest common subsequence). */
function matchLines(base: string[], other: string[]): number[] {
  const width = other.length + 1;
  const lengths = new Uint16Array((base.length + 1) * width);
  for (let i = base.length - 1; i >= 0; i -= 1) {
    for (let j = other.length - 1; j >= 0; j -= 1) {
      lengths[i * width + j] =
        base[i] === other[j]
          ? lengths[(i + 1) * width + j + 1]! + 1
          : Math.max(lengths[(i + 1) * width + j]!, lengths[i * width + j + 1]!);
    }
  }
  const matches = new Array<number>(base.length).fill(-1);
  let i = 0;
  let j = 0;
  while (i < base.length && j < other.length) {
    if (base[i] === other[j]) {
      matches[i] = j;
      i += 1;
      j += 1;
    } else if (lengths[(i + 1) * width + j]! >= lengths[i * width + j + 1]!) i += 1;
    else j += 1;
  }
  return matches;
}

const same = (a: string[], b: string[]) => a.length === b.length && a.every((line, index) => line === b[index]);

/**
 * Two people changed the same notes: a line-wise three-way merge. A place only
 * one of them changed takes that change; a place both changed keeps both
 * texts, mine first. Nothing anybody wrote is dropped.
 */
export function mergeCallNotes(base: string, mine: string, theirs: string): string {
  const baseLines = base.split("\n");
  const myLines = mine.split("\n");
  const theirLines = theirs.split("\n");
  const inMine = matchLines(baseLines, myLines);
  const inTheirs = matchLines(baseLines, theirLines);
  const out: string[] = [];
  let b = 0;
  let m = 0;
  let t = 0;
  for (let next = 0; next <= baseLines.length; next += 1) {
    const end = next === baseLines.length;
    if (!end && (inMine[next]! < 0 || inTheirs[next]! < 0)) continue;
    const nextMine = end ? myLines.length : inMine[next]!;
    const nextTheirs = end ? theirLines.length : inTheirs[next]!;
    const was = baseLines.slice(b, next);
    const my = myLines.slice(m, nextMine);
    const their = theirLines.slice(t, nextTheirs);
    if (same(my, was) || same(my, their)) out.push(...their);
    else if (same(their, was)) out.push(...my);
    else out.push(...my, ...their);
    if (end) break;
    out.push(baseLines[next]!);
    b = next + 1;
    m = nextMine + 1;
    t = nextTheirs + 1;
  }
  return out.join("\n");
}

/** Where a cursor at `position` of `before` belongs once the text became `after`. */
export function shiftCursor(before: string, after: string, position: number): number {
  if (after.startsWith(before.slice(0, position))) return position;
  if (after.endsWith(before.slice(position))) return after.length - (before.length - position);
  return Math.min(position, after.length);
}
