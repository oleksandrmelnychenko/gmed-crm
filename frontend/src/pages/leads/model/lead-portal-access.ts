import type { LeadPortalAccountSummary, LoginEmailDeliveryStatus } from "@/lib/api/types";

import { isMinor } from "./lead-wizard.model";

/**
 * State of the patient login created with a lead (owner decision 2026-10-03):
 * - `none`: the lead has no login (older leads, or created without e-mail)
 * - `disabled`: the lead was deleted, so the login was switched off
 * - `never_logged_in`: the issued password has not been used yet
 * - `password_pending`: an administrator forced a password change that is still open
 * - `active`: signed in
 */
export type LeadPortalStatus =
  | "none"
  | "disabled"
  | "never_logged_in"
  | "password_pending"
  | "active";

export function leadPortalStatus(
  account: LeadPortalAccountSummary | null | undefined,
): LeadPortalStatus {
  if (!account) return "none";
  if (!account.is_active) return "disabled";
  if (!account.last_login_at) return "never_logged_in";
  return account.password_change_pending ? "password_pending" : "active";
}

type Lang = "de" | "ru" | string;

const STATUS_LABELS: Record<LeadPortalStatus, { ru: string; de: string }> = {
  none: { ru: "Нет доступа", de: "Kein Zugang" },
  disabled: { ru: "Отключён", de: "Deaktiviert" },
  never_logged_in: { ru: "Ещё не входил", de: "Noch nicht angemeldet" },
  password_pending: { ru: "Входил, пароль не сменил", de: "Angemeldet, Passwort nicht geändert" },
  active: { ru: "Входил", de: "Angemeldet" },
};

export function leadPortalStatusLabel(status: LeadPortalStatus, lang: Lang): string {
  return lang === "de" ? STATUS_LABELS[status].de : STATUS_LABELS[status].ru;
}

export function leadPortalStatusTone(
  status: LeadPortalStatus,
): "neutral" | "warning" | "success" | "error" {
  switch (status) {
    case "active":
      return "success";
    case "never_logged_in":
    case "password_pending":
      return "warning";
    case "disabled":
      return "error";
    default:
      return "neutral";
  }
}

/** Only the CEO and patient managers see or issue a one-time password. */
export function canIssueLeadPortalPassword(role: string | null | undefined): boolean {
  return role === "ceo" || role === "patient_manager";
}

/** Owner of an address a lead may not take, from a 409 `portal_email_taken`. */
export type PortalEmailOwner = {
  name: string | null;
  role: string | null;
  lead_id: string | null;
  lead_name: string | null;
  patient_id: string | null;
  patient_code: string | null;
  patient_name: string | null;
};

export function portalEmailOwnerFromError(error: unknown): PortalEmailOwner | null {
  if (!error || typeof error !== "object") return null;
  const body = (error as { body?: Record<string, unknown> | null }).body;
  if (!body || body.code !== "portal_email_taken") return null;
  const owner = body.owner;
  return owner && typeof owner === "object" ? (owner as PortalEmailOwner) : null;
}

const ROLE_LABELS: Record<string, { ru: string; de: string }> = {
  ceo: { ru: "CEO", de: "CEO" },
  ceo_assistant: { ru: "ассистент CEO", de: "CEO-Assistenz" },
  patient_manager: { ru: "менеджер пациентов", de: "Patientenmanager" },
  teamlead_interpreter: { ru: "тимлид переводчиков", de: "Teamleitung Dolmetscher" },
  interpreter: { ru: "переводчик", de: "Dolmetscher" },
  concierge: { ru: "консьерж", de: "Concierge" },
  billing: { ru: "бухгалтерия", de: "Buchhaltung" },
  sales: { ru: "продажи", de: "Vertrieb" },
  it_admin: { ru: "IT-администратор", de: "IT-Administration" },
};

