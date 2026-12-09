import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";

export type TranslationGlossaryEntryKind =
  | "term"
  | "abbreviation"
  | "heading"
  | "rewrite";

export type TranslationGlossaryLanguage = "de" | "ru" | "uk" | "en" | "es";

export type TranslationGlossaryEntry = {
  id: string;
  entry_kind: TranslationGlossaryEntryKind;
  source_language: TranslationGlossaryLanguage;
  target_language: TranslationGlossaryLanguage | null;
  source_text: string;
  target_text: string;
  case_sensitive: boolean;
  is_active: boolean;
  notes: string | null;
  created_by?: string | null;
  updated_by?: string | null;
  created_at?: string;
  updated_at: string;
};

export type TranslationGlossaryListResponse = {
  items: TranslationGlossaryEntry[];
  total: number;
};

export type TranslationGlossaryMutationPayload = {
  entry_kind: TranslationGlossaryEntryKind;
  source_language: TranslationGlossaryLanguage;
  target_language: TranslationGlossaryLanguage | null;
  source_text: string;
  target_text: string;
  case_sensitive: boolean;
  is_active: boolean;
  notes: string | null;
};

export const TRANSLATION_GLOSSARY_KINDS: readonly TranslationGlossaryEntryKind[] = [
  "term",
  "abbreviation",
  "heading",
  "rewrite",
];

export const TRANSLATION_GLOSSARY_LANGUAGES: readonly TranslationGlossaryLanguage[] = [
  "de",
  "ru",
  "en",
  "es",
  "uk",
];

export const TRANSLATION_GLOSSARY_VIEW_ROLES = [
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "it_admin",
] as const;

export const TRANSLATION_GLOSSARY_MANAGE_ROLES = [
  "ceo",
  "patient_manager",
  "teamlead_interpreter",
  "it_admin",
] as const;

export function canViewTranslationGlossary(role?: string | null): boolean {
  return Boolean(
    role &&
      (TRANSLATION_GLOSSARY_VIEW_ROLES as readonly string[]).includes(role),
  );
}

export function canManageTranslationGlossary(role?: string | null): boolean {
  return Boolean(
    role &&
      (TRANSLATION_GLOSSARY_MANAGE_ROLES as readonly string[]).includes(role),
  );
}

export function entryKindRequiresTargetLanguage(
  kind: TranslationGlossaryEntryKind,
): boolean {
  return kind === "term" || kind === "heading";
}

export function normalizeGlossaryLanguage(
  value: string | null | undefined,
  fallback: TranslationGlossaryLanguage = "de",
): TranslationGlossaryLanguage {
  const normalized = value?.trim().toLowerCase() ?? "";
  if (normalized === "ua") return "uk";
  if (
    (TRANSLATION_GLOSSARY_LANGUAGES as readonly string[]).includes(normalized)
  ) {
    return normalized as TranslationGlossaryLanguage;
  }
  return fallback;
}

export function translationGlossaryKindLabel(
  kind: TranslationGlossaryEntryKind,
  lang: string,
): string {
  const de = lang === "de";
  switch (kind) {
    case "term":
      return de ? "Begriff / Phrase" : "Термин / фраза";
    case "abbreviation":
      return de ? "Abkürzung" : "Аббревиатура";
    case "heading":
      return de ? "Überschrift" : "Заголовок раздела";
    case "rewrite":
      return de ? "Umformulierung" : "Перефразирование";
  }
}

export function translationGlossaryKindHint(
  kind: TranslationGlossaryEntryKind,
  lang: string,
): string {
  const de = lang === "de";
  switch (kind) {
    case "term":
      return de
        ? "Ersetzt einen Fachbegriff oder eine feste Wendung in der gewählten Zielsprache."
        : "Заменяет медицинский термин или устойчивую фразу для выбранного целевого языка.";
    case "abbreviation":
      return de
        ? "Löst medizinische Abkürzungen vor der Übersetzung auf (optional für alle Zielsprachen)."
        : "Расшифровывает медицинскую аббревиатуру до перевода (можно задать для всех языков).";
    case "heading":
      return de
        ? "Einheitliche Übersetzung für Abschnittsüberschriften in Befunden und Briefen."
        : "Единый перевод для заголовков разделов в заключениях и письмах.";
    case "rewrite":
      return de
        ? "Formuliert unklare Ausgangstexte vor dem Übersetzen klar um (optional für alle Zielsprachen)."
        : "Уточняет или переформулирует исходный фрагмент перед переводом (можно для всех языков).";
  }
}

export function translationGlossaryLanguageLabel(
  code: TranslationGlossaryLanguage | "" | null | undefined,
  lang: string,
): string {
  const de = lang === "de";
  switch (code) {
    case "de":
      return de ? "Deutsch (DE)" : "Немецкий (DE)";
    case "ru":
      return de ? "Russisch (RU)" : "Русский (RU)";
    case "en":
      return de ? "Englisch (EN)" : "Английский (EN)";
    case "es":
      return de ? "Spanisch (ES)" : "Испанский (ES)";
    case "uk":
      return de ? "Ukrainisch (UK)" : "Украинский (UK)";
    default:
      return de ? "Alle Zielsprachen" : "Все целевые языки";
  }
}

