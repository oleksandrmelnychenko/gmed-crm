const DOCTOR_SALUTATIONS = ["Herr", "Frau"] as const;

function salutationToken(token: string): string {
  const lower = token.toLowerCase();
  return DOCTOR_SALUTATIONS.find((salutation) => salutation.toLowerCase() === lower) ?? "";
}

/**
 * German order for a doctor's name: salutation first, then the academic title,
 * then the name — «Herr Dr. Thomas Platzer», «Frau Prof. Dr. Anna Weber».
 * The salutation is usually stored at the start of the name («Herr Thomas
 * Platzer»), so a plain `[title, name].join(" ")` gives «Dr. Herr …».
 * A salutation found in the title is moved to the front too, and never doubled.
 */
export function doctorNameWithTitle(
  title: string | null | undefined,
  name: string | null | undefined,
): string {
  let salutation = "";
  const titleParts: string[] = [];
  for (const token of (title ?? "").trim().split(/\s+/).filter(Boolean)) {
    const found = salutationToken(token);
    if (found) salutation ||= found;
    else titleParts.push(token);
  }
  const nameParts = (name ?? "").trim().split(/\s+/).filter(Boolean);
  const leading = nameParts[0] ? salutationToken(nameParts[0]) : "";
  if (leading) {
    salutation = leading;
    nameParts.shift();
  }
  return [salutation, ...titleParts, ...nameParts].filter(Boolean).join(" ");
}
