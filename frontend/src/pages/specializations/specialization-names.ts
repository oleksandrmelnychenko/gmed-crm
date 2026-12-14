export type LocalizedNames = {
  name_de?: string | null;
  name_ru?: string | null;
  name_en?: string | null;
  name_es?: string | null;
};

const LANGUAGE_FIELDS = [
  ["RU", "name_ru"],
  ["EN", "name_en"],
  ["ES", "name_es"],
] as const;

function sameName(left: string, right: string) {
  return left.localeCompare(right, undefined, { sensitivity: "accent" }) === 0;
}

export function differingLanguageNames(item: LocalizedNames) {
  const german = item.name_de?.trim() ?? "";
  const parts = german ? [`DE: ${german}`] : [];
  for (const [label, field] of LANGUAGE_FIELDS) {
    const name = item[field]?.trim() ?? "";
    if (name && !(german && sameName(name, german))) parts.push(`${label}: ${name}`);
  }
  return parts;
}

export function secondaryName(shown: string, other: string | null | undefined) {
  const name = other?.trim() ?? "";
  return name && !sameName(name, shown.trim()) ? name : null;
}