export function validateTranslationGlossaryForm(
  input: {
    entry_kind: TranslationGlossaryEntryKind;
    source_language: TranslationGlossaryLanguage;
    target_language: TranslationGlossaryLanguage | "";
    source_text: string;
    target_text: string;
    notes: string;
  },
  lang: string,
): string | null {
  const de = lang === "de";
  const sourceText = input.source_text.trim();
  const targetText = input.target_text.trim();
  const notes = input.notes.trim();

  if (!sourceText) {
    return de
      ? "Bitte geben Sie den Ausgangsbegriff oder die Abkürzung ein."
      : "Введите исходный термин, аббревиатуру или фразу.";
  }
  if (sourceText.length > 256) {
    return de
      ? "Der Ausgangstext darf höchstens 256 Zeichen enthalten."
      : "Исходный текст не должен превышать 256 символов.";
  }
  if (!targetText) {
    return de
      ? "Bitte geben Sie die gewünschte Übersetzung oder Ersetzung ein."
      : "Введите целевой перевод или замену.";
  }
  if (targetText.length > 512) {
    return de
      ? "Der Zieltext darf höchstens 512 Zeichen enthalten."
      : "Целевой текст не должен превышать 512 символов.";
  }
  if (entryKindRequiresTargetLanguage(input.entry_kind) && !input.target_language) {
    return de
      ? "Für Begriffe und Überschriften muss eine Zielsprache gewählt werden."
      : "Для терминов и заголовков необходимо выбрать целевой язык.";
  }
  if (notes.length > 500) {
    return de
      ? "Die Notiz darf höchstens 500 Zeichen enthalten."
      : "Комментарий не должен превышать 500 символов.";
  }
  return null;
}

export function localizeTranslationGlossaryError(
  error: unknown,
  lang: string,
): string {
  const de = lang === "de";
  const status = error instanceof ApiRequestError ? error.status : undefined;
  const code =
    error instanceof ApiRequestError ? (error.code ?? "").toLowerCase() : "";
  const rawMessage =
    error instanceof Error ? error.message.trim() : "";
  const lower = rawMessage.toLowerCase();

  if (
    status === 409 ||
    code === "translation_glossary_duplicate" ||
    lower.includes("duplicate") ||
    lower.includes("already exists")
  ) {
    return de
      ? "Für diesen Typ, diese Sprache und diesen Ausgangstext existiert bereits ein Glossareintrag."
      : "Запись для этого типа, языка и исходного текста уже существует в глоссарии.";
  }

  if (status === 404 || lower.includes("not found")) {
    return de
      ? "Der Glossareintrag wurde nicht gefunden (möglicherweise wurde er bereits gelöscht)."
      : "Запись глоссария не найдена (возможно, она уже была удалена).";
  }

  if (status === 403 || lower.includes("forbidden")) {
    return de
      ? "Sie haben keine Berechtigung, das Übersetzungsglossar zu bearbeiten."
      : "Недостаточно прав для редактирования глоссария переводов.";
  }

  if (status === 400 || status === 422) {
    if (lower.includes("target_language")) {
      return de
        ? "Für diesen Regeltyp ist eine gültige Zielsprache erforderlich."
        : "Для выбранного типа правила необходимо указать корректный целевой язык.";
    }
    if (lower.includes("source_language")) {
      return de
        ? "Die ausgewählte Ausgangssprache wird nicht unterstützt."
        : "Выбранный исходный язык не поддерживается.";
    }
    if (lower.includes("entry_kind")) {
      return de
        ? "Der ausgewählte Regeltyp ist ungültig."
        : "Выбран недопустимый тип правила глоссария.";
    }
    if (lower.includes("source_text")) {
      return de
        ? "Der Ausgangstext muss zwischen 1 und 256 Zeichen lang sein."
        : "Исходный текст должен содержать от 1 до 256 символов.";
    }
    if (lower.includes("target_text")) {
      return de
        ? "Der Zieltext muss zwischen 1 und 512 Zeichen lang sein."
        : "Целевой текст должен содержать от 1 до 512 символов.";
    }
    if (lower.includes("notes")) {
      return de
        ? "Die Notiz darf höchstens 500 Zeichen enthalten."
        : "Комментарий не должен превышать 500 символов.";
    }
    return de
      ? "Bitte prüfen Sie die Eingaben der Glossarregel."
      : "Проверьте корректность заполнения полей правила глоссария.";
  }

  return de
    ? "Das Übersetzungsglossar konnte nicht geladen oder gespeichert werden. Bitte versuchen Sie es erneut."
    : "Не удалось загрузить или сохранить глоссарий переводов. Попробуйте ещё раз.";
}

export function listTranslationGlossary(): Promise<TranslationGlossaryListResponse> {
  return apiFetch<TranslationGlossaryListResponse>("/translation-glossary");
}

export async function createTranslationGlossaryEntry(
  payload: TranslationGlossaryMutationPayload,
): Promise<TranslationGlossaryEntry> {
  const created = await apiFetch<TranslationGlossaryEntry>(
    "/translation-glossary",
    {
      method: "POST",
      body: JSON.stringify(payload),
    },
  );
  clearApiCache("/translation-glossary");
  return created;
}

export async function updateTranslationGlossaryEntry(
  id: string,
  payload: TranslationGlossaryMutationPayload,
): Promise<TranslationGlossaryEntry> {
  const updated = await apiFetch<TranslationGlossaryEntry>(
    `/translation-glossary/${encodeURIComponent(id)}/update`,
    {
      method: "POST",
      body: JSON.stringify(payload),
    },
  );
  clearApiCache("/translation-glossary");
  return updated;
}

export async function deleteTranslationGlossaryEntry(
  id: string,
): Promise<{ ok: boolean }> {
  const result = await apiFetch<{ ok: boolean }>(
    `/translation-glossary/${encodeURIComponent(id)}`,
    {
      method: "DELETE",
    },
  );
  clearApiCache("/translation-glossary");
  return result;
}
