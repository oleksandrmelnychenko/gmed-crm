import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { CheckCircle2, LoaderCircle } from "lucide-react";
import { Navigate, useLocation } from "react-router-dom";

import { GmedWordmark } from "@/components/gmed-wordmark";
import { Button } from "@/components/ui/button";
import { ComboboxTextContext, comboboxTextFor } from "@/components/ui/combobox-text";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { payerSignaturePackageOf } from "@/pages/patient-lead/lead-request-payer-questionnaire-model";
import { LEAD_CABINET_LANGS, asLeadCabinetLang, type LeadCabinetLang } from "@/pages/patient-lead/lead-request-text";

import {
  PayerLinkError,
  createPayerLinkClient,
  type PayerLinkInfo,
  type PayerQuestionnaire,
  type PayerVerified,
} from "./payer-link-api";
import { PayerCodeStep } from "./payer-link-code-step";
import { PayerLinkForm, type LinkProblem } from "./payer-link-form";
import {
  LINK_STORAGE_KEY,
  PayerSecrets,
  SESSION_STORAGE_KEY,
  browserLocalStorage,
  browserSessionStorage,
  captureLinkToken,
  fatalPageLang,
  isFatalKind,
  payerErrorKind,
  payerErrorMessage,
  readPayerPageLang,
  storePayerPageLang,
  type FatalKind,
  type PayerErrorKind,
} from "./payer-link-session";
import { Notice } from "./payer-link-parts";
import { payerLinkText } from "./payer-link-text";

/**
 * The payer's own page (contract phase 3a, 5.1): reached by the link in the
 * invitation e-mail, `/payer#<token>`, without an account. The token is taken
 * out of the address at once and kept for this tab only; the questionnaire
 * opens after a code mailed to the payer. Submission replaces this route by
 * `/payer/completed`. Nothing of the staff app (session,
 * menu, `/me`) is used here.
 */

const PAYER_PATH = "/payer";
const COMPLETED_PATH = "/payer/completed";
/** Non-secret completion receipt for this tab after the verified bearer session is cleared (CAB-09). */
const SUBMITTED_STORAGE_KEY = "gmed-payer-submitted";

type SubmittedMarker = {
  linkKey: string;
  submittedAt: string | null;
};

/** Non-reversible tab-local fingerprint so the completion marker never stores the link token or bearer secret. */
function linkTokenFingerprint(token: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x811c9dc5 ^ 0x9e3779b9;
  for (let i = 0; i < token.length; i += 1) {
    const c = token.charCodeAt(i);
    h1 = Math.imul(h1 ^ c, 0x01000193);
    h2 = Math.imul(h2 ^ (c + i), 0x01000193);
  }
  return `${(h1 >>> 0).toString(16).padStart(8, "0")}${(h2 >>> 0).toString(16).padStart(8, "0")}`;
}

function readSubmittedMarker(secrets: PayerSecrets, linkToken: string): SubmittedMarker | null {
  const raw = secrets.get(SUBMITTED_STORAGE_KEY);
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as Partial<SubmittedMarker> | null;
    if (!parsed || typeof parsed !== "object" || parsed.linkKey !== linkTokenFingerprint(linkToken)) {
      return null;
    }
    return {
      linkKey: parsed.linkKey,
      submittedAt: typeof parsed.submittedAt === "string" ? parsed.submittedAt : null,
    };
  } catch {
    return null;
  }
}

function storeSubmittedMarker(secrets: PayerSecrets, linkToken: string, submittedAt: string | null): void {
  const marker: SubmittedMarker = {
    linkKey: linkTokenFingerprint(linkToken),
    submittedAt,
  };
  secrets.set(SUBMITTED_STORAGE_KEY, JSON.stringify(marker));
}

function clearSubmittedMarker(secrets: PayerSecrets): void {
  secrets.set(SUBMITTED_STORAGE_KEY, null);
}

let secretsOfTab: PayerSecrets | null = null;

/** The secrets of this tab, created on first use (the storage may throw in a private window). */
function tabSecrets(): PayerSecrets {
  secretsOfTab ??= new PayerSecrets(browserSessionStorage());
  return secretsOfTab;
}

