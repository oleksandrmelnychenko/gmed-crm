/**
 * Free text split into paragraphs at blank lines. Single line breaks stay
 * inside a paragraph (rendered with `whitespace-pre-line`), so a Befund keeps
 * both its paragraphs and its line structure.
 */
export function textParagraphs(text: string | null | undefined): string[] {
  if (!text) return [];
  return text
    .replace(/\r\n?/g, "\n")
    .split(/\n[ \t]*\n/)
    .map((paragraph) =>
      paragraph
        .split("\n")
        .map((line) => line.trimEnd())
        .join("\n")
        .replace(/^\n+|\n+$/g, ""),
    )
    .filter((paragraph) => paragraph.trim() !== "");
}
