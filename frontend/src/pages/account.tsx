import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from "react";
import { CheckCircle2, Info, KeyRound, Languages, LogOut, Monitor, Save, ShieldCheck, Smartphone, UserRound, type LucideIcon } from "lucide-react";

import { AccountSectionHeading } from "@/components/account-section-heading";
import { AppearanceSettings } from "@/components/appearance-settings";
import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select-field";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { Banner, Field, PageHeader, SuccessBanner } from "@/components/ui-shell";
import {
  describeSessionDevice,
  isConsoleLang,
  mapPasswordChangeError,
  sortSessions,
  validatePasswordForm,
  validateProfileForm,
  type AccountProfile,
  type AccountSession,
  type ProfileFormErrorKey,
  type ProfileLanguage,
} from "@/lib/account";
import { apiFetch, clearApiCache } from "@/lib/api";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang, type Lang } from "@/lib/i18n";
import {
  PORTAL_LANGUAGES,
  PORTAL_LANGUAGE_LABELS,
  normalizePortalLang,
  setPortalLang,
  usePortalLang,
  type PortalLang,
} from "@/lib/portal-i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { formatRoleLabel } from "@/lib/role-labels";
import { isLeadPortalUser } from "@/lib/staff-route-access";
import { publishLeadCabinetLang, storeLeadCabinetLang, useInterfaceLang } from "@/pages/patient-lead/lead-cabinet-language";
import { isRetiredLeadLang } from "@/pages/patient-lead/lead-cabinet-lang-helpers";
import { leadAccountText } from "@/pages/patient-lead/lead-shell-text";
import { TwoFactorSection } from "@/pages/two-factor";

type AccountLanguageValue = ProfileLanguage | PortalLang;

const PATIENT_ACCOUNT_TRANSLATIONS: Record<"en" | "es", Record<string, string>> = {
  en: {
    account_title: "My account",
    account_subtitle: "Profile, password, security, and active sessions",
    account_profile_title: "Profile",
    account_profile_email: "Email",
    account_profile_role: "Role",
    account_profile_name: "Name",
    account_profile_phone: "Phone",
    account_profile_language: "Preferred language",
    account_profile_save: "Save",
    account_profile_saved: "Profile saved.",
    account_password_title: "Change password",
    account_password_current: "Current password",
    account_password_new: "New password",
    account_password_confirm: "Confirm new password",
    account_password_policy_hint: "Use at least 8 characters with uppercase, lowercase, a digit, and a symbol.",
    account_password_submit: "Update password",
    account_password_changed: "Password updated.",
    account_password_error_current_required: "Please enter your current password.",
    account_password_error_too_short: "Password must be at least 8 characters.",
    account_password_error_too_long: "Password is too long.",
    account_password_error_policy: "Password must include uppercase, lowercase, a digit, and a symbol.",
    account_password_error_mismatch: "New passwords do not match.",
    account_password_error_same_as_current: "New password must differ from the current password.",
    account_password_error_invalid_current: "Current password is incorrect.",
    account_password_error_reused: "This password was used recently. Please choose another.",
    twofactor_title: "Two-factor authentication",
    account_sessions_title: "Active sessions",
    account_sessions_logout_all: "Sign out everywhere",
    account_sessions_empty: "No active sessions.",
    account_sessions_unknown_device: "Unknown device",
    account_sessions_current: "Current session",
    account_sessions_last_seen: "Last activity",
    nav_my_privacy: "Privacy",
    nav_legal_notice: "Legal notice",
  },
  es: {
    account_title: "Mi cuenta",
    account_subtitle: "Perfil, contraseña, seguridad y sesiones activas",
    account_profile_title: "Perfil",
    account_profile_email: "Correo electrónico",
    account_profile_role: "Rol",
    account_profile_name: "Nombre",
    account_profile_phone: "Teléfono",
    account_profile_language: "Idioma preferido",
    account_profile_save: "Guardar",
    account_profile_saved: "Perfil guardado.",
    account_password_title: "Cambiar contraseña",
    account_password_current: "Contraseña actual",
    account_password_new: "Nueva contraseña",
    account_password_confirm: "Confirmar nueva contraseña",
    account_password_policy_hint: "Use al menos 8 caracteres con mayúsculas, minúsculas, un número y un símbolo.",
    account_password_submit: "Actualizar contraseña",
    account_password_changed: "Contraseña actualizada.",
    account_password_error_current_required: "Introduzca su contraseña actual.",
    account_password_error_too_short: "La contraseña debe tener al menos 8 caracteres.",
    account_password_error_too_long: "La contraseña es demasiado larga.",
    account_password_error_policy: "La contraseña debe incluir mayúsculas, minúsculas, un número y un símbolo.",
    account_password_error_mismatch: "Las nuevas contraseñas no coinciden.",
    account_password_error_same_as_current: "La nueva contraseña debe ser diferente de la actual.",
    account_password_error_invalid_current: "La contraseña actual es incorrecta.",
    account_password_error_reused: "Esta contraseña se utilizó recientemente. Elija otra.",
    twofactor_title: "Autenticación en dos pasos",
    account_sessions_title: "Sesiones activas",
    account_sessions_logout_all: "Cerrar sesión en todos los dispositivos",
    account_sessions_empty: "No hay sesiones activas.",
    account_sessions_unknown_device: "Dispositivo desconocido",
    account_sessions_current: "Sesión actual",
    account_sessions_last_seen: "Última actividad",
    nav_my_privacy: "Privacidad",
    nav_legal_notice: "Aviso legal",
  },
};

