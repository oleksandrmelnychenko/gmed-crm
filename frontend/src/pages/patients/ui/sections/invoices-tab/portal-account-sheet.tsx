import type { FormEvent, SetStateAction } from "react";
import { CheckCircle2, Copy, KeyRound, LockKeyhole, UserRoundCog } from "lucide-react";

import { EmailDomainWarning } from "@/components/email-domain-warning";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Banner, Field, inputClass } from "@/components/ui-shell";
import { FormSection } from "../../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../../shared/patient-sheet-scaffold";

import {
  generateTemporaryPortalPassword,
  type PortalAccountActivationForm,
  type PortalAccountActivationResponse,
} from "./helpers";

export function PortalAccountSheet({
  open,
  lang,
  patientName,
  portalAccountIsActive,
  hasLinkedPortalAssignment,
  activatedPortalAccount,
  form,
  busy,
  error,
  credentialsCopied,
  onFormChange,
  onOpenChange,
  onClose,
  onSubmit,
  onCopyCredentials,
}: {
  open: boolean;
  lang: string;
  patientName: string;
  portalAccountIsActive: boolean;
  hasLinkedPortalAssignment: boolean;
  activatedPortalAccount: PortalAccountActivationResponse | null;
  form: PortalAccountActivationForm;
  busy: boolean;
  error: string;
  credentialsCopied: boolean;
  onFormChange: (nextValue: SetStateAction<PortalAccountActivationForm>) => void;
  onOpenChange: (open: boolean) => void;
  onClose: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onCopyCredentials: () => void;
}) {
  return (
    <PatientSheetScaffold
      icon={UserRoundCog}
      open={open}
      onOpenChange={onOpenChange}
      width="default"
      onSubmit={activatedPortalAccount ? undefined : onSubmit}
      title={
        portalAccountIsActive
          ? lang === "de"
            ? "Patientenkonto bearbeiten"
            : "Редактировать аккаунт пациента"
          : lang === "de"
            ? "Patientenkonto aktivieren"
            : "Активировать аккаунт пациента"
      }
      description={
        lang === "de"
          ? `Portalzugang für ${patientName}`
          : `Доступ в портал для ${patientName}`
      }
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        activatedPortalAccount ? (
          <Button
            type="button"
            size="sm"
            className="h-8 rounded-lg"
            onClick={onClose}
          >
            {lang === "de" ? "Fertig" : "Готово"}
          </Button>
        ) : (
          <>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-lg"
              onClick={onClose}
              disabled={busy}
            >
              {lang === "de" ? "Abbrechen" : "Отмена"}
            </Button>
            <Button
              type="submit"
              size="sm"
              className="h-8 rounded-lg"
              disabled={
                busy ||
                !form.email.trim() ||
                !form.password ||
                !form.passwordConfirm
              }
            >
              {busy
                ? portalAccountIsActive
                  ? lang === "de"
                    ? "Wird gespeichert…"
                    : "Сохранение…"
                  : lang === "de"
                    ? "Wird aktiviert…"
                    : "Активация…"
                : portalAccountIsActive
                  ? lang === "de"
                    ? "Änderungen speichern"
                    : "Сохранить изменения"
                  : lang === "de"
                    ? "Konto aktivieren"
                    : "Активировать аккаунт"}
            </Button>
          </>
        )
      }
    >
      {error ? (
        <Banner tone="error" withIcon>
          {error}
        </Banner>
      ) : null}

      {activatedPortalAccount ? (
        <>
          <div className="flex items-start gap-3 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800">
            <CheckCircle2 className="mt-0.5 size-4 shrink-0" />
            <div>
              <p className="font-semibold">
                {activatedPortalAccount.reused
                  ? lang === "de" ? "Bestehender Elternzugang verknüpft" : "Подключён существующий аккаунт родителя"
                  : activatedPortalAccount.created
                  ? lang === "de"
                    ? "Patientenkonto wurde erstellt"
                    : "Аккаунт пациента создан"
                  : lang === "de"
                    ? "Patientenkonto wurde aktualisiert"
                    : "Аккаунт пациента обновлён"}
              </p>
              <p className="mt-1 text-emerald-700">
                {activatedPortalAccount.reused
                  ? lang === "de" ? "Das bisherige Passwort und der Zugang zu den Kindern bleiben erhalten." : "Прежний пароль и доступ к детям сохранены."
                  : lang === "de"
                  ? "Das temporäre Passwort wird nach dem Schließen nicht mehr angezeigt."
                  : "После закрытия временный пароль больше не будет показан."}
              </p>
            </div>
          </div>

          {!activatedPortalAccount.reused ? (
            <FormSection icon={KeyRound} title={lang === "de" ? "Zugangsdaten" : "Данные для входа"}>
              <div className="space-y-3">
                <Field
                  label={lang === "de" ? "E-Mail" : "Электронная почта"}
                  htmlFor="portal-account-result-email"
                >
                  <Input
                    id="portal-account-result-email"
                    value={activatedPortalAccount.email}
                    className={inputClass}
                    readOnly
                  />
                </Field>
                <Field
                  label={
                    portalAccountIsActive
                      ? lang === "de"
                        ? "Neues Passwort"
                        : "Новый пароль"
                      : lang === "de"
                        ? "Temporäres Passwort"
                        : "Временный пароль"
                  }
                  htmlFor="portal-account-result-password"
                >
                  <Input
                    id="portal-account-result-password"
                    value={form.password}
                    className={inputClass}
                    readOnly
                  />
                </Field>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 rounded-lg gap-1.5"
                  onClick={onCopyCredentials}
                >
                  {credentialsCopied ? (
                    <CheckCircle2 className="size-3.5" />
                  ) : (
                    <Copy className="size-3.5" />
                  )}
                  {credentialsCopied
                    ? lang === "de"
                      ? "Kopiert"
                      : "Скопировано"
                    : lang === "de"
                      ? "Zugangsdaten kopieren"
                      : "Скопировать данные"}
                </Button>
              </div>
            </FormSection>
          ) : null}
        </>
      ) : (
        <>
          <Banner tone="warning" withIcon>
            {portalAccountIsActive
              ? lang === "de"
                ? "Aktive Sitzungen werden nach dem Speichern beendet."
                : "После сохранения активные сессии будут завершены."
              : hasLinkedPortalAssignment
                ? lang === "de"
                  ? "Das bestehende Patientenkonto erhält ein neues Passwort."
                  : "Существующий аккаунт пациента получит новый пароль."
              : lang === "de"
                ? "Ein bestehender Elternzugang derselben Person wird mit seinem bisherigen Passwort verknüpft."
                : "Существующий аккаунт родителя для этого же человека подключается с прежним паролем."}
          </Banner>

          <FormSection icon={LockKeyhole} title={lang === "de" ? "Patientenzugang" : "Доступ пациента"}>
            <div className="space-y-3">
              <Field
                label={lang === "de" ? "E-Mail" : "Электронная почта"}
                htmlFor="portal-account-email"
              >
                <Input
                  id="portal-account-email"
                  type="email"
                  autoComplete="off"
                  value={form.email}
                  onChange={(event) =>
                    onFormChange((current) => ({
                      ...current,
                      email: event.target.value,
                    }))
                  }
                  className={inputClass}
                  disabled={busy}
                  required
                />
                <EmailDomainWarning email={form.email} lang={lang} />
              </Field>
              <Field
                label={
                  portalAccountIsActive
                    ? lang === "de"
                      ? "Neues Passwort"
                      : "Новый пароль"
                    : lang === "de"
                      ? "Temporäres Passwort"
                      : "Временный пароль"
                }
                htmlFor="portal-account-password"
              >
                <Input
                  id="portal-account-password"
                  type="text"
                  autoComplete="new-password"
                  value={form.password}
                  onChange={(event) =>
                    onFormChange((current) => ({
                      ...current,
                      password: event.target.value,
                    }))
                  }
                  className={inputClass}
                  disabled={busy}
                  required={hasLinkedPortalAssignment}
                />
              </Field>
              <Field
                label={lang === "de" ? "Passwort bestätigen" : "Повторите пароль"}
                htmlFor="portal-account-password-confirm"
              >
                <Input
                  id="portal-account-password-confirm"
                  type="text"
                  autoComplete="new-password"
                  value={form.passwordConfirm}
                  onChange={(event) =>
                    onFormChange((current) => ({
                      ...current,
                      passwordConfirm: event.target.value,
                    }))
                  }
                  className={inputClass}
                  disabled={busy}
                  required={hasLinkedPortalAssignment}
                />
              </Field>
              <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
                <span>
                  {lang === "de"
                    ? "Mindestens 8 Zeichen mit Groß- und Kleinbuchstaben, Zahl und Sonderzeichen."
                    : "Минимум 8 символов: большие и маленькие буквы, цифра и специальный символ."}
                </span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="h-7 rounded-lg px-2 text-xs"
                  onClick={() =>
                    onFormChange((current) => {
                      const password = generateTemporaryPortalPassword();
                      return { ...current, password, passwordConfirm: password };
                    })
                  }
                  disabled={busy}
                >
                  {lang === "de" ? "Neu generieren" : "Сгенерировать новый"}
                </Button>
              </div>
            </div>
          </FormSection>
        </>
      )}
    </PatientSheetScaffold>
  );
}
