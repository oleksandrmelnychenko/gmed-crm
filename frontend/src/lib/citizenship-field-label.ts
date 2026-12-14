export const CITIZENSHIP_FIELD_LABELS = {
  ru: "Гражданство (если несколько — укажите все)",
  de: "Staatsangehörigkeit (bei mehreren alle angeben)",
  uk: "Громадянство (якщо кілька — вкажіть усі)",
  en: "Citizenship (if several, list all)",
} as const;

export function citizenshipFieldLabel(lang: string): string {
  return Object.prototype.hasOwnProperty.call(CITIZENSHIP_FIELD_LABELS, lang)
    ? CITIZENSHIP_FIELD_LABELS[lang as keyof typeof CITIZENSHIP_FIELD_LABELS]
    : CITIZENSHIP_FIELD_LABELS.de;
}

export const CITIZENSHIP_PLACEHOLDERS = {
  ru: "Выберите страны",
  de: "Länder wählen",
  uk: "Виберіть країни",
  en: "Choose countries",
} as const;

export function citizenshipPlaceholder(lang: string): string {
  return Object.prototype.hasOwnProperty.call(CITIZENSHIP_PLACEHOLDERS, lang)
    ? CITIZENSHIP_PLACEHOLDERS[lang as keyof typeof CITIZENSHIP_PLACEHOLDERS]
    : CITIZENSHIP_PLACEHOLDERS.de;
}