function useUiText() {
  const { t, lang } = useLang();
  const { portalLang } = usePortalLang();
  // The lead cabinet's account page speaks the cabinet language, EN
  // included (QA 2026-11-12, B S3-1: it was German there).
  const { user } = useAuth();
  const cabinetLang = useInterfaceLang();
  const leadCabinet = isLeadPortalUser(user);
  const patientPortal = user?.role === "patient";
  const l = useCallback(
    (key: string) => {
      if (leadCabinet) {
        const leadCopy = leadAccountText(cabinetLang, key);
        if (leadCopy) return leadCopy;
      }
      if (patientPortal && (portalLang === "en" || portalLang === "es")) {
        const portalCopy = PATIENT_ACCOUNT_TRANSLATIONS[portalLang][key];
        if (portalCopy) return portalCopy;
      }
      return t.uiText[key] ?? key;
    },
    [cabinetLang, leadCabinet, patientPortal, portalLang, t],
  );
  return { l, lang, portalLang, t };
}

function AccountSection({ title, icon: Icon, accessory, children }: { title: string; icon: LucideIcon; accessory?: ReactNode; children: ReactNode }) {
  return (
    <section className="min-w-0 overflow-hidden rounded-xl border border-border bg-card">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 px-3 py-2.5">
        <AccountSectionHeading icon={Icon} title={title} />
        {accessory}
      </div>
      <div className="space-y-3 p-3">{children}</div>
    </section>
  );
}

/**
 * Own account: profile, password, second factor, sessions. Available to every
 * staff role and to patients; the backend endpoints are role-agnostic.
 */
export function AccountPage() {
  const { l } = useUiText();
  const { t } = useLang();
  const { user } = useAuth();
  // The lead cabinet keeps the account to profile and language. A lead signs
  // in with the password the manager issued and does not change it here
  // (owner decision 2026-10-05); a lost one is replaced by staff.
  const leadCabinet = isLeadPortalUser(user);
  // A password change ends the other sessions: the list reloads (QA 2026-11-12, B S3-8).
  const [sessionsVersion, setSessionsVersion] = useState(0);
  return (
    <div className={user?.role === "patient" ? "w-full min-w-0 space-y-3 [&_label]:font-mono [&_label]:text-xs" : "space-y-3"} data-testid="account-page">
      <PageHeader title={l("account_title")} description={l("account_subtitle")} />
      <div className="space-y-3">
        <div className={leadCabinet ? "min-w-0" : "grid items-start gap-3 xl:grid-cols-2"}>
          <ProfileSection />
          {leadCabinet ? null : (
            <AccountSection title={l("account_password_title")} icon={KeyRound}>
              <ChangePasswordForm compact onChanged={() => setSessionsVersion((current) => current + 1)} />
            </AccountSection>
          )}
        </div>
        {/* Leads pick their theme and colours too (owner 2026-11-03). */}
        {user?.role === "interpreter" || user?.role === "teamlead_interpreter" ? (
          <InterpreterSelfProfileSection userId={user.id} />
        ) : null}
        <AppearanceSettings />
        {leadCabinet ? null : (
          <>
            <AccountSection title={l("twofactor_title")} icon={ShieldCheck}>
              <TwoFactorSection embedded />
            </AccountSection>
            <SessionsSection version={sessionsVersion} />
          </>
        )}
        {/* Staff reach the legal notice from their account (owner 2026-11-12); the portal and
            the lead cabinet keep their own sidebar link. */}
        {leadCabinet ? null : (
          <div className="flex flex-wrap gap-2 px-1 text-sm text-muted-foreground lg:gap-x-4 lg:gap-y-1 lg:text-xs">
            {/* The patient portal has no menu entries for these two (owner 2026-11-28). */}
            {user?.role === "patient" ? (
              <StaffLink to="/privacy" data-testid="account-privacy-link" className="inline-flex min-h-11 items-center rounded-lg px-2 underline underline-offset-2 hover:bg-muted/50 hover:text-foreground lg:min-h-0 lg:px-0 pointer-coarse:min-h-11 pointer-coarse:px-2">{l("nav_my_privacy") || t.nav_my_privacy}</StaffLink>
            ) : null}
            <StaffLink to="/legal" className="inline-flex min-h-11 items-center rounded-lg px-2 underline underline-offset-2 hover:bg-muted/50 hover:text-foreground lg:min-h-0 lg:px-0 pointer-coarse:min-h-11 pointer-coarse:px-2">{l("nav_legal_notice") || t.nav_legal_notice}</StaffLink>
          </div>
        )}
      </div>
    </div>
  );
}

