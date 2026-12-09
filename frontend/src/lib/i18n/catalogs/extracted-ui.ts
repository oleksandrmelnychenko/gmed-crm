import { extractedUiDe } from "./extracted-ui.de";
import { extractedUiRu } from "./extracted-ui.ru";

export interface ExtractedUiTranslations {
  uiText: Record<string, string>;
}

export type ExtractedUiKey = keyof typeof extractedUiDe | keyof typeof extractedUiRu;

export { extractedUiDe, extractedUiRu };
