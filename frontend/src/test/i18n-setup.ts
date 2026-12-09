import { ensureLangLoaded, type Lang, type Translations } from "@/lib/i18n";

const [de, ru] = await Promise.all([ensureLangLoaded("de"), ensureLangLoaded("ru")]);
(
  globalThis as { __GMED_PRELOADED_I18N__?: Partial<Record<Lang, Translations>> }
).__GMED_PRELOADED_I18N__ = { de, ru };
