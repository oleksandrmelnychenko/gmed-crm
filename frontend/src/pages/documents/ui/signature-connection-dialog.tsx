import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Check,
  ExternalLink,
  FileSignature,
  KeyRound,
  LoaderCircle,
  LogIn,
  Pencil,
  ShieldCheck,
  type LucideIcon,
} from "lucide-react";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { ApiRequestError } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  checkSignatureConnection,
  disconnectSignatureConnection,
  fetchSignatureConnection,
  saveSignatureConnection,
  type SignatureConnection,
} from "../data/document-signature-api";
import { runWithErrorHandling } from "../model/async-runner";

function ConnectionSection({
  icon,
  title,
  action,
  children,
}: {
  icon: LucideIcon;
  title: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="min-w-0 overflow-hidden rounded-lg border border-border/70 bg-card">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 bg-muted/20 px-3.5 py-2.5">
        <AdminSectionTitle icon={icon}>{title}</AdminSectionTitle>
        {action}
      </div>
      {children}
    </section>
  );
}

function signatureUsernameMismatch(username: string, mode: "demo" | "live"): boolean {
  const prefix = mode === "demo" ? "api_demo" : "api_prod";
  const typed = username.trim();
  return typed.length > 0 && !typed.startsWith(prefix) && !prefix.startsWith(typed);
}

