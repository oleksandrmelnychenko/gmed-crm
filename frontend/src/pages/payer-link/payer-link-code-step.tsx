import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { LoaderCircle, Mail } from "lucide-react";

import { Button } from "@/components/ui/button";
import { formatAppDate } from "@/lib/app-time-zone";

import { PayerLinkError, type PayerLinkClient, type PayerLinkInfo, type PayerVerified } from "./payer-link-api";
import {
  codeDigits,
  codeProblemMessage,
  codeWaiting,
  isFatalKind,
  payerErrorKind,
  resendAllowedAt,
  secondsLeft,
  startCodeStatusPoll,
  type CodeProblem,
  type FatalKind,
} from "./payer-link-session";
import { Notice } from "./payer-link-parts";
import type { PayerLinkText } from "./payer-link-text";

// Step 0 of the payer page (contract phase 3a, 3.2/3.3, 5.1): the link alone
// shows only the patient's name and the masked address; the questionnaire
// needs the 6-digit code mailed there. The code never leaves this form except
// in the body of "confirm".

export function PayerCodeStep({
  info,
  text,
  lang,
  client,
  notice,
  onVerified,
  onFatal,
}: {
  info: PayerLinkInfo;
  text: PayerLinkText;
  /** The language the page is read in: the code e-mail follows it (QA 2026-11-10). */
  lang: string;
  client: PayerLinkClient;
  /** Why the payer is here again (the session ended). */
  notice: string | null;
  onVerified: (verified: PayerVerified) => void;
  onFatal: (kind: FatalKind) => void;
}) {
  // The code field only for a code that can still be entered: one used on an earlier visit, or
  // expired since, is not "sent" — the page offers to send one (QA 2026-11-10).
  const [codeSent, setCodeSent] = useState(() => codeWaiting(info));
  const [resendAt, setResendAt] = useState<number | null>(() =>
    info.code_sent_at ? resendAllowedAt(info.code_sent_at, null, Date.now()) : null,
  );
  const [now, setNow] = useState(() => Date.now());
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState<"send" | "verify" | null>(null);
  // Kept as what went wrong, not as a text: the message follows a switch of the language.
  const [problem, setProblem] = useState<CodeProblem | null>(null);
  const error = problem ? codeProblemMessage(problem, text) : null;
  const codeInput = useRef<HTMLInputElement | null>(null);
  // Counts the codes sent from here: after each, the field takes the focus once it is shown.
  const [sentCount, setSentCount] = useState(0);
  const seconds = secondsLeft(resendAt, now);
  const fatalRef = useRef(onFatal);
  useEffect(() => {
    fatalRef.current = onFatal;
  }, [onFatal]);

  // The field for a code that came another way (fix-84: the CEO issued it by hand and
  // told it by phone): as after "send", with the minute counted from when it was made.
  const showCodeField = useCallback((sentAt: string | null) => {
    const at = Date.now();
    if (sentAt) setResendAt(resendAllowedAt(sentAt, null, at));
    setNow(at);
    setCodeSent(true);
    setCode("");
    setProblem(null);
    setSentCount((count) => count + 1);
  }, []);

  // While "send" is offered, ask every few seconds whether a code waits (fix-86): the
  // field appears without a reload. Paused in a hidden tab, asked at once on return,
  // stopped after a quarter of an hour; a failed ask stays silent.
  useEffect(() => {
    if (codeSent) return;
    return startCodeStatusPoll({
      ask: client.codeStatus,
      onPending: showCodeField,
      onFatal: (kind) => fatalRef.current(kind),
      isHidden: () => document.visibilityState === "hidden",
      onVisibilityChange: (listener) => {
        document.addEventListener("visibilitychange", listener);
        return () => document.removeEventListener("visibilitychange", listener);
      },
    });
  }, [client, codeSent, showCodeField]);

  // The countdown of "send again" ticks while it runs.
  useEffect(() => {
    if (seconds <= 0) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [seconds]);

  useEffect(() => {
    if (sentCount > 0) codeInput.current?.focus();
  }, [sentCount]);

  function refused(cause: unknown) {
    const failure = cause instanceof PayerLinkError ? cause : new PayerLinkError(0, "network");
    const kind = payerErrorKind(failure.status, failure.code);
    if (isFatalKind(kind)) {
      onFatal(kind);
      return;
    }
    if (failure.code === "code_rate_limited") {
      const retry = typeof failure.body.retry_after_seconds === "number" ? failure.body.retry_after_seconds : null;
      const at = Date.now();
      setResendAt(resendAllowedAt(null, retry, at));
      setNow(at);
      // A code was sent a moment ago: it can be entered — unless the server said that none
      // waits (the last one was used): then "send" stays and counts the time down.
      if (info.code_pending !== false) setCodeSent(true);
    }
    if (failure.code === "code_expired") setCode("");
    setProblem({ kind: "refused", status: failure.status, code: failure.code, body: failure.body });
  }

  async function send() {
    setBusy("send");
    setProblem(null);
    try {
      const sent = await client.requestCode(lang);
      const at = Date.now();
      // Counted from this browser's clock: the server's may differ.
      setResendAt(resendAllowedAt(null, sent.resend_after_seconds, at));
      setNow(at);
      setCodeSent(true);
      setCode("");
      setSentCount((count) => count + 1);
    } catch (cause) {
      refused(cause);
    } finally {
      setBusy(null);
    }
  }

  async function verify(event: FormEvent) {
    event.preventDefault();
    const digits = codeDigits(code);
    if (digits.length !== 6) {
      setProblem({ kind: "format" });
      codeInput.current?.focus();
      return;
    }
    setBusy("verify");
    setProblem(null);
    try {
      onVerified(await client.verifyCode(digits));
    } catch (cause) {
      refused(cause);
      codeInput.current?.select();
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="space-y-4" data-testid="payer-link-code-step">
      <div className="space-y-2">
        <h1 className="text-xl font-semibold leading-tight">{text.pageTitle}</h1>
        <p className="text-sm leading-6" data-testid="payer-link-named">
          {text.namedYou(info.patient_name, info.payer_type !== "person")}
        </p>
      </div>
      {notice ? (
        <Notice tone="warning" role="status" testId="payer-link-code-notice">
          {notice}
        </Notice>
      ) : null}
      {info.state === "submitted" ? (
        <Notice tone="neutral" role="note" testId="payer-link-submitted-note">
          {text.submittedCodeNote}
        </Notice>
      ) : null}
      <p className="flex items-start gap-2 text-sm leading-6 text-muted-foreground" data-testid="payer-link-code-target">
        <Mail aria-hidden="true" className="mt-1 size-4 shrink-0" />
        <span className="min-w-0 break-words">
          {codeSent ? text.codeSentTo(info.email_masked) : text.codeWillBeSent(info.email_masked)}
        </span>
      </p>

      {codeSent ? (
        <form className="space-y-3" onSubmit={(event) => void verify(event)} noValidate>
          <div className="space-y-1.5">
            <label htmlFor="payer-link-code" className="block text-sm font-medium">
              {text.codeLabel}
            </label>
            <div className="flex flex-col gap-2 sm:flex-row sm:flex-wrap sm:items-center">
              <input
                ref={codeInput}
                id="payer-link-code"
                name="one-time-code"
                type="text"
                inputMode="numeric"
                autoComplete="one-time-code"
                pattern="[0-9]*"
                // No `maxLength`: a pasted "482 915" would be cut before the spaces are dropped.
                spellCheck={false}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? "payer-link-code-error" : undefined}
                // 16 px and more: a smaller text makes iOS zoom into the field.
                className="h-11 w-full rounded-lg border border-input bg-field px-3 text-center font-mono text-lg tracking-[0.35em] text-foreground outline-none transition focus:border-ring focus:ring-2 focus:ring-ring/30 aria-invalid:border-destructive sm:w-44"
                value={code}
                onChange={(event) => setCode(codeDigits(event.target.value))}
              />
              <Button type="submit" className="min-h-11 w-full gap-2 px-4 sm:w-auto" disabled={busy !== null} data-testid="payer-link-verify">
                {busy === "verify" ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : null}
                {busy === "verify" ? text.confirming : text.confirmCode}
              </Button>
            </div>
          </div>
          <Button
            type="button"
            variant="link"
            className="h-auto min-h-11 px-0 py-1.5 text-sm lg:min-h-0 lg:py-0 pointer-coarse:min-h-11 pointer-coarse:py-1.5"
            disabled={busy !== null || seconds > 0}
            onClick={() => void send()}
            data-testid="payer-link-resend"
          >
            {seconds > 0 ? text.resendIn(seconds) : text.resendCode}
          </Button>
        </form>
      ) : (
        <div className="flex flex-col items-start gap-2 sm:flex-row sm:flex-wrap sm:items-center sm:gap-x-4">
          {/* A code mailed less than a minute ago and used since: the next one waits out the minute. */}
          <Button type="button" className="min-h-11 w-full gap-2 px-4 sm:w-auto lg:h-10 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11" disabled={busy !== null || seconds > 0} onClick={() => void send()} data-testid="payer-link-send-code">
            {busy === "send" ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : null}
            {busy === "send" ? text.sendingCode : seconds > 0 ? text.resendIn(seconds) : text.sendCode}
          </Button>
          <Button
            type="button"
            variant="link"
            className="h-auto min-h-11 px-0 py-1.5 text-sm lg:min-h-0 lg:py-0 pointer-coarse:min-h-11 pointer-coarse:py-1.5"
            disabled={busy !== null}
            onClick={() => showCodeField(null)}
            data-testid="payer-link-have-code"
          >
            {text.haveCode}
          </Button>
        </div>
      )}

      {error ? (
        <p id="payer-link-code-error" role="alert" className="text-sm text-destructive" data-testid="payer-link-code-error">
          {error}
        </p>
      ) : null}
      {info.expires_at ? <p className="text-xs text-muted-foreground">{text.linkValidUntil(formatAppDate(info.expires_at))}</p> : null}
    </div>
  );
}
