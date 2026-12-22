import { useState, type FormEvent, type ReactNode } from "react";
import { LoaderCircle, Pencil, Trash2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { apiFetch } from "@/lib/api";
import { formatAppDateTime, isoToBerlinLocalInput, parseBerlinLocalInput } from "@/lib/app-time-zone";
import { portalText, type PortalLang } from "@/lib/portal-i18n";

import { glucoseIn, glucoseToMmol, glucoseUnitLabel, measuredNumber, type GlucoseUnit, type VitalHistoryRow, type VitalMetric, type VitalMetricId } from "./portal-vitals-model";

function copyOf(lang: PortalLang) {
  return portalText(lang, {
    de: { value: "Wert", when: "Datum und Uhrzeit", add: "Hinzufügen", save: "Speichern", cancel: "Abbrechen", close: "Fertig", own: "Eigener Wert", clinic: "Klinik", history: "Verlauf", none: "Keine Werte im Zeitraum", edit: "Bearbeiten", remove: "Löschen", widgets: "Messwerte auswählen", wrong: "Bitte Wert prüfen", future: "Der Zeitpunkt darf nicht in der Zukunft liegen.", failed: "Speichern fehlgeschlagen. Bitte erneut versuchen." },
    ru: { value: "Значение", when: "Дата и время", add: "Добавить", save: "Сохранить", cancel: "Отмена", close: "Готово", own: "Моё значение", clinic: "Клиника", history: "История", none: "Нет значений за период", edit: "Изменить", remove: "Удалить", widgets: "Выбрать показатели", wrong: "Проверьте значение", future: "Время не может быть в будущем.", failed: "Не удалось сохранить. Повторите попытку." },
    en: { value: "Value", when: "Date and time", add: "Add", save: "Save", cancel: "Cancel", close: "Done", own: "My value", clinic: "Clinic", history: "History", none: "No values in this period", edit: "Edit", remove: "Delete", widgets: "Choose measurements", wrong: "Please check the value", future: "The time cannot be in the future.", failed: "Could not save. Please try again." },
    es: { value: "Valor", when: "Fecha y hora", add: "Añadir", save: "Guardar", cancel: "Cancelar", close: "Listo", own: "Mi valor", clinic: "Clínica", history: "Historial", none: "Sin valores en el período", edit: "Editar", remove: "Eliminar", widgets: "Elegir mediciones", wrong: "Compruebe el valor", future: "La hora no puede ser futura.", failed: "No se pudo guardar. Inténtelo de nuevo." },
  });
}

const contentClass = "max-h-[calc(var(--vvh,100dvh)-2rem)] overflow-y-auto";

/**
 * One measurement in full: the large chart, a new own value and the history.
 * The clinic's values are read only, own ones are corrected or deleted here.
 */
export function VitalDetailDialog({ metric, history, chart, periods, canAdd, ownLabel, lang, glucoseUnit, onGlucoseUnitChange, format, onClose, onChanged }: {
  metric: VitalMetric;
  history: VitalHistoryRow[];
  chart: ReactNode;
  periods: ReactNode;
  canAdd: boolean;
  /** Staff read the patient's value under another name than the patient. */
  ownLabel?: string;
  lang: PortalLang;
  glucoseUnit: GlucoseUnit;
  onGlucoseUnitChange: (unit: GlucoseUnit) => void;
  format: (value: number) => string;
  onClose: () => void;
  onChanged: () => Promise<void>;
}) {
  const copy = copyOf(lang);
  const pair = metric.series.length > 1;
  const glucose = metric.id === "glucose";
  const shown = (stored: number) => glucose ? glucoseIn(glucoseUnit, stored) : stored;
  const [editing, setEditing] = useState<string | null>(null);
  const [value, setValue] = useState("");
  const [lower, setLower] = useState("");
  const [when, setWhen] = useState(() => isoToBerlinLocalInput(new Date()));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [removing, setRemoving] = useState<string | null>(null);

  function reset() {
    setRemoving(null);
    setEditing(null);
    setValue("");
    setLower("");
    setWhen(isoToBerlinLocalInput(new Date()));
    setError("");
  }

  async function send(path: string, body?: unknown) {
    setBusy(true);
    setError("");
    try {
      await apiFetch(path, { method: "POST", ...(body ? { body: JSON.stringify(body) } : {}) });
      reset();
      await onChanged();
    } catch {
      setError(copy.failed);
    } finally {
      setBusy(false);
    }
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    const main = measuredNumber(value);
    const second = pair ? measuredNumber(lower) : null;
    const [min, max] = metric.range;
    const outside = (number: number | null) => number === null || number < min || number > max;
    if (outside(main) || (pair && (outside(second) || (second ?? 0) >= (main ?? 0)))) {
      setError(`${copy.wrong}: ${format(min)} – ${format(max)}${metric.unit ? ` ${metric.unit}` : ""}.`);
      return;
    }
    const measured = parseBerlinLocalInput(when);
    if (!measured || measured.getTime() > Date.now() + 60_000) {
      setError(copy.future);
      return;
    }
    void send(editing ? `/me/measurements/${editing}` : "/me/measurements", {
      metric: metric.id,
      value: glucose && main !== null ? glucoseToMmol(glucoseUnit, main) : main,
      value_secondary: second,
      measured_at: measured.toISOString(),
    });
  }

  return (
    <Dialog open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <DialogContent className={`${contentClass} sm:max-w-2xl`} data-testid="portal-vital-entries">
        <DialogHeader><DialogTitle>{metric.title}{metric.unit ? `, ${metric.unit}` : ""}</DialogTitle></DialogHeader>
        <div className="space-y-2">
          {glucose ? (
            <div className="grid grid-cols-2 gap-1 rounded-md bg-muted/30 p-0.5">
              {(["mmol", "mgdl"] as const).map((unit) => (
                <Button key={unit} type="button" variant="ghost" className="h-11 rounded-md" data-workspace-tab aria-pressed={glucoseUnit === unit} disabled={busy} onClick={() => {
                  // A typed value is not converted: it belongs to the unit on the device.
                  if (unit !== glucoseUnit) reset();
                  onGlucoseUnitChange(unit);
                }}>
                  {glucoseUnitLabel(unit, lang)}
                </Button>
              ))}
            </div>
          ) : null}
          {periods}
          {history.length > 0 ? <div className="h-56 min-w-0 touch-pan-y">{chart}</div> : <p className="py-4 text-center text-sm text-muted-foreground">{copy.none}</p>}
        </div>
        {canAdd ? (
        <form noValidate className="space-y-3 border-t border-border/60 pt-3" onSubmit={submit}>
          <div className="grid gap-3 sm:grid-cols-2">
          <div className={pair ? "grid grid-cols-2 gap-3" : ""}>
            {metric.series.map((series, index) => (
              <label key={series.key} className="grid gap-1 text-sm text-muted-foreground">
                {pair ? series.label : copy.value}
                <Input
                  className="h-11 text-base text-foreground"
                  inputMode="decimal"
                  autoComplete="off"
                  value={index === 0 ? value : lower}
                  onChange={(event) => (index === 0 ? setValue : setLower)(event.target.value)}
                />
              </label>
            ))}
          </div>
          <label className="grid gap-1 text-sm text-muted-foreground">
            {copy.when}
            <Input type="datetime-local" className="h-11" aria-label={copy.when} value={when} onChange={(event) => setWhen(event.target.value)} />
          </label>
          </div>
          {error ? <p role="alert" className="text-sm text-destructive">{error}</p> : null}
          <div className="flex justify-end gap-2">
            {editing ? <Button type="button" variant="outline" className="h-11" disabled={busy} onClick={reset}>{copy.cancel}</Button> : null}
            <Button type="submit" className="h-11" disabled={busy || !value.trim()}>
              {busy ? <LoaderCircle className="animate-spin" /> : null}{editing ? copy.save : copy.add}
            </Button>
          </div>
        </form>
        ) : null}
        {history.length > 0 ? (
          <div className="space-y-1 border-t border-border/60 pt-3">
            <p className="text-sm font-medium text-foreground">{copy.history}</p>
            <ul className="divide-y divide-border/60">
              {history.map(({ key, measuredAt, text, own }) => (
                <li key={key} className="flex min-h-11 items-center gap-3 py-1">
                  <span className="w-20 shrink-0 text-sm font-semibold tabular-nums text-foreground">{text}</span>
                  <span className="min-w-0 flex-1 text-xs text-muted-foreground">
                    <span className="block tabular-nums">{formatAppDateTime(measuredAt)}</span>
                    <span className="block">{own ? ownLabel ?? copy.own : copy.clinic}</span>
                  </span>
                  {own && canAdd ? removing === own.id ? (
                    <>
                      <Button type="button" variant="outline" className="h-10" disabled={busy} onClick={() => setRemoving(null)}>{copy.cancel}</Button>
                      <Button type="button" variant="destructive" className="h-10" disabled={busy} onClick={() => void send(`/me/measurements/${own.id}/delete`)}>{copy.remove}</Button>
                    </>
                  ) : (
                    <>
                      <Button type="button" variant="ghost" className="size-10 p-0" disabled={busy} aria-label={copy.edit} title={copy.edit} onClick={() => {
                        setRemoving(null);
                        setEditing(own.id);
                        setValue(String(shown(own.value)).replace(".", ","));
                        setLower(own.value_secondary === null ? "" : String(own.value_secondary).replace(".", ","));
                        setWhen(isoToBerlinLocalInput(own.measured_at));
                        setError("");
                      }}><Pencil /></Button>
                      <Button type="button" variant="ghost" className="size-10 p-0" disabled={busy} aria-label={copy.remove} title={copy.remove} onClick={() => setRemoving(own.id)}><Trash2 /></Button>
                    </>
                  ) : null}
                </li>
              ))}
            </ul>
          </div>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

/** Which measurements the overview shows. */
export function VitalWidgetsDialog({ metrics, chosen, lang, onClose, onChanged }: {
  metrics: VitalMetric[];
  chosen: VitalMetricId[];
  lang: PortalLang;
  onClose: () => void;
  onChanged: () => Promise<void>;
}) {
  const copy = copyOf(lang);
  const [selected, setSelected] = useState(chosen);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function save() {
    setBusy(true);
    setError("");
    try {
      await apiFetch("/me/measurements/widgets", { method: "PUT", body: JSON.stringify({ widgets: selected }) });
      await onChanged();
      onClose();
    } catch {
      setError(copy.failed);
      setBusy(false);
    }
  }

  return (
    <Dialog open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <DialogContent className={`${contentClass} sm:max-w-md`} data-testid="portal-vital-widgets">
        <DialogHeader><DialogTitle>{copy.widgets}</DialogTitle></DialogHeader>
        <div className="grid gap-1 sm:grid-cols-2">
          {metrics.map((metric) => (
            <label key={metric.id} className="flex min-h-11 cursor-pointer items-center gap-3 text-sm text-foreground">
              <input
                type="checkbox"
                className="size-5 rounded border-input accent-primary"
                checked={selected.includes(metric.id)}
                disabled={busy}
                onChange={(event) => setSelected((current) => event.target.checked ? [...current, metric.id] : current.filter((id) => id !== metric.id))}
              />
              {metric.title}
            </label>
          ))}
        </div>
        {error ? <p role="alert" className="text-sm text-destructive">{error}</p> : null}
        <div className="flex justify-end gap-2">
          <Button type="button" variant="outline" className="h-11" disabled={busy} onClick={onClose}>{copy.cancel}</Button>
          <Button type="button" className="h-11" disabled={busy} onClick={() => void save()}>
            {busy ? <LoaderCircle className="animate-spin" /> : null}{copy.close}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
