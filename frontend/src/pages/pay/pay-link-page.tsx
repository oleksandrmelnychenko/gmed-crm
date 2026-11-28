import { useEffect, useState } from "react";
import { CreditCard, LoaderCircle } from "lucide-react";
import { useParams, useSearchParams } from "react-router-dom";

import { GmedWordmark } from "@/components/gmed-wordmark";
import { Button } from "@/components/ui/button";

import {
  PAY_TEXT,
  PayLinkError,
  fetchPayLink,
  formatPayAmount,
  payLangFrom,
  payLinkMessage,
  startPayLinkPayment,
  type PayLinkInfo,
} from "./pay-link-model";

/** `/pay/:token`: the QR code on an invoice leads here (owner 2026-11-28). */
export function PayLinkPage() {
  const { token = "" } = useParams();
  const [params] = useSearchParams();
  const returned = params.get("done") === "1";
  const lang = payLangFrom(typeof navigator === "undefined" ? [] : navigator.languages ?? [navigator.language]);
  const text = PAY_TEXT[lang];
  const [info, setInfo] = useState<PayLinkInfo | null>(null);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let cancelled = false;
    void fetchPayLink(token, returned)
      .then((value) => {
        if (!cancelled) setInfo(value);
      })
      .catch((error) => {
        if (!cancelled) setProblem(error instanceof PayLinkError && error.status === 404 ? text.notFound : text.failed);
      });
    return () => {
      cancelled = true;
    };
  }, [token, returned, text.notFound, text.failed]);

  async function pay() {
    if (busy) return;
    setBusy(true);
    setProblem("");
    try {
      const started = await startPayLinkPayment(token);
      window.location.assign(started.checkout_url);
    } catch {
      setBusy(false);
      setProblem(text.failed);
    }
  }

  const message = info ? payLinkMessage(info, lang) : null;
  return (
    <div lang={lang} className="flex min-h-dvh flex-col bg-background text-foreground" data-testid="pay-link-page">
      <header className="border-b border-border bg-card">
        <div className="mx-auto flex w-full max-w-xl items-center px-4 py-3">
          <GmedWordmark className="h-6 w-auto text-[#04060c] dark:text-foreground" />
          <span className="sr-only">GMED</span>
        </div>
      </header>
      <main className="mx-auto w-full max-w-xl flex-1 px-4 py-8">
        <div className="space-y-5 rounded-2xl border border-border bg-card px-5 py-6 shadow-sm">
          <h1 className="text-xl font-semibold leading-tight">{text.title}</h1>
          {!info && !problem ? (
            <p role="status" className="flex items-center gap-2 text-sm text-muted-foreground">
              <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
            </p>
          ) : null}
          {info ? (
            <dl className="grid gap-3 rounded-lg border border-border/70 bg-muted/20 p-4 sm:grid-cols-2">
              <div className="space-y-1">
                <dt className="text-xs text-muted-foreground">{text.invoice}</dt>
                <dd className="font-mono text-sm font-medium" data-testid="pay-link-number">{info.invoice_number ?? "—"}</dd>
              </div>
              <div className="space-y-1">
                <dt className="text-xs text-muted-foreground">{text.amount}</dt>
                <dd className="text-lg font-semibold tabular-nums" data-testid="pay-link-amount">
                  {formatPayAmount(info.amount_to_pay, info.currency, lang)}
                </dd>
              </div>
            </dl>
          ) : null}
          {message ? <p role="status" className="text-sm leading-6 text-muted-foreground">{message}</p> : null}
          {problem ? <p role="alert" className="text-sm leading-6 text-destructive">{problem}</p> : null}
          {info?.state === "payable" ? (
            <Button type="button" className="h-10 w-full gap-2 sm:w-auto" disabled={busy} onClick={() => void pay()} data-testid="pay-link-pay">
              {busy ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : <CreditCard aria-hidden="true" className="size-4" />}
              {text.pay}
            </Button>
          ) : null}
        </div>
      </main>
    </div>
  );
}
