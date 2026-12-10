import { useRef, useState } from "react";
import { CalendarDays, KeyRound, LoaderCircle, Mail } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { EmailDomainWarning } from "@/components/email-domain-warning";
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
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import {
  leadPortalStatus,
  leadPortalStatusLabel,
  leadPortalStatusTone,
  loginEmailErrorMessage,
} from "@/pages/leads/model/lead-portal-access";
import { leadErrorMessage } from "@/pages/leads/model/leads-model";
import { isMinor } from "@/pages/leads/model/lead-wizard.model";
import { AccessRequestFact, LoginEmailFact, PortalCredentialsDialog, PortalFact } from "@/pages/leads/ui/lead-portal-access";

import {
  issuePatientPortalAccess,
  type PatientPortalAccessIssued,
} from "../../data/patient-portal-access-api";
import {
  subscriptionKindLabel,
  type PatientSubscriptionSummary,
  type PatientSummary,
} from "../../model/list-model";

type Lang = string;

function subscriptionPeriod(subscription: PatientSubscriptionSummary, de: boolean): string {
  const status =
    subscription.status === "paused"
      ? de ? "pausiert" : "приостановлен"
      : subscription.status === "draft"
        ? de ? "Entwurf" : "черновик"
        : de ? "aktiv" : "активен";
  if (subscription.ends_on) {
    return `${status} · ${de ? "bis" : "до"} ${formatAppDate(subscription.ends_on)}`;
  }
  if (subscription.starts_on) {
    return `${status} · ${de ? "seit" : "с"} ${formatAppDate(subscription.starts_on)}`;
  }
  return status;
}

/**
 * Expanded row of the patients table: the patient's portal login and account
 * type (owner request 2026-10-05: the login row of the leads table, without
 * the GwG sheet, plus the subscription chosen in an order).
 */
