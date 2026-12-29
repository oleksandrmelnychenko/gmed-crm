import { useMemo, useState, type FormEvent } from "react";
import { LoaderCircle, Merge } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { joinLabAnalytes, saveLabUnit } from "@/pages/patients/data/lab-categories-store";
import { labUnitKey } from "../../model/lab-categories";
import { incompatibleLabUnits, labUnitChoices } from "../../model/lab-units";
import { similarLabNames } from "../../model/lab-similar-names";
import { runWithFinally } from "../../model/async-task";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

type Bilingual = (ru: string, de: string) => string;

export type LabMergeGroup = { name: string; detail: string; value: string; units: readonly string[] };

function groupKey(name: string) {
  return name.trim().toLocaleLowerCase();
}

export function defaultLabMergeTarget(names: readonly string[]): string {
  return names.reduce(
    (best, name) => (name.trim().length > best.trim().length ? name : best),
    names[0] ?? "",
  );
}

export function LabMergeSheet(props: {
  groups: readonly LabMergeGroup[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onMerged: () => void;
  /** Already chosen when the dialog opens. */
  initialNames?: readonly string[];
}) {
  return (
    <LabMergeSheetContent
      key={props.open ? "open" : "closed"}
      {...props}
    />
  );
}

function LabMergeSheetContent({
  groups,
  open,
  onOpenChange,
  onMerged,
  initialNames = [],
}: {
  groups: readonly LabMergeGroup[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onMerged: () => void;
  initialNames?: readonly string[];
}) {
  const { lang } = useLang();
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<string[]>(() => initialNames.map(groupKey));
  const [target, setTarget] = useState("");
  const [ownName, setOwnName] = useState("");
  const [unit, setUnit] = useState("");
  const [sameThing, setSameThing] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const selectedSet = useMemo(() => new Set(selected), [selected]);
  const groupsByKey = useMemo(() => {
    const map = new Map<string, LabMergeGroup>();
    for (const group of groups) {
      const key = groupKey(group.name);
      if (!map.has(key)) map.set(key, group);
    }
    return map;
  }, [groups]);
  const selectedNames = useMemo(
    () =>
      selected
        .map((key) => groupsByKey.get(key)?.name)
        .filter((name): name is string => Boolean(name)),
    [groupsByKey, selected],
  );
  const visibleGroups = useMemo(() => {
    const query = search.trim().toLocaleLowerCase();
    if (!query) return groups;
    return groups.filter(
      (group) =>
        selectedSet.has(groupKey(group.name)) ||
        group.name.toLocaleLowerCase().includes(query),
    );
  }, [groups, search, selectedSet]);
  const selectedUnits = useMemo(() => {
    const units = new Set<string>();
    for (const key of selected) {
      for (const unit of groupsByKey.get(key)?.units ?? []) units.add(unit);
    }
    return [...units];
  }, [groupsByKey, selected]);
  const similar = useMemo(() => similarLabNames(groups), [groups]);
  const effectiveTarget =
    ownName.trim() ? ownName.trim() : target && selectedNames.includes(target) ? target : defaultLabMergeTarget(selectedNames);

  // Written differently, but one unit: nothing to choose.
  const distinctUnits = [...new Map(selectedUnits.map((entry) => [labUnitKey(entry), entry])).values()];
  const otherThings = incompatibleLabUnits(effectiveTarget, distinctUnits);
  const unitChoices = otherThings.length > 0 ? [] : labUnitChoices(effectiveTarget, distinctUnits);

  function toggle(name: string) {
    setSameThing(false);
    const key = groupKey(name);
    setSelected((current) =>
      current.includes(key) ? current.filter((item) => item !== key) : [...current, key],
    );
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || selectedNames.length < 2 || !effectiveTarget || (otherThings.length > 0 && !sameThing)) return;
    setBusy(true);
    setError("");
    await runWithFinally(
      async () => {
        try {
          await joinLabAnalytes(selectedNames, effectiveTarget);
          if (unit && unitChoices.includes(unit)) await saveLabUnit(effectiveTarget, unit);
          onMerged();
          onOpenChange(false);
          toast.success(
            tx(
              `Объединено в «${effectiveTarget}» у всех пациентов.`,
              `Bei allen Patienten zu „${effectiveTarget}“ zusammengeführt.`,
            ),
          );
        } catch (submitError) {
          const message =
            submitError instanceof Error
              ? submitError.message
              : tx("Не удалось объединить показатели", "Laborwerte konnten nicht zusammengeführt werden");
          setError(message);
          toast.error(message);
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  return (
    <PatientSheetScaffold
      icon={Merge}
      presentation="dialog"
      open={open}
      onOpenChange={(nextOpen) => {
        if (!busy) onOpenChange(nextOpen);
      }}
      width="narrow"
      onSubmit={handleSubmit}
      title={tx("Объединить показатели", "Laborwerte zusammenführen")}
      footerError={error || undefined}
      footer={
        <>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-8 rounded-lg"
            disabled={busy}
            onClick={() => onOpenChange(false)}
          >
            {tx("Отмена", "Abbrechen")}
          </Button>
          <Button
            type="submit"
            size="sm"
            className="h-8 gap-1.5 rounded-lg"
            disabled={busy || selectedNames.length < 2 || (otherThings.length > 0 && !sameThing)}
          >
            {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Merge className="size-3.5" />}
            {tx("Объединить", "Zusammenführen")}
          </Button>
        </>
      }
    >
      <Input
        data-readonly="exempt"
        value={search}
        onChange={(event) => setSearch(event.target.value)}
        placeholder={tx("Найти показатель", "Laborwert suchen")}
        aria-label={tx("Найти показатель", "Laborwert suchen")}
        className="h-9 rounded-lg border-border/60 bg-field"
      />
      {similar.length > 0 && !search.trim() ? (
        <div className="space-y-1.5" data-testid="lab-similar-names">
          <p className="text-xs font-semibold text-muted-foreground">{tx("Похожие названия", "Ähnliche Namen")}</p>
          <div className="flex max-h-28 flex-wrap gap-1.5 overflow-y-auto">
            {similar.map((names) => (
              <Button
                key={names.join("|")}
                type="button"
                size="sm"
                variant="outline"
                className="h-auto min-h-7 max-w-full whitespace-normal py-1 text-left text-xs"
                disabled={busy}
                onClick={() => {
                  setSelected(names.map(groupKey));
                  setTarget("");
                }}
              >
                {names.join(" + ")}
              </Button>
            ))}
          </div>
        </div>
      ) : null}
      <div
        role="group"
        aria-label={tx("Показатели", "Laborwerte")}
        className="max-h-[320px] divide-y divide-border/50 overflow-y-auto rounded-lg border border-border/60 bg-card"
      >
        {visibleGroups.map((group) => {
          const checked = selectedSet.has(groupKey(group.name));
          return (
            <label
              key={groupKey(group.name)}
              className={cn(
                "grid cursor-pointer grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-2.5 px-3 py-2 text-sm",
                checked && "bg-primary/5",
              )}
            >
              <input
                type="checkbox"
                aria-label={group.name}
                className="size-4 accent-[var(--primary)]"
                checked={checked}
                disabled={busy}
                onChange={() => toggle(group.name)}
              />
              <span className="min-w-0">
                <span className="block truncate font-medium text-foreground">{group.name}</span>
                <span className="block text-[11px] text-muted-foreground">
                  {group.detail}
                </span>
              </span>
              <span className="font-mono text-xs tabular-nums text-foreground">
                {group.value}
              </span>
            </label>
          );
        })}
      </div>
      {otherThings.length > 0 ? (
        <div role="alert" className="space-y-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800">
          <p className="font-semibold">
            {tx("Похоже, это разные показатели", "Das sind wohl verschiedene Parameter")}: {otherThings.join(", ")}
          </p>
          <label className="flex cursor-pointer items-center gap-2 text-foreground">
            <input type="checkbox" className="size-4 accent-[var(--primary)]" checked={sameThing} disabled={busy} onChange={(event) => setSameThing(event.target.checked)} />
            {tx("Это один показатель, строки останутся раздельными по единицам", "Es ist ein Parameter, die Zeilen bleiben nach Einheiten getrennt")}
          </label>
        </div>
      ) : null}
      {selectedNames.length >= 2 && unitChoices.length > 1 ? (
        <fieldset className="flex flex-wrap items-center gap-x-4 gap-y-1.5 rounded-lg border border-border/60 bg-card px-3 py-2.5">
          <legend className="px-1 text-xs font-medium text-muted-foreground">{tx("Показывать в единице", "Anzeigen in Einheit")}</legend>
          {["", ...unitChoices].map((entry) => (
            <label key={entry || "printed"} className="flex cursor-pointer items-center gap-2 text-sm">
              <input type="radio" name="lab-merge-unit" className="size-4 accent-[var(--primary)]" checked={unit === entry} disabled={busy} onChange={() => setUnit(entry)} />
              {entry || tx("Как в документе", "Wie im Dokument")}
            </label>
          ))}
        </fieldset>
      ) : null}
      {selectedNames.length >= 2 ? (
        <fieldset className="space-y-1.5 rounded-lg border border-border/60 bg-card px-3 py-2.5">
          <legend className="px-1 text-xs font-medium text-muted-foreground">
            {tx("Оставить название", "Name behalten")}
          </legend>
          {selectedNames.map((name) => (
            <label key={groupKey(name)} className="flex cursor-pointer items-center gap-2 text-sm">
              <input
                type="radio"
                name="lab-merge-target"
                className="size-4 accent-[var(--primary)]"
                checked={!ownName.trim() && effectiveTarget === name}
                disabled={busy}
                onChange={() => {
                  setOwnName("");
                  setTarget(name);
                }}
              />
              <span className="truncate text-foreground">{name}</span>
            </label>
          ))}
          <Input
            value={ownName}
            maxLength={200}
            disabled={busy}
            onChange={(event) => setOwnName(event.target.value)}
            placeholder={tx("Другое название", "Anderer Name")}
            aria-label={tx("Другое название", "Anderer Name")}
            className="h-8 rounded-lg bg-field"
          />
        </fieldset>
      ) : null}
    </PatientSheetScaffold>
  );
}