/** "Anna Müller · пациент P-00123", "Max Muster · сотрудник (продажи)", … */
export function portalEmailOwnerLabel(owner: PortalEmailOwner, lang: Lang): string {
  const de = lang === "de";
  if (owner.patient_id) {
    const name = owner.patient_name ?? owner.name ?? "";
    const code = owner.patient_code ? ` ${owner.patient_code}` : "";
    return `${name} · ${de ? "Patient" : "пациент"}${code}`;
  }
  if (owner.lead_id) {
    return `${owner.lead_name ?? owner.name ?? ""} · ${de ? "Lead" : "лид"}`;
  }
  if (owner.role && owner.role !== "patient") {
    const role = ROLE_LABELS[owner.role];
    const roleLabel = role ? (de ? role.de : role.ru) : owner.role;
    return `${owner.name ?? ""} · ${de ? "Mitarbeiter" : "сотрудник"} (${roleLabel})`;
  }
  return `${owner.name ?? ""} · ${de ? "Patientenkonto" : "аккаунт пациента"}`;
}

/** Where the owner of a taken address can be opened, if anywhere. */
export function portalEmailOwnerHref(owner: PortalEmailOwner): string | null {
  if (owner.patient_id) return `/patients/${owner.patient_id}`;
  if (owner.lead_id) return `/leads?lead=${owner.lead_id}`;
  return null;
}

const LOGIN_EMAIL_ERRORS: Record<string, { ru: string; de: string }> = {
  mail_recipient_domain_no_mail: {
    ru: "Домен адреса получателя не принимает почту. Проверьте адрес",
    de: "Die Domain der Empfängeradresse empfängt keine E-Mails. Bitte Adresse prüfen",
  },
  mail_recipient_blocked: {
    ru: "eusend блокирует этот адрес после прежнего отказа или жалобы на спам. Передайте доступ сообщением",
    de: "eusend sperrt diese Adresse nach einer früheren Rückweisung oder Spam-Meldung. Zugang bitte per Nachricht weitergeben",
  },
  mail_not_configured: {
    ru: "Отправка e-mail не настроена (eusend). Передайте доступ сообщением",
    de: "Der E-Mail-Versand ist nicht eingerichtet (eusend). Zugang bitte per Nachricht weitergeben",
  },
  mail_quota_reached: {
    ru: "Лимит писем eusend исчерпан. Повторите позже",
    de: "Das E-Mail-Kontingent bei eusend ist ausgeschöpft. Bitte später erneut versuchen",
  },
  mail_rejected: {
    ru: "eusend отклонил ключ или домен отправителя. Сообщите администратору",
    de: "eusend hat den Schlüssel oder die Absenderdomain abgelehnt. Bitte die Administration informieren",
  },
  mail_invalid_message: {
    ru: "eusend не принял письмо. Сообщите администратору",
    de: "eusend hat die E-Mail nicht angenommen. Bitte die Administration informieren",
  },
  mail_unavailable: {
    ru: "Сервис e-mail временно недоступен. Повторите попытку",
    de: "Der E-Mail-Dienst ist vorübergehend nicht erreichbar. Bitte erneut versuchen",
  },
  portal_password_outdated: {
    ru: "Этот пароль уже заменён. Выдайте новый пароль и отправьте его",
    de: "Dieses Passwort wurde bereits ersetzt. Bitte ein neues Passwort ausgeben und senden",
  },
  login_inactive: {
    ru: "Вход отключён",
    de: "Der Zugang ist deaktiviert",
  },
  login_email_invalid: {
    ru: "У входа нет корректного e-mail",
    de: "Der Zugang hat keine gültige E-Mail-Adresse",
  },
  too_many_attempts: {
    ru: "Слишком много попыток отправки. Подождите немного и попробуйте снова",
    de: "Zu viele Sendeversuche. Bitte warten Sie einen Moment und versuchen Sie es erneut",
  },
  rate_limited: {
    ru: "Слишком много попыток отправки. Подождите немного и попробуйте снова",
    de: "Zu viele Sendeversuche. Bitte warten Sie einen Moment und versuchen Sie es erneut",
  },
};

