import { useMemo, useState, type FormEvent } from "react";
import { LoaderCircle, Merge } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { mergePatientLabResults } from "@/pages/patients/data/patient-lab-results";
import type { PatientLabResult } from "@/pages/patients/model/detail-resource-types";
import { runWithFinally } from "../../model/async-task";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

type Bilingual = (ru: string, de: string) => string;

export type PatientLabMergeGroup = { name: string; rows: PatientLabResult[] };

function groupKey(name: string) {
  return name.trim().toLocaleLowerCase();
}

export function defaultLabMergeTarget(names: readonly string[]): string {
  return names.reduce(
    (best, name) => (name.trim().length > best.trim().length ? name : best),
    names[0] ?? "",
  );
}

export function PatientLabMergeSheet(props: {
  patientId: string;
  groups: readonly PatientLabMergeGroup[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onMerged: () => void;
}) {
  return (
    <PatientLabMergeSheetContent
      key={`${props.patientId}:${props.open ? "open" : "closed"}`}
      {...props}
    />
  );
}

function PatientLabMergeSheetContent({
  patientId,
  groups,
  open,
  onOpenChange,
  onMerged,
}: {
  patientId: string;
  groups: readonly PatientLabMergeGroup[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onMerged: () => void;
}) {
  const { lang } = useLang();
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [target, setTarget] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const selectedSet = useMemo(() => new Set(selected), [selected]);
  const groupsByKey = useMemo(() => {
    const map = new Map<string, PatientLabMergeGroup>();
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
      const group = groupsByKey.get(key);
      for (const row of group?.rows ?? []) {
        const unit = row.unit?.trim();
        if (unit) units.add(unit);
      }
    }
    return [...units];
  }, [groupsByKey, selected]);
  const effectiveTarget =
    target && selectedNames.includes(target) ? target : defaultLabMergeTarget(selectedNames);

  function toggle(name: string) {
    const key = groupKey(name);
    setSelected((current) =>
      current.includes(key) ? current.filter((item) => item !== key) : [...current, key],
    );
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || selectedNames.length < 2 || !effectiveTarget) return;
    setBusy(true);
    setError("");
    await runWithFinally(
      async () => {
        try {
          const renamed = await mergePatientLabResults(patientId, selectedNames, effectiveTarget);
          onMerged();
          onOpenChange(false);
          toast.success(
            tx(
              `Объединено в «${effectiveTarget}»: ${renamed} знач.`,
              `Zusammengeführt zu „${effectiveTarget}“: ${renamed} Werte`,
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
            disabled={busy || selectedNames.length < 2}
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
      <div
        role="group"
        aria-label={tx("Показатели", "Laborwerte")}
        className="max-h-[320px] divide-y divide-border/50 overflow-y-auto rounded-lg border border-border/60 bg-card"
      >
        {visibleGroups.map((group) => {
          const latest = group.rows[0];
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
                  {group.rows.length} · {latest ? formatAppDate(latest.measured_at) : ""}
                </span>
              </span>
              <span className="font-mono text-xs tabular-nums text-foreground">
                {latest ? `${latest.result_text}${latest.unit ? ` ${latest.unit}` : ""}` : ""}
              </span>
            </label>
          );
        })}
      </div>
      {selectedUnits.length > 1 ? (
        <p role="alert" className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-800">
          {tx("Разные единицы", "Unterschiedliche Einheiten")}: {selectedUnits.join(", ")}
        </p>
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
                checked={effectiveTarget === name}
                disabled={busy}
                onChange={() => setTarget(name)}
              />
              <span className="truncate text-foreground">{name}</span>
            </label>
          ))}
        </fieldset>
      ) : null}
    </PatientSheetScaffold>
  );
}
