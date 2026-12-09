import { portalTabTone } from "@/components/ui/portal-tab-style";
import { SectionHeading } from "@/components/ui/section-heading";
import { TrustedContactRole } from "./trusted-contact-role";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { CalendarDays, Check, Copy, FileText, KeyRound, LoaderCircle, Mail, ShieldCheck, UserRound, UsersRound, MonitorSmartphone } from "lucide-react";

import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { EmailDomainWarning } from "@/components/email-domain-warning";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { StatusChip } from "@/components/ui/status-chip";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { StatusBadge } from "@/components/record-workspace/recipes/status-badge";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import type { Lead, LoginEmailDeliveryStatus } from "@/lib/api/types";
import { copyText, selectElementText } from "@/lib/copy-text";
import { cn } from "@/lib/utils";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { downloadDocumentFile, fetchDocuments, generateDocument } from "@/pages/documents/data/document-api";

import {
  fetchLeadLoginEmails,
  fetchPortalLoginEmails,
  issueLeadPortalAccess,
  sendLeadLoginEmail,
  sendPortalLoginEmail,
  type LeadLoginEmailInfo,
  type LeadLoginEmailSent,
  type LeadPortalAccountIssued,
} from "../data/leads-api";
import {
  leadPortalMinor,
  leadPortalStatus,
  leadPortalStatusLabel,
  leadPortalStatusTone,
  loginEmailDelivery,
  loginEmailErrorMessage,
  patientMessageLanguage,
  portalCredentialsMessage,
  type PatientMessageLanguage,
  type PortalCredentialsAudience,
} from "../model/lead-portal-access";
import { currentGwgSheet, gwgSheetErrorText, gwgSheetRequest } from "../model/gwg-identification";
import { guardianLinkRelation, medicalDocumentsFactLabel } from "../model/lead-portal-intake";
import { guardianOwnLoginError, leadErrorMessage } from "../model/leads-model";
import { LeadConfirmDialog } from "./lead-confirm-dialog";
import {
  fetchLeadPortalIntake,
  issueLeadGuardianAccess,
  resetLeadGuardianPassword,
  revokeLeadGuardianAccess,
  type LeadGuardianAccessIssued,
  type LeadPortalIntake,
} from "../data/lead-portal-intake-api";

type Lang = string;

/** The languages of the sign-in message; no Ukrainian (owner 2026-12-09, QA T9-15). */
const MESSAGE_LANGUAGES: { value: PatientMessageLanguage; label: string }[] = [
  { value: "de", label: "DE" },
  { value: "en", label: "EN" },
  { value: "ru", label: "RU" },
];

/** One labelled fact of the portal row: small caption above, value below. */
export function PortalFact({
  label,
  className,
  testId,
  children,
}: {
  label: string;
  className?: string;
  testId?: string;
  children: ReactNode;
}) {
  return (
    <div className={cn("min-w-0", className)} data-testid={testId}>
      <dt className="font-mono text-[11px] font-medium text-muted-foreground">{label}</dt>
      <dd className="mt-0.5 text-[13px] font-medium leading-snug text-foreground">{children}</dd>
    </div>
  );
}

/** Date of the last sign-in e-mail and what the mail provider reported for it. */
export function LoginEmailFact({
  emailedAt,
  delivery,
  lang,
}: {
  emailedAt?: string | null;
  delivery?: LoginEmailDeliveryStatus | null;
  lang: Lang;
}) {
  const state = delivery ? loginEmailDelivery(delivery, lang) : null;
  return (
    <PortalFact label={lang === "de" ? "Zugang per E-Mail" : "Доступ по e-mail"} testId="portal-login-email-fact">
      {emailedAt ? formatAppDateTime(emailedAt) : lang === "de" ? "noch nicht gesendet" : "ещё не отправлялся"}
      {state ? (
        <span className="mt-1 flex flex-col items-start gap-1">
          <StatusBadge tone={state.tone}>
            <span data-testid="portal-login-email-delivery" data-status={delivery}>{state.label}</span>
          </StatusBadge>
          {state.hint ? (
            <span className={cn("text-[11px] font-normal", state.tone === "error" ? "text-rose-700" : "text-muted-foreground")}>
              {state.hint}
            </span>
          ) : null}
        </span>
      ) : null}
    </PortalFact>
  );
}

/**
 * The client asked for new access on the sign-in page («Passwort vergessen?»);
 * it stays until the login gets a new password.
 */
export function AccessRequestFact({ requestedAt, lang }: { requestedAt?: string | null; lang: Lang }) {
  if (!requestedAt) return null;
  return (
    <PortalFact label={lang === "de" ? "Passwort vergessen" : "Забыл пароль"} testId="portal-access-request-fact">
      <StatusChip tone="error" className="whitespace-normal">
        <KeyRound aria-hidden="true" />
        {lang === "de" ? "Neuer Zugang angefragt" : "Просит новый доступ"} · {formatAppDateTime(requestedAt)}
      </StatusChip>
    </PortalFact>
  );
}