/**
 * Reads the token from `#<token>`, keeps it, and removes it from the address
 * so the token is neither in the history nor in a bookmark nor in a
 * referrer. Safe to run twice (strict mode): the second run finds the stored token.
 */
function takeLinkFromAddress(secrets: PayerSecrets): string | null {
  if (typeof window === "undefined") return secrets.get(LINK_STORAGE_KEY);
  const before = secrets.get(LINK_STORAGE_KEY);
  const { hash, search, pathname } = window.location;
  const token = captureLinkToken(hash, secrets);
  if (!token || token !== before) clearSubmittedMarker(secrets);
  const path = pathname === COMPLETED_PATH ? COMPLETED_PATH : PAYER_PATH;
  if (hash || search || pathname !== path) {
    try {
      window.history.replaceState(window.history.state, "", path);
    } catch {
      // An address that cannot be replaced still shows the page; the token is kept anyway.
    }
  }
  return token;
}

function browserLang(): LeadCabinetLang {
  if (typeof navigator === "undefined") return "de";
  for (const candidate of navigator.languages ?? [navigator.language]) {
    const lang = asLeadCabinetLang(candidate);
    if (lang) return lang;
  }
  return "de";
}

/** Why the payer is at the code step again; the message is written in the language shown. */
type CodeNotice = "session_expired";

type View =
  | { kind: "loading" }
  | { kind: "fatal"; reason: FatalKind }
  | { kind: "failed"; reason: PayerErrorKind }
  | { kind: "code"; info: PayerLinkInfo; notice: CodeNotice | null }
  | { kind: "submitted"; info: PayerLinkInfo; submittedAt: string | null }
  | { kind: "form"; info: PayerLinkInfo; questionnaire: PayerQuestionnaire };

/** The link this page works with; `generation` counts the links opened in this tab. */
type OpenLink = { token: string | null; generation: number };

