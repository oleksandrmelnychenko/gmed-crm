import { useEffect, useRef, useState, type FormEvent } from "react";
import { ArrowUpRight, Briefcase, LoaderCircle, Plus } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { SectionHeading } from "@/components/ui/section-heading";
import { apiFetch, clearApiCache } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { localizeTaskTitle } from "@/lib/task-labels";
import { cn } from "@/lib/utils";

import { runWithFinally } from "../model/async-task";

type OrderWorkCenterTask = {
  id: string;
  title: string;
  status: string;
  priority: string;
  assigned_to_name?: string | null;
  due_at?: string | null;
  starts_at?: string | null;
  concierge_service_id?: string | null;
};

const STATUS_LABELS: Record<string, { ru: string; de: string; tone: string }> = {
  open: {
    ru: "К выполнению",
    de: "Offen",
    tone: "border-border bg-muted/40 text-muted-foreground",
  },
  in_progress: {
    ru: "В работе",
    de: "In Arbeit",
    tone: "border-sky-200 bg-sky-50 text-sky-800 dark:border-sky-800 dark:bg-sky-950/40 dark:text-sky-200",
  },
  on_hold: {
    ru: "На паузе",
    de: "Pausiert",
    tone: "border-border bg-muted/40 text-muted-foreground",
  },
  review: {
    ru: "На проверке",
    de: "Zur Prüfung",
    tone: "border-amber-300 bg-amber-50 text-amber-900 dark:border-amber-800 dark:bg-amber-950/40 dark:text-amber-200",
  },
  completed: {
    ru: "Выполнена",
    de: "Erledigt",
    tone: "border-emerald-200 bg-emerald-50 text-emerald-700 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-200",
  },
  cancelled: {
    ru: "Отменена",
    de: "Storniert",
    tone: "border-border bg-muted/40 text-muted-foreground line-through",
  },
};

