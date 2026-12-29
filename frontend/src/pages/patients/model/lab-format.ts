import type { LabCategoryLang } from "./lab-categories";

/** Three decimals may be thousands: such a number stays as it is printed. */
const DECIMAL = /(?<![\d.,])(\d+)[.,](\d{1,2}|\d{4,})(?![\d.,])/g;

const withSeparator = (text: string, lang: LabCategoryLang) => text.replace(DECIMAL, lang === "en" ? "$1.$2" : "$1,$2");

/** One way of writing a norm: "<= 5.7", "< 5,7" and "65 - 100" as "≤5,7", "<5,7" and "65–100". */
export function formatLabReference(text: string | null | undefined, lang: LabCategoryLang): string {
  return withSeparator((text ?? "").trim(), lang)
    .replace(/<\s*=|≤/g, "≤")
    .replace(/>\s*=|≥/g, "≥")
    .replace(/([<>≤≥])\s+(?=\d)/g, "$1")
    .replace(/(\d)\s*[-–—]\s*(?=\d)/g, "$1–");
}

/** A result in the reader's way of writing numbers; its digits stay as they are printed. */
export function formatLabResult(
  result: { result_text: string; numeric_result?: number | string | null },
  lang: LabCategoryLang,
): string {
  const text = result.result_text.trim();
  const match = /^((?:[<>]=?|[≤≥])?)\s*(\d+)[.,](\d+)$/.exec(text);
  if (!match) return text.replace(/^([<>]=?|[≤≥])\s+(?=\d)/, "$1");
  const [, comparator, whole, decimals] = match;
  const stored = result.numeric_result;
  const known = stored !== null && stored !== undefined && stored !== "";
  if (known ? Number(`${whole}.${decimals}`) !== Number(stored) : decimals.length === 3) return text;
  return `${comparator}${whole}${lang === "en" ? "." : ","}${decimals}`;
}
