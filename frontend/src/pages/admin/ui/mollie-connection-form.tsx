import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Check, CreditCard, ExternalLink, LoaderCircle, Pencil, RefreshCw, Settings2, type LucideIcon } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ApiRequestError } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  checkMollieConnection,
  disconnectMollieConnection,
  fetchMollieConnection,
  saveMollieConnection,
  type MollieConnection,
} from "../data/mollie-connection-api";

const PROVIDER_APP = "https://my.mollie.com/dashboard";

const ERRORS: Record<string, [ru: string, de: string]> = {
  mollie_key_format: [
    "Ключ Mollie начинается с test_ или live_.",
    "Ein Mollie-Schlüssel beginnt mit test_ oder live_.",
  ],
  mollie_key_invalid: ["Mollie не принял этот ключ.", "Mollie hat diesen Schlüssel nicht angenommen."],
  mollie_test_key_on_production: [
    "На рабочей системе нужен боевой ключ live_.",
    "Im Produktivsystem ist nur ein live_-Schlüssel zulässig.",
  ],
  mollie_live_key_on_non_production: [
    "Боевой ключ live_ допускается только на рабочей системе (PROD).",
    "Ein live_-Schlüssel ist nur im Produktivsystem (PROD) zulässig.",
  ],
  mollie_unreachable: ["Mollie временно недоступен. Повторите попытку.", "Mollie ist vorübergehend nicht erreichbar. Bitte erneut versuchen."],
  mollie_not_connected: ["Mollie не подключён.", "Mollie ist nicht verbunden."],
};

function errorCode(reason: unknown): string | null {
  if (!(reason instanceof ApiRequestError)) return null;
  const body = reason.body as Record<string, unknown> | null | undefined;
  return typeof body?.code === "string" ? body.code : null;
}

function Section({ icon, title, action, children }: { icon: LucideIcon; title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="min-w-0 overflow-hidden rounded-lg border border-border/70 bg-card" data-testid="mollie-connection">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 bg-muted/20 px-3.5 py-2.5">
        <AdminSectionTitle icon={icon}>{title}</AdminSectionTitle>
        {action}
      </div>
      {children}
    </section>
  );
}

function formatDate(value: string | null): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleString("de-DE", { day: "2-digit", month: "2-digit", year: "numeric", hour: "2-digit", minute: "2-digit", timeZone: "Europe/Berlin" });
}

/**
 * Online payment of invoices through Mollie on the API connections page: the
 * API key (stored encrypted, never shown again), its mode and a check that
 * lists the payment methods enabled in Mollie.
 */