const DELIVERY_LABELS: Record<LoginEmailDeliveryStatus, { ru: string; de: string }> = {
  queued: { ru: "В очереди", de: "In Warteschlange" },
  sending: { ru: "Отправляется", de: "Wird übergeben" },
  sent: { ru: "Принято сервером", de: "Übergeben" },
  delivered: { ru: "Доставлено", de: "Zugestellt" },
  deferred: { ru: "Доставка откладывается", de: "Zurückgestellt" },
  bounced: { ru: "Не доставлено", de: "Unzustellbar" },
  failed: { ru: "Ошибка доставки", de: "Fehlgeschlagen" },
  suppressed: { ru: "Адрес заблокирован", de: "Adresse gesperrt" },
  complained: { ru: "Отмечено как спам", de: "Als Spam gemeldet" },
  unknown: { ru: "Статус неизвестен", de: "Status unbekannt" },
};

/**
 * Delivery state of the last sign-in e-mail (eusend, checked by the server):
 * label, badge tone and, when the person did not get it, what to do.
 */
export function loginEmailDelivery(status: LoginEmailDeliveryStatus, lang: Lang) {
  const de = lang === "de";
  const label = de ? DELIVERY_LABELS[status].de : DELIVERY_LABELS[status].ru;
  switch (status) {
    case "delivered":
    case "sent":
      return { label, tone: "success" as const, hint: null };
    case "deferred":
      return {
        label,
        tone: "warning" as const,
        hint: de
          ? "Der Empfangsserver nimmt die E-Mail noch nicht an; eusend versucht es weiter."
          : "Сервер получателя пока не принимает письмо; eusend пробует ещё.",
      };
    case "bounced":
    case "failed":
      return {
        label,
        tone: "error" as const,
        hint: de
          ? "Die E-Mail ist nicht angekommen: Adresse prüfen oder Zugang per Nachricht weitergeben."
          : "Письмо не дошло: проверьте адрес или передайте доступ сообщением.",
      };
    case "suppressed":
      return {
        label,
        tone: "error" as const,
        hint: de
          ? "eusend sendet nach einer Rückweisung oder Spam-Meldung nicht mehr an diese Adresse: Zugang per Nachricht weitergeben."
          : "eusend больше не отправляет на этот адрес после отказа или жалобы на спам: передайте доступ сообщением.",
      };
    case "complained":
      return {
        label,
        tone: "error" as const,
        hint: de
          ? "Der Empfänger hat die E-Mail als Spam gemeldet; weitere E-Mails an diese Adresse werden gesperrt."
          : "Получатель отметил письмо как спам; дальнейшие письма на этот адрес блокируются.",
      };
    default:
      return { label, tone: "neutral" as const, hint: null };
  }
}

/** Localized reason a sign-in e-mail was not sent, from the server's code. */
export function loginEmailErrorMessage(error: unknown, lang: Lang): string | null {
  if (!error || typeof error !== "object") return null;
  const record = error as { status?: unknown; code?: unknown; body?: Record<string, unknown> | null };
  const body = record.body;
  const code =
    (body && typeof body.code === "string" ? body.code : null) ??
    (body && typeof body.error === "string" ? body.error : null) ??
    (typeof record.code === "string" ? record.code : null);
  const message =
    (code ? LOGIN_EMAIL_ERRORS[code] : undefined) ??
    (record.status === 429 ? LOGIN_EMAIL_ERRORS.too_many_attempts : undefined);
  if (!message) return null;
  return lang === "de" ? message.de : message.ru;
}

export type PatientMessageLanguage = "de" | "en" | "ru" | "uk";