/** Expanded row of the leads table: the state of the lead's patient login. */
export function LeadPortalAccessDetail({
  lead,
  lang,
  canIssue,
  refreshVersion = 0,
  onChanged,
}: {
  lead: Lead;
  lang: Lang;
  canIssue: boolean;
  refreshVersion?: number;
  onChanged?: () => void;
}) {
  const de = lang === "de";
  const status = leadPortalStatus(lead.portal_account);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [issued, setIssued] = useState<LeadPortalAccountIssued | null>(null);
  // The password answers the client's «Passwort vergessen?»: it goes out by e-mail at once.
  const [issuedOnRequest, setIssuedOnRequest] = useState(false);
  // `busy` reaches the button a render later: a double click issued two passwords,
  // the mail carried the first and the dialog showed the second (QA 2026-10-31).
  const issuingRef = useRef(false);

  async function issue() {
    if (issuingRef.current) return;
    issuingRef.current = true;
    setBusy(true);
    setError("");
    try {
      const requested = Boolean(lead.portal_account?.access_requested_at);
      const result = await issueLeadPortalAccess(lead.id);
      setConfirmOpen(false);
      setIssuedOnRequest(requested);
      setIssued(result);
      if (result.reused) setEmailNotice(de ? "Bestehender Elternzugang verknüpft. Passwort und Zugang zu den Kindern bleiben erhalten." : "Подключён существующий аккаунт родителя. Пароль и доступ к детям сохранены.");
      onChanged?.();
    } catch (nextError) {
      setError(leadErrorMessage(nextError, (ru, de) => (lang === "de" ? de : ru)));
    } finally {
      issuingRef.current = false;
      setBusy(false);
    }
  }

  const lastLogin = lead.portal_account?.last_login_at;
  const intake = lead.portal_intake ?? null;
  // Whether the lead is a minor, from the portal state the parents' block
  // loads: `undefined` while loading, `null` when it is not known.
  const [intakeMinor, setMinor] = useState<boolean | null | undefined>(undefined);
  // A minor by the date of birth when the intake did not load (yet).
  const minor = leadPortalMinor(intakeMinor, lead.date_of_birth);
  // The child's own login while the parents have access (QA 2026-10-12, A3-01).
  const [ownLoginClosed, setOwnLoginClosed] = useState(false);
  const onPortalIntake = useCallback((intake: LeadPortalIntake | null) => {
    setMinor(intake ? intake.minor : null);
    setOwnLoginClosed(intake?.own_login_closed === true);
  }, []);
  // A minor gets no login of his own (the server refuses to create one): the
  // parents get theirs in the block below, so no access is created for the
  // child. A login made before the date of birth was known reaches nothing
  // once it shows a minor, and gets no new password (the server refuses it too).
  const canCreate = minor !== true && status === "none" && Boolean(lead.email);
  const canReset = status !== "none" && status !== "disabled" && !ownLoginClosed;
  const canOffer = canIssue && (canCreate || canReset);

  // Whether the sign-in data can go out by e-mail, and the lead's language.
  // `undefined` while loading; `null` when the answer could not be read.
  const [emailInfo, setEmailInfo] = useState<LeadLoginEmailInfo | null | undefined>(undefined);
  const [emailConfirmOpen, setEmailConfirmOpen] = useState(false);
  const [emailLanguage, setEmailLanguage] = useState<PatientMessageLanguage | null>(null);
  const [emailNotice, setEmailNotice] = useState("");

  useEffect(() => {
    if (!canOffer) return;
    let cancelled = false;
    fetchLeadLoginEmails(lead.id)
      .then((info) => {
        if (!cancelled) setEmailInfo(info);
      })
      .catch(() => {
        if (!cancelled) setEmailInfo(null);
      });
    return () => {
      cancelled = true;
    };
  }, [canOffer, lead.id]);

  const [sheetBusy, setSheetBusy] = useState(false);
  // "Сформирован DD.MM.YYYY HH:mm" after the quick button made the sheet.
  const [sheetNotice, setSheetNotice] = useState("");
  // A minor has no sheet of his own: each legal representative gets one, in
  // the wizard. The quick button is for the patient's own sheet only.
  const canOfferSheet = canIssue && minor !== undefined && minor !== true;

  /**
   * The GwG identification sheet of the patient, filled by the server from
   * what the lead entered, as a file. It replaces the current sheet as its
   * next version, so the lead keeps one.
   */
  async function downloadGwgSheet() {
    setSheetBusy(true);
    setError("");
    setSheetNotice("");
    try {
      const existing = await fetchDocuments(`/documents?lead_id=${encodeURIComponent(lead.id)}`);
      const generated = await generateDocument(
        gwgSheetRequest({
          leadId: lead.id,
          subject: "contract_partner",
          replaceDocument: currentGwgSheet(existing, "contract_partner"),
        }),
      );
      // The sheet is saved with the lead; the row says so even when the download is blocked.
      const at = formatAppDateTime(new Date().toISOString());
      setSheetNotice(de ? `Erstellt am ${at}` : `Сформирован ${at}`);
      await downloadDocumentFile(generated.id, generated.original_filename || generated.auto_name);
    } catch (nextError) {
      const tx = (ru: string, deText: string) => (de ? deText : ru);
      setError(gwgSheetErrorText(nextError, tx) ?? leadErrorMessage(nextError, tx));
    } finally {
      setSheetBusy(false);
    }
  }

  const mailReady = emailInfo?.available === true && emailInfo.can_send === true;
  const language: PatientMessageLanguage = emailLanguage ?? patientMessageLanguage(emailInfo?.lead_language);

  /**
   * One click instead of "new password, then send": the stored hash cannot be
   * e-mailed, so a new password is issued and goes out at once. If the e-mail
   * fails, the password is already the new one — the usual window shows it.
   */
  async function issueAndEmail() {
    if (issuingRef.current) return;
    issuingRef.current = true;
    setBusy(true);
    setError("");
    setEmailNotice("");
    let result: LeadPortalAccountIssued | null = null;
    try {
      result = await issueLeadPortalAccess(lead.id);
      if (result.reused) {
        setEmailConfirmOpen(false);
        setEmailNotice(de ? "Bestehender Elternzugang verknüpft. Das bisherige Passwort gilt weiterhin; es wurde keine E-Mail versendet." : "Подключён существующий аккаунт родителя. Прежний пароль действует; письмо с новым паролем не отправлялось.");
        return;
      }
      if (!result.one_time_password) throw new Error("no password issued");
      const sent = await sendLeadLoginEmail(lead.id, {
        user_id: result.user_id,
        password: result.one_time_password,
        language,
      });
      setEmailConfirmOpen(false);
      const sentNotice = de
        ? `Zugang gesendet an ${sent.sent_to} · ${formatAppDateTime(sent.sent_at)}`
        : `Доступ отправлен на ${sent.sent_to} · ${formatAppDateTime(sent.sent_at)}`;
      setEmailNotice(sentNotice);
      // The dialog just closed; the line in the row is easy to miss (QA 2026-11-10).
      toast.success(sentNotice);
    } catch (nextError) {
      setEmailConfirmOpen(false);
      const reason =
        loginEmailErrorMessage(nextError, lang)
        ?? leadErrorMessage(nextError, (ru, deText) => (de ? deText : ru));
      if (result?.one_time_password) {
        setIssued(result);
        setError(
          de
            ? `E-Mail nicht gesendet: ${reason}. Das neue Passwort gilt bereits – bitte aus dem Fenster weitergeben oder dort erneut senden.`
            : `Письмо не отправлено: ${reason}. Новый пароль уже действует — передайте его из окна или отправьте оттуда ещё раз.`,
        );
      } else {
        setError(reason);
      }
    } finally {
      issuingRef.current = false;
      setBusy(false);
      if (result) onChanged?.();
    }
  }

  return (
    <div className="@container space-y-3 border-y border-border/60 bg-muted/40 px-4 py-3 text-[13px] text-foreground" data-testid="lead-portal-access">
      {/* Portal state and grouped actions stay visually separate. */}
      <div className="grid items-center gap-3 @[64rem]:grid-cols-[minmax(0,1fr)_auto]">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <AdminSectionTitle icon={MonitorSmartphone}>{de ? "Patientenportal" : "Портал пациента"}</AdminSectionTitle>
          <StatusChip tone={minor === true ? "neutral" : leadPortalStatusTone(status)}>
            {minor === true ? <><UsersRound aria-hidden="true" />{de ? "Zugang über gesetzliche Vertreter" : "Вход через законных представителей"}</> : leadPortalStatusLabel(status, lang)}
          </StatusChip>
        </div>
        <div className="flex flex-wrap items-center gap-2 [&>button]:w-auto [&>button]:shadow-none" role="group" aria-label={de ? "Portalaktionen" : "Действия с порталом"}>
          {canOffer ? (
            <Button
              type="button"
              variant="default"
              size="sm"
              className={cn("h-auto min-h-8 w-full gap-1.5 whitespace-normal rounded-lg px-2.5 py-1.5 text-xs shadow-xs")}
              disabled={busy}
              onClick={() => (canReset ? setConfirmOpen(true) : void issue())}
            >
              {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <KeyRound className="size-3.5" />}
              {canReset
                ? de
                  ? "Neues Passwort"
                  : "Новый пароль"
                : de
                  ? "Zugang anlegen"
                  : "Создать доступ"}
            </Button>
          ) : null}
          {canOffer ? (
            <Button
              type="button"
              variant="default"
              size="sm"
              className={cn("h-auto min-h-8 w-full gap-1.5 whitespace-normal rounded-lg px-2.5 py-1.5 text-xs shadow-xs")}
              disabled={busy || emailInfo === undefined}
              onClick={() => {
                setEmailNotice("");
                setEmailConfirmOpen(true);
              }}
              data-testid="lead-portal-send-email"
            >
              <Mail className="size-3.5" />
              {de ? "Zugang per E-Mail senden" : "Отправить доступ на e-mail"}
            </Button>
          ) : null}
          {canIssue && minor !== true ? (
            <Button
              type="button"
              variant="default"
              size="sm"
              className="h-auto min-h-8 w-full gap-1.5 whitespace-normal rounded-lg px-2.5 py-1.5 text-xs shadow-xs @[32rem]:col-start-3"
              disabled={!canOfferSheet || busy || sheetBusy}
              title={de ? "Dokumentationsbogen natürliche Personen (GwG), aus der Anfrage ausgefüllt" : "Лист идентификации по GwG, заполненный из заявки"}
              onClick={() => void downloadGwgSheet()}
              data-testid="lead-gwg-sheet"
            >
              {sheetBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : <FileText className="size-3.5" />}
              Doku-Bogen GwG
            </Button>
          ) : null}
        </div>
      </div>
      {sheetNotice || emailNotice ? <div className="flex flex-wrap gap-2">
          {sheetNotice ? (
            <span className="text-emerald-700" role="status" data-testid="lead-gwg-sheet-notice">
              {sheetNotice}
            </span>
          ) : null}
          {emailNotice ? (
            <span className="text-emerald-700" role="status" data-testid="lead-portal-email-notice">
              {emailNotice}
            </span>
          ) : null}
      </div> : null}
      {status !== "none" ? (
        <dl className="flex flex-wrap items-stretch gap-1.5 [&>div]:flex [&>div]:max-w-full [&>div]:flex-none [&>div]:flex-col [&>div]:gap-1 [&>div]:rounded-lg [&>div]:border [&>div]:border-border/60 [&>div]:bg-card [&>div]:px-3 [&>div]:py-2 [&_dt]:text-[10px] [&_dt]:normal-case [&_dt]:leading-4 [&_dt]:tracking-normal [&_dd]:mt-0 [&_dd]:min-w-0 [&_dd]:text-xs [&_dd>.inline-flex]:gap-1 [&_dd>.inline-flex]:px-1.5 [&_dd>.inline-flex]:py-0 [&_dd>.inline-flex]:text-[11px] [&_dd>.inline-flex]:leading-4 [&_dd>.inline-flex>svg]:size-3">
          <PortalFact label={de ? "Login" : "Логин"}>
            <StatusChip tone="warning" className="max-w-full whitespace-normal [overflow-wrap:anywhere]"><Mail aria-hidden="true" />{lead.email ?? "—"}</StatusChip>
            <EmailDomainWarning email={lead.email} lang={lang} className="mt-1" />
          </PortalFact>
          <PortalFact label={de ? "Letzte Anmeldung" : "Последний вход"}>
            {lastLogin ? <StatusChip tone="info" className="whitespace-normal"><CalendarDays aria-hidden="true" />{formatAppDateTime(lastLogin)}</StatusChip> : de ? "noch nie" : "ещё не было"}
          </PortalFact>
            <AccessRequestFact requestedAt={lead.portal_account?.access_requested_at} lang={lang} />
            <LoginEmailFact
              emailedAt={lead.portal_account?.login_emailed_at}
              delivery={lead.portal_account?.login_email_delivery}
              lang={lang}
            />
          <PortalFact label={de ? "Zugang bis" : "Доступ до"}>{lead.retention_deadline_at && status !== "disabled" ? <StatusChip tone="info"><CalendarDays aria-hidden="true" />{formatAppDate(lead.retention_deadline_at)}</StatusChip> : "—"}</PortalFact>
          {intake ? (
            <>
              <PortalFact label={de ? "Fragebogen" : "Анкета"} testId="lead-portal-progress">
                {intake.submitted_at ? (de ? "gesendet" : "отправлена") : (
                  <>
                    {de ? `${intake.filled} von ${intake.total} Feldern` : `${intake.filled} из ${intake.total} полей`}
                    <span aria-hidden="true" className="mt-1 block h-0.5 w-24 max-w-full overflow-hidden rounded-full bg-muted">
                      <span
                        className="block h-full rounded-full bg-[var(--brand)]"
                        style={{ width: `${intake.total > 0 ? Math.round((intake.filled / intake.total) * 100) : 0}%` }}
                      />
                    </span>
                  </>
                )}
              </PortalFact>
              {/* Medical files only, as the wizard banner counts them (QA 2026-10-11, A-11). */}
              <PortalFact
                label={medicalDocumentsFactLabel((ru, deText) => (de ? deText : ru))}
                testId="lead-portal-medical-documents"
              >
                {intake.documents}
              </PortalFact>
              <PortalFact label={de ? "Gesendet" : "Отправлено"}>
                {intake.submitted_at ? <StatusChip tone="info" className="whitespace-normal"><CalendarDays aria-hidden="true" />{formatAppDateTime(intake.submitted_at)}</StatusChip> : de ? "noch nicht" : "ещё нет"}
              </PortalFact>
            </>
          ) : null}
        </dl>
      ) : minor !== true && !lead.email ? (
        <p className="leading-6 text-foreground">
          {de
              ? "Ohne E-Mail-Adresse kann kein Zugang angelegt werden."
              : "Без электронной почты доступ создать нельзя."}
        </p>
      ) : minor !== true && status === "none" ? (
        <EmailDomainWarning email={lead.email} lang={lang} />
      ) : null}
      {ownLoginClosed && status !== "none" ? (
        <p className="leading-6 text-foreground" data-testid="lead-portal-own-login-closed">
          {de
            ? "Der eigene Zugang des Kindes ist gesperrt: Die Anfrage füllen die Eltern mit ihrem Zugang (unten) aus."
            : "Собственный вход ребёнка закрыт: заявку заполняют родители через свой доступ (ниже)."}
        </p>
      ) : null}
      {error ? <p className="text-rose-700" role="alert">{error}</p> : null}
      <LeadGuardianAccess lead={lead} lang={lang} canIssue={canIssue} refreshVersion={refreshVersion} onChanged={onChanged} onIntake={onPortalIntake} />

      <Dialog open={confirmOpen} onOpenChange={(open) => !busy && setConfirmOpen(open)}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{de ? "Neues Passwort ausgeben?" : "Выдать новый пароль?"}</DialogTitle>
            <DialogDescription>
              {de
                ? "Das bisherige Passwort funktioniert danach nicht mehr, offene Sitzungen des Patienten werden beendet."
                : "Старый пароль перестанет работать, открытые сессии пациента будут завершены."}
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <DialogClose
              render={
                <Button type="button" variant="outline" disabled={busy}>
                  {de ? "Abbrechen" : "Отмена"}
                </Button>
              }
            />
            <Button type="button" disabled={busy} onClick={() => void issue()}>
              {busy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
              {de ? "Passwort ausgeben" : "Выдать пароль"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={emailConfirmOpen} onOpenChange={(open) => !busy && setEmailConfirmOpen(open)}>
        <DialogContent className="sm:max-w-md" data-testid="lead-portal-email-dialog">
          <DialogHeader>
            <DialogTitle>{de ? "Zugang per E-Mail senden?" : "Отправить доступ на e-mail?"}</DialogTitle>
            <DialogDescription>
              {!mailReady
                ? de
                  ? "Der E-Mail-Versand ist nicht eingerichtet: Zugang bitte per Nachricht weitergeben."
                  : "Отправка e-mail не настроена: передайте доступ сообщением."
                : canReset
                  ? de
                    ? `Das bisherige Passwort funktioniert danach nicht mehr. Die E-Mail geht an ${lead.email}.`
                    : `Старый пароль перестанет работать. Письмо уйдёт на ${lead.email}.`
                  : de
                    ? `Die E-Mail mit dem Zugang geht an ${lead.email}.`
                    : `Письмо с доступом уйдёт на ${lead.email}.`}
            </DialogDescription>
          </DialogHeader>
          {mailReady ? (
            <div className="flex items-center justify-between gap-2 text-xs">
              <span className="text-muted-foreground">{de ? "Sprache der E-Mail" : "Язык письма"}</span>
              <div className="flex gap-1" role="group" aria-label={de ? "Sprache der E-Mail" : "Язык письма"}>
                {MESSAGE_LANGUAGES.map((option) => (
                  <button
                    key={option.value}
                    type="button"
                    aria-pressed={language === option.value}
                    className={cn("rounded-md border px-2 py-0.5 text-xs", portalTabTone(language === option.value))}
                    onClick={() => setEmailLanguage(option.value)}
                  >
                    {option.label}
                  </button>
                ))}
              </div>
            </div>
          ) : null}
          <DialogFooter>
            <DialogClose
              render={
                <Button type="button" variant="outline" disabled={busy}>
                  {mailReady ? (de ? "Abbrechen" : "Отмена") : de ? "Schließen" : "Закрыть"}
                </Button>
              }
            />
            {mailReady ? (
              <Button
                type="button"
                disabled={busy}
                onClick={() => void issueAndEmail()}
                data-testid="lead-portal-email-confirm"
              >
                {busy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : <Mail className="mr-2 size-4" />}
                {canReset
                  ? de
                    ? "Passwort ausgeben und senden"
                    : "Выдать пароль и отправить"
                  : de
                    ? "Zugang anlegen und senden"
                    : "Создать доступ и отправить"}
              </Button>
            ) : null}
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <PortalCredentialsDialog
        credentials={
          issued?.one_time_password
            ? {
                email: issued.email,
                password: issued.one_time_password,
                firstName: lead.first_name,
                leadId: lead.id,
                userId: issued.user_id,
                autoSend: issuedOnRequest,
              }
            : null
        }
        created={issued?.created ?? false}
        lang={lang}
        // The dialog may have e-mailed the access: the row reloads to show it (QA T6-22).
        onClose={() => {
          setIssued(null);
          setIssuedOnRequest(false);
          onChanged?.();
        }}
      />
    </div>
  );
}

/**
 * A freshly issued password; `userId` with `leadId` or `patientId` allows
 * sending it by e-mail.
 */
export type PortalCredentials = {
  email: string;
  password: string;
  firstName: string;
  leadId?: string;
  patientId?: string;
  userId?: string;
  /**
   * Whose login it is: the patient's own (the default), or a parent's — a
   * legal representative who fills in the request of a minor child.
   */
  audience?: PortalCredentialsAudience;
  /**
   * The person asked for new access on the sign-in page: the password goes
   * out by e-mail as soon as the dialog knows e-mail is set up.
   */
  autoSend?: boolean;
};

/**
 * Shows a one-time password exactly once, with copy actions, a ready text in
 * the patient's language and, where e-mail is set up, "send by e-mail".
 * Closing it discards the password.
 */
export function PortalCredentialsDialog({
  credentials,
  created,
  lang,
  defaultLanguage,
  onClose,
}: {
  credentials: PortalCredentials | null;
  created: boolean;
  lang: Lang;
  defaultLanguage?: string | null;
  onClose: () => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, deText: string) => (de ? deText : ru);
  // A parent's login fills in the request of the child: the dialog speaks of the parent.
  const parent = credentials?.audience === "parent";
  return (
    <Dialog
      open={credentials !== null}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent className="sm:w-[calc(100vw-3rem)] sm:max-w-2xl" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>
            {created
              ? parent
                ? tx("Доступ для родителя / законного представителя создан", "Zugang für den Elternteil / die gesetzliche Vertretung angelegt")
                : tx("Доступ для пациента создан", "Zugang für den Patienten angelegt")
              : tx("Новый пароль", "Neues Passwort")}
          </DialogTitle>
        </DialogHeader>
        {credentials ? (
          // A new account/target starts with fresh state without placing the password in React keys.
          <PortalCredentialsContent
            key={`${credentials.leadId ?? ""}:${credentials.patientId ?? ""}:${credentials.userId ?? credentials.email}`}
            credentials={credentials}
            lang={lang}
            defaultLanguage={defaultLanguage}
          />
        ) : null}
        <DialogFooter>
          <DialogClose render={<Button type="button">{de ? "Fertig" : "Готово"}</Button>} />
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** Non-secret key scoped to an open credentials dialog (never contains the password). */
export function portalCredentialsAutoSendKey(
  targetKind: "lead" | "patient",
  targetId: string,
  userId: string,
): string {
  return `${targetKind}:${targetId}:${userId}`;
}

/**
 * Runs a portal-credentials e-mail send with dialog-scoped concurrency,
 * failure-reset, and unmount guards so a failed auto-send can be retried
 * cleanly and unmounted dialogs never call state setters.
 */
export async function runPortalCredentialsEmailSend<TResult>(options: {
  inFlightRef: { current: boolean };
  mountedRef: { current: boolean };
  autoSentKeyRef: { current: string | null };
  autoAttemptKey?: string;
  send: () => Promise<TResult>;
  onStart: () => void;
  onSuccess: (result: TResult) => void;
  onError: (error: unknown) => void;
  onFinish: () => void;
}): Promise<boolean> {
  if (options.inFlightRef.current) return false;
  options.inFlightRef.current = true;
  options.onStart();
  try {
    const result = await options.send();
    if (options.mountedRef.current) options.onSuccess(result);
    return true;
  } catch (error) {
    if (options.autoAttemptKey && options.autoSentKeyRef.current === options.autoAttemptKey) {
      options.autoSentKeyRef.current = null;
    }
    if (options.mountedRef.current) options.onError(error);
    return false;
  } finally {
    options.inFlightRef.current = false;
    if (options.mountedRef.current) options.onFinish();
  }
}

function PortalCredentialsContent({
  credentials,
  lang,
  defaultLanguage,
}: {
  credentials: PortalCredentials;
  lang: Lang;
  defaultLanguage?: string | null;
}) {
  const de = lang === "de";
  const [copied, setCopied] = useState<string | null>(null);
  const [copyFailed, setCopyFailed] = useState<string | null>(null);
  const [messageLanguage, setMessageLanguage] = useState<PatientMessageLanguage>(
    patientMessageLanguage(defaultLanguage),
  );
  const [languageChosen, setLanguageChosen] = useState(Boolean(defaultLanguage));
  const [emailInfo, setEmailInfo] = useState<LeadLoginEmailInfo | null>(null);
  const [emailBusy, setEmailBusy] = useState(false);
  const [emailSent, setEmailSent] = useState<LeadLoginEmailSent | null>(null);
  const [emailError, setEmailError] = useState("");
  const mountedRef = useRef(true);
  const sendInFlightRef = useRef(false);
  // Scoped to this open dialog mount (no module-level plaintext password retention).
  const autoSentKeyRef = useRef<string | null>(null);
  const { leadId, patientId, userId } = credentials;
  const targetKind = leadId ? "lead" : patientId ? "patient" : null;
  const targetId = leadId ?? patientId ?? null;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (!targetKind || !targetId || !userId) return;
    let cancelled = false;
    fetchPortalLoginEmails({ kind: targetKind, id: targetId }, userId)
      .then((info) => {
        if (!cancelled) setEmailInfo(info);
      })
      .catch(() => {
        if (!cancelled) setEmailInfo(null);
      });
    return () => {
      cancelled = true;
    };
  }, [targetKind, targetId, userId]);

  // Without a language from the caller, the person's own language applies.
  const personLanguage = emailInfo?.default_language ?? emailInfo?.lead_language ?? null;
  const language: PatientMessageLanguage =
    !languageChosen && personLanguage ? patientMessageLanguage(personLanguage) : messageLanguage;

  // On failure the text is selected so it can be copied with Ctrl+C.
  async function copy(key: string, text: string, event: { currentTarget: Element }) {
    const dialog = event.currentTarget.closest("[role='dialog']");
    if (await copyText(text, dialog)) {
      setCopied(key);
      setCopyFailed(null);
      return;
    }
    setCopied(null);
    setCopyFailed(key);
    const source = dialog?.querySelector(`[data-copy-source='${key}']`);
    const preview = source?.closest("details");
    if (preview) preview.open = true;
    selectElementText(source);
  }

  async function sendByEmail(autoAttemptKey?: string) {
    if (!targetKind || !targetId || !userId) return;
    await runPortalCredentialsEmailSend({
      inFlightRef: sendInFlightRef,
      mountedRef,
      autoSentKeyRef,
      autoAttemptKey,
      send: () =>
        sendPortalLoginEmail(
          { kind: targetKind, id: targetId },
          { user_id: userId, password: credentials.password, language },
        ),
      onStart: () => {
        setEmailBusy(true);
        setEmailError("");
      },
      onSuccess: (sent) => {
        setEmailSent(sent);
      },
      onError: (error) => {
        setEmailSent(null);
        setEmailError(
          loginEmailErrorMessage(error, lang)
            ?? leadErrorMessage(error, (ru, deText) => (de ? deText : ru)),
        );
      },
      onFinish: () => {
        setEmailBusy(false);
      },
    });
  }

  const canAutoSend = Boolean(
    credentials.autoSend && targetId && userId && emailInfo?.can_send && emailInfo.available,
  );
  useEffect(() => {
    if (!canAutoSend || !targetKind || !targetId || !userId) return;
    // Once per open credentials dialog, keyed without the plaintext password.
    const key = portalCredentialsAutoSendKey(targetKind, targetId, userId);
    if (autoSentKeyRef.current === key) return;
    autoSentKeyRef.current = key;
    void sendByEmail(key);
    // sendByEmail reads this render's credentials and language; it runs once per issuance.
  }, [canAutoSend, targetKind, targetId, userId]);

  const loginUrl = typeof window === "undefined" ? "/login" : `${window.location.origin}/login`;
  const parent = credentials.audience === "parent";
  const message = portalCredentialsMessage({ ...credentials, loginUrl, language });
  const canEmail = Boolean(targetId && userId && emailInfo?.can_send);

  return (
    // A long login (plus addressing) wraps instead of pushing the dialog wider (DEV 2026-10-11).
    <div className="min-w-0 space-y-3 text-sm">
      <dl className="grid grid-cols-[4rem_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-3 rounded-xl border border-border/60 bg-card p-3">
        <dt className="font-mono text-xs text-foreground/75">{de ? "Login" : "Логин"}</dt>
        <dd className="min-w-0 select-all [overflow-wrap:anywhere]" data-copy-source="email" data-testid="portal-credentials-email">{credentials.email}</dd>
        <CopyButton copied={copied === "email"} label={de ? "Kopieren" : "Копировать"} onClick={(event) => void copy("email", credentials.email, event)} />
        <dt className="font-mono text-xs text-foreground/75">{de ? "Passwort" : "Пароль"}</dt>
        <dd className="min-w-0 select-all break-all font-mono" data-copy-source="password" data-testid="portal-credentials-password">{credentials.password}</dd>
        <CopyButton copied={copied === "password"} label={de ? "Kopieren" : "Копировать"} onClick={(event) => void copy("password", credentials.password, event)} />
      </dl>
      <div className="min-w-0 space-y-3 rounded-xl border border-border/60 bg-card p-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <SectionHeading icon={Mail}>
            {parent
              ? de
                ? "Nachricht an den Elternteil / die gesetzliche Vertretung"
                : "Сообщение для родителя / законного представителя"
              : de
                ? "Nachricht an den Patienten"
                : "Сообщение для пациента"}
          </SectionHeading>
          <div className="flex shrink-0 gap-0.5 rounded-lg border border-border bg-card p-0.5" role="group" aria-label={de ? "Sprache" : "Язык"}>
            {MESSAGE_LANGUAGES.map((option) => (
              <button
                key={option.value}
                type="button"
                aria-pressed={language === option.value}
                className={cn("rounded-md border px-2 py-1 text-xs", portalTabTone(language === option.value))}
                onClick={() => {
                  setMessageLanguage(option.value);
                  setLanguageChosen(true);
                }}
              >
                {option.label}
              </button>
            ))}
          </div>
        </div>
        <details className="rounded-lg bg-muted/30 px-3 py-2">
          <summary className="cursor-pointer text-xs font-medium">{de ? "Nachricht anzeigen" : "Показать сообщение"}</summary>
          <pre className="mt-2 select-all whitespace-pre-wrap font-sans text-xs leading-5 text-foreground [overflow-wrap:anywhere]" data-copy-source="message">{message}</pre>
        </details>
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            className="h-8 gap-1.5 rounded-lg text-xs"
            onClick={(event) => void copy("message", message, event)}
          >
            {copied === "message" ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
            {de ? "Nachricht kopieren" : "Скопировать сообщение"}
          </Button>
          {canEmail && emailInfo?.available ? (
            <Button
              type="button"
              size="sm"
              className="h-8 gap-1.5 rounded-lg text-xs"
              disabled={emailBusy}
              onClick={() => void sendByEmail()}
              data-testid="portal-credentials-send-email"
              title={credentials.email}
            >
              {emailBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Mail className="size-3.5" />}
              {de ? "Per E-Mail senden" : "Отправить по e-mail"}
            </Button>
          ) : null}
        </div>
        {canEmail && emailInfo && !emailInfo.available ? (
          <p className="text-xs text-muted-foreground">
            {de
              ? "Der E-Mail-Versand (eusend) ist nicht eingerichtet – Zugang bitte per Nachricht weitergeben."
              : "Отправка e-mail (eusend) не настроена — передайте доступ сообщением."}
          </p>
        ) : null}
        <p className="text-xs empty:hidden" role="status" aria-live="polite" data-testid="portal-credentials-email-status">
          {emailSent ? (
            <span className="text-emerald-700">
              {emailSent.replayed
                ? de
                  ? `Diese E-Mail wurde bereits an ${emailSent.sent_to} gesendet – kein zweites Mal.`
                  : `Это письмо уже было отправлено на ${emailSent.sent_to} — повторно не отправляем.`
                : de
                  ? `Gesendet an ${emailSent.sent_to} · ${formatAppDateTime(emailSent.sent_at)}`
                  : `Отправлено на ${emailSent.sent_to} · ${formatAppDateTime(emailSent.sent_at)}`}
            </span>
          ) : emailError ? (
            <span className="text-rose-700">{emailError}</span>
          ) : null}
        </p>
      </div>
      <p className="text-xs empty:hidden" role="status" aria-live="polite">
        {copied ? (
          <span className="text-emerald-700">{de ? "Kopiert" : "Скопировано"}</span>
        ) : copyFailed ? (
          <span className="text-amber-700">
            {de
              ? "Kopieren hat der Browser blockiert – Text ist markiert, mit Strg+C kopieren"
              : "Браузер не дал скопировать — текст выделен, скопируйте его через Ctrl+C"}
          </span>
        ) : null}
      </p>
    </div>
  );
}

function CopyButton({
  copied,
  label,
  onClick,
}: {
  copied: boolean;
  label: string;
  onClick: (event: { currentTarget: Element }) => void;
}) {
  return (
    <Button type="button" variant="ghost" size="sm" className="h-7 w-7 p-0" aria-label={label} onClick={onClick}>
      {copied ? <Check className="size-3.5 text-emerald-600" /> : <Copy className="size-3.5" />}
    </Button>
  );
}

/**
 * Parents' logins for a minor's request (owner decision 2026-10-03: a minor
 * has no own login). CEO and patient managers issue, renew or revoke them
 * for a trusted contact with relation parent / guardian and an e-mail.
 */
export function LeadGuardianAccess({
  lead,
  lang,
  canIssue,
  refreshVersion = 0,
  onChanged,
  onIntake,
}: {
  lead: Lead;
  lang: Lang;
  canIssue: boolean;
  refreshVersion?: number;
  onChanged?: () => void;
  /** Receives the portal state after each load (null when it could not be read). */
  onIntake?: (intake: LeadPortalIntake | null) => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, deText: string) => (de ? deText : ru);
  const [intake, setIntake] = useState<LeadPortalIntake | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");
  // Where the parent's own request or patient record opens (409 `use_patient_access` naming it).
  const [errorLink, setErrorLink] = useState<{ href: string; target: "lead" | "patient" } | null>(null);
  const { staffGo } = useStaffNavigate();
  // `name`: the parent's own, for the greeting of the message (QA 2026-10-10: "Здравствуйте!" without a name).
  const [issued, setIssued] = useState<{ email: string; password: string; created: boolean; userId: string; name: string; autoSend: boolean } | null>(null);
  const [notice, setNotice] = useState("");
  // "Отозвать" asks in the app's own dialog, never the browser's `confirm()`,
  // which an embedded browser dismisses silently (QA 2026-10-12, round 3).
  const [revoking, setRevoking] = useState<{ accessId: string; name: string } | null>(null);
  const onIntakeRef = useRef(onIntake);
  const intakeLoadGeneration = useRef(0);
  useEffect(() => {
    onIntakeRef.current = onIntake;
  }, [onIntake]);

  const load = useCallback(async () => {
    const generation = ++intakeLoadGeneration.current;
    let next: LeadPortalIntake | null;
    try {
      next = await fetchLeadPortalIntake(lead.id);
    } catch {
      next = null;
    }
    if (generation !== intakeLoadGeneration.current) return;
    setIntake(next);
    onIntakeRef.current?.(next);
  }, [lead.id]);

  useEffect(() => {
    void load();
    return () => { intakeLoadGeneration.current += 1; };
  }, [load, refreshVersion]);

  async function run(
    key: string,
    action: () => Promise<LeadGuardianAccessIssued | { login_deactivated: boolean }>,
    name: string | null = null,
    autoSend = false,
  ) {
    setBusy(key);
    setError("");
    setErrorLink(null);
    setNotice("");
    try {
      const result = await action();
      if ("one_time_password" in result) {
        if (result.one_time_password) {
          setIssued({
            email: result.email,
            password: result.one_time_password,
            created: result.created,
            userId: result.user_id,
            name: name?.trim() ?? "",
            autoSend,
          });
        } else if (result.reused) {
          setNotice(tx(
            "У родителя уже есть вход: он войдёт со своим паролем и увидит эту заявку.",
            "Der Elternteil hat bereits einen Zugang: Er meldet sich mit seinem Passwort an und sieht diese Anfrage.",
          ));
        }
      }
      await load();
      onChanged?.();
    } catch (nextError) {
      setError(leadErrorMessage(nextError, tx));
      // The parent's own login: its password is reset in the parent's own request.
      const own = guardianOwnLoginError(nextError);
      setErrorLink(own?.href ? { href: own.href, target: own.target } : null);
    } finally {
      setBusy(null);
    }
  }

  const links = intake?.guardians.links.filter((link) => !link.revoked_at) ?? [];
  const allCandidates = intake?.guardians.candidates ?? [];
  const candidates = allCandidates.filter((candidate) => !candidate.access_id);
  if (!intake || (!intake.minor && links.length === 0)) return null;

  return (
    <div className="w-full space-y-3 border-t border-border pt-4" data-testid="lead-guardian-access">
      <p className="flex items-center gap-2 text-sm font-semibold text-foreground">
        <UsersRound aria-hidden="true" className="size-4 text-muted-foreground" />
        {tx("Доступ родителей (несовершеннолетний)", "Zugang der Eltern (minderjährig)")}
      </p>
      {links.map((link) => {
        // The relation stays beside the name once the login exists (QA 2026-10-11, N-10).
        const relation = guardianLinkRelation(link, allCandidates);
        return (
          <div key={link.access_id} className="grid min-w-0 items-center gap-3 rounded-xl border border-input bg-card p-3.5 shadow-xs @[48rem]:grid-cols-[minmax(0,1fr)_auto]">
            <div className="min-w-0 space-y-2">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
                <span className="flex min-w-0 items-center gap-2 text-sm font-semibold text-foreground"><UserRound aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" /><span className="break-words">{link.name ?? "—"}</span></span>
                <StatusChip tone={link.is_active ? "success" : "warning"}>
                  {link.is_active ? <ShieldCheck aria-hidden="true" /> : null}
                  {link.is_active ? tx("Доступ выдан", "Zugang erteilt") : tx("Аккаунт отключён", "Konto deaktiviert")}
                </StatusChip>
                {link.access_requested_at ? (
                  <StatusChip tone="error" className="whitespace-normal" data-testid="lead-guardian-access-request">
                    <KeyRound aria-hidden="true" />
                    {tx("Просит новый доступ", "Neuer Zugang angefragt")} · {formatAppDateTime(link.access_requested_at)}
                  </StatusChip>
                ) : null}
              </div>
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-foreground">
                {relation ? <TrustedContactRole relation={relation} tx={tx} /> : null}
                <span className="inline-flex min-w-0 items-center gap-1.5"><Mail aria-hidden="true" className="size-3.5 shrink-0" /><span className="break-all">{link.email}</span></span>
                <span>{tx("Последний вход: ", "Letzte Anmeldung: ")}{link.last_login_at ? formatAppDateTime(link.last_login_at) : tx("ещё не входил", "noch nie")}</span>
              </div>
            </div>
            {canIssue ? (
              <span className="flex flex-wrap items-center gap-2">
                <Button
                  type="button"
                  variant="default"
                  size="sm"
                  className="h-7 gap-1.5 rounded-md border-input bg-background px-2.5 text-xs text-foreground hover:bg-muted"
                  disabled={busy !== null}
                  onClick={() => void run(`reset-${link.access_id}`, () => resetLeadGuardianPassword(lead.id, link.access_id), link.name, Boolean(link.access_requested_at))}
                >
                  <KeyRound className="size-3.5" />
                  {tx("Новый пароль", "Neues Passwort")}
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-7 rounded-md border-rose-200 bg-rose-50 px-2.5 text-xs text-rose-800 hover:border-rose-300 hover:bg-rose-100 hover:text-rose-900 dark:border-rose-800 dark:bg-rose-950/40 dark:text-rose-200 dark:hover:bg-rose-950/70 dark:hover:text-rose-100"
                  disabled={busy !== null}
                  data-testid="lead-guardian-revoke"
                  onClick={() => setRevoking({ accessId: link.access_id, name: link.name ?? "" })}
                >
                  {tx("Отозвать", "Widerrufen")}
                </Button>
              </span>
            ) : null}
          </div>
        );
      })}
      {candidates.map((candidate) => {
        const contactId = candidate.trusted_contact_id;
        // A parent who does not represent the child gets no access (QA 2026-11-30, B-1).
        const represents = candidate.represents !== false;
        return (
          <div key={contactId ?? candidate.name ?? ""} className="grid min-w-0 items-center gap-3 rounded-xl border border-input bg-card p-3.5 shadow-xs @[48rem]:grid-cols-[minmax(0,1fr)_auto]" data-testid="lead-guardian-candidate">
            <div className="min-w-0 space-y-2">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
                <span className="flex min-w-0 items-center gap-2 text-sm font-semibold text-foreground"><UserRound aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" /><span className="break-words">{candidate.name ?? "—"}</span></span>
                {represents
                  ? <StatusChip tone="warning">{tx("Доступ не выдан", "Zugang nicht erteilt")}</StatusChip>
                  : <StatusChip tone="neutral">{tx("Не представляет ребёнка", "Vertritt das Kind nicht")}</StatusChip>}
              </div>
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-foreground">
                {candidate.relation ? <TrustedContactRole relation={candidate.relation} tx={tx} /> : null}
                <span className="inline-flex min-w-0 items-center gap-1.5"><Mail aria-hidden="true" className="size-3.5 shrink-0" /><span className="break-all">{candidate.email ?? tx("нет e-mail", "keine E-Mail")}</span></span>
              </div>
            </div>
            {canIssue && represents && contactId && candidate.email ? (
              <Button
                type="button"
                variant="default"
                size="sm"
                className="h-7 w-fit gap-1.5 rounded-md bg-primary px-2.5 text-xs text-primary-foreground shadow-xs hover:bg-primary/90"
                disabled={busy !== null}
                onClick={() => void run(`issue-${contactId}`, () => issueLeadGuardianAccess(lead.id, contactId), candidate.name)}
              >
                {busy === `issue-${contactId}` ? <LoaderCircle className="size-3.5 animate-spin" /> : <KeyRound className="size-3.5" />}
                {tx("Выдать доступ", "Zugang anlegen")}
              </Button>
            ) : null}
          </div>
        );
      })}
      {links.length === 0 && candidates.length === 0 ? (
        <p className="rounded-lg border border-dashed border-input bg-card p-3 leading-6 text-foreground">
          {tx(
            "Добавьте в шаге «Данные клиента» мать, отца или законного представителя с e-mail.",
            "Unter „Personendaten“ Mutter, Vater oder gesetzlichen Vertreter mit E-Mail ergänzen.",
          )}
        </p>
      ) : null}
      {notice ? <p className="rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 leading-5 text-emerald-900 dark:border-emerald-800 dark:bg-emerald-950/40 dark:text-emerald-200" role="status">{notice}</p> : null}
      {error ? (
        <p className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 leading-5 text-rose-900 dark:border-rose-800 dark:bg-rose-950/40 dark:text-rose-200" role="alert">
          {error}
          {errorLink ? (
            <>
              {" "}
              <button
                type="button"
                className="font-semibold underline underline-offset-2"
                data-testid="lead-guardian-own-login-link"
                onClick={() => staffGo(errorLink.href)}
              >
                {errorLink.target === "lead"
                  ? tx("Открыть его заявку", "Eigene Anfrage öffnen")
                  : tx("Открыть пациента", "Patientenakte öffnen")}
              </button>
            </>
          ) : null}
        </p>
      ) : null}
      <LeadConfirmDialog
        open={revoking !== null}
        title={tx("Отозвать доступ родителя к этой заявке?", "Zugang des Elternteils zu dieser Anfrage widerrufen?")}
        description={tx(
          `${revoking?.name || "Родитель"} больше не сможет открыть эту заявку.`,
          `${revoking?.name || "Der Elternteil"} kann diese Anfrage danach nicht mehr öffnen.`,
        )}
        confirmLabel={tx("Отозвать", "Widerrufen")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        destructive
        busy={revoking !== null && busy === `revoke-${revoking.accessId}`}
        testId="lead-guardian-revoke-dialog"
        onCancel={() => setRevoking(null)}
        onConfirm={() => {
          const current = revoking;
          if (!current) return;
          void run(`revoke-${current.accessId}`, () => revokeLeadGuardianAccess(lead.id, current.accessId)).finally(
            () => setRevoking(null),
          );
        }}
      />
      <PortalCredentialsDialog
        credentials={
          issued
            ? {
                email: issued.email,
                password: issued.password,
                firstName: issued.name,
                leadId: lead.id,
                userId: issued.userId,
                audience: "parent",
                autoSend: issued.autoSend,
              }
            : null
        }
        created={issued?.created ?? false}
        lang={lang}
        onClose={() => setIssued(null)}
      />
    </div>
  );
}