/** The three languages of the lead cabinet, each named in itself (no Ukrainian: owner 2026-12-09, QA T9-15). */
const LEAD_CABINET_LANGUAGE_OPTIONS: readonly { value: ProfileLanguage; label: string }[] = [
  { value: "de", label: "Deutsch" },
  { value: "en", label: "English" },
  { value: "ru", label: "Русский" },
];

/**
 * The saved language the select keeps until it is used: an EN/ES one, not the console's own two,
 * and not a Ukrainian saved before (owner 2026-12-09, QA T9-15): the select then shows and saves
 * the interface language instead.
 */
function keptLanguageOf(value: AccountLanguageValue | null | undefined): AccountLanguageValue | null {
  return isConsoleLang(value) || isRetiredLeadLang(value) ? null : value ?? null;
}

/** The four languages of the patient portal, each named in itself. */
const PATIENT_PORTAL_LANGUAGE_OPTIONS: readonly { value: PortalLang; label: string }[] =
  PORTAL_LANGUAGES.map((code) => ({
    value: code,
    label: PORTAL_LANGUAGE_LABELS[code].native,
  }));

export type InterpreterSelfProfile = {
  status?: string | null;
  contractType?: string | null;
  employmentKind?: string | null;
  workCountries?: string[] | null;
  workLocations?: string[] | null;
  workPermitValidUntil?: string | null;
  weeklyCapacityHours?: number | string | null;
  gdprTrainingAt?: string | null;
  confidentialityStatus?: string | null;
  availability?: {
    weeklyHours?: number | string | null;
  } | null;
  compliance?: {
    confidentialityStatus?: string | null;
    gdprTrainingAt?: string | null;
    workPermitValidUntil?: string | null;
  } | null;
};

type InterpreterSelfProfilePayload = {
  profile?: InterpreterSelfProfile | null;
};

export type InterpreterSelfLanguage = {
  id: string;
  language_code: string;
  language_label?: string | null;
  proficiency?: string | null;
  cefr_level?: string | null;
  specialization?: string | null;
  is_active?: boolean | null;
};

const INTERPRETER_PROFICIENCY_LABELS: Record<string, { ru: string; de: string }> = {
  native: { ru: "Родной", de: "Muttersprache" },
  fluent: { ru: "Свободно", de: "Fließend" },
  working: { ru: "Рабочий", de: "Arbeitssicher" },
  basic: { ru: "Базовый", de: "Basis" },
  unknown: { ru: "Неизвестно", de: "Unbekannt" },
};

const INTERPRETER_STATUS_LABELS: Record<string, { ru: string; de: string }> = {
  active: { ru: "Активен", de: "Aktiv" },
  vacation: { ru: "В отпуске", de: "Im Urlaub" },
  sick: { ru: "На больничном", de: "Krankgemeldet" },
  inactive: { ru: "Неактивен", de: "Inaktiv" },
  training: { ru: "Обучение", de: "Training" },
  blocked: { ru: "Заблокирован", de: "Gesperrt" },
  terminated: { ru: "Уволен", de: "Beendet" },
};

const INTERPRETER_CONFIDENTIALITY_LABELS: Record<string, { ru: string; de: string }> = {
  signed: { ru: "Подписано", de: "Unterzeichnet" },
  missing: { ru: "Отсутствует", de: "Fehlt" },
  pending: { ru: "Ожидает", de: "Ausstehend" },
};

export function filterActiveInterpreterLanguages(
  languages: readonly InterpreterSelfLanguage[],
): InterpreterSelfLanguage[] {
  return languages.filter(
    (item) =>
      item.is_active !== false &&
      Boolean((item.language_code ?? "").trim() || item.language_label?.trim()),
  );
}

export function interpreterLanguageProficiencyLabel(
  proficiency: string | null | undefined,
  lang: Lang,
): string | null {
  const key = proficiency?.trim().toLowerCase() ?? "";
  const entry = INTERPRETER_PROFICIENCY_LABELS[key];
  if (!entry) return null;
  return lang === "de" ? entry.de : entry.ru;
}

