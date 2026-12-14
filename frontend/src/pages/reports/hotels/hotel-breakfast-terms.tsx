import { useEffect, useState } from "react";
import { Check, Pencil, Utensils } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { apiFetch, clearApiCache } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { runWithFinally } from "../model/async-helpers";
import {
  MAX_HOTEL_MONEY_CENTS,
  emptyHotelBreakfastTerms,
  moneyCents,
  type HotelBreakfastTerms,
} from "./model";

export type { HotelBreakfastTerms } from "./model";

const empty = emptyHotelBreakfastTerms;
const CURRENCY_RE = /^[A-Z]{3}$/;
const TERMS_MODES = ["unknown", "included", "extra", "unavailable"] as const;
const EDITABLE_ROLES = new Set(["ceo", "patient_manager", "concierge"]);

const copy = {
  ru: { title: "Завтраки в гостинице", mode: "Условия гостиницы", unknown: "Условия не указаны", included: "Включён в стоимость проживания", extra: "Гостиница предлагает за доплату", unavailable: "Гостиница не предоставляет", price: "Цена за человека / завтрак", currency: "Валюта", notes: "Условия и примечания", edit: "Изменить условия", save: "Сохранить условия", cancel: "Сбросить изменения", failed: "Не удалось загрузить условия завтраков", saveFailed: "Не удалось сохранить условия. Введённые данные сохранены в форме.", invalid: "Укажите корректную цену и валюту", retry: "Повторить", link: "Для общих условий выберите гостиницу из провайдеров в бронировании.", saved: "Условия сохранены", loading: "Загрузка…" },
  de: { title: "Frühstück im Hotel", mode: "Hotelkonditionen", unknown: "Konditionen nicht erfasst", included: "Im Übernachtungspreis enthalten", extra: "Hotel bietet Frühstück gegen Aufpreis", unavailable: "Hotel bietet kein Frühstück", price: "Preis pro Person / Frühstück", currency: "Währung", notes: "Konditionen und Hinweise", edit: "Konditionen bearbeiten", save: "Konditionen speichern", cancel: "Änderungen verwerfen", failed: "Frühstückskonditionen konnten nicht geladen werden", saveFailed: "Konditionen konnten nicht gespeichert werden. Eingaben bleiben erhalten.", invalid: "Gültigen Preis und gültige Währung angeben", retry: "Erneut versuchen", link: "Für allgemeine Konditionen ein Hotel aus den Anbietern in der Buchung wählen.", saved: "Konditionen gespeichert", loading: "Wird geladen…" },
} as const;

type TermsDraft = {
  mode: HotelBreakfastTerms["mode"];
  price: string;
  currency: string;
  notes: string;
};

const draftOf = (terms: HotelBreakfastTerms): TermsDraft => ({
  mode: terms.mode,
  price: terms.price_per_person ?? "",
  currency: terms.currency ?? "EUR",
  notes: terms.notes ?? "",
});

function termsDraftEquals(left: TermsDraft, right: TermsDraft) {
  return (
    left.mode === right.mode &&
    left.price === right.price &&
    left.currency === right.currency &&
    left.notes === right.notes
  );
}