export function PatientPortalAccessDetail({
  patient,
  lang,
  canIssue,
  onChanged,
}: {
  patient: PatientSummary;
  lang: Lang;
  canIssue: boolean;
  onChanged?: () => void;
}) {
  const de = lang === "de";
  const account = patient.portal_account ?? null;
  const status = leadPortalStatus(account);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [issued, setIssued] = useState<PatientPortalAccessIssued | null>(null);
  // The password answers the client's «Passwort vergessen?»: it goes out by e-mail at once.
  const [issuedOnRequest, setIssuedOnRequest] = useState(false);
  const [emailNotice, setEmailNotice] = useState("");
  // `busy` reaches the button a render later: a double click would issue two
  // passwords, invalidating the first one before it is emailed or copied.
  const issuingRef = useRef(false);

  const loginEmail = account?.email ?? patient.email ?? null;
  const minor = isMinor(patient.birth_date ?? "", new Date());
  const canCreate = !minor && status === "none" && Boolean(patient.email);
  const canReset = !minor && status !== "none" && status !== "disabled";
  const canOffer = canIssue && (canCreate || canReset);
  const errorText = (nextError: unknown) =>
    loginEmailErrorMessage(nextError, lang)
    ?? leadErrorMessage(nextError, (ru, deText) => (de ? deText : ru));

  async function issue() {
    if (issuingRef.current) return;
    issuingRef.current = true;
    setBusy(true);
    setError("");
    try {
      const requested = Boolean(account?.access_requested_at);
      const result = await issuePatientPortalAccess(patient.id);
      setConfirmOpen(false);
      setIssuedOnRequest(requested);
      setIssued(result);
      if (result.reused) setEmailNotice(de ? "Bestehender Elternzugang verknüpft. Passwort und Zugang zu den Kindern bleiben erhalten." : "Подключён существующий аккаунт родителя. Пароль и доступ к детям сохранены.");
      onChanged?.();
    } catch (nextError) {
      setError(errorText(nextError));
    } finally {
      issuingRef.current = false;
      setBusy(false);
    }
  }

  const subscription = patient.subscription ?? null;

  return (
    <div className="@container space-y-3 border-y border-border/60 bg-muted/40 px-4 py-3 text-[13px] text-foreground" data-testid="patient-portal-access">
      <div className="grid items-center gap-3 @[52rem]:grid-cols-[minmax(0,1fr)_auto]">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <AdminSectionTitle icon={KeyRound}>{de ? "Patientenportal" : "Портал пациента"}</AdminSectionTitle>
          <StatusChip tone={minor ? "neutral" : leadPortalStatusTone(status)}>{minor
            ? de ? "Über Eltern / gesetzliche Vertretung" : "Через родителя / представителя"
            : leadPortalStatusLabel(status, lang)}</StatusChip>
        </div>
        <div className="flex flex-wrap items-center gap-2 [&>button]:w-auto [&>button]:shadow-none" role="group" aria-label={de ? "Portalaktionen" : "Действия с порталом"}>
        {canOffer ? (
          <Button
            type="button"
            variant="default"
            size="sm"
            className="h-auto min-h-8 max-w-full gap-1.5 whitespace-normal rounded-lg px-2.5 py-1.5 text-xs"
            disabled={busy}
            onClick={() => (canReset ? setConfirmOpen(true) : void issue())}
            data-testid="patient-portal-issue"
          >
            {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <KeyRound className="size-3.5" />}
            {canReset ? (de ? "Neues Passwort" : "Новый пароль") : de ? "Zugang anlegen" : "Создать доступ"}
          </Button>
        ) : null}
        </div>
      </div>
      {emailNotice ? (
          <span className="text-emerald-700" role="status" data-testid="patient-portal-email-notice">
            {emailNotice}
          </span>
        ) : null}
      <dl className="flex flex-wrap items-stretch gap-1.5 [&>div]:flex [&>div]:max-w-full [&>div]:flex-none [&>div]:flex-col [&>div]:gap-1 [&>div]:rounded-lg [&>div]:border [&>div]:border-border/60 [&>div]:bg-card [&>div]:px-3 [&>div]:py-2 [&_dt]:text-[10px] [&_dt]:normal-case [&_dt]:leading-4 [&_dt]:tracking-normal [&_dd]:mt-0 [&_dd]:min-w-0 [&_dd]:text-xs [&_dd>.inline-flex]:gap-1 [&_dd>.inline-flex]:px-1.5 [&_dd>.inline-flex]:py-0 [&_dd>.inline-flex]:text-[11px] [&_dd>.inline-flex]:leading-4 [&_dd>.inline-flex>svg]:size-3">
        <PortalFact label={de ? "Kontotyp" : "Тип аккаунта"} testId="patient-account-type">
          {subscription ? (
            <>
              <StatusChip tone={subscription.status === "active" ? "success" : "warning"}>{subscriptionKindLabel(subscription, lang)}</StatusChip>
              <span className="mt-0.5 block text-[11px] font-normal text-muted-foreground">
                {[subscription.name, subscriptionPeriod(subscription, de)].filter(Boolean).join(" · ")}
              </span>
            </>
          ) : (
            <StatusChip tone="neutral">{de ? "Ohne Abonnement" : "Без подписки"}</StatusChip>
          )}
        </PortalFact>
        {status !== "none" ? (
          <>
            <PortalFact label={de ? "Login" : "Логин"}>
              <StatusChip tone="warning" className="max-w-full whitespace-normal [overflow-wrap:anywhere]"><Mail aria-hidden="true" />{loginEmail ?? "—"}</StatusChip>
              <EmailDomainWarning email={loginEmail} lang={lang} className="mt-1" />
            </PortalFact>
            <PortalFact label={de ? "Letzte Anmeldung" : "Последний вход"}>
              {account?.last_login_at ? <StatusChip tone="info" className="whitespace-normal"><CalendarDays aria-hidden="true" />{formatAppDateTime(account.last_login_at)}</StatusChip> : de ? "noch nie" : "ещё не было"}
            </PortalFact>
            <AccessRequestFact requestedAt={account?.access_requested_at} lang={lang} />
            <LoginEmailFact emailedAt={account?.login_emailed_at} delivery={account?.login_email_delivery} lang={lang} />
          </>
        ) : null}
      </dl>
      {status === "none" ? (
        <p className="text-muted-foreground">
          {patient.email
            ? de
              ? "Für diesen Patienten wurde noch kein Zugang angelegt."
              : "Для этого пациента доступ ещё не создан."
            : de
              ? "Ohne E-Mail-Adresse kann kein Zugang angelegt werden."
              : "Без электронной почты доступ создать нельзя."}
        </p>
      ) : null}
      {status === "none" && !minor ? (
        <EmailDomainWarning email={patient.email} lang={lang} />
      ) : null}
      {error ? <p className="text-rose-700">{error}</p> : null}

      <Dialog open={confirmOpen} onOpenChange={(open) => !busy && setConfirmOpen(open)}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle><SectionHeading icon={KeyRound}>{de ? "Neues Passwort ausgeben?" : "Выдать новый пароль?"}</SectionHeading></DialogTitle>
            <DialogDescription>
              {de
                ? "Das bisherige Passwort funktioniert danach nicht mehr."
                : "Старый пароль перестанет работать."}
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


      <PortalCredentialsDialog
        credentials={
          issued?.one_time_password
            ? {
                email: issued.email ?? loginEmail ?? "",
                password: issued.one_time_password,
                firstName: patient.first_name ?? "",
                patientId: patient.id,
                userId: issued.user_id,
                autoSend: issuedOnRequest,
              }
            : null
        }
        created={issued?.created ?? false}
        lang={lang}
        // The dialog may have e-mailed the access: the row reloads to show it
        // (QA T6-22: «ещё не отправлялся» stayed until the list was reloaded).
        onClose={() => {
          setIssued(null);
          setIssuedOnRequest(false);
          onChanged?.();
        }}
      />
    </div>
  );
}
