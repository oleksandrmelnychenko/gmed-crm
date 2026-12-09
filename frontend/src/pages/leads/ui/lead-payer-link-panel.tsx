import { useEffect, useState } from "react";
import { ChevronRight, FileSignature, FileText, History, Info, KeyRound, LoaderCircle, Mail, Undo2, Link2 } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Banner, checkboxClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { cn } from "@/lib/utils";
import { downloadDocumentFile } from "@/pages/documents/data/document-api";

import {
  PAYER_LINK_LANGUAGES,
  issueLeadPayerLinkManualCode,
  prepareLeadPayerLink,
  type PayerLinkIssuedCode,
  type PayerLinkShare,
  type LeadPayerLinkState,
  type PayerLinkLanguage,
} from "../data/lead-payer-link-api";
import type { PayerPackageStatus, PayerPackageSummary } from "../data/lead-payer-package-api";
import { payerPackageSummaryText } from "../model/lead-payer-package";
import {
  payerLinkActions,
  payerLinkCabinetNote,
  payerLinkEmailLines,
  payerLinkErrorText,
  payerLinkManualCodeLine,
  payerLinkStatusLine,
  previousQuestionnaireSummary,
  type Tx,
} from "../model/lead-payer-link";
import type { LeadPayerLinkController } from "../model/use-lead-payer-link";
import { LeadPayerLinkDialog } from "./lead-payer-link-dialog";
import { LeadConfirmDialog } from "./lead-confirm-dialog";
import { LeadPayerManualCodeDialog } from "./lead-payer-manual-code-dialog";
import { LeadPayerQuestionnairePreview } from "./lead-payer-questionnaire-preview";
import { LeadPayerIdentityDocumentData } from "./lead-payer-identity-data";

const PACKAGE_TONES: Record<PayerPackageStatus, StatusChipTone> = {
  prepared: "success", sending: "info", pending: "info", signed: "success",
  needs_review: "warning", declined: "error", withdrawn: "neutral", expired: "warning", error: "error",
};

/** The lead's language as a language of the invitation; German when it is none of the four. */
export function payerLinkLanguageOf(value: string | null | undefined): PayerLinkLanguage {
  const code = (value ?? "").trim().toLowerCase().split(/[-_]/)[0];
  if (code === "ua") return "uk";
  return PAYER_LINK_LANGUAGES.find((language) => language === code) ?? "de";
}

/**
 * "Zahler-Link" in the payer section (contract phase 3a, 6.1): the state of
 * the payer's own link with its times, the language of the invitation, send,
 * send again (with "reopen for correction" once the payer answered) and
 * revoke, each disabled with the reason; a note instead for a paying parent
 * who answers in the cabinet. Amounts belong in the cost estimate. Writes only for
 * `canEdit` (leads.edit); the server checks the same.
 */
