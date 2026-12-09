import { useCallback, useMemo, useState } from "react";

import { Languages, LoaderCircle, TriangleAlert } from "lucide-react";

import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { apiFetch } from "@/lib/api";
import { portalText, type PortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";

/**
 * Machine translation of the staff-written texts of a screen (owner
 * 2026-11-28): recommendations and visit titles are written in German, the
 * patient reads the portal in another language. The offline service of the
 * server translates them (`POST /translations/texts`); the original stays one
 * click away and the result is marked as machine-made.
 */
type TranslationsResponse = { translations: { source: string; text: string | null }[]; failed: number };

export type ScreenTranslation = {
  /** Texts worth translating exist and the screen is not German. */
  available: boolean;
  active: boolean;
  busy: boolean;
  failed: boolean;
  toggle: () => void;
  /** The translation of a text while it is switched on, else the text. */
  tr: <T extends string | null | undefined>(text: T) => T | string;
};

/** Staff write in German: a German screen needs no translation. */
const SOURCE_LANGUAGE = "de";

export function useScreenTranslation(texts: (string | null | undefined)[], lang: string): ScreenTranslation {
  const [active, setActive] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [known, setKnown] = useState<Record<string, string | null>>({});
  // The list is rebuilt on every render; its content decides.
  const signature = texts.map((text) => text?.trim() ?? "").join("\u0000");
  const wanted = useMemo(() => [...new Set(signature.split("\u0000").filter(Boolean))], [signature]);
  const cacheKey = useCallback((text: string) => `${lang}\u0000${text}`, [lang]);

  const load = useCallback(async () => {
    const missing = wanted.filter((text) => !(cacheKey(text) in known));
    if (!missing.length) return true;
    const answer = await apiFetch<TranslationsResponse>("/translations/texts", {
      method: "POST",
      body: JSON.stringify({ target_language: lang, texts: missing.slice(0, 60) }),
    });
    setKnown((current) => {
      const next = { ...current };
      for (const item of answer.translations) next[cacheKey(item.source)] = item.text;
      return next;
    });
    return answer.failed === 0;
  }, [cacheKey, known, lang, wanted]);

  const toggle = useCallback(() => {
    if (busy) return;
    if (active) {
      setActive(false);
      return;
    }
    setBusy(true);
    setFailed(false);
    load()
      .then((complete) => {
        setActive(true);
        setFailed(!complete);
      })
      .catch(() => setFailed(true))
      .finally(() => setBusy(false));
  }, [active, busy, load]);

  const tr = useCallback(
    <T extends string | null | undefined>(text: T): T | string => {
      if (!active || !text) return text;
      return known[cacheKey(text.trim())] ?? text;
    },
    [active, cacheKey, known],
  );

  return { available: lang !== SOURCE_LANGUAGE && wanted.length > 0, active, busy, failed, toggle, tr };
}

export function autoTranslationLegalCopy(lang: PortalLang | string): {
  disclaimer: string;
  shortTooltip: string;
  showOriginalShort: string;
  showOriginalWithLang: string;
  openOriginalWithLang: string;
  backToTranslation: string;
  viewingOriginalLabel: string;
  machineTranslatedBadge: string;
  translateLabel: string;
  unavailableLabel: string;
} {
  return portalText(lang, {
    de: {
      disclaimer:
        "Die automatische Übersetzung dient ausschließlich der Orientierung. Rechtlich und medizinisch maßgeblich ist ausschließlich das deutsche Original.",
      shortTooltip:
        "Automatische Übersetzung zur Orientierung; maßgeblich ist ausschließlich das deutsche Original.",
      showOriginalShort: "Original anzeigen",
      showOriginalWithLang: "Original anzeigen (DE)",
      openOriginalWithLang: "Original öffnen (DE)",
      backToTranslation: "Zur Übersetzung",
      viewingOriginalLabel: "Originaldokument (DE)",
      machineTranslatedBadge: "Maschinelle Übersetzung",
      translateLabel: "Übersetzen",
      unavailableLabel: "Übersetzung nicht verfügbar",
    },
    ru: {
      disclaimer:
        "Автоматический перевод носит исключительно информационный характер. Юридически и медицински определяющим является оригинал на немецком языке.",
      shortTooltip:
        "Автоматический перевод носит информационный характер; определяющим является оригинал на немецком языке.",
      showOriginalShort: "Показать оригинал",
      showOriginalWithLang: "Показать оригинал (DE)",
      openOriginalWithLang: "Открыть оригинал (DE)",
      backToTranslation: "Вернуться к переводу",
      viewingOriginalLabel: "Оригинал документа (DE)",
      machineTranslatedBadge: "Машинный перевод",
      translateLabel: "Перевести",
      unavailableLabel: "Перевод недоступен",
    },
    en: {
      disclaimer:
        "Automatic translation is provided for orientation purposes only. Only the German original is legally and medically binding.",
      shortTooltip:
        "Automatic translation for orientation only; only the German original is binding.",
      showOriginalShort: "Show original",
      showOriginalWithLang: "Show original (DE)",
      openOriginalWithLang: "Open original (DE)",
      backToTranslation: "Back to translation",
      viewingOriginalLabel: "Original document (DE)",
      machineTranslatedBadge: "Machine translation",
      translateLabel: "Translate",
      unavailableLabel: "Translation unavailable",
    },
    es: {
      disclaimer:
        "La traducción automática tiene carácter meramente orientativo. Únicamente el original en alemán es vinculante a efectos legales y médicos.",
      shortTooltip:
        "Traducción automática meramente orientativa; únicamente el original en alemán es vinculante.",
      showOriginalShort: "Ver original",
      showOriginalWithLang: "Mostrar original (DE)",
      openOriginalWithLang: "Abrir original (DE)",
      backToTranslation: "Volver a la traducción",
      viewingOriginalLabel: "Documento original (DE)",
      machineTranslatedBadge: "Traducción automática",
      translateLabel: "Traducir",
      unavailableLabel: "Traducción no disponible",
    },
  });
}

/** «Перевести» / «Показать оригинал» for a page header, with the machine-translation mark. */
export function ScreenTranslateButton({ translation, lang }: { translation: ScreenTranslation; lang: PortalLang | string }) {
  if (!translation.available) return null;
  const copy = autoTranslationLegalCopy(lang);
  return (
    <>
      {translation.active ? (
        <StatusChip
          tone="info"
          title={copy.shortTooltip}
          className="max-lg:col-span-full max-lg:w-full max-lg:justify-center"
          data-testid="screen-translation-mark"
        >
          {copy.machineTranslatedBadge}
        </StatusChip>
      ) : null}
      {translation.failed ? (
        <StatusChip tone="warning" role="status" className="max-lg:col-span-full max-lg:w-full max-lg:justify-center" data-testid="screen-translation-failed">
          {copy.unavailableLabel}
        </StatusChip>
      ) : null}
      <Button
        type="button"
        variant="outline"
        className="min-h-11 rounded-lg sm:min-h-9 [@media(pointer:coarse)_and_(hover:none)]:min-h-11"
        disabled={translation.busy}
        aria-pressed={translation.active}
        data-testid="screen-translate"
        onClick={translation.toggle}
      >
        {translation.busy ? <LoaderCircle className="size-4 animate-spin" /> : <Languages className="size-4" />}
        {translation.active ? copy.showOriginalShort : copy.translateLabel}
      </Button>
    </>
  );
}

/**
 * Legal auto-translation disclaimer banner displayed whenever automatic screen
 * translation is active, with a one-click return to the German original.
 */
export function ScreenTranslationDisclaimer({
  translation,
  lang,
  className,
}: {
  translation: Pick<ScreenTranslation, "active" | "busy" | "toggle">;
  lang: PortalLang | string;
  className?: string;
}) {
  if (!translation.active) return null;
  const copy = autoTranslationLegalCopy(lang);
  return (
    <div
      role="note"
      data-testid="screen-translation-disclaimer"
      className={cn(
        "flex flex-col gap-2.5 rounded-xl border border-amber-200 bg-amber-50/90 px-3.5 py-2.5 text-xs leading-relaxed text-amber-950 sm:flex-row sm:items-center sm:justify-between dark:border-amber-900/70 dark:bg-amber-950/35 dark:text-amber-100",
        className,
      )}
    >
      <div className="flex min-w-0 items-start gap-2">
        <TriangleAlert
          aria-hidden="true"
          className="mt-0.5 size-4 shrink-0 text-amber-700 dark:text-amber-300"
        />
        <p className="min-w-0">{copy.disclaimer}</p>
      </div>
      <Button
        type="button"
        variant="outline"
        size="sm"
        disabled={translation.busy}
        data-testid="screen-translation-show-original"
        onClick={translation.toggle}
        className="min-h-10 shrink-0 gap-1.5 rounded-lg border-amber-300 bg-background/90 text-xs text-amber-950 hover:bg-amber-100 sm:h-8 sm:min-h-0 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-100 dark:hover:bg-amber-900/50 pointer-coarse:min-h-11"
      >
        <Languages aria-hidden="true" className="size-3.5 shrink-0" />
        {copy.showOriginalWithLang}
      </Button>
    </div>
  );
}
