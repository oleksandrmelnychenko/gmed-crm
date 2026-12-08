import { useCallback, useMemo, useState } from "react";

import { Languages, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { apiFetch } from "@/lib/api";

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

/** «Перевести» / «Оригинал» for a page header, with the machine-translation mark. */
export function ScreenTranslateButton({ translation, lang }: { translation: ScreenTranslation; lang: string }) {
  if (!translation.available) return null;
  const de = lang === "de";
  return (
    <>
      {translation.active ? (
        <StatusChip tone="info" className="max-lg:col-span-full max-lg:w-full max-lg:justify-center" data-testid="screen-translation-mark">
          {de ? "Maschinelle Übersetzung" : "Машинный перевод"}
        </StatusChip>
      ) : null}
      {translation.failed ? (
        <StatusChip tone="warning" role="status" className="max-lg:col-span-full max-lg:w-full max-lg:justify-center" data-testid="screen-translation-failed">
          {de ? "Übersetzung nicht verfügbar" : "Перевод недоступен"}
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
        {translation.active ? (de ? "Original" : "Оригинал") : de ? "Übersetzen" : "Перевести"}
      </Button>
    </>
  );
}