export function LeadPayerLinkPanel({
  leadId,
  state,
  controller,
  canEdit,
  disabled = false,
  beforePrepare,
  leadLanguage,
  tx,
  errorText,
  onSent,
  packageSummary,
  packageStepLabel,
  leadSubmitted = true,
  onOpenDocument,
}: {
  leadId: string;
  state: LeadPayerLinkState;
  controller: Pick<LeadPayerLinkController, "send" | "revoke" | "reload">;
  canEdit: boolean;
  disabled?: boolean;
  /** Saves the payer's pending edit; false when it could not (the link would name the old payer). */
  beforePrepare?: () => Promise<boolean>;
  /** The lead's language: the first choice for the invitation. */
  leadLanguage?: string | null;
  tx: Tx;
  errorText: (error: unknown) => string;
  /** After a link went out: the server marked the payer as informed. */
  onSent?: () => void;
  /**
   * The payer's signature package from the declaration's status (phase 3b):
   * named once the payer has answered; null while none is prepared, absent
   * (undefined) on an older server — then nothing is shown.
   */
  packageSummary?: PayerPackageSummary | null;
  /** Label of the step where the payer signature package lives. */
  packageStepLabel?: string;
  /** The lead has sent the request; before that "теперь можно отправить ссылку" is not said (QA 2026-10-25). */
  leadSubmitted?: boolean;
  /** Opens a document of the lead (the wizard's preview): the archived identity document of a previous payer. */
  onOpenDocument?: (documentId: string, title: string) => void;
}) {
  const [language, setLanguage] = useState<PayerLinkLanguage | null>(null);
  const [reopen, setReopen] = useState(false);
  const [busy, setBusy] = useState<"prepare" | "send" | "revoke" | "manual" | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  // The question asked before revoking, before a new link replaces one the payer is filling in,
  // or before the CEO issues a code by hand.
  const [confirm, setConfirm] = useState<"revoke" | "resend" | "manual" | null>(null);
  // The code issued by hand: in memory for this lead only, gone once its dialog closes.
  const [issued, setIssued] = useState<{ leadId: string; data: PayerLinkIssuedCode } | null>(null);

  const [share, setShare] = useState<{ leadId: string; data: PayerLinkShare } | null>(null);
  const [shareDialogOpen, setShareDialogOpen] = useState(false);
  const [nowMs, setNowMs] = useState(0);
  useEffect(() => {
    setNowMs(Date.now());
  }, [share]);
  const link = state.link;
  const currentShare = link && share?.leadId === leadId && share.data.id === link.id
    && !["revoked", "expired", "locked", "submitted"].includes(link.status)
    && Date.parse(share.data.expires_at) > nowMs ? share.data : null;
  const actions = payerLinkActions({ ...state, can_send: state.can_prepare === true, mail_available: true }, reopen, tx, leadSubmitted);
  const chosenLanguage = language ?? link?.language ?? payerLinkLanguageOf(leadLanguage);
  const status = link ? payerLinkStatusLine(link, state.questionnaire?.submitted_at, tx) : null;
  const locked = disabled || busy !== null;
  const message = (cause: unknown) => payerLinkErrorText(cause, tx) ?? errorText(cause);

  async function prepare() {
    setConfirm(null);
    setBusy("prepare");
    setError("");
    setNotice("");
    setShare(null);
    setShareDialogOpen(false);
    try {
      if (beforePrepare && !(await beforePrepare())) {
        throw new Error(tx(
          "Данные плательщика не сохранены: проверьте e-mail и телефон плательщика и повторите.",
          "Die Zahlerangaben sind nicht gespeichert: Prüfen Sie E-Mail und Telefon des Zahlers und versuchen Sie es erneut.",
        ));
      }
      const data = await prepareLeadPayerLink(leadId, { language: chosenLanguage, reopen: actions.reopenOffered && reopen });
      const refreshed = await controller.reload();
      if (refreshed?.link?.id !== data.id) {
        throw new Error(tx("Не удалось обновить статус ссылки. Подготовьте приглашение ещё раз.", "Der Linkstatus konnte nicht aktualisiert werden. Bereiten Sie die Einladung erneut vor."));
      }
      setShare({ leadId, data });
      setShareDialogOpen(true);
      setReopen(false);
    } catch (cause) {
      setError(message(cause));
      void controller.reload();
    } finally {
      setBusy(null);
    }
  }

  async function send() {
    if (!currentShare) return;
    setConfirm(null);
    setBusy("send");
    setError("");
    setNotice("");
    try {
      const next = await controller.send({ language: chosenLanguage, reopen: false, token: currentShare.token });
      setReopen(false);
      // The invitation informed the payer (Art. 14 DSGVO): the declaration says so now.
      onSent?.();
      const email = next?.link?.email ?? link?.email ?? "";
      setNotice(email ? tx(`Ссылка отправлена на ${email}`, `Link gesendet an ${email}`) : tx("Ссылка отправлена", "Link gesendet"));
    } catch (cause) {
      setError(message(cause));
      // Refresh delivery metadata; a prepared link survives mail failures.
      void controller.reload();
    } finally {
      setBusy(null);
    }
  }

  async function revoke() {
    setConfirm(null);
    setBusy("revoke");
    setError("");
    setNotice("");
    try {
      await controller.revoke();
      setShare(null);
      setShareDialogOpen(false);
      setNotice(tx("Ссылка отозвана", "Link widerrufen"));
    } catch (cause) {
      setError(message(cause));
    } finally {
      setBusy(null);
    }
  }

  async function issueManualCode() {
    setConfirm(null);
    setBusy("manual");
    setError("");
    setNotice("");
    try {
      const data = await issueLeadPayerLinkManualCode(leadId);
      setIssued({ leadId, data });
    } catch (cause) {
      setError(message(cause));
    } finally {
      setBusy(null);
      // The history line and the button follow the server.
      void controller.reload();
    }
  }

  const manualCodeLine = link ? payerLinkManualCodeLine(link.manual_codes, tx) : null;
  const currentIssued = issued?.leadId === leadId ? issued.data : null;

  return (
    <div className="space-y-2 bg-card text-[13px] text-foreground" data-testid="lead-payer-link">
      <div className="flex flex-wrap items-center gap-2">
        <AdminSectionTitle icon={Link2} variant="mono">{tx("Ссылка для плательщика", "Zahler-Link")}</AdminSectionTitle>
        {status && !actions.cabinet ? (
          <StatusChip tone={status.tone} data-testid="lead-payer-link-badge" data-status={link?.status}>
            {status.label}
          </StatusChip>
        ) : !actions.cabinet && !status ? (
          <StatusChip tone="warning" data-testid="lead-payer-link-status">{tx("Ссылка ещё не отправлялась", "Noch kein Link gesendet")}</StatusChip>
        ) : null}
      </div>

      <LeadPayerQuestionnairePreview key={leadId} state={state} tx={tx} />
      {/* The payer's link takes the copy only (owner 2026-11-21): staff enter its data here. */}
      {canEdit ? (
        <LeadPayerIdentityDocumentData
          leadId={leadId}
          state={state}
          tx={tx}
          lang={tx("ru", "de")}
          disabled={disabled}
          onSaved={() => void controller.reload()}
        />
      ) : null}

      {actions.cabinet ? (
        <p className="text-xs leading-5 text-muted-foreground" data-testid="lead-payer-link-cabinet">
          {actions.note ?? payerLinkCabinetNote(tx)}
        </p>
      ) : (
        <>
          {state.questionnaire?.submitted_at ? null : status ? (
            <p className="break-words text-xs leading-5 text-muted-foreground" data-testid="lead-payer-link-status">
              {status.text}
            </p>
          ) : null}
          {link && link.emails.length > 0 ? (
            <ul className="flex flex-wrap gap-1.5 text-xs leading-5" data-testid="lead-payer-link-emails">
              {payerLinkEmailLines(link.emails, tx).map((line) => (
                <li
                  key={line.kind}
                  data-testid={`lead-payer-link-email-${line.kind}`}
                  data-problem={line.problem ? "true" : undefined}
                  className={cn("rounded-md border border-border bg-muted/40 px-2 py-1 break-words", line.problem ? "text-destructive" : "text-foreground")}
                >
                  {line.text}
                </li>
              ))}
            </ul>
          ) : null}
          {manualCodeLine || link?.can_issue_manual_code ? (
            <div className="flex flex-wrap items-center gap-2 text-xs leading-5">
              {manualCodeLine ? (
                <span className="rounded-md border border-border bg-muted/40 px-2 py-1 break-words text-foreground" data-testid="lead-payer-link-manual-code-line">
                  {manualCodeLine}
                </span>
              ) : null}
              {link?.can_issue_manual_code ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="h-8 rounded-lg text-xs"
                  disabled={locked}
                  data-testid="lead-payer-link-manual-code"
                  onClick={() => setConfirm("manual")}
                >
                  {busy === "manual" ? <LoaderCircle className="size-3.5 animate-spin" /> : <KeyRound className="size-3.5" />}
                  {tx("Выдать код вручную", "Code manuell ausgeben")}
                </Button>
              ) : null}
            </div>
          ) : null}
          {actions.highlight ? (
            // Its own line, not glued to the "no link yet" chip (QA 2026-10-25).
            <div>
              <StatusChip tone="success" className="rounded-lg" data-testid="lead-payer-link-ready">
                {tx(
                  "Пациент отправил заявку: теперь можно отправить ссылку плательщику",
                  "Die Anfrage ist eingegangen: Der Zahler-Link kann jetzt gesendet werden",
                )}
              </StatusChip>
            </div>
          ) : null}
          {canEdit ? (
            <div className="flex flex-wrap items-center gap-2">
              {actions.reopenOffered ? (
                <label className="inline-flex cursor-pointer items-center gap-2 text-xs text-foreground">
                  <input
                    type="checkbox"
                    className={checkboxClass}
                    checked={reopen}
                    disabled={locked}
                    onChange={(event) => setReopen(event.target.checked)}
                  />
                  {tx("Открыть анкету для исправлений", "Zur Korrektur öffnen")}
                </label>
              ) : null}
              <div className="flex flex-wrap gap-2">
                <Button
                  type="button"
                  size="sm"
                  variant="default"
                  className={cn("h-8 rounded-lg text-xs", actions.highlight && "ring-2 ring-[var(--brand)]/40 ring-offset-1")}
                  disabled={locked || !actions.sendEnabled}
                  data-highlight={actions.highlight ? "true" : undefined}
                  onClick={() => {
                    // Creating another link replaces the current invitation.
                    if (actions.sendKind === "resend") setConfirm("resend");
                    else void prepare();
                  }}
                >
                  {busy === "prepare" ? <LoaderCircle className="size-3.5 animate-spin" /> : <Mail className="size-3.5" />}
                  {tx("Подготовить приглашение", "Einladung vorbereiten")}
                </Button>
                {currentShare && !shareDialogOpen ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-8 rounded-lg text-xs"
                    disabled={locked}
                    data-testid="lead-payer-link-reopen-share"
                    onClick={() => {
                      setError("");
                      setShareDialogOpen(true);
                    }}
                  >
                    <Mail className="size-3.5" />
                    {tx("Открыть ссылку", "Link anzeigen")}
                  </Button>
                ) : null}
                {actions.revokeEnabled ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="destructive"
                    className="rounded-lg text-xs"
                    disabled={locked}
                    onClick={() => setConfirm("revoke")}
                  >
                    {busy === "revoke" ? <LoaderCircle className="size-3.5 animate-spin" /> : <Undo2 className="size-3.5" />}
                    {tx("Отозвать ссылку", "Link widerrufen")}
                  </Button>
                ) : null}
              </div>
            </div>
          ) : null}
          {canEdit && actions.sendBlockedText ? (
            <StatusChip tone="warning" className="w-fit max-w-full items-start rounded-lg px-2.5 py-1.5" data-testid="lead-payer-link-blocked">
              <Info aria-hidden="true" className="mt-0.5" />
              <span>{actions.sendBlockedText}</span>
            </StatusChip>
          ) : null}
        </>
      )}

      {state.previous_questionnaires.length > 0 ? (
        // The sent statements of previous payers (QA 2026-10-25, map item 95): one
        // collapsed line each, newest first; the archived identity document opens
        // through the wizard's document preview.
        <ul className="space-y-1 border-t border-border/50 pt-3" data-testid="lead-payer-link-previous">
          {state.previous_questionnaires.map((entry) => {
            const summary = previousQuestionnaireSummary(entry, tx);
            const documentId = entry.document_id;
            return (
              <li key={entry.statement_id}>
                <details
                  className="group rounded-lg border border-border/50 bg-field/40 text-xs"
                  data-testid="lead-payer-link-previous-entry"
                  data-statement-id={entry.statement_id}
                >
                  <summary className="flex cursor-pointer list-none items-center gap-1.5 px-2.5 py-1.5 leading-5 text-foreground [&::-webkit-details-marker]:hidden">
                    <ChevronRight aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground transition-transform group-open:rotate-90" />
                    <History aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
                    <span className="break-words">{summary.title}</span>
                  </summary>
                  <div className="space-y-1.5 px-2.5 pb-2.5 pl-9 text-muted-foreground">
                    {summary.details.map((line) => (
                      <p key={line} className="break-words leading-5">
                        {line}
                      </p>
                    ))}
                    {summary.documentLabel && documentId ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="default"
                        className="rounded-lg text-xs"
                        disabled={disabled}
                        data-testid="lead-payer-link-previous-document"
                        onClick={() => {
                          // The wizard's preview when it is wired; a download of the archived copy otherwise.
                          if (onOpenDocument) onOpenDocument(documentId, summary.title);
                          else downloadDocumentFile(documentId, `${summary.title}.pdf`).catch((cause) => setError(message(cause)));
                        }}
                      >
                        <FileText className="size-3.5" />
                        {summary.documentLabel}
                      </Button>
                    ) : null}
                  </div>
                </details>
              </li>
            );
          })}
        </ul>
      ) : null}

      {state.questionnaire?.submitted_at && packageSummary !== undefined ? (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5 border-t border-border/50 pt-2" data-testid="lead-payer-link-package" data-status={packageSummary?.status ?? "none"}>
          <span className="inline-flex items-center gap-1.5 font-mono text-xs font-medium text-foreground">
            <FileSignature aria-hidden="true" className="size-3.5" />
            {tx("Пакет на подпись", "Unterschriftenpaket")}
          </span>
          <StatusChip tone={packageSummary?.outdated ? "warning" : packageSummary ? PACKAGE_TONES[packageSummary.status] : "neutral"}>
            {payerPackageSummaryText(packageSummary, tx)}
          </StatusChip>
          <StatusChip>{packageStepLabel ?? tx("Договор и смета", "Vertrag & Angebot")}</StatusChip>
        </div>
      ) : null}

      {error && !(currentShare && shareDialogOpen) ? <Banner tone="error">{error}</Banner> : null}
      {notice && !(currentShare && shareDialogOpen) ? (
        <StatusChip tone="success" role="status" data-testid="lead-payer-link-notice">
          {notice}
        </StatusChip>
      ) : null}

      {currentShare && shareDialogOpen && <LeadPayerLinkDialog
        key={currentShare.id} share={currentShare} language={chosenLanguage} onLanguage={setLanguage}
        busy={busy === "send"} canSend={canEdit && !disabled && state.can_send && !state.risk_hold && !state.blocked_reason}
        error={error} notice={notice} tx={tx} onSend={() => void send()} onClose={() => { setShareDialogOpen(false); setError(""); }}
      />}
      <LeadConfirmDialog
        open={confirm === "revoke"}
        testId="lead-payer-link-revoke-dialog"
        title={tx("Отозвать ссылку плательщика?", "Link des Zahlers widerrufen?")}
        description={tx(
          "Открыть её больше будет нельзя.",
          "Er lässt sich danach nicht mehr öffnen.",
        )}
        confirmLabel={tx("Отозвать ссылку", "Link widerrufen")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        destructive
        onConfirm={() => void revoke()}
        onCancel={() => setConfirm(null)}
      />
      <LeadConfirmDialog
        open={confirm === "resend"}
        testId="lead-payer-link-resend-dialog"
        title={tx("Подготовить новую ссылку?", "Neuen Link vorbereiten?")}
        description={tx("Предыдущая ссылка перестанет работать.", "Der vorherige Link wird ungültig.")}
        confirmLabel={tx("Подготовить", "Vorbereiten")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        onConfirm={() => void prepare()}
        onCancel={() => setConfirm(null)}
      />
      <LeadConfirmDialog
        open={confirm === "manual"}
        testId="lead-payer-link-manual-code-dialog"
        title={tx("Выдать код вручную?", "Code manuell ausgeben?")}
        description={tx(
          "Сообщите код плательщику по телефону после его идентификации.",
          "Geben Sie den Code dem Zahler telefonisch, nachdem Sie ihn identifiziert haben.",
        )}
        confirmLabel={tx("Выдать код", "Code ausgeben")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        onConfirm={() => void issueManualCode()}
        onCancel={() => setConfirm(null)}
      />
      {currentIssued ? <LeadPayerManualCodeDialog issued={currentIssued} tx={tx} onClose={() => setIssued(null)} /> : null}
    </div>
  );
}