export function SignatureConnectionDialog({
  canConfigure,
  onChanged,
}: {
  canConfigure: boolean;
  onChanged: () => void;
}) {
  const { lang } = useLang();
  const [open, setOpen] = useState(false);
  const [dirty, setDirty] = useState(false);
  const changed = useRef(false);
  return (
    <>
      <Button type="button" variant="outline" size="sm" onClick={() => setOpen(true)}>
        <KeyRound aria-hidden="true" className="size-4" />
        {lang === "de" ? "Skribble anmelden / verbinden" : "Вход / подключение Skribble"}
      </Button>
      {open ? (
        <Dialog
          open
          onOpenChange={(value) => {
            setOpen(value);
            if (!value) {
              setDirty(false);
              if (changed.current) {
                changed.current = false;
                onChanged();
              }
            }
          }}
          dirty={dirty}
        >
          <DialogContent className="grid max-h-[calc(100dvh-1rem)] grid-rows-[auto_minmax(0,1fr)] gap-0 overflow-hidden rounded-xl p-0 sm:pb-0 sm:max-h-[90dvh] sm:max-w-2xl">
            <DialogHeader className="border-b border-border/70 px-4 py-3.5 pr-12 sm:px-5 sm:pr-14">
              <DialogTitle>
                <SectionHeading icon={KeyRound}>
                  {lang === "de" ? "Skribble verbinden" : "Подключить Skribble"}
                </SectionHeading>
              </DialogTitle>
            </DialogHeader>
            <div className="min-h-0 overflow-y-auto p-4 sm:p-5">
              <SignatureConnectionForm
                canConfigure={canConfigure}
                onChanged={() => {
                  changed.current = true;
                }}
                onDirtyChange={setDirty}
              />
            </div>
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
}

export function SignatureConnectionForm({
  canConfigure,
  onChanged,
  onDirtyChange,
}: {
  canConfigure: boolean;
  onChanged?: () => void;
  onDirtyChange?: (dirty: boolean) => void;
}) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [connection, setConnection] = useState<SignatureConnection | null>(null);
  const [username, setUsername] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [mode, setMode] = useState<"demo" | "live">("demo");
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(canConfigure);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const busyRef = useRef(false);
  const onDirtyChangeRef = useRef(onDirtyChange);
  useEffect(() => {
    onDirtyChangeRef.current = onDirtyChange;
  }, [onDirtyChange]);

  const usernamePrefix = mode === "demo" ? "api_demo" : "api_prod";
  const usernameRuleId = useId();
  const usernameMismatch = signatureUsernameMismatch(username, mode);

  function notifyDirty(
    nextUsername: string,
    nextMode: "demo" | "live",
    nextApiKey: string,
    nextConnection: SignatureConnection | null = connection,
    nextLoading: boolean = loading,
  ) {
    const isDirty =
      canConfigure &&
      !nextLoading &&
      (nextUsername !== (nextConnection?.username ?? "") ||
        nextMode !== (nextConnection?.mode ?? "demo") ||
        nextApiKey.length > 0);
    onDirtyChangeRef.current?.(isDirty);
  }

  useEffect(() => {
    if (!canConfigure) return;
    let cancelled = false;
    void fetchSignatureConnection()
      .then((value) => {
        if (cancelled) return;
        setConnection(value);
        setUsername(value.username ?? "");
        setMode(value.mode);
        onDirtyChangeRef.current?.(false);
      })
      .catch(() => {})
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
    await runWithErrorHandling(
      action,
      (reason) => {
        const code = reason instanceof ApiRequestError ? reason.body?.error : null;
        setError(
          code === "signature_account_has_pending_requests"
            ? tx(
                "Сначала завершите или отзовите текущие запросы подписей.",
                "Bitte zuerst offene Signaturanfragen abschließen oder zurückziehen.",
              )
            : code === "signature_credentials_invalid"
              ? tx(
                  "Проверьте API-имя, ключ и выбранный режим.",
                  "Bitte API-Benutzer, Schlüssel und Betriebsart prüfen.",
                )
              : tx(
                  "Не удалось подтвердить подключение. Проверьте немецкий аккаунт и API-доступ.",
                  "Verbindung nicht bestätigt. Bitte deutsches Konto und API-Zugang prüfen.",
                ),
        );
      },
      () => {
        busyRef.current = false;
        setBusy(false);
      },
    );
  }

  function save(event: FormEvent) {
    event.preventDefault();
    void run(async () => {
      const next = await saveSignatureConnection(username, apiKey, mode);
      setConnection(next);
      setUsername(next.username ?? "");
      setMode(next.mode);
      setApiKey("");
      setEditing(false);
      notifyDirty(next.username ?? "", next.mode, "", next, false);
      setNotice(tx("Подключение проверено и сохранено.", "Verbindung geprüft und gespeichert."));
      onChanged?.();
    });
  }

  function resetDraft() {
    const nextUsername = connection?.username ?? "";
    const nextMode = connection?.mode ?? "demo";
    setUsername(nextUsername);
    setMode(nextMode);
    setApiKey("");
    setNotice("");
    setError("");
    notifyDirty(nextUsername, nextMode, "");
  }

  const feedback = (
    <>
      {notice ? (
        <p
          role="status"
          className="rounded-md border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs leading-5 text-emerald-700 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-300"
        >
          {notice}
        </p>
      ) : null}
      {error ? (
        <p
          role="alert"
          className="rounded-md border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs leading-5 text-destructive"
        >
          {error}
        </p>
      ) : null}
    </>
  );
  const portalLink = (
    <a
      href="https://my.skribble.de/"
      target="_blank"
      rel="noopener noreferrer"
      className={cn(buttonVariants({ variant: "outline", size: "sm" }), "h-8 shrink-0 rounded-md")}
    >
      {tx("Кабинет Skribble", "Skribble-Konto öffnen")}
      <ExternalLink className="size-3.5" aria-hidden="true" />
    </a>
  );
  return (
    <div className="grid min-w-0 gap-3">
      {!loading && !connection?.configured ? (
        <ConnectionSection icon={LogIn} title={tx("Вход в кабинет Skribble", "Bei Skribble anmelden")}>
          <div className="flex flex-col items-start gap-3 p-3.5 sm:flex-row sm:items-center sm:justify-between">
            {portalLink}
          </div>
        </ConnectionSection>
      ) : null}
      {canConfigure && loading ? (
        <ConnectionSection icon={FileSignature} title={tx("Подключение Skribble", "Skribble-Verbindung")}>
          <p role="status" className="flex items-center gap-2 p-3.5 text-xs text-muted-foreground">
            <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
            {tx("Загрузка подключения…", "Verbindung wird geladen…")}
          </p>
        </ConnectionSection>
      ) : canConfigure && connection?.configured && !editing ? (
        <ConnectionSection
          icon={FileSignature}
          title={tx("Подключение Skribble", "Skribble-Verbindung")}
          action={
            <Badge
              variant="outline"
              className="gap-1 rounded-full border-emerald-200 bg-emerald-50 text-[10px] text-emerald-700 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-300"
            >
              <Check aria-hidden="true" className="size-3" />
              {tx("Подключено", "Verbunden")}
            </Badge>
          }
        >
          <div className="space-y-4 p-3.5">
            <div className="flex items-center gap-3">
              <span className="flex size-5 shrink-0 items-center justify-center text-emerald-700 dark:text-emerald-300">
                <ShieldCheck aria-hidden="true" className="size-5" />
              </span>
              <p className="min-w-0 text-sm font-medium">
                {tx("Электронная подпись подключена", "Elektronische Signatur eingerichtet")}
              </p>
            </div>
            <dl className="grid min-w-0 gap-x-5 gap-y-3 rounded-md border border-border/60 bg-muted/20 p-3 sm:grid-cols-2">
              <div className="space-y-1">
                <dt className="text-xs text-muted-foreground">{tx("Режим", "Betriebsart")}</dt>
                <dd className="text-sm font-medium">
                  {connection.mode === "demo"
                    ? tx("Тестовый · DEMO", "Testbetrieb · DEMO")
                    : tx("Рабочий · QES / eIDAS", "Echtbetrieb · QES / eIDAS")}
                </dd>
              </div>
              <div className="space-y-1">
                <dt className="text-xs text-muted-foreground">{tx("Регион", "Region")}</dt>
                <dd className="text-sm font-medium">{tx("Германия", "Deutschland")}</dd>
              </div>
              <div className="min-w-0 space-y-1 sm:col-span-2">
                <dt className="text-xs text-muted-foreground">
                  {tx("Имя API-пользователя", "API-Benutzername")}
                </dt>
                <dd className="break-all font-mono text-xs leading-5">
                  {connection.username ?? tx("Настроен на сервере", "Auf dem Server eingerichtet")}
                </dd>
              </div>
              <div className="space-y-1 sm:col-span-2">
                <dt className="text-xs text-muted-foreground">{tx("API-ключ", "API-Schlüssel")}</dt>
                <dd className="flex items-center gap-1.5 text-xs">
                  <KeyRound aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
                  {tx(
                    "Сохранён · повторный ввод не нужен",
                    "Gespeichert · keine erneute Eingabe nötig",
                  )}
                </dd>
              </div>
            </dl>
            {feedback}
          </div>
          <div className="flex flex-col gap-2 border-t border-border/60 bg-muted/20 px-3.5 py-3 sm:flex-row sm:flex-wrap sm:items-center">
            {portalLink}
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-md sm:ml-auto"
              disabled={busy}
              onClick={() => {
                resetDraft();
                setEditing(true);
              }}
            >
              <Pencil aria-hidden="true" className="size-3.5" />
              {tx("Изменить подключение", "Verbindung ändern")}
            </Button>
            <Button
              type="button"
              size="sm"
              className="h-8 rounded-md"
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  await checkSignatureConnection();
                  setNotice(tx("Соединение работает.", "Verbindung erfolgreich geprüft."));
                })
              }
            >
              {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {tx("Проверить соединение", "Verbindung prüfen")}
            </Button>
          </div>
        </ConnectionSection>
      ) : canConfigure ? (
        <form onSubmit={save}>
          <ConnectionSection
            icon={KeyRound}
            title={
              connection?.configured
                ? tx("Изменить подключение", "Verbindung ändern")
                : tx("Подключение GMED", "GMED anbinden")
            }
          >
            <div className="space-y-3 p-3.5">
              <p className="text-xs leading-5 text-muted-foreground">
                <a
                  href="https://docs.skribble.com/business-admin/api/apicreate.html"
                  target="_blank"
                  rel="noopener noreferrer"
                  className="text-foreground underline underline-offset-4"
                >
                  {tx("Инструкция", "Anleitung")}
                </a>
              </p>
              <fieldset disabled={busy || loading} className="grid min-w-0 gap-3 sm:grid-cols-2">
                <label className="grid min-w-0 gap-1.5 text-xs font-medium text-muted-foreground">
                  <span>{tx("Режим", "Betriebsart")}</span>
                  <NativeComboboxSelect
                    className="h-9 bg-field text-sm font-normal text-foreground"
                    value={mode}
                    onChange={(event) => {
                      const nextMode = event.target.value as "demo" | "live";
                      setMode(nextMode);
                      notifyDirty(username, nextMode, apiKey);
                    }}
                  >
                    <option value="demo">{tx("Тестовый — DEMO", "Testbetrieb – DEMO")}</option>
                    <option value="live">{tx("Рабочий — QES / eIDAS", "Echtbetrieb – QES / eIDAS")}</option>
                  </NativeComboboxSelect>
                </label>
                <label className="grid min-w-0 gap-1.5 text-xs font-medium text-muted-foreground">
                  <span>{tx("Имя API-пользователя", "API-Benutzername")}</span>
                  <Input
                    className="h-9 bg-field font-normal"
                    autoComplete="off"
                    maxLength={200}
                    value={username}
                    required
                    aria-invalid={usernameMismatch || undefined}
                    aria-describedby={usernameRuleId}
                    placeholder={mode === "demo" ? "api_demo_…" : "api_production_…"}
                    onChange={(event) => {
                      const nextUsername = event.target.value;
                      setUsername(nextUsername);
                      notifyDirty(nextUsername, mode, apiKey);
                    }}
                  />
                </label>
                <p id={usernameRuleId} className="text-xs leading-5 text-muted-foreground sm:col-span-2">
                  {tx(
                    "В тестовом режиме имя API-пользователя начинается с «api_demo», в рабочем — с «api_prod». Имя и ключ другого режима не пройдут проверку.",
                    "Im Testbetrieb beginnt der API-Benutzername mit „api_demo“, im Echtbetrieb mit „api_prod“. Zugangsdaten der anderen Betriebsart bestehen die Prüfung nicht.",
                  )}
                  {usernameMismatch ? (
                    <span
                      role="alert"
                      className="mt-1 block font-medium text-destructive"
                      data-testid="signature-username-mismatch"
                    >
                      {tx(
                        `Это имя не подходит к выбранному режиму: оно должно начинаться с «${usernamePrefix}».`,
                        `Dieser Name passt nicht zur gewählten Betriebsart: Er muss mit „${usernamePrefix}“ beginnen.`,
                      )}
                    </span>
                  ) : null}
                </p>
                <label className="grid min-w-0 gap-1.5 text-xs font-medium text-muted-foreground sm:col-span-2">
                  <span>{tx("API-ключ", "API-Schlüssel")}</span>
                  <Input
                    className="h-9 bg-field font-normal"
                    type="password"
                    autoComplete="new-password"
                    maxLength={8192}
                    value={apiKey}
                    required
                    onChange={(event) => {
                      const nextApiKey = event.target.value;
                      setApiKey(nextApiKey);
                      notifyDirty(username, mode, nextApiKey);
                    }}
                  />
                </label>
              </fieldset>
              {feedback}
            </div>
            <div className="flex flex-col gap-2 border-t border-border/60 bg-muted/20 px-3.5 py-3 sm:flex-row sm:flex-wrap sm:items-center sm:justify-end">
              {connection?.configured ? (
                <>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-8 rounded-md text-destructive hover:text-destructive sm:mr-auto"
                    disabled={busy}
                    onClick={() =>
                      void run(async () => {
                        await disconnectSignatureConnection();
                        setConnection(null);
                        setUsername("");
                        setApiKey("");
                        setMode("demo");
                        setEditing(false);
                        notifyDirty("", "demo", "", null, false);
                        setNotice(tx("Подключение отключено.", "Verbindung getrennt."));
                        onChanged?.();
                      })
                    }
                  >
                    {tx("Отключить", "Verbindung trennen")}
                  </Button>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-8 rounded-md"
                    disabled={busy}
                    onClick={() => {
                      resetDraft();
                      setEditing(false);
                    }}
                  >
                    {tx("Отменить изменения", "Änderungen verwerfen")}
                  </Button>
                </>
              ) : null}
              <Button
                type="submit"
                size="sm"
                className="h-9 rounded-md sm:h-8"
                disabled={!username.trim() || !apiKey || busy || loading}
              >
                {busy ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : null}
                {connection?.configured
                  ? tx("Проверить и сохранить", "Prüfen und speichern")
                  : tx("Проверить и подключить", "Prüfen und verbinden")}
              </Button>
            </div>
          </ConnectionSection>
        </form>
      ) : (
        <p className="rounded-lg border border-border/70 bg-muted/20 px-3.5 py-3 text-xs leading-5 text-muted-foreground">
          {tx(
            "API-подключение GMED настраивает администратор.",
            "Die API-Anbindung von GMED richtet die Administration ein.",
          )}
        </p>
      )}
    </div>
  );
}