export function MollieConnectionForm({ canConfigure }: { canConfigure: boolean }) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [connection, setConnection] = useState<MollieConnection | null>(null);
  const [loading, setLoading] = useState(canConfigure);
  const [editing, setEditing] = useState(false);
  const [apiKey, setApiKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const busyRef = useRef(false);

  useEffect(() => {
    if (!canConfigure) return;
    let cancelled = false;
    void fetchMollieConnection()
      .then((value) => {
        if (!cancelled) setConnection(value);
      })
      .catch(() => {
        // Discovery is best-effort; errors are shown for explicit actions.
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [canConfigure]);

  async function run(action: () => Promise<void>) {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await action();
    } catch (reason) {
      const message = ERRORS[errorCode(reason) ?? ""];
      setError(message
        ? tx(message[0], message[1])
        : tx("Не удалось выполнить действие. Повторите попытку.", "Aktion fehlgeschlagen. Bitte erneut versuchen."));
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }

  function save(event: FormEvent) {
    event.preventDefault();
    void run(async () => {
      setConnection(await saveMollieConnection(apiKey));
      setApiKey("");
      setEditing(false);
      setNotice(tx("Подключение сохранено.", "Verbindung gespeichert."));
    });
  }

  function check() {
    void run(async () => {
      setConnection(await checkMollieConnection());
      setNotice(tx("Ключ работает.", "Der Schlüssel funktioniert."));
    });
  }

  function disconnect() {
    void run(async () => {
      setConnection(await disconnectMollieConnection());
      setEditing(false);
      setNotice(tx("Онлайн-оплата отключена.", "Online-Zahlung getrennt."));
    });
  }

  const feedback = (
    <>
      {notice ? (
        <p role="status" className="rounded-md border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs leading-5 text-emerald-700 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-300">
          {notice}
        </p>
      ) : null}
      {error ? (
        <p role="alert" className="rounded-md border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs leading-5 text-destructive">
          {error}
        </p>
      ) : null}
    </>
  );
  const providerLink = (
    <a href={PROVIDER_APP} target="_blank" rel="noopener noreferrer" className={cn(buttonVariants({ variant: "outline", size: "sm" }), "h-8 shrink-0 rounded-md")}>
      {tx("Кабинет Mollie", "Mollie-Dashboard öffnen")}
      <ExternalLink className="size-3.5" aria-hidden="true" />
    </a>
  );
  const title = tx("Подключение Mollie", "Mollie-Verbindung");

  if (!canConfigure) {
    return (
      <p className="rounded-lg border border-border/70 bg-muted/20 px-3.5 py-3 text-xs leading-5 text-muted-foreground">
        {tx("Онлайн-оплату настраивает администратор.", "Die Online-Zahlung richtet die Administration ein.")}
      </p>
    );
  }
  if (loading) {
    return (
      <Section icon={CreditCard} title={title}>
        <p role="status" className="flex items-center gap-2 p-3.5 text-xs text-muted-foreground">
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
          {tx("Загрузка подключения…", "Verbindung wird geladen…")}
        </p>
      </Section>
    );
  }

  if (connection?.connected && !editing) {
    const live = connection.mode === "live";
    return (
      <Section
        icon={CreditCard}
        title={title}
        action={
          <Badge variant="outline" className="gap-1 rounded-full border-emerald-200 bg-emerald-50 text-[10px] text-emerald-700 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-300">
            <Check aria-hidden="true" className="size-3" />
            {tx("Подключено", "Verbunden")}
          </Badge>
        }
      >
        <div className="space-y-4 p-3.5">
          <dl className="grid min-w-0 gap-x-5 gap-y-3 rounded-md border border-border/60 bg-muted/20 p-3 sm:grid-cols-2">
            <div className="min-w-0 space-y-1">
              <dt className="text-xs text-muted-foreground">{tx("Режим", "Modus")}</dt>
              <dd className="text-sm font-medium" data-testid="mollie-connection-mode">
                <Badge variant="outline" className={cn("rounded-full text-[11px]", live ? "border-emerald-200 text-emerald-700" : "border-amber-200 text-amber-700")}>
                  {live ? tx("Боевой (live)", "Live") : tx("Тестовый (test)", "Test")}
                </Badge>
              </dd>
            </div>
            <div className="min-w-0 space-y-1">
              <dt className="text-xs text-muted-foreground">{tx("Сохранено", "Gespeichert")}</dt>
              <dd className="text-sm font-medium">{formatDate(connection.updated_at)}</dd>
            </div>
            <div className="min-w-0 space-y-1 sm:col-span-2">
              <dt className="text-xs text-muted-foreground">{tx("Возврат и webhook", "Rückkehr und Webhook")}</dt>
              <dd className="break-all font-mono text-xs leading-5">{connection.console_url ?? "—"}</dd>
            </div>
            {connection.methods ? (
              <div className="min-w-0 space-y-1 sm:col-span-2">
                <dt className="text-xs text-muted-foreground">{tx("Способы оплаты в Mollie", "Zahlungsarten bei Mollie")}</dt>
                <dd className="text-sm" data-testid="mollie-connection-methods">{connection.methods.length ? connection.methods.join(", ") : "—"}</dd>
              </div>
            ) : null}
          </dl>
          {feedback}
        </div>
        <div className="flex flex-col gap-2 border-t border-border/60 bg-muted/20 px-3.5 py-3 sm:flex-row sm:flex-wrap sm:items-center">
          {providerLink}
          <Button type="button" variant="outline" size="sm" className="h-8 rounded-md" disabled={busy} onClick={check} data-testid="mollie-connection-check">
            {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <RefreshCw aria-hidden="true" className="size-3.5" />}
            {tx("Проверить", "Prüfen")}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-md sm:ml-auto"
            disabled={busy}
            onClick={() => {
              setNotice("");
              setError("");
              setEditing(true);
            }}
          >
            <Pencil aria-hidden="true" className="size-3.5" />
            {tx("Изменить подключение", "Verbindung ändern")}
          </Button>
        </div>
      </Section>
    );
  }

  return (
    <form onSubmit={save}>
      <Section icon={Settings2} title={connection?.connected ? tx("Изменить подключение", "Verbindung ändern") : title}>
        <div className="space-y-3 p-3.5">
          <fieldset disabled={busy} className="grid min-w-0 gap-3">
            <label className="grid min-w-0 gap-1.5 text-xs font-medium text-muted-foreground">
              <span>{tx("API-ключ", "API-Schlüssel")}</span>
              <Input
                className="h-9 bg-field font-normal"
                type="password"
                autoComplete="new-password"
                maxLength={160}
                value={apiKey}
                required
                placeholder="test_… / live_…"
                onChange={(event) => setApiKey(event.target.value)}
                data-testid="mollie-connection-key"
              />
            </label>
          </fieldset>
          {feedback}
        </div>
        <div className="flex flex-col gap-2 border-t border-border/60 bg-muted/20 px-3.5 py-3 sm:flex-row sm:flex-wrap sm:items-center sm:justify-end">
          {connection?.connected ? (
            <>
              <Button type="button" variant="ghost" size="sm" className="h-8 rounded-md text-destructive hover:text-destructive sm:mr-auto" disabled={busy} onClick={disconnect}>
                {tx("Отключить", "Verbindung trennen")}
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-md"
                disabled={busy}
                onClick={() => {
                  setApiKey("");
                  setError("");
                  setEditing(false);
                }}
              >
                {tx("Отменить изменения", "Änderungen verwerfen")}
              </Button>
            </>
          ) : (
            <span className="sm:mr-auto">{providerLink}</span>
          )}
          <Button type="submit" size="sm" className="h-9 rounded-md sm:h-8" disabled={busy || !apiKey.trim()} data-testid="mollie-connection-save">
            {busy ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : null}
            {tx("Сохранить", "Speichern")}
          </Button>
        </div>
      </Section>
    </form>
  );
}
