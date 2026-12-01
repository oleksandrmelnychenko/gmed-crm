import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { LockKeyhole } from "lucide-react";

import { Banner } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";
import {
  groupPortalClosureItems,
  portalClosureItemKey,
  portalClosureItemLabel,
  portalClosureKindLabel,
  type PortalClosureItem,
  type PortalClosureState,
} from "./patient-portal-closure-model";

/**
 * «Кабинет закрыт» in the patient card header (owner decision 2026-11-30):
 * closing first lists everything the portal shows; checked items are hidden,
 * unchecked ones stay visible while the cabinet is closed.
 */
export function PatientPortalClosureControl({
  patientId,
  lang,
  onClosedChange,
}: {
  patientId: string;
  lang: Lang;
  onClosedChange?: (closed: boolean) => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const [closure, setClosure] = useState<PortalClosureState | null>(null);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const saveInFlightRef = useRef(false);

  useEffect(() => {
    let cancelled = false;
    setClosure(null);
    apiFetch<PortalClosureState>(`/patients/${patientId}/portal-closure`, {
      forceFresh: true,
    })
      .then((state) => {
        if (!cancelled) setClosure(state);
      })
      .catch(() => {
        if (!cancelled) setClosure(null);
      });
    return () => {
      cancelled = true;
    };
  }, [patientId]);

  const closed = closure?.closed ?? false;
  useEffect(() => {
    onClosedChange?.(closed);
  }, [closed, onClosedChange]);

  const items = useMemo(() => closure?.items ?? [], [closure]);
  const groups = useMemo(() => groupPortalClosureItems(items), [items]);

  if (!closure?.can_manage) return null;

  async function save(closed: boolean, keepVisible: PortalClosureItem[]) {
    if (busy || saveInFlightRef.current) return;
    saveInFlightRef.current = true;
    setBusy(true);
    setError("");
    try {
      const next = await apiFetch<PortalClosureState>(
        `/patients/${patientId}/portal-closure`,
        {
          method: "POST",
          body: JSON.stringify({
            closed,
            keep_visible: keepVisible.map((item) => ({ kind: item.kind, id: item.id })),
          }),
        },
      );
      setClosure(next);
      setDialogOpen(false);
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tx("Не удалось сохранить.", "Speichern fehlgeschlagen."),
      );
    } finally {
      saveInFlightRef.current = false;
      setBusy(false);
    }
  }

  async function openDialog() {
    setError("");
    setBusy(true);
    try {
      // What the portal shows right now, not at page load.
      const fresh = await apiFetch<PortalClosureState>(
        `/patients/${patientId}/portal-closure`,
        { forceFresh: true },
      );
      setClosure(fresh);
      setHidden(new Set((fresh.items ?? []).map(portalClosureItemKey)));
      setDialogOpen(true);
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : tx("Не удалось загрузить.", "Laden fehlgeschlagen."),
      );
    } finally {
      setBusy(false);
    }
  }

  function onToggle(checked: boolean) {
    if (busy) return;
    if (checked) {
      void openDialog();
    } else {
      void save(false, []);
    }
  }

  function setGroup(kind: string, hide: boolean) {
    setHidden((current) => {
      const next = new Set(current);
      for (const item of items) {
        if (item.kind !== kind) continue;
        if (hide) next.add(portalClosureItemKey(item));
        else next.delete(portalClosureItemKey(item));
      }
      return next;
    });
  }

  function setItem(item: PortalClosureItem, hide: boolean) {
    setHidden((current) => {
      const next = new Set(current);
      if (hide) next.add(portalClosureItemKey(item));
      else next.delete(portalClosureItemKey(item));
      return next;
    });
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || saveInFlightRef.current) return;
    void save(
      true,
      items.filter((item) => !hidden.has(portalClosureItemKey(item))),
    );
  }

  return (
    <>
      <label
        data-testid="patient-header-portal-closed"
        className={cn(
          "inline-flex h-8 shrink-0 cursor-pointer items-center gap-1.5 rounded-lg border px-2.5 text-xs",
          closure.closed
            ? "border-amber-300 bg-amber-50 text-amber-900 dark:border-amber-900/60 dark:bg-amber-950/40 dark:text-amber-200"
            : "border-border bg-card text-foreground",
          busy && "opacity-60",
        )}
      >
        <input
          type="checkbox"
          className="size-3.5 accent-amber-600"
          checked={closure.closed}
          disabled={busy}
          onChange={(event) => onToggle(event.target.checked)}
        />
        <LockKeyhole className="size-3.5 shrink-0" />
        {tx("Кабинет закрыт", "Portal geschlossen")}
      </label>
      {error && !dialogOpen ? (
        <span className="text-xs text-destructive">{error}</span>
      ) : null}

      <PatientSheetScaffold
        icon={LockKeyhole}
        presentation="dialog"
        open={dialogOpen}
        onOpenChange={(open) => {
          if (!open && !busy) setDialogOpen(false);
        }}
        width="form-heavy"
        onSubmit={handleSubmit}
        title={tx("Закрыть кабинет пациента", "Patientenportal schließen")}
        bodyClassName="space-y-3 px-4 py-3"
        footer={
          <>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-lg"
              onClick={() => setDialogOpen(false)}
              disabled={busy}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="submit"
              size="sm"
              className="h-8 rounded-lg"
              disabled={busy}
              data-testid="portal-closure-submit"
            >
              {tx("Закрыть кабинет", "Portal schließen")}
            </Button>
          </>
        }
      >
        {error ? (
          <Banner tone="error" withIcon>
            {error}
          </Banner>
        ) : null}
        {groups.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {tx("В кабинете ничего не показано.", "Im Portal wird nichts angezeigt.")}
          </p>
        ) : (
          groups.map(({ kind, items: groupItems }) => {
            const hiddenCount = groupItems.filter((item) =>
              hidden.has(portalClosureItemKey(item)),
            ).length;
            return (
              <fieldset
                key={kind}
                className="rounded-lg border border-border bg-card px-3 py-2"
                data-testid={`portal-closure-group-${kind}`}
              >
                <legend className="sr-only">{portalClosureKindLabel(kind, lang)}</legend>
                <GroupCheckbox
                  label={`${portalClosureKindLabel(kind, lang)} (${groupItems.length})`}
                  checked={hiddenCount === groupItems.length}
                  indeterminate={hiddenCount > 0 && hiddenCount < groupItems.length}
                  disabled={busy}
                  onChange={(hide) => setGroup(kind, hide)}
                />
                <ul className="mt-1 space-y-0.5 pl-6">
                  {groupItems.map((item) => {
                    const date = item.date ? formatAppDate(item.date) : "";
                    return (
                      <li key={portalClosureItemKey(item)}>
                        <label className="flex cursor-pointer items-baseline gap-2 py-0.5 text-[13px]">
                          <input
                            type="checkbox"
                            className="size-3.5 translate-y-0.5 accent-amber-600"
                            checked={hidden.has(portalClosureItemKey(item))}
                            disabled={busy}
                            onChange={(event) => setItem(item, event.target.checked)}
                          />
                          <span className="min-w-0 flex-1 truncate">
                            {portalClosureItemLabel(item, lang)}
                          </span>
                          {item.detail && item.kind === "invoice" ? (
                            <span className="shrink-0 text-xs text-muted-foreground">
                              {item.detail}
                            </span>
                          ) : null}
                          {date ? (
                            <span className="shrink-0 text-xs tabular-nums text-muted-foreground">
                              {date}
                            </span>
                          ) : null}
                        </label>
                      </li>
                    );
                  })}
                </ul>
              </fieldset>
            );
          })
        )}
      </PatientSheetScaffold>
    </>
  );
}

function GroupCheckbox({
  label,
  checked,
  indeterminate,
  disabled,
  onChange,
}: {
  label: string;
  checked: boolean;
  indeterminate: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = indeterminate;
  }, [indeterminate]);
  return (
    <label className="flex cursor-pointer items-center gap-2 text-[13px] font-semibold">
      <input
        ref={ref}
        type="checkbox"
        className="size-3.5 accent-amber-600"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
      />
      {label}
    </label>
  );
}

