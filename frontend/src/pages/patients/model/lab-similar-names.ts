import { labLooseKey, labUnitKey } from "./lab-categories";

export interface LabNameUse {
  name: string;
  units: readonly string[];
}

/** Letters to change until one text is the other; stops counting beyond `limit`. */
function distance(a: string, b: string, limit: number): number {
  if (Math.abs(a.length - b.length) > limit) return limit + 1;
  let previous = Array.from({ length: b.length + 1 }, (_, index) => index);
  for (let row = 1; row <= a.length; row += 1) {
    const current = [row];
    for (let column = 1; column <= b.length; column += 1) {
      current[column] = Math.min(
        previous[column] + 1,
        current[column - 1] + 1,
        previous[column - 1] + (a[row - 1] === b[column - 1] ? 0 : 1),
      );
    }
    if (Math.min(...current) > limit) return limit + 1;
    previous = current;
  }
  return previous[b.length];
}

const digitsOf = (text: string) => text.replace(/\D/g, "");
const withoutBrackets = (name: string) => labLooseKey(name.replace(/\([^()]*\)/g, " "));
const inBrackets = (name: string) => [...name.matchAll(/\(([^()]*)\)/g)].map((match) => labLooseKey(match[1])).filter((key) => key.length >= 2);

function similar(a: LabNameUse, b: LabNameUse): boolean {
  const units = (use: LabNameUse) => use.units.map(labUnitKey).filter(Boolean);
  const [unitsA, unitsB] = [units(a), units(b)];
  // Other units are mostly other measurements: "Albumin" in % and in g/l.
  if (unitsA.length > 0 && unitsB.length > 0 && !unitsA.some((unit) => unitsB.includes(unit))) return false;
  const [keyA, keyB] = [labLooseKey(a.name), labLooseKey(b.name)];
  // "Vitamin B1" and "Vitamin B12", "Interleukin 6" and "8" differ by a digit only.
  if (digitsOf(keyA) !== digitsOf(keyB)) return false;
  const [coreA, coreB] = [withoutBrackets(a.name), withoutBrackets(b.name)];
  if (coreA.length >= 2 && coreA === coreB) return true;
  if (inBrackets(a.name).includes(coreB) || inBrackets(b.name).includes(coreA)) return true;
  const shorter = Math.min(keyA.length, keyB.length);
  if (shorter < 6) return false;
  // One letter apart may be another analyte in short names: "Immunglobulin A" and "G".
  if (keyA.slice(0, -1) === keyB.slice(0, -1) && keyA.length === keyB.length) return false;
  const limit = shorter >= 12 ? 2 : 1;
  return distance(keyA, keyB, limit) <= limit;
}

/** Names that look like one analyte. Proposals only: the office decides. */
export function similarLabNames(uses: readonly LabNameUse[]): string[][] {
  const group = new Map<number, number>();
  const root = (index: number): number => {
    const parent = group.get(index) ?? index;
    return parent === index ? index : root(parent);
  };
  for (let a = 0; a < uses.length; a += 1) {
    for (let b = a + 1; b < uses.length; b += 1) {
      if (root(a) !== root(b) && similar(uses[a], uses[b])) group.set(root(b), root(a));
    }
  }
  const found = new Map<number, string[]>();
  uses.forEach((use, index) => {
    const key = root(index);
    found.set(key, [...(found.get(key) ?? []), use.name]);
  });
  return [...found.values()].filter((names) => names.length > 1);
}