export function PayerLinkPage() {
  const location = useLocation();
  const mainRef = useRef<HTMLElement>(null);
  const secrets = tabSecrets();
  // Before anything is shown: the token leaves the address.
  const [link, setLink] = useState<OpenLink>(() => ({ token: takeLinkFromAddress(secrets), generation: 0 }));
  const [view, setView] = useState<View>(() =>
    link.token ? { kind: "loading" } : { kind: "fatal", reason: "link_incomplete" },
  );
  const completed = (view.kind === "form" && view.questionnaire.state === "submitted") || view.kind === "submitted";
  const draftLoaded = view.kind === "form" && view.questionnaire.state !== "submitted";
  const destination = completed ? COMPLETED_PATH : draftLoaded ? PAYER_PATH : null;
  useEffect(() => {
    if (completed) mainRef.current?.scrollTo({ top: 0 });
  }, [completed]);
  // The choice of the switch is kept in the browser: the link opened again, also once it is
  // dead, reads in that language (QA 2026-10-25, H-13).
  const [chosenLang, setChosenLang] = useState<LeadCabinetLang | null>(() => readPayerPageLang(browserLocalStorage()));
  const chooseLang = useCallback((next: LeadCabinetLang) => {
    setChosenLang(next);
    storePayerPageLang(browserLocalStorage(), next);
  }, []);
  const [linkLang, setLinkLang] = useState<LeadCabinetLang | null>(null);
  const [fallbackLang] = useState(browserLang);
  // A dead link (revoked, expired, locked) is shown in the language chosen before or sent with
  // the link, else in German; the browser language is no promise the e-mail made.
  const lang = view.kind === "fatal" ? fatalPageLang(chosenLang, linkLang) : chosenLang ?? linkLang ?? fallbackLang;
  const text = payerLinkText(lang);
  // The shared controls (search in the select lists) speak the app language: DE or RU
  // like the page (QA 2026-10-10: "Поиск..." on the German page).
  const { setLang: setAppLang } = useLang();
  useEffect(() => {
    if (lang === "de" || lang === "ru") setAppLang(lang);
  }, [lang, setAppLang]);
  // What answers late for a link this tab has left behind changes nothing.
  const generationRef = useRef(link.generation);
  generationRef.current = link.generation;

  const client = useMemo(
    () =>
      createPayerLinkClient({
        link: () => secrets.get(LINK_STORAGE_KEY),
        session: () => secrets.get(SESSION_STORAGE_KEY),
      }),
    [secrets],
  );

  const fail = useCallback(
    (cause: unknown, info: PayerLinkInfo | null) => {
      const error = cause instanceof PayerLinkError ? cause : null;
      const kind = error ? payerErrorKind(error.status, error.code) : "other";
      if (isFatalKind(kind)) {
        secrets.set(SESSION_STORAGE_KEY, null);
        clearSubmittedMarker(secrets);
        setView({ kind: "fatal", reason: kind });
        return;
      }
      if (kind === "session" && info) {
        secrets.set(SESSION_STORAGE_KEY, null);
        setView({ kind: "code", info, notice: "session_expired" });
        return;
      }
      setView({ kind: "failed", reason: kind });
    },
    [secrets],
  );

  const load = useCallback(async () => {
    const generation = generationRef.current;
    const current = () => generation === generationRef.current;
    let info: PayerLinkInfo | null = null;
    try {
      const withSession = Boolean(secrets.get(SESSION_STORAGE_KEY));
      try {
        info = await client.info(withSession);
      } catch (cause) {
        // A stale session must not hide the link: ask again without it.
        if (!(withSession && cause instanceof PayerLinkError && payerErrorKind(cause.status, cause.code) === "session")) throw cause;
        if (!current()) return;
        secrets.set(SESSION_STORAGE_KEY, null);
        info = await client.info(false);
      }
      if (!current()) return;
      setLinkLang(asLeadCabinetLang(info.language));
      if (info.session_valid && secrets.get(SESSION_STORAGE_KEY)) {
        const questionnaire = await client.questionnaire();
        if (!current()) return;
        setView({ kind: "form", info, questionnaire });
      } else {
        secrets.set(SESSION_STORAGE_KEY, null);
        const activeLink = secrets.get(LINK_STORAGE_KEY);
        const submittedMarker = activeLink ? readSubmittedMarker(secrets, activeLink) : null;
        if (info.state === "submitted" && submittedMarker) {
          setView({ kind: "submitted", info, submittedAt: submittedMarker.submittedAt });
        } else {
          if (submittedMarker) clearSubmittedMarker(secrets);
          setView({ kind: "code", info, notice: null });
        }
      }
    } catch (cause) {
      if (current()) fail(cause, info);
    }
  }, [client, fail, secrets]);

  // Loaded once per link, also under strict mode's second mount (opening the
  // link is recorded by the server); "try again" loads on request.
  const loadedGeneration = useRef<number | null>(null);
  useEffect(() => {
    if (!link.token || loadedGeneration.current === link.generation) return;
    loadedGeneration.current = link.generation;
    void load();
  }, [link, load]);

  // Another link opened in this tab changes only the fragment: the page takes
  // it like a fresh visit — the new token is kept, the old session goes.
  useEffect(() => {
    const opened = () => {
      if (!window.location.hash) return;
      const before = secrets.get(LINK_STORAGE_KEY);
      const token = takeLinkFromAddress(secrets);
      if (token && token === before) return;
      clearSubmittedMarker(secrets);
      if (!token) {
        // A cut-off link: the one opened before is not used any more either.
        secrets.set(LINK_STORAGE_KEY, null);
        secrets.set(SESSION_STORAGE_KEY, null);
      }
      // At once, not with the next render: a late answer for the old link is ignored from now on.
      const generation = generationRef.current + 1;
      generationRef.current = generation;
      setLinkLang(null);
      setLink({ token, generation });
      setView(token ? { kind: "loading" } : { kind: "fatal", reason: "link_incomplete" });
    };
    window.addEventListener("hashchange", opened);
    return () => window.removeEventListener("hashchange", opened);
  }, [secrets]);

  // The callbacks of the steps answer for the link they were shown for: one
  // that comes back after another link was opened in this tab is dropped.
  const generation = link.generation;
  const stale = useCallback(() => generation !== generationRef.current, [generation]);

  const verified = useCallback(
    (result: PayerVerified) => {
      if (stale()) return;
      secrets.set(SESSION_STORAGE_KEY, result.session);
      if (result.questionnaire.state !== "submitted") clearSubmittedMarker(secrets);
      setView((current) =>
        current.kind === "code" ? { kind: "form", info: current.info, questionnaire: result.questionnaire } : current,
      );
      // Details sent before: where the documents for signing stand is asked for
      // once more, now with the session (the answer before the code may leave it out).
      if (result.questionnaire.state === "submitted" && result.questionnaire.signature_package === undefined) {
        client
          .info(true)
          .then((info) => {
            if (!stale()) setView((current) => (current.kind === "form" ? { ...current, info } : current));
          })
          .catch(() => {
            // The thanks are shown without it; the next visit asks again.
          });
      }
    },
    [client, secrets, stale],
  );

  const codeFatal = useCallback(
    (reason: FatalKind) => {
      if (stale()) return;
      secrets.set(SESSION_STORAGE_KEY, null);
      clearSubmittedMarker(secrets);
      setView({ kind: "fatal", reason });
    },
    [secrets, stale],
  );

  const questionnaireChanged = useCallback(
    (questionnaire: PayerQuestionnaire) => {
      if (stale()) return;
      if (questionnaire.state === "submitted") {
        // Clear the verified bearer session immediately on submission so it
        // does not linger in sessionStorage on shared browsers (CAB-09).
        secrets.set(SESSION_STORAGE_KEY, null);
        const activeLink = secrets.get(LINK_STORAGE_KEY);
        if (activeLink) storeSubmittedMarker(secrets, activeLink, questionnaire.submitted_at);
      }
      setView((current) => (current.kind === "form" ? { ...current, questionnaire } : current));
    },
    [secrets, stale],
  );

  const linkProblem = useCallback(
    (problem: LinkProblem) => {
      if (stale()) return;
      secrets.set(SESSION_STORAGE_KEY, null);
      if (problem === "session") {
        setView((current) =>
          current.kind === "form"
            ? {
                kind: "code",
                // The code of this session was used: a new one is to be sent.
                info: { ...current.info, code_sent_at: null, code_pending: false, session_valid: false, state: current.questionnaire.state === "submitted" ? "submitted" : current.info.state },
                notice: "session_expired",
              }
            : current,
        );
        return;
      }
      clearSubmittedMarker(secrets);
      setView({ kind: "fatal", reason: problem });
    },
    [secrets, stale],
  );

  const fatalMessage = (reason: FatalKind) => payerErrorMessage(reason, text);

  let body: ReactNode;
  switch (view.kind) {
    case "loading":
      body = (
        <div className="flex items-center gap-2 py-10 text-sm text-muted-foreground" role="status">
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
          {text.loading}
        </div>
      );
      break;
    case "fatal":
      body = (
        <div className="space-y-3" data-testid="payer-link-fatal" data-reason={view.reason}>
          <h1 className="text-xl font-semibold leading-tight">{text.pageTitle}</h1>
          <Notice tone="error" role="alert">
            {fatalMessage(view.reason)}
          </Notice>
        </div>
      );
      break;
    case "failed":
      body = (
        <div className="space-y-3" data-testid="payer-link-failed">
          <h1 className="text-xl font-semibold leading-tight">{text.pageTitle}</h1>
          <Notice tone="error" role="alert">
            {text.loadFailed} {payerErrorMessage(view.reason, text)}
          </Notice>
          <Button
            type="button"
            variant="outline"
            className="h-9"
            onClick={() => {
              setView({ kind: "loading" });
              void load();
            }}
          >
            {text.retry}
          </Button>
        </div>
      );
      break;
    case "code":
      body = (
        <PayerCodeStep
          // A new notice (session ended) starts the step afresh.
          key={view.notice ?? "start"}
          info={view.info}
          text={text}
          lang={lang}
          client={client}
          notice={view.notice === "session_expired" ? text.sessionExpired : null}
          onVerified={verified}
          onFatal={codeFatal}
        />
      );
      break;
    case "submitted": {
      const signature = view.info.signature_package ?? null;
      const signed = signature?.status === "signed";
      body = (
        <div className="space-y-5" data-testid="payer-link-thanks">
          <div className="flex flex-col items-center gap-4 py-3 text-center sm:py-5">
            <span className="flex size-14 items-center justify-center rounded-full bg-emerald-50 text-emerald-600 dark:bg-emerald-950/30 dark:text-emerald-400">
              <CheckCircle2 aria-hidden="true" className="size-7" />
            </span>
            <div className="min-w-0 space-y-2">
              <h1 tabIndex={-1} className="text-xl font-semibold leading-snug outline-none sm:text-2xl">
                {text.thanksTitle} <span className="block">{text.thanksBody}</span>
              </h1>
              {view.submittedAt ? (
                <p className="font-mono text-xs text-muted-foreground">{text.submittedAt(formatAppDateTime(view.submittedAt))}</p>
              ) : null}
            </div>
          </div>
          {signature ? (
            <div data-testid="payer-link-signature" data-status={signature.status}>
              <Notice tone={signed ? "success" : "neutral"} role="status">
                <span className={signed ? undefined : "text-foreground"}>
                  {signed ? text.signatureSigned(formatAppDate(signature.signed_at)) : text.signatureSent(formatAppDate(signature.sent_at))}
                </span>
              </Notice>
            </div>
          ) : null}
        </div>
      );
      break;
    }
    case "form":
      body = (
        <div className="space-y-5">
          {!completed ? <div className="space-y-1">
            <h1 className="text-xl font-semibold leading-tight">{text.pageTitle}</h1>
            <p className="text-sm leading-6 text-muted-foreground">{text.namedYou(view.questionnaire.patient_name, view.questionnaire.payer_type !== "person")}</p>
          </div> : null}
          <PayerLinkForm
            questionnaire={view.questionnaire}
            client={client}
            text={text}
            lang={lang}
            signature={payerSignaturePackageOf(view.questionnaire, view.info)}
            onQuestionnaire={questionnaireChanged}
            onLinkProblem={linkProblem}
          />
        </div>
      );
      break;
  }

  return (
    <ComboboxTextContext.Provider value={comboboxTextFor(lang)}>
      {destination && location.pathname !== destination ? <Navigate to={destination} replace /> : null}
      <div lang={lang} className="flex h-dvh min-h-0 flex-col overflow-hidden bg-background text-foreground" data-testid="payer-link-page">
        <header className="shrink-0 border-b border-border bg-card">
          <div className="mx-auto flex w-full max-w-5xl items-center justify-between gap-3 px-4 py-3">
            <span className="inline-flex shrink-0 items-center">
              <GmedWordmark className="h-6 w-auto text-[#04060c] dark:text-foreground" />
              <span className="sr-only">GMED</span>
            </span>
            <LanguageSwitch lang={lang} label={text.language} onChange={chooseLang} />
          </div>
        </header>
        <main ref={mainRef} className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain">
          <div className={cn("mx-auto w-full px-4 py-6 pb-16", completed ? "max-w-2xl sm:pt-12" : "max-w-5xl")}>
            {/* Another link opened in this tab starts every step afresh. */}
            <div key={generation} className="rounded-2xl border border-border bg-card px-4 py-5 shadow-sm sm:px-6 sm:py-6">
              {body}
            </div>
          </div>
        </main>
      </div>
    </ComboboxTextContext.Provider>
  );
}

function LanguageSwitch({ lang, label, onChange }: { lang: LeadCabinetLang; label: string; onChange: (lang: LeadCabinetLang) => void }) {
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex shrink-0 rounded-lg border border-border bg-card p-0.5" data-testid="payer-link-language">
      {LEAD_CABINET_LANGS.map((option) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          aria-checked={lang === option.value}
          title={option.name}
          lang={option.value}
          className={cn(
            "min-w-9 rounded-md px-2 py-1 text-xs font-medium transition-colors",
            lang === option.value ? "bg-[var(--brand)] text-white" : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
          )}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}