/** Resolves the lead's language to one of the message templates (German fallback). */
export function patientMessageLanguage(language: string | null | undefined): PatientMessageLanguage {
  const code = (language ?? "").trim().toLowerCase().split(/[-_]/)[0];
  if (code === "en" || code === "ru" || code === "uk") return code;
  return "de";
}

/**
 * Whose login a password is for: the patient's own, or a parent's — a legal
 * representative who fills in the request of a minor child.
 */
export type PortalCredentialsAudience = "patient" | "parent";

/**
 * Text the staff member sends to the patient (messenger, SMS) together with
 * the password. The password is never put into a URL. The lead keeps this
 * password: the cabinet neither forces nor offers a change (owner decision
 * 2026-10-05); a lost one is replaced by staff. A parent's login is told
 * about the child's request, like the e-mail of that login.
 */
export function portalCredentialsMessage(input: {
  firstName: string;
  email: string;
  password: string;
  loginUrl: string;
  language: PatientMessageLanguage;
  audience?: PortalCredentialsAudience;
}): string {
  const { firstName, email, password, loginUrl, language } = input;
  const parent = input.audience === "parent";
  const name = firstName.trim();
  switch (language) {
    case "en":
      return [
        `Hello${name ? ` ${name}` : ""},`,
        parent
          ? "your access to the GMED patient portal is ready. Please enter the details for your child's request there and upload the documents."
          : "your access to the GMED patient portal is ready. Please enter your personal details and upload your documents there.",
        `Sign in: ${loginUrl}`,
        `Login: ${email}`,
        `Password: ${password}`,
      ].join("\n");
    case "ru":
      return [
        `Здравствуйте${name ? `, ${name}` : ""}!`,
        parent
          ? "Ваш доступ в портал пациента GMED готов. Пожалуйста, заполните там данные заявки для вашего ребёнка и загрузите документы."
          : "Ваш доступ в портал пациента GMED готов. Пожалуйста, заполните там свои данные и загрузите документы.",
        `Вход: ${loginUrl}`,
        `Логин: ${email}`,
        `Пароль: ${password}`,
      ].join("\n");
    case "uk":
      return [
        `Вітаємо${name ? `, ${name}` : ""}!`,
        parent
          ? "Ваш доступ до порталу пацієнта GMED готовий. Будь ласка, заповніть там дані заявки для вашої дитини та завантажте документи."
          : "Ваш доступ до порталу пацієнта GMED готовий. Будь ласка, заповніть там свої дані та завантажте документи.",
        `Вхід: ${loginUrl}`,
        `Логін: ${email}`,
        `Пароль: ${password}`,
      ].join("\n");
    default:
      return [
        `Guten Tag${name ? ` ${name}` : ""},`,
        parent
          ? "Ihr Zugang zum GMED-Patientenportal ist eingerichtet. Bitte tragen Sie dort die Angaben zur Anfrage für Ihr Kind ein und laden Sie die Unterlagen hoch."
          : "Ihr Zugang zum GMED-Patientenportal ist eingerichtet. Bitte tragen Sie dort Ihre persönlichen Daten ein und laden Sie Ihre Unterlagen hoch.",
        `Anmeldung: ${loginUrl}`,
        `Benutzername: ${email}`,
        `Passwort: ${password}`,
      ].join("\n");
  }
}

/**
 * Whether the lead of the portal row is a minor. The portal intake decides
 * (`undefined` while it loads, `null` when it could not be read); without
 * it a date of birth under 18 on the Berlin date of `today` still makes the
 * row a minor's, so it shows the parents' wording and never the adult
 * "no e-mail, no access" text.
 */
export function leadPortalMinor(
  intakeMinor: boolean | null | undefined,
  dateOfBirth: string | null | undefined,
  today: Date = new Date(),
): boolean | null | undefined {
  if (typeof intakeMinor === "boolean") return intakeMinor;
  return dateOfBirth && isMinor(dateOfBirth, today) ? true : intakeMinor;
}