export function formatInterpreterSelfLanguage(
  item: InterpreterSelfLanguage,
  lang: Lang,
): string {
  const code = (item.language_code ?? "").trim().toUpperCase();
  const label = item.language_label?.trim() ?? "";
  const name = code && label && label.toUpperCase() !== code ? `${code} (${label})` : code || label;
  const proficiencyKey = item.proficiency?.trim().toLowerCase() ?? "";
  const cefr = item.cefr_level?.trim().toUpperCase() ?? "";
  const proficiencyLabel =
    proficiencyKey === "unknown" && cefr
      ? null
      : interpreterLanguageProficiencyLabel(proficiencyKey, lang);
  return [name, proficiencyLabel, cefr].filter(Boolean).join(" · ");
}

export function interpreterSelfStatusLabel(
  status: string | null | undefined,
  lang: Lang,
): string {
  const trimmed = status?.trim() ?? "";
  if (!trimmed) return "—";
  const entry = INTERPRETER_STATUS_LABELS[trimmed.toLowerCase()];
  if (!entry) return trimmed;
  return lang === "de" ? entry.de : entry.ru;
}

export function interpreterSelfStatusTone(
  status: string | null | undefined,
): StatusChipTone {
  switch (status?.trim().toLowerCase()) {
    case "active":
      return "success";
    case "blocked":
    case "terminated":
      return "error";
    case "vacation":
    case "sick":
    case "training":
      return "warning";
    default:
      return "neutral";
  }
}

export function interpreterConfidentialityLabel(
  status: string | null | undefined,
  lang: Lang,
): string | null {
  const trimmed = status?.trim() ?? "";
  if (!trimmed) return null;
  const entry = INTERPRETER_CONFIDENTIALITY_LABELS[trimmed.toLowerCase()];
  if (!entry) return trimmed;
  return lang === "de" ? entry.de : entry.ru;
}

function normalizeWeeklyHoursValue(value: number | string | null | undefined): string | null {
  if (typeof value === "number") {
    return Number.isFinite(value) ? String(value) : null;
  }
  if (typeof value === "string") {
    const trimmed = value.trim();
    return trimmed ? trimmed : null;
  }
  return null;
}

export function formatInterpreterWeeklyHours(
  profile: InterpreterSelfProfile | null | undefined,
  lang: Lang,
): string | null {
  const raw =
    normalizeWeeklyHoursValue(profile?.weeklyCapacityHours) ??
    normalizeWeeklyHoursValue(profile?.availability?.weeklyHours);
  if (raw === null) return null;
  const formattedNumber = /^-?\d+\.\d+$/.test(raw) ? raw.replace(".", ",") : raw;
  return `${formattedNumber} ${lang === "de" ? "Std." : "ч"}`;
}

export function formatInterpreterSelfDate(
  value: string | null | undefined,
): string | null {
  const trimmed = value?.trim();
  if (!trimmed) return null;
  return formatAppDate(trimmed) || trimmed;
}