export function HotelBreakfastTermsEditor({
  providerId,
  role,
  lang,
  onDirty,
  onSaved,
}: {
  providerId: string | null;
  role: string;
  lang: Lang;
  onDirty: (id: string, dirty: boolean) => void;
  onSaved?: () => void;
}) {
  const labels = copy[lang];
  const editable = EDITABLE_ROLES.has(role);
  const dirtyKey = `hotel-breakfast-terms:${providerId}`;
  const [reloadVersion, setReloadVersion] = useState(0);
  const fetchKey = providerId ? `${providerId}:${reloadVersion}` : "";
  const [loadedState, setLoadedState] = useState<{
    key: string;
    terms: HotelBreakfastTerms;
    failed: boolean;
  }>({ key: "", terms: empty, failed: false });
  const [draft, setDraft] = useState<TermsDraft>(() => draftOf(empty));
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [saved, setSaved] = useState(false);

  const loading = Boolean(fetchKey) && loadedState.key !== fetchKey;
  const terms = loadedState.key === fetchKey ? loadedState.terms : empty;
  const error = loadedState.key === fetchKey && loadedState.failed ? labels.failed : "";
  const baseline = draftOf(terms);
  const changed = !termsDraftEquals(draft, baseline);

  useEffect(() => {
    if (!providerId || !fetchKey) return;
    const controller = new AbortController();
    void apiFetch<Partial<HotelBreakfastTerms>>(
      `/stats/reports/hotels/${providerId}/breakfast-terms`,
      { forceFresh: true, signal: controller.signal },
    )
      .then((response) => {
        if (controller.signal.aborted) return;
        setLoadedState({
          key: fetchKey,
          terms: { ...empty, ...response },
          failed: false,
        });
      })
      .catch(() => {
        if (controller.signal.aborted) return;
        setLoadedState({
          key: fetchKey,
          terms: empty,
          failed: true,
        });
      });
    return () => {
      controller.abort();
    };
  }, [fetchKey, providerId]);

  function updateDraft(updater: (current: TermsDraft) => TermsDraft, clearErr = false) {
    const next = updater(draft);
    setDraft(next);
    onDirty(dirtyKey, (editing && !termsDraftEquals(next, baseline)) || busy);
    if (clearErr) setSaveError("");
  }

  async function save() {
    if (!providerId || !changed || busy || !editable) return;
    const price = draft.price.trim().replace(",", ".");
    const currency = draft.currency.trim().toUpperCase();
    const parsedPrice = draft.mode === "extra" && price ? moneyCents(price) : null;
    if (
      draft.mode === "extra" &&
      price &&
      (parsedPrice === null || parsedPrice > MAX_HOTEL_MONEY_CENTS || !CURRENCY_RE.test(currency))
    ) {
      setSaveError(labels.invalid);
      return;
    }
    setBusy(true);
    setSaveError("");
    onDirty(dirtyKey, true);
    const body: HotelBreakfastTerms = {
      mode: draft.mode,
      price_per_person: draft.mode === "extra" && price ? price : null,
      currency: draft.mode === "extra" && price ? currency : null,
      notes: draft.notes.trim() || null,
    };
    let savedOk = false;
    await runWithFinally(
      async () => {
        try {
          const result = await apiFetch<HotelBreakfastTerms>(
            `/stats/reports/hotels/${providerId}/breakfast-terms`,
            { method: "PUT", body: JSON.stringify(body) },
          );
          savedOk = true;
          setLoadedState({ key: fetchKey, terms: result, failed: false });
          setDraft(draftOf(result));
          setEditing(false);
          setSaved(true);
          onDirty(dirtyKey, false);
          clearApiCache(`/providers/${providerId}`);
        } catch {
          setSaveError(labels.saveFailed);
        }
      },
      () => {
        setBusy(false);
        if (!savedOk) {
          onDirty(dirtyKey, editing && changed);
        }
      },
    );
    if (savedOk && onSaved) {
      onSaved();
    }
  }

  return (
    <section className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card" data-testid="hotel-breakfast-terms">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 bg-card px-3 py-2">
        <h3 className="flex items-center gap-2 text-sm font-semibold">
          <SectionHeading icon={Utensils}>{labels.title}</SectionHeading>
        </h3>
        {providerId && editable && !loading && !error && !editing ? (
          <Button
            size="sm"
            variant="outline"
            className="pointer-coarse:min-h-11"
            onClick={() => {
              setDraft(draftOf(terms));
              setEditing(true);
              setSaved(false);
              setSaveError("");
            }}
          >
            <Pencil className="size-3.5" />
            {labels.edit}
          </Button>
        ) : null}
      </header>
      <div className="space-y-2 p-3">
        {!providerId ? (
          <p className="text-xs text-muted-foreground">{labels.link}</p>
        ) : loading ? (
          <p role="status" className="text-xs text-muted-foreground">
            {labels.loading}
          </p>
        ) : error ? (
          <div role="alert" className="text-xs text-destructive">
            {error}
            <Button
              variant="ghost"
              size="sm"
              className="pointer-coarse:min-h-11"
              onClick={() => setReloadVersion((value) => value + 1)}
            >
              {labels.retry}
            </Button>
          </div>
        ) : editing ? (
          <form
            className="space-y-3"
            onSubmit={(event) => {
              event.preventDefault();
              void save();
            }}
          >
            <label className="block space-y-1 text-xs text-muted-foreground">
              {labels.mode}
              <NativeComboboxSelect
                aria-label={labels.mode}
                className="pointer-coarse:h-11 pointer-coarse:text-base"
                disabled={busy}
                value={draft.mode}
                onChange={(event) => {
                  const mode = event.target.value as HotelBreakfastTerms["mode"];
                  updateDraft(
                    (current) => ({ ...current, mode, price: mode === "extra" ? current.price : "" }),
                    true,
                  );
                }}
              >
                {TERMS_MODES.map((mode) => (
                  <option key={mode} value={mode}>
                    {labels[mode]}
                  </option>
                ))}
              </NativeComboboxSelect>
            </label>
            {draft.mode === "extra" ? (
              <div className="grid grid-cols-[minmax(0,1fr)_5rem] gap-3">
                <label className="space-y-1 text-xs text-muted-foreground">
                  {labels.price}
                  <Input
                    aria-label={labels.price}
                    className="text-base lg:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base"
                    inputMode="decimal"
                    disabled={busy}
                    placeholder="—"
                    value={draft.price}
                    onChange={(event) =>
                      updateDraft((current) => ({ ...current, price: event.target.value }))
                    }
                  />
                </label>
                <label className="space-y-1 text-xs text-muted-foreground">
                  {labels.currency}
                  <Input
                    aria-label={labels.currency}
                    className="text-base lg:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base"
                    maxLength={3}
                    disabled={busy}
                    value={draft.currency}
                    onChange={(event) =>
                      updateDraft((current) => ({
                        ...current,
                        currency: event.target.value.toUpperCase(),
                      }))
                    }
                  />
                </label>
              </div>
            ) : null}
            <label className="block space-y-1 text-xs text-muted-foreground">
              {labels.notes}
              <textarea
                aria-label={labels.notes}
                className="min-h-20 w-full rounded-lg border border-input bg-field p-2 text-base lg:text-sm pointer-coarse:text-base text-foreground"
                maxLength={2000}
                disabled={busy}
                value={draft.notes}
                onChange={(event) =>
                  updateDraft((current) => ({ ...current, notes: event.target.value }))
                }
              />
            </label>
            {saveError ? (
              <p role="alert" className="text-xs text-destructive">
                {saveError}
              </p>
            ) : null}
            <div className="flex flex-wrap justify-end gap-2">
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="pointer-coarse:min-h-11"
                disabled={busy}
                onClick={() => {
                  setDraft(draftOf(terms));
                  setEditing(false);
                  setSaveError("");
                  onDirty(dirtyKey, false);
                }}
              >
                {labels.cancel}
              </Button>
              <Button type="submit" size="sm" className="pointer-coarse:min-h-11" disabled={busy || !changed}>
                <Check className="size-3.5" />
                {labels.save}
              </Button>
            </div>
          </form>
        ) : (
          <div>
            <p className="text-sm font-medium">{labels[terms.mode] ?? labels.unknown}</p>
            {terms.price_per_person && terms.currency ? (
              <p className="mt-1 text-sm tabular-nums">
                <span className="money">{formatMoneyAmount(terms.price_per_person, terms.currency)}</span>{" "}
                <span className="text-xs text-muted-foreground">· {labels.price}</span>
              </p>
            ) : null}
            {terms.notes ? (
              <p className="mt-2 whitespace-pre-wrap text-xs text-muted-foreground">{terms.notes}</p>
            ) : null}
            {saved ? (
              <p role="status" className="mt-2 text-xs text-emerald-700">
                {labels.saved}
              </p>
            ) : null}
          </div>
        )}
      </div>
    </section>
  );
}
