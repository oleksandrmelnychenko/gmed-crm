import { memo, startTransition, useEffect, useState, type FormEvent } from "react";
import {
  CheckCircle2,
  Copy,
  KeyRound,
  LockKeyhole,
  MessageSquare,
} from "lucide-react";

import { EmailDomainWarning, knownNoMailEmailError } from "@/components/email-domain-warning";
import { Banner, Field, inputClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { isValidEmailAddress } from "@/lib/contact-validation";
import type { Lang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";

import { runWithFinally } from "../../model/async-task";
import type { PatientServicePackageItem } from "../../model/detail-tab-types";
import type { PatientAssignment } from "../../model/list-model";
import { FormSection } from "../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";
import { PatientPortalClosureControl } from "./patient-portal-closure-control";

const PATIENT_CHAT_STAFF_ROLES = new Set([
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
]);

type PortalAccountActivationForm = {
  email: string;
  password: string;
  passwordConfirm: string;
};

type PortalAccountActivationResponse = {
  user_id: string;
  email: string;
  is_active: boolean;
  created: boolean;
  reused?: boolean;
};

function generateTemporaryPortalPassword() {
  return `Gm!${crypto.randomUUID().replaceAll("-", "").slice(0, 14)}`;
}

function createPortalAccountForm(email = ""): PortalAccountActivationForm {
  const password = generateTemporaryPortalPassword();
  return { email, password, passwordConfirm: password };
}

const ELIGIBLE_PORTAL_PACKAGE_STATUSES = new Set(["draft", "active", "paused"]);
const PORTAL_PACKAGES_CACHE_TTL_MS = 15_000;

export const PatientPortalHeaderActions = memo(function PatientPortalHeaderActions(props: {
  patientId: string;
  patientEmail?: string | null;
  assignments: PatientAssignment[];
  servicePackages: PatientServicePackageItem[];
  lang: Lang;
  reloadKey?: number;
  onActivated: () => void;
}) {
  const {
    patientId,
    patientEmail,
    assignments,
    servicePackages,
    lang,
    onActivated,
  } = props;
  const reloadKey = props.reloadKey ?? 0;
  const { user } = useAuth();
  const { staffGo } = useStaffNavigate();
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);

  const canManagePortalAccount =
    user?.role === "ceo" || user?.role === "patient_manager";
  const currentUserId = user?.id;
  let linkedPortalAssignment: PatientAssignment | undefined;
  let hasActivePatientAssignment = false;
  let hasCurrentStaffAssignment = false;
  for (const item of assignments) {
    if (item.revoked_at) continue;
    if (item.user_role === "patient") {
      hasActivePatientAssignment = true;
      if (!linkedPortalAssignment && item.source !== "lead_guardian") {
        linkedPortalAssignment = item;
      }
    } else if (currentUserId && item.user_id === currentUserId) {
      hasCurrentStaffAssignment = true;
    }
  }

  const [activatedState, setActivatedState] = useState<{
    patientId: string;
    value: PortalAccountActivationResponse | null;
  }>({ patientId, value: null });
  const activatedPortalAccount =
    activatedState.patientId === patientId ? activatedState.value : null;
  const [portalClosed, setPortalClosed] = useState(false);
  const [loadedPackagesState, setLoadedPackagesState] = useState<{
    patientId: string;
    items: PatientServicePackageItem[] | null;
  }>({ patientId, items: null });
  const loadedPackages =
    loadedPackagesState.patientId === patientId ? loadedPackagesState.items : null;
  const [portalAccountOpen, setPortalAccountOpen] = useState(false);
  const [portalAccountBusy, setPortalAccountBusy] = useState(false);
  const [portalAccountError, setPortalAccountError] = useState("");
  const [portalCredentialsCopied, setPortalCredentialsCopied] = useState(false);
  const [portalAccountForm, setPortalAccountForm] =
    useState<PortalAccountActivationForm>(() =>
      createPortalAccountForm(
        linkedPortalAssignment?.user_email ?? patientEmail ?? "",
      ),
    );

  const portalAccountEmail =
    activatedPortalAccount?.email ??
    linkedPortalAssignment?.user_email ??
    patientEmail ??
    "";
  const portalAccountIsActive =
    activatedPortalAccount?.is_active ??
    linkedPortalAssignment?.user_active ??
    false;
  const portalAccountUserId =
    activatedPortalAccount?.user_id ?? linkedPortalAssignment?.user_id ?? "";

  useEffect(() => {
    if (
      !patientId ||
      !canManagePortalAccount ||
      portalAccountIsActive ||
      (servicePackages.length > 0 && reloadKey === 0)
    ) {
      return;
    }
    const controller = new AbortController();
    void apiFetch<PatientServicePackageItem[]>(
      `/patients/${patientId}/service-packages`,
      {
        cacheTtlMs: PORTAL_PACKAGES_CACHE_TTL_MS,
        forceFresh: reloadKey > 0,
        signal: controller.signal,
      },
    )
      .then((rows) => {
        if (!controller.signal.aborted) {
          startTransition(() => {
            setLoadedPackagesState({ patientId, items: Array.isArray(rows) ? rows : [] });
          });
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          startTransition(() => {
            setLoadedPackagesState({ patientId, items: [] });
          });
        }
      });
    return () => {
      controller.abort();
    };
  }, [canManagePortalAccount, patientId, portalAccountIsActive, reloadKey, servicePackages.length]);

  const effectivePackages =
    loadedPackages !== null ? loadedPackages : servicePackages;
  const hasEligiblePortalPackage = effectivePackages.some((item) =>
    ELIGIBLE_PORTAL_PACKAGE_STATUSES.has(item.status),
  );

  const canOpenPatientChat = Boolean(
    portalAccountIsActive &&
      portalAccountUserId &&
      currentUserId &&
      user?.role &&
      PATIENT_CHAT_STAFF_ROLES.has(user.role) &&
      hasCurrentStaffAssignment,
  );

  const showActiveChip = canManagePortalAccount && portalAccountIsActive;
  const showActivateButton =
    canManagePortalAccount && hasEligiblePortalPackage && !portalAccountIsActive;
  const showClosureControl = canManagePortalAccount && hasActivePatientAssignment;

  if (
    !showActiveChip &&
    !showActivateButton &&
    !canOpenPatientChat &&
    !showClosureControl
  ) {
    return null;
  }

  function openPortalAccountActivation() {
    setPortalAccountError("");
    setPortalCredentialsCopied(false);
    setActivatedState({ patientId, value: null });
    setPortalAccountForm(
      createPortalAccountForm(
        linkedPortalAssignment?.user_email ?? patientEmail ?? "",
      ),
    );
    setPortalAccountOpen(true);
  }

  function closePortalAccountActivation() {
    setPortalAccountOpen(false);
    setPortalAccountError("");
    setPortalCredentialsCopied(false);
    setPortalAccountForm((current) => ({
      ...current,
      password: "",
      passwordConfirm: "",
    }));
  }

  async function handleActivatePortalAccount(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!patientId || portalAccountBusy) return;
    if (!isValidEmailAddress(portalAccountForm.email)) {
      setPortalAccountError(
        tx("Укажите корректный email.", "Bitte geben Sie eine gültige E-Mail-Adresse ein."),
      );
      return;
    }
    const portalEmailNoMail = knownNoMailEmailError(portalAccountForm.email, lang);
    if (portalEmailNoMail) {
      setPortalAccountError(portalEmailNoMail);
      return;
    }
    if (portalAccountForm.password !== portalAccountForm.passwordConfirm) {
      setPortalAccountError(
        tx("Пароли не совпадают.", "Die Passwörter stimmen nicht überein."),
      );
      return;
    }

    const activationBody = JSON.stringify({
      email: portalAccountForm.email.trim(),
      password: portalAccountForm.password || undefined,
    });
    setPortalAccountBusy(true);
    setPortalAccountError("");
    await runWithFinally(
      async () => {
        try {
          const response = await apiFetch<PortalAccountActivationResponse>(
            `/patients/${patientId}/portal-account/activate`,
            {
              method: "POST",
              body: activationBody,
            },
          );
          setActivatedState({ patientId, value: response });
          onActivated();
        } catch (error) {
          setPortalAccountError(
            error instanceof Error
              ? error.message
              : tx(
                  "Не удалось активировать аккаунт пациента.",
                  "Das Patientenkonto konnte nicht aktiviert werden.",
                ),
          );
        }
      },
      () => {
        setPortalAccountBusy(false);
      },
    );
  }

  async function copyPortalCredentials() {
    if (activatedPortalAccount?.reused) return;
    const text = `${activatedPortalAccount?.email ?? portalAccountForm.email}\n${portalAccountForm.password}`;
    try {
      await navigator.clipboard.writeText(text);
      setPortalCredentialsCopied(true);
    } catch {
      setPortalCredentialsCopied(false);
    }
  }

  return (
    <>
      {showActiveChip ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          data-testid="patient-header-portal-active"
          data-portal-closed={portalClosed ? "true" : undefined}
          className={
            portalClosed
              ? "h-8 max-w-64 shrink-0 gap-1.5 rounded-lg border-amber-300 bg-amber-50 px-2.5 text-xs text-amber-900 hover:border-amber-400 hover:bg-amber-100 hover:text-amber-950 dark:border-amber-900/60 dark:bg-amber-950/40 dark:text-amber-200"
              : "h-8 max-w-64 shrink-0 gap-1.5 rounded-lg border-emerald-200 bg-emerald-50 px-2.5 text-xs text-emerald-800 hover:border-emerald-300 hover:bg-emerald-100 hover:text-emerald-900 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-300"
          }
          onClick={openPortalAccountActivation}
          title={tx("Редактировать аккаунт портала", "Patientenkonto bearbeiten")}
        >
          {portalClosed ? (
            <LockKeyhole className="size-3.5 shrink-0" />
          ) : (
            <CheckCircle2 className="size-3.5 shrink-0" />
          )}
          <span className="min-w-0 truncate">
            {portalClosed
              ? tx("Портал закрыт", "Portal geschlossen")
              : tx("Портал активен", "Portal aktiv")}
            {portalAccountEmail ? ` · ${portalAccountEmail}` : ""}
          </span>
        </Button>
      ) : null}

      {showClosureControl ? (
        <PatientPortalClosureControl
          patientId={patientId}
          lang={lang}
          onClosedChange={setPortalClosed}
        />
      ) : null}

      {showActivateButton ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          data-testid="patient-header-portal-activate"
          className="h-8 shrink-0 gap-1.5 rounded-lg text-xs"
          onClick={openPortalAccountActivation}
        >
          <KeyRound className="size-3.5" />
          {tx("Активировать портал", "Portal aktivieren")}
        </Button>
      ) : null}

      {canOpenPatientChat ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          data-testid="patient-header-chat"
          className="h-8 shrink-0 gap-1.5 rounded-lg text-xs"
          onClick={() =>
            staffGo(`/chat?peer=${encodeURIComponent(portalAccountUserId)}`)
          }
        >
          <MessageSquare className="size-3.5" />
          {tx("Чат", "Chat")}
        </Button>
      ) : null}

      {portalAccountOpen && canManagePortalAccount ? (
      <PatientSheetScaffold
        icon={KeyRound}
        presentation="dialog"
        open={portalAccountOpen}
        onOpenChange={(open) => {
          if (!open) closePortalAccountActivation();
        }}
        width="form-heavy"
        onSubmit={activatedPortalAccount ? undefined : handleActivatePortalAccount}
        title={
          portalAccountIsActive
            ? tx("Редактировать аккаунт пациента", "Patientenkonto bearbeiten")
            : tx("Активировать аккаунт пациента", "Patientenkonto aktivieren")
        }
        bodyClassName="space-y-4 px-5 py-4"
        footer={
          activatedPortalAccount ? (
            <Button
              type="button"
              size="sm"
              className="h-8 rounded-lg"
              onClick={closePortalAccountActivation}
            >
              {tx("Готово", "Fertig")}
            </Button>
          ) : (
            <>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg"
                onClick={closePortalAccountActivation}
                disabled={portalAccountBusy}
              >
                {tx("Отмена", "Abbrechen")}
              </Button>
              <Button
                type="submit"
                size="sm"
                className="h-8 rounded-lg"
                disabled={portalAccountBusy || !portalAccountForm.email.trim()}
              >
                {portalAccountIsActive
                  ? tx("Сохранить", "Speichern")
                  : tx("Активировать", "Aktivieren")}
              </Button>
            </>
          )
        }
      >
        {portalAccountError ? (
          <Banner tone="error" withIcon>
            {portalAccountError}
          </Banner>
        ) : null}

        {activatedPortalAccount ? (
          <>
            <div className="flex items-start gap-3 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800">
              <CheckCircle2 className="mt-0.5 size-4 shrink-0" />
              <div>
                <p className="font-semibold">
                  {activatedPortalAccount.reused
                    ? tx(
                        "Подключён существующий аккаунт родителя",
                        "Bestehender Elternzugang verknüpft",
                      )
                    : activatedPortalAccount.created
                      ? tx("Аккаунт пациента создан", "Patientenkonto wurde erstellt")
                      : tx("Аккаунт пациента обновлён", "Patientenkonto wurde aktualisiert")}
                </p>
                <p className="mt-1 text-emerald-700">
                  {activatedPortalAccount.reused
                    ? tx(
                        "Прежний пароль и доступ к детям сохранены.",
                        "Das bisherige Passwort und der Zugang zu den Kindern bleiben erhalten.",
                      )
                    : tx(
                        "После закрытия временный пароль больше не будет показан.",
                        "Das temporäre Passwort wird nach dem Schließen nicht mehr angezeigt.",
                      )}
                </p>
              </div>
            </div>

            {!activatedPortalAccount.reused ? (
              <FormSection icon={KeyRound} title={tx("Данные для входа", "Zugangsdaten")}>
                <div className="space-y-3">
                  <Field
                    label={tx("Электронная почта", "E-Mail")}
                    htmlFor="header-portal-account-result-email"
                  >
                    <Input
                      id="header-portal-account-result-email"
                      value={activatedPortalAccount.email}
                      className={inputClass}
                      readOnly
                    />
                  </Field>
                  <Field
                    label={
                      portalAccountIsActive
                        ? tx("Новый пароль", "Neues Passwort")
                        : tx("Временный пароль", "Temporäres Passwort")
                    }
                    htmlFor="header-portal-account-result-password"
                  >
                    <Input
                      id="header-portal-account-result-password"
                      value={portalAccountForm.password}
                      className={inputClass}
                      readOnly
                    />
                  </Field>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-8 gap-1.5 rounded-lg"
                    onClick={() => void copyPortalCredentials()}
                  >
                    {portalCredentialsCopied ? (
                      <CheckCircle2 className="size-3.5" />
                    ) : (
                      <Copy className="size-3.5" />
                    )}
                    {portalCredentialsCopied
                      ? tx("Скопировано", "Kopiert")
                      : tx("Скопировать данные", "Zugangsdaten kopieren")}
                  </Button>
                </div>
              </FormSection>
            ) : null}
          </>
        ) : (
          <>
            <Banner tone="warning" withIcon>
              {portalAccountIsActive
                ? tx(
                    "После сохранения активные сессии будут завершены.",
                    "Aktive Sitzungen werden nach dem Speichern beendet.",
                  )
                : linkedPortalAssignment
                  ? tx(
                      "Существующий аккаунт пациента получит новый пароль.",
                      "Das bestehende Patientenkonto erhält ein neues Passwort.",
                    )
                  : tx(
                      "Существующий аккаунт родителя для этого же человека подключается с прежним паролем.",
                      "Ein bestehender Elternzugang derselben Person wird mit seinem bisherigen Passwort verknüpft.",
                    )}
            </Banner>

            <FormSection icon={LockKeyhole} title={tx("Доступ пациента", "Patientenzugang")}>
              <div className="space-y-3">
                <Field
                  label={tx("Электронная почта", "E-Mail")}
                  htmlFor="header-portal-account-email"
                >
                  <Input
                    id="header-portal-account-email"
                    type="email"
                    autoComplete="off"
                    value={portalAccountForm.email}
                    onChange={(event) =>
                      setPortalAccountForm((current) => ({
                        ...current,
                        email: event.target.value,
                      }))
                    }
                    className={inputClass}
                    disabled={portalAccountBusy}
                    required
                  />
                  <EmailDomainWarning email={portalAccountForm.email} lang={lang} />
                </Field>
                <Field
                  label={
                    portalAccountIsActive
                      ? tx("Новый пароль", "Neues Passwort")
                      : tx("Временный пароль", "Temporäres Passwort")
                  }
                  htmlFor="header-portal-account-password"
                >
                  <Input
                    id="header-portal-account-password"
                    type="text"
                    autoComplete="new-password"
                    value={portalAccountForm.password}
                    onChange={(event) =>
                      setPortalAccountForm((current) => ({
                        ...current,
                        password: event.target.value,
                      }))
                    }
                    className={inputClass}
                    disabled={portalAccountBusy}
                    required={Boolean(linkedPortalAssignment)}
                  />
                </Field>
                <Field
                  label={tx("Повторите пароль", "Passwort bestätigen")}
                  htmlFor="header-portal-account-password-confirm"
                >
                  <Input
                    id="header-portal-account-password-confirm"
                    type="text"
                    autoComplete="new-password"
                    value={portalAccountForm.passwordConfirm}
                    onChange={(event) =>
                      setPortalAccountForm((current) => ({
                        ...current,
                        passwordConfirm: event.target.value,
                      }))
                    }
                    className={inputClass}
                    disabled={portalAccountBusy}
                    required={Boolean(linkedPortalAssignment)}
                  />
                </Field>
                <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
                  <span>
                    {tx(
                      "Минимум 8 символов: большие и маленькие буквы, цифра и специальный символ.",
                      "Mindestens 8 Zeichen mit Groß- und Kleinbuchstaben, Zahl und Sonderzeichen.",
                    )}
                  </span>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 rounded-lg px-2 text-xs"
                    onClick={() =>
                      setPortalAccountForm((current) => {
                        const password = generateTemporaryPortalPassword();
                        return { ...current, password, passwordConfirm: password };
                      })
                    }
                    disabled={portalAccountBusy}
                  >
                    {tx("Сгенерировать новый", "Neu generieren")}
                  </Button>
                </div>
              </div>
            </FormSection>
          </>
        )}
      </PatientSheetScaffold>
      ) : null}
    </>
  );
});