export function InterpreterSelfProfileCard({
  profile,
  languages,
  lang,
}: {
  profile: InterpreterSelfProfile;
  languages: readonly InterpreterSelfLanguage[];
  lang: Lang;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const statusLabel = interpreterSelfStatusLabel(profile.status, lang);
  const statusTone = interpreterSelfStatusTone(profile.status);
  const activeLanguages = filterActiveInterpreterLanguages(languages);
  const locations = [...(profile.workLocations ?? []), ...(profile.workCountries ?? [])].filter(Boolean);
  const workPermit = formatInterpreterSelfDate(
    profile.compliance?.workPermitValidUntil?.trim() || profile.workPermitValidUntil,
  );
  const gdprTraining = formatInterpreterSelfDate(
    profile.compliance?.gdprTrainingAt?.trim() || profile.gdprTrainingAt,
  );
  const confidentiality = interpreterConfidentialityLabel(
    profile.compliance?.confidentialityStatus?.trim() || profile.confidentialityStatus,
    lang,
  );
  const weeklyHours = formatInterpreterWeeklyHours(profile, lang);

  return (
    <AccountSection
      title={tx("Профиль переводчика", "Dolmetscherprofil")}
      icon={Languages}
      accessory={
        <StatusChip tone={statusTone}>
          {statusLabel}
        </StatusChip>
      }
    >
      <div className="grid gap-3 text-xs sm:grid-cols-2 lg:grid-cols-4" data-testid="interpreter-self-profile">
        <div>
          <div className="text-muted-foreground">{tx("Языки", "Sprachen")}</div>
          <div className="mt-0.5 flex flex-wrap gap-1 font-medium text-foreground">
            {activeLanguages.length > 0 ? (
              activeLanguages.map((item) => (
                <span
                  key={item.id}
                  title={item.specialization?.trim() || undefined}
                  className="inline-flex items-center rounded-md border border-border/70 bg-muted/30 px-1.5 py-0.5 text-[11px]"
                >
                  {formatInterpreterSelfLanguage(item, lang)}
                </span>
              ))
            ) : (
              <span>—</span>
            )}
          </div>
        </div>
        <div>
          <div className="text-muted-foreground">{tx("Регионы и локации", "Einsatzorte")}</div>
          <div className="mt-0.5 font-medium text-foreground">
            {locations.length > 0 ? locations.join(", ") : "—"}
          </div>
        </div>
        {weeklyHours ? (
          <div>
            <div className="text-muted-foreground">{tx("Часов в неделю", "Wochenkapazität")}</div>
            <div className="mt-0.5 font-mono font-medium text-foreground">{weeklyHours}</div>
          </div>
        ) : null}
        {workPermit ? (
          <div>
            <div className="text-muted-foreground">{tx("Разрешение на работу до", "Arbeitserlaubnis bis")}</div>
            <div className="mt-0.5 font-mono font-medium text-foreground">{workPermit}</div>
          </div>
        ) : null}
        {gdprTraining ? (
          <div>
            <div className="text-muted-foreground">{tx("Обучение DSGVO", "DSGVO-Schulung")}</div>
            <div className="mt-0.5 font-mono font-medium text-foreground">{gdprTraining}</div>
          </div>
        ) : null}
        {confidentiality ? (
          <div>
            <div className="text-muted-foreground">{tx("Конфиденциальность", "Vertraulichkeit")}</div>
            <div className="mt-0.5 font-medium text-foreground">{confidentiality}</div>
          </div>
        ) : null}
      </div>
      <p className="text-[11px] text-muted-foreground">
        {tx(
          "Данные профиля переводчика обновляются менеджером или тимлидом переводчиков.",
          "Profildaten für Dolmetscher werden von der Einsatzleitung gepflegt.",
        )}
      </p>
    </AccountSection>
  );
}

function InterpreterSelfProfileSection({ userId }: { userId: string }) {
  const { lang } = useLang();
  const [data, setData] = useState<{
    profile: InterpreterSelfProfile;
    languages: InterpreterSelfLanguage[];
  } | null>(null);

  useEffect(() => {
    let cancelled = false;
    Promise.all([
      apiFetch<InterpreterSelfProfilePayload>(`/interpreters/${encodeURIComponent(userId)}/profile`, {
        cache: "no-store",
      }),
      apiFetch<InterpreterSelfLanguage[]>(`/interpreters/${encodeURIComponent(userId)}/languages`, {
        cache: "no-store",
      }).catch(() => [] as InterpreterSelfLanguage[]),
    ])
      .then(([profilePayload, languages]) => {
        if (cancelled) return;
        if (!profilePayload?.profile) return;
        setData({
          profile: profilePayload.profile,
          languages: Array.isArray(languages) ? languages : [],
        });
      })
      .catch(() => {
        // Silently omit when no interpreter profile exists or access is unavailable.
      });
    return () => {
      cancelled = true;
    };
  }, [userId]);

  if (!data) return null;

  return <InterpreterSelfProfileCard profile={data.profile} languages={data.languages} lang={lang} />;
}

function ProfileSection() {
  const { l, lang, portalLang, setLangFromProfile } = useProfileLanguage();
  const { t } = useLang();
  const { user, refreshUser } = useAuth();
  const portalUser = user?.role === "patient";
  // The lead cabinet speaks DE, EN and RU: its account offers the same
  // three, not the console's two (QA 2026-11-10).
  const leadCabinet = isLeadPortalUser(user);
  const activeUiLang: AccountLanguageValue = portalUser ? portalLang : lang;
  const [profile, setProfile] = useState<AccountProfile | null>(null);
  const [name, setName] = useState("");
  const [phone, setPhone] = useState("");
  // What the select was set to since the page showed `activeUiLang`: a switch of the
  // interface language elsewhere (the header) makes the select follow it
  // again instead of naming the language saved earlier (QA 2026-11-10).
  const [picked, setPicked] = useState<{
    value: AccountLanguageValue;
    under: AccountLanguageValue;
  } | null>(null);
  // An EN/ES language from the lead cabinet or portal is kept unless the select is used.
  const [keptLanguage, setKeptLanguage] = useState<AccountLanguageValue | null>(null);
  const [busy, setBusy] = useState(false);
  // Messages are kept as keys and worded when shown, so a saved language
  // switch does not leave "saved" in the language before it.
  const [problem, setProblem] = useState<ProfileFormErrorKey | "">("");
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const pickedLanguage = picked && picked.under === activeUiLang ? picked.value : null;
  const language: AccountLanguageValue =
    pickedLanguage ?? (leadCabinet ? keptLanguage : null) ?? activeUiLang;

  useEffect(() => {
    let cancelled = false;
    apiFetch<AccountProfile>("/me/profile", { cache: "no-store" })
      .then((loaded) => {
        if (cancelled) return;
        setProfile(loaded);
        setName(loaded.name ?? "");
        setPhone(loaded.phone ?? "");
        setKeptLanguage(keptLanguageOf(loaded.preferred_language as AccountLanguageValue | null | undefined));
      })
      .catch((cause) => {
        if (!cancelled) setError(cause instanceof Error ? cause.message : String(cause));
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // The name can change behind the user's back (a lead renamed by staff): the
  // page follows it unless the field is being edited.
  useRealtimeSubscription(["user.updated"], (event) => {
    if (!user || event.entity_id !== user.id || profile === null) return;
    apiFetch<AccountProfile>("/me/profile", { cache: "no-store", forceFresh: true })
      .then((fresh) => {
        setProfile(fresh);
        setName((current) => (current === (profile.name ?? "") ? (fresh.name ?? "") : current));
      })
      .catch(() => undefined);
  });

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError("");
    setSaved(false);
    const formProblem = validateProfileForm({ name, phone });
    setProblem(formProblem ?? "");
    if (formProblem) return;
    setBusy(true);
    try {
      const preferredLanguageToSave: AccountLanguageValue = portalUser
        ? (pickedLanguage ?? activeUiLang)
        : (pickedLanguage ?? keptLanguage ?? lang);
      const stored = await apiFetch<AccountProfile>("/me/profile", {
        method: "PUT",
        body: JSON.stringify({
          name: name.trim(),
          phone: phone.trim(),
          // The select as shown; an untouched EN/ES of a former lead is kept.
          preferred_language: preferredLanguageToSave,
        }),
      });
      setProfile(stored);
      setPicked(null);
      const storedLang = stored.preferred_language as AccountLanguageValue | null | undefined;
      setKeptLanguage(keptLanguageOf(storedLang));
      if (portalUser && storedLang) {
        setPortalLang(normalizePortalLang(storedLang, portalLang));
      } else {
        setLangFromProfile(stored.preferred_language);
      }
      // The cabinet around the page follows the language chosen here.
      if (leadCabinet && user?.id && stored.preferred_language) {
        storeLeadCabinetLang(user.id, stored.preferred_language);
        publishLeadCabinetLang(user.id, stored.preferred_language);
      }
      clearApiCache();
      await refreshUser().catch(() => null);
      setSaved(true);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  };

  return (
    <AccountSection title={l("account_profile_title")} icon={UserRound}>
      <form className="space-y-3" onSubmit={(event) => void submit(event)} data-testid="account-profile-form">
        {problem || error ? <Banner tone="error">{problem ? l(problem) : error}</Banner> : null}
        {saved ? <SuccessBanner>{l("account_profile_saved")}</SuccessBanner> : null}
        <div className={`grid gap-3 rounded-lg border border-border bg-muted/30 p-3${portalUser ? "" : " sm:grid-cols-2"}`}>
          <Field label={l("account_profile_email")} htmlFor="account-email">
            <Input id="account-email" value={profile?.email ?? ""} readOnly title={profile?.email || undefined} className="h-11 text-ellipsis rounded-lg border-border bg-muted/40 px-3 text-base text-foreground lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base" />
          </Field>
          {/* A raw role code means nothing to a lead, parent or patient. */}
          {portalUser ? null : (
            <Field label={l("account_profile_role")} htmlFor="account-role">
              <Input id="account-role" value={profile?.role ? formatRoleLabel(profile.role, t) : ""} readOnly disabled className="h-11 rounded-lg border-transparent bg-transparent px-3 text-base text-foreground disabled:opacity-100 lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base" />
            </Field>
          )}
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label={l("account_profile_name")} htmlFor="account-name" required>
            <Input
              id="account-name"
              value={name}
              maxLength={200}
              autoComplete="name"
              className="h-11 rounded-lg bg-field text-base lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
              onChange={(event) => setName(event.target.value)}
            />
          </Field>
          <Field label={l("account_profile_phone")} htmlFor="account-phone">
            <Input
              id="account-phone"
              value={phone}
              maxLength={40}
              inputMode="tel"
              autoComplete="tel"
              // A neutral hint, lighter than a value: a full sample number read as a stored one
              // (QA 2026-11-10, A-4).
              placeholder="+49 …"
              className="h-11 rounded-lg bg-field text-base placeholder:text-muted-foreground/60 lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
              onChange={(event) => setPhone(event.target.value)}
            />
          </Field>
          <Field label={l("account_profile_language")}>
            <SelectField
              aria-label={l("account_profile_language")}
              value={language}
              className="md:h-11 md:text-base lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
              options={
                leadCabinet
                  ? LEAD_CABINET_LANGUAGE_OPTIONS.map((option) => ({ value: option.value, label: option.label }))
                  : portalUser
                    ? PATIENT_PORTAL_LANGUAGE_OPTIONS.map((option) => ({ value: option.value, label: option.label }))
                    : [
                        { value: "ru", label: l("account_language_ru") },
                        { value: "de", label: l("account_language_de") },
                      ]
              }
              onValueChange={(value) => {
                if (portalUser) {
                  const next = PATIENT_PORTAL_LANGUAGE_OPTIONS.find((option) => option.value === value)?.value;
                  if (!next) return;
                  setKeptLanguage(null);
                  setPicked({ value: next, under: activeUiLang });
                  return;
                }
                const next = LEAD_CABINET_LANGUAGE_OPTIONS.find((option) => option.value === value)?.value;
                if (!next || (!leadCabinet && !isConsoleLang(next))) return;
                setKeptLanguage(null);
                setPicked({ value: next, under: activeUiLang });
              }}
            />
          </Field>
        </div>
        <div className="flex justify-end border-t border-border/70 pt-3">
          <Button type="submit" size="sm" className="min-h-11 w-full rounded-lg gap-1.5 text-sm sm:w-auto lg:h-8 lg:min-h-0 lg:text-xs pointer-coarse:h-auto pointer-coarse:min-h-11" disabled={busy || profile === null}>
            <Save className="size-4 lg:size-3.5" aria-hidden="true" />
            {l("account_profile_save")}
          </Button>
        </div>
      </form>
    </AccountSection>
  );
}

function useProfileLanguage() {
  const { l, lang, portalLang } = useUiText();
  const { setLang } = useLang();
  const setLangFromProfile = useCallback(
    (preferred: ProfileLanguage | null | undefined) => {
      if (isConsoleLang(preferred) && preferred !== lang) {
        setLang(preferred);
      }
    },
    [lang, setLang],
  );
  return { l, lang, portalLang, setLangFromProfile };
}

/**
 * Current + new + confirm. Used on /account and on the forced-change screen;
 * `onChanged` lets the caller leave the gated state.
 */
export function ChangePasswordForm({
  onChanged,
  compact = false,
  currentLabelKey = "account_password_current",
}: {
  onChanged?: () => void | Promise<void>;
  compact?: boolean;
  /** The first field's label: "one-time password" on the forced-change screen after a reset. */
  currentLabelKey?: string;
}) {
  const { l } = useUiText();
  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError("");
    setNotice("");
    const problem = validatePasswordForm({ currentPassword, newPassword, confirmPassword });
    if (problem) {
      setError(l(problem));
      return;
    }
    setBusy(true);
    try {
      await apiFetch("/me/password", {
        method: "PUT",
        body: JSON.stringify({ current_password: currentPassword, new_password: newPassword }),
      });
      setCurrentPassword("");
      setNewPassword("");
      setConfirmPassword("");
      clearApiCache();
      setNotice(l("account_password_changed"));
      await onChanged?.();
    } catch (cause) {
      setError(l(mapPasswordChangeError(cause)));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="space-y-3" onSubmit={(event) => void submit(event)} data-testid="account-password-form">
      <div className={compact ? "grid gap-3" : "grid gap-3 md:grid-cols-3"}>
        <Field label={l(currentLabelKey)} htmlFor="account-password-current" required>
          <Input
            id="account-password-current"
            type="password"
            autoComplete="current-password"
            className="h-11 rounded-lg bg-field text-base lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
            value={currentPassword}
            onChange={(event) => setCurrentPassword(event.target.value)}
          />
        </Field>
        <Field label={l("account_password_new")} htmlFor="account-password-new" required>
          <Input
            id="account-password-new"
            type="password"
            autoComplete="new-password"
            className="h-11 rounded-lg bg-field text-base lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
            value={newPassword}
            onChange={(event) => setNewPassword(event.target.value)}
          />
        </Field>
        <Field label={l("account_password_confirm")} htmlFor="account-password-confirm" required>
          <Input
            id="account-password-confirm"
            type="password"
            autoComplete="new-password"
            className="h-11 rounded-lg bg-field text-base lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
            value={confirmPassword}
            onChange={(event) => setConfirmPassword(event.target.value)}
          />
        </Field>
      </div>
      <div className="flex items-start gap-2 rounded-lg border border-border bg-muted/30 px-3 py-2.5 text-xs leading-5 text-muted-foreground">
        <Info className="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
        <p>{l("account_password_policy_hint")}</p>
      </div>
      {/* Next to the button that was pressed, not at the top of the form (QA 2026-12-08, T9-11). */}
      {error ? <Banner tone="error">{error}</Banner> : null}
      {notice ? <SuccessBanner>{notice}</SuccessBanner> : null}
      <div className="flex justify-end border-t border-border/70 pt-3">
        <Button type="submit" size="sm" className="min-h-11 w-full rounded-lg gap-1.5 text-sm sm:w-auto lg:h-8 lg:min-h-0 lg:text-xs pointer-coarse:h-auto pointer-coarse:min-h-11" disabled={busy}>
          <KeyRound className="size-4 lg:size-3.5" aria-hidden="true" />
          {l("account_password_submit")}
        </Button>
      </div>
    </form>
  );
}

function SessionsSection({ version }: { version: number }) {
  const { l } = useUiText();
  const { logout, user } = useAuth();
  const [sessions, setSessions] = useState<AccountSession[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const load = useCallback(async () => {
    try {
      const loaded = await apiFetch<AccountSession[]>("/auth/sessions", { cache: "no-store", forceFresh: true });
      setSessions(sortSessions(loaded));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load, version]);

  const revoke = async (session: AccountSession) => {
    setBusy(true);
    setError("");
    try {
      await apiFetch(`/auth/sessions/${session.family_id}/revoke`, { method: "POST" });
      if (session.is_current) {
        await logout();
        return;
      }
      clearApiCache();
      await load();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  };

  const logoutEverywhere = async () => {
    setBusy(true);
    try {
      await apiFetch("/auth/logout-all", { method: "POST" });
    } catch {
      // The local session is cleared regardless.
    } finally {
      await logout();
    }
  };

  const formatDate = (value: string) => formatAppDateTime(value) || value;

  return (
    <AccountSection
      title={l("account_sessions_title")}
      icon={Monitor}
      accessory={
        <Button type="button" variant="outline" size="sm" className="min-h-11 rounded-lg gap-1.5 text-xs lg:h-8 lg:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11" disabled={busy} onClick={() => void logoutEverywhere()}>
          <LogOut className="size-3.5" aria-hidden="true" />
          {l("account_sessions_logout_all")}
        </Button>
      }
    >
      {error ? <Banner tone="error">{error}</Banner> : null}
      {sessions === null ? null : sessions.length === 0 ? (
        <p className="text-sm text-muted-foreground">{l("account_sessions_empty")}</p>
      ) : (
        <ul className="space-y-3" data-testid="account-sessions">
          {sessions.map((session) => {
            const device = describeSessionDevice(session) ?? l("account_sessions_unknown_device");
            const DeviceIcon = /iOS|Android/.test(device) ? Smartphone : Monitor;
            return (
              <li key={session.family_id} className="grid min-w-0 gap-3 rounded-xl border border-border bg-muted/20 p-3 sm:grid-cols-[2rem_minmax(0,1fr)_auto] sm:items-center">
                <div className="hidden size-8 items-center justify-center text-foreground sm:flex">
                  <DeviceIcon className="size-4" aria-hidden="true" />
                </div>
                <div className="min-w-0 space-y-2">
                  <p className="flex flex-wrap items-center gap-2 text-sm font-medium">
                    <DeviceIcon className="size-4 shrink-0 text-foreground sm:hidden" aria-hidden="true" />
                    <span className="min-w-0 break-words">{device}</span>
                    {session.is_current ? (
                      <StatusChip tone="success">
                        <CheckCircle2 aria-hidden="true" />
                        {l("account_sessions_current")}
                      </StatusChip>
                    ) : null}
                  </p>
                  <dl className="flex min-w-0 flex-wrap gap-x-6 gap-y-2 text-xs">
                    {session.ip_address ? <div className="space-y-0.5">
                      <dt className="font-mono text-[10px] text-muted-foreground">IP</dt>
                      <dd className="break-all font-mono tabular-nums">{session.ip_address}</dd>
                    </div> : null}
                    <div className="space-y-0.5">
                      <dt className="font-mono text-[10px] text-muted-foreground">{l("account_sessions_last_seen")}</dt>
                      <dd className="font-mono tabular-nums">{user?.role === "patient" ? <PortalDateChip timestamp={session.last_activity_at} /> : formatDate(session.last_activity_at)}</dd>
                    </div>
                  </dl>
                </div>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-11 w-full rounded-lg gap-1.5 bg-card text-sm sm:w-fit lg:h-8 lg:min-h-0 lg:text-xs pointer-coarse:h-auto pointer-coarse:min-h-11"
                  disabled={busy}
                  onClick={() => void revoke(session)}
                >
                  <LogOut className="size-4 lg:size-3.5" aria-hidden="true" />
                  {session.is_current ? l("account_sessions_end_current") : l("account_sessions_revoke")}
                </Button>
              </li>
            );
          })}
        </ul>
      )}
    </AccountSection>
  );
}
