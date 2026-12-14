import { ApiRequestError, isLocalizedApiError } from "@/lib/api";
import { getLang, uiText, type Lang } from "@/lib/i18n";

const RECORD_UNAVAILABLE_TEXT = {
  ru: "Запись не найдена или недоступна для вашей роли.",
  de: "Der Eintrag wurde nicht gefunden oder ist für Ihre Rolle nicht freigegeben.",
} as const;

export function recordLoadErrorText(error: unknown, lang?: Lang): string {
  if (
    error instanceof ApiRequestError
    && (error.status === 400 || error.status === 403 || error.status === 404 || error.status === 422)
  ) {
    return RECORD_UNAVAILABLE_TEXT[lang ?? getLang()];
  }
  if (isLocalizedApiError(error)) return error.message;
  return uiText("patient_section_load_failed", lang);
}

export function sectionLoadErrorText(error: unknown, lang?: Lang): string {
  if (isLocalizedApiError(error)) return error.message;
  if (error instanceof ApiRequestError && (error.status === 401 || error.status === 403)) {
    return uiText("patient_section_load_forbidden", lang);
  }
  return uiText("patient_section_load_failed", lang);
}