export function OrderWorkCenterTasks({
  orderId,
  patientId,
  lang,
  reloadNonce = 0,
  canCreate = false,
}: {
  orderId: string;
  patientId: string | null;
  lang: Lang;
  reloadNonce?: number;
  canCreate?: boolean;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [loadState, setLoadState] = useState<{
    orderId: string;
    items: OrderWorkCenterTask[];
    failed: boolean;
  } | null>(null);
  const [adding, setAdding] = useState(false);
  const [title, setTitle] = useState("");
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [localNonce, setLocalNonce] = useState(0);
  const submitInFlightRef = useRef(false);

  useEffect(() => {
    const controller = new AbortController();
    apiFetch<OrderWorkCenterTask[]>(
      `/concierge-operational-items?order_id=${encodeURIComponent(orderId)}&archive=active`,
      {
        forceFresh: reloadNonce > 0 || localNonce > 0,
        signal: controller.signal,
      },
    )
      .then((rows) => {
        if (!controller.signal.aborted) {
          setLoadState({ orderId, items: Array.isArray(rows) ? rows : [], failed: false });
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          setLoadState({ orderId, items: [], failed: true });
        }
      });
    return () => {
      controller.abort();
    };
  }, [orderId, reloadNonce, localNonce]);

  async function handleQuickCreate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const trimmed = title.trim();
    if (!trimmed || saving || submitInFlightRef.current) return;
    submitInFlightRef.current = true;
    setSaving(true);
    setSaveError(null);
    await runWithFinally(
      async () => {
        try {
          await apiFetch("/concierge-operational-items", {
            method: "POST",
            body: JSON.stringify({
              request_id: crypto.randomUUID(),
              kind: "task",
              title: trimmed,
              priority: "normal",
              task_audience: "internal",
              order_id: orderId,
              ...(patientId ? { patient_id: patientId } : {}),
            }),
          });
          clearApiCache("/concierge-operational-items");
          setTitle("");
          setAdding(false);
          setLocalNonce((current) => current + 1);
        } catch (error) {
          setSaveError(
            error instanceof Error
              ? error.message
              : tx("Не удалось создать задачу", "Aufgabe konnte nicht erstellt werden"),
          );
        }
      },
      () => {
        submitInFlightRef.current = false;
        setSaving(false);
      },
    );
  }

  const items = loadState?.orderId === orderId && !loadState.failed ? loadState.items : null;
  if (items === null) return null;

  const openCount = items.filter(
    (item) => item.status !== "completed" && item.status !== "cancelled",
  ).length;

  return (
    <section
      data-testid="order-work-center-tasks"
      className="rounded-lg border border-border/70 bg-card p-6"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-sm font-semibold text-foreground">
            <SectionHeading icon={Briefcase}>
              {tx("Задачи заказа в Рабочем центре", "Aufgaben im Arbeitszentrum")}
            </SectionHeading>
          </h2>
          <Badge variant="outline" className="rounded-full text-[11px]">
            {tx(`Открыто: ${openCount} из ${items.length}`, `Offen: ${openCount} von ${items.length}`)}
          </Badge>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {canCreate ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-7 gap-1 text-xs"
              onClick={() => {
                setSaveError(null);
                setAdding((current) => !current);
              }}
            >
              <Plus className="size-3.5" />
              {tx("Задача по заказу", "Aufgabe anlegen")}
            </Button>
          ) : null}
          <StaffLink
            to={`/task-manager?order=${encodeURIComponent(orderId)}`}
            className="inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline"
          >
            {tx("Рабочий центр", "Arbeitszentrum")}
            <ArrowUpRight className="size-3.5" />
          </StaffLink>
        </div>
      </div>

      {adding ? (
        <form onSubmit={handleQuickCreate} className="mt-3 flex flex-wrap items-center gap-2">
          <Input
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            placeholder={tx("Что нужно сделать по заказу…", "Was ist für diesen Auftrag zu tun…")}
            className="h-9 min-w-0 flex-1 text-base pointer-coarse:text-base sm:min-w-[220px] lg:h-8 lg:text-xs"
            disabled={saving}
            autoFocus
          />
          <Button type="submit" size="sm" className="min-h-9 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" disabled={saving || !title.trim()}>
            {saving ? <LoaderCircle className="mr-1.5 size-3.5 animate-spin" /> : null}
            {tx("Создать", "Anlegen")}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="min-h-9 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
            disabled={saving}
            onClick={() => {
              setAdding(false);
              setSaveError(null);
            }}
          >
            {tx("Отмена", "Abbrechen")}
          </Button>
          {saveError ? (
            <p className="w-full text-xs text-destructive">{saveError}</p>
          ) : null}
        </form>
      ) : null}

      {items.length === 0 ? (
        <p className="mt-3 text-xs text-muted-foreground">
          {tx(
            "К этому заказу пока не привязано задач в Рабочем центре.",
            "Mit diesem Auftrag sind noch keine Aufgaben im Arbeitszentrum verknüpft.",
          )}
        </p>
      ) : (
        <ul className="mt-3 divide-y divide-border/70 rounded-lg border border-border/70">
          {items.map((item) => {
            const statusInfo = STATUS_LABELS[item.status] ?? {
              ru: item.status,
              de: item.status,
              tone: "border-border bg-muted/40 text-muted-foreground",
            };
            const timestamp = item.starts_at ?? item.due_at ?? null;
            return (
              <li
                key={item.id}
                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2"
              >
                <div className="min-w-0 flex-1">
                  <StaffLink
                    to={`/task-manager?task=${encodeURIComponent(item.id)}`}
                    className="block truncate text-sm font-medium text-foreground hover:text-primary hover:underline"
                  >
                    {localizeTaskTitle(item.title, lang)}
                  </StaffLink>
                  {item.assigned_to_name ? (
                    <span className="text-xs text-muted-foreground">
                      {item.assigned_to_name}
                    </span>
                  ) : null}
                </div>
                <span className="flex flex-wrap items-center gap-1.5">
                  {timestamp ? <PortalDateChip timestamp={timestamp} /> : null}
                  <Badge variant="outline" className={cn("rounded-full text-[10px]", statusInfo.tone)}>
                    {de ? statusInfo.de : statusInfo.ru}
                  </Badge>
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
