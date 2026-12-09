import { useEffect, useState } from "react";
import { AlertTriangle, CircleCheck, CreditCard, Globe, LoaderCircle, ReceiptText, RefreshCw } from "lucide-react";
import { useParams, useSearchParams } from "react-router-dom";

import { GmedWordmark } from "@/components/gmed-wordmark";
import { Button, buttonVariants } from "@/components/ui/button";
import { cn } from "@/lib/utils";

import { PageLanguageSwitch } from "@/pages/payer-link/page-language-switch";

import {
  PAY_LANGS,
  PAY_TEXT,
  PayLinkError,
  fetchPayLink,
  formatPayAmount,
  initialPayLang,
  payLinkMessage,
  payLinkStartErrorMessage,
  startPayLinkPayment,
  storePayLang,
  type PayLang,
  type PayLinkInfo,
} from "./pay-link-model";

const GMED_WEBSITE = "https://gmed-health.com";

function browserLocalStorage(): Storage | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

const LOADING_TEXT = {
  de: "Wird geladen…",
  en: "Loading…",
  ru: "Загрузка…",
  uk: "Завантаження…",
} as const;

/** `/pay/:token`: the QR code on an invoice leads here (owner 2026-11-28). */
export function PayLinkPage() {
  const { token = "" } = useParams();
  const [params] = useSearchParams();
  const returned = params.get("done") === "1";
  // A switch like the payer page's, and <html lang> follows the text shown (QA 2026-12-08, T9-16).
  const [lang, setLang] = useState(() =>
    initialPayLang(browserLocalStorage(), typeof navigator === "undefined" ? [] : navigator.languages ?? [navigator.language]),
  );
  const chooseLang = (next: PayLang) => {
    setLang(next);
    storePayLang(browserLocalStorage(), next);
  };
  useEffect(() => {
    const root = document.documentElement;
    const before = root.lang;
    root.lang = lang;
    return () => {
      root.lang = before;
    };
  }, [lang]);
  const text = PAY_TEXT[lang];
  const [info, setInfo] = useState<PayLinkInfo | null>(null);
  // What went wrong, said in the language shown at the time (it can change on the page).
  const [problem, setProblem] = useState<null | "notFound" | "failed" | { error: unknown }>(null);
  const [busy, setBusy] = useState(false);
  const [polling, setPolling] = useState(true);
  const [checkingStatus, setCheckingStatus] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setPolling(true);
    setInfo(null);
    setProblem(null);
    void (async () => {
      try {
        const attempts = returned ? 4 : 1;
        for (let attempt = 0; attempt < attempts && !cancelled; attempt += 1) {
          let latest: PayLinkInfo;
          try {
            latest = await fetchPayLink(token, returned);
            if (!cancelled) setInfo(latest);
          } catch (error) {
            if (!cancelled) {
              if (error instanceof PayLinkError && error.status === 404) {
                setInfo(null);
                setProblem("notFound");
              } else {
                setProblem("failed");
              }
            }
            return;
          }
          if (latest.state !== "processing") break;
          if (attempt + 1 < attempts) {
            await new Promise((resolve) => window.setTimeout(resolve, 2000));
          }
        }
        // Drop `?done=1` once the return check finished so reloading after an
        // abandoned checkout shows the pay button again instead of sticking in
        // `processing` (real `pending`/`authorized` payments still report
        // `processing` without `?done=1`).
        if (!cancelled && returned && typeof window !== "undefined") {
          const next = new URLSearchParams(window.location.search);
          next.delete("done");
          const rest = next.toString();
          window.history.replaceState(
            window.history.state,
            "",
            `${window.location.pathname}${rest ? `?${rest}` : ""}`,
          );
        }
      } finally {
        if (!cancelled) setPolling(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [token, returned]);

  async function pay() {
    if (busy) return;
    setBusy(true);
    setProblem(null);
    try {
      const started = await startPayLinkPayment(token);
      window.location.assign(started.checkout_url);
    } catch (error) {
      setBusy(false);
      if (error instanceof PayLinkError && error.status === 404) {
        setInfo(null);
        setProblem("notFound");
        return;
      }
      setProblem({ error });
      if (error instanceof PayLinkError && error.status === 409) {
        try {
          const refreshed = await fetchPayLink(token, false);
          setInfo(refreshed);
        } catch (refreshError) {
          if (refreshError instanceof PayLinkError && refreshError.status === 404) {
            setInfo(null);
            setProblem("notFound");
          }
          // Keep the localized 409 message if refreshing fails otherwise.
        }
      }
    }
  }

  async function checkStatus() {
    if (checkingStatus) return;
    setCheckingStatus(true);
    setProblem(null);
    try {
      const latest = await fetchPayLink(token, true);
      setInfo(latest);
    } catch (error) {
      if (error instanceof PayLinkError && error.status === 404) {
        setInfo(null);
        setProblem("notFound");
      } else {
        setProblem("failed");
      }
    } finally {
      setCheckingStatus(false);
    }
  }

  const message = info ? payLinkMessage(info, lang) : null;
  const problemText =
    problem === null ? "" : problem === "notFound" ? text.notFound : problem === "failed" ? text.failed : payLinkStartErrorMessage(problem.error, lang);
  return (
    <div lang={lang} className="flex h-dvh flex-col overflow-x-clip overflow-y-auto overscroll-contain bg-background text-foreground [-webkit-overflow-scrolling:touch]" data-testid="pay-link-page">
      <header className="shrink-0 border-b border-border bg-card pt-[var(--safe-area-top,env(safe-area-inset-top))]">
        <div className="mx-auto flex w-full max-w-xl items-center justify-between gap-3 py-3 pl-[max(1rem,var(--safe-area-left,env(safe-area-inset-left)))] pr-[max(1rem,var(--safe-area-right,env(safe-area-inset-right)))]">
          <span className="inline-flex shrink-0 items-center">
            <GmedWordmark className="h-6 w-auto text-[#04060c] dark:text-foreground" />
            <span className="sr-only">GMED</span>
          </span>
          <PageLanguageSwitch lang={lang} label={text.language} options={PAY_LANGS} onChange={chooseLang} testId="pay-link-language" />
        </div>
      </header>
      <main className="mx-auto w-full max-w-xl flex-1 pt-6 pb-[max(2rem,var(--safe-area-bottom,env(safe-area-inset-bottom)))] pl-[max(1rem,var(--safe-area-left,env(safe-area-inset-left)))] pr-[max(1rem,var(--safe-area-right,env(safe-area-inset-right)))] sm:pt-8">
        <div className="space-y-5 rounded-2xl border border-border bg-card px-4 py-5 shadow-sm sm:px-5 sm:py-6">
          <h1 className="text-xl font-semibold leading-tight">{text.title}</h1>
          {!info && !problem ? (
            <p role="status" className="flex items-center gap-2 text-sm text-muted-foreground">
              <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
              <span className="sr-only">{LOADING_TEXT[lang]}</span>
            </p>
          ) : null}
          {info ? (
            <dl className="grid gap-3 rounded-lg border border-border/70 bg-muted/20 p-4 sm:grid-cols-2">
              <div className="min-w-0 space-y-1">
                <dt className="text-xs text-muted-foreground">{text.invoice}</dt>
                <dd className="font-mono text-sm font-medium [overflow-wrap:anywhere]" data-testid="pay-link-number">{info.invoice_number ?? "—"}</dd>
              </div>
              <div className="min-w-0 space-y-1">
                <dt className="text-xs text-muted-foreground">{text.amount}</dt>
                <dd className="text-lg font-semibold tabular-nums" data-testid="pay-link-amount">
                  {formatPayAmount(info.amount_to_pay, info.currency, lang)}
                </dd>
              </div>
            </dl>
          ) : null}
          {message ? (
            info?.state === "paid" ? (
              <p role="status" className="flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2.5 text-sm font-medium text-emerald-700 dark:border-emerald-800 dark:bg-emerald-950 dark:text-emerald-300">
                <CircleCheck aria-hidden="true" className="size-4 shrink-0" />
                {message}
              </p>
            ) : info?.state === "booking_problem" ? (
              <p
                role="alert"
                data-testid="pay-link-booking-problem"
                className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2.5 text-sm leading-6 font-medium text-amber-800 dark:border-amber-800 dark:bg-amber-950 dark:text-amber-200"
              >
                <AlertTriangle aria-hidden="true" className="mt-1 size-4 shrink-0" />
                <span>{message}</span>
              </p>
            ) : (
              <p role="status" className="text-sm leading-6 text-muted-foreground">{message}</p>
            )
          ) : null}
          {problemText ? <p role="alert" className="text-sm leading-6 text-destructive">{problemText}</p> : null}
          {info?.state === "processing" && !polling ? (
            <Button
              type="button"
              variant="outline"
              className="min-h-11 w-full gap-2 sm:w-auto lg:h-10 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11"
              disabled={checkingStatus}
              onClick={() => void checkStatus()}
              data-testid="pay-link-check-status"
            >
              {checkingStatus ? (
                <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
              ) : (
                <RefreshCw aria-hidden="true" className="size-4" />
              )}
              {text.checkStatus}
            </Button>
          ) : null}
          {info?.state === "payable" ? (
            <Button type="button" className="min-h-11 w-full gap-2 sm:w-auto lg:h-10 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11" disabled={busy} onClick={() => void pay()} data-testid="pay-link-pay">
              {busy ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : <CreditCard aria-hidden="true" className="size-4" />}
              {text.pay}
            </Button>
          ) : null}
          {info && info.state !== "payable" ? (
            <div className="flex flex-col gap-2 border-t border-border/60 pt-4 sm:flex-row sm:items-center">
              {/* The cabinet's invoices; without a session the login page comes first. */}
              <a href="/invoices" className={cn(buttonVariants({ variant: "default" }), "min-h-11 w-full gap-2 sm:w-auto lg:h-10 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11")} data-testid="pay-link-cabinet">
                <ReceiptText aria-hidden="true" className="size-4" />
                {text.toCabinet}
              </a>
              <a href={GMED_WEBSITE} className={cn(buttonVariants({ variant: "outline" }), "min-h-11 w-full gap-2 sm:w-auto lg:h-10 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11")}>
                <Globe aria-hidden="true" className="size-4" />
                {text.toWebsite}
              </a>
            </div>
          ) : null}
        </div>
      </main>
    </div>
  );
}
