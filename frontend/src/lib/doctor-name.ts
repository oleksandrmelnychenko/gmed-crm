const DOCTOR_SALUTATIONS = ["Herr", "Frau"] as const;

function salutationToken(token: string): string {
  const lower = token.toLowerCase();
  return DOCTOR_SALUTATIONS.find((salutation) => salutation.toLowerCase() === lower) ?? "";
}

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
