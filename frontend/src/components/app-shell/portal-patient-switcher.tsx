import type { ReactNode } from "react";
import { ArrowLeftRight, CheckCircle2, UsersRound } from "lucide-react";

import {
  normalizePortalLang,
  portalText,
  usePortalLang,
  type PortalLang,
} from "@/lib/portal-i18n";
import type { PortalPatient } from "@/lib/portal-patient-context";
import { cn } from "@/lib/utils";

function personInitials(name: string): string {
  return (
    name
      .split(/\s+/)
      .filter((part) => /\p{L}/u.test(part))
      .slice(0, 2)
      .map((part) => part.match(/\p{L}/u)?.[0]?.toUpperCase() ?? "")
      .join("") || "?"
  );
}

export function portalPatientRoleLabel(
  patient: Pick<PortalPatient, "access_kind">,
  lang: PortalLang | string,
): string {
  if (patient.access_kind === "guardian") {
    return portalText(lang, {
      de: "Kind / Vertretung",
      ru: "Ребёнок / подопечный",
      en: "Child / dependent",
      es: "Hijo/a o representado/a",
    });
  }
  return portalText(lang, {
    de: "Mein Profil",
    ru: "Мой профиль",
    en: "My profile",
    es: "Mi perfil",
  });
}

function switcherHeading(
  patients: readonly PortalPatient[],
  lang: PortalLang | string,
): string {
  const hasSelf = patients.some((p) => p.access_kind !== "guardian");
  const hasChild = patients.some((p) => p.access_kind === "guardian");
  if (hasSelf && hasChild) {
    return portalText(lang, {
      de: "Profil wechseln: Sie oder Ihr Kind",
      ru: "Переключить кабинет: вы или ребёнок",
      en: "Switch profile: you or your child",
      es: "Cambiar de perfil: usted o su hijo/a",
    });
  }
  if (hasChild) {
    return portalText(lang, {
      de: "Kind / vertretenes Profil wählen",
      ru: "Выберите ребёнка / подопечного",
      en: "Choose child / dependent profile",
      es: "Seleccionar perfil del/de la menor o representado/a",
    });
  }
  return portalText(lang, {
    de: "Profil im Portal wählen",
    ru: "Выберите профиль кабинета",
    en: "Choose portal profile",
    es: "Seleccionar perfil del portal",
  });
}

/** Classes of one tab in the portal profile tabs (a person or a child's form). */
export function portalProfileTabClass(active: boolean): string {
  return cn(
    "group -mb-px flex min-h-12 shrink-0 cursor-pointer items-center gap-2.5 border-b-2 px-3 py-2 text-left transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:min-h-0",
    active
      ? "border-primary text-foreground"
      : "border-transparent text-muted-foreground hover:border-border hover:text-foreground",
  );
}

/**
 * Profile tabs at the top of the Patient Portal (owner 2026-12-13: «в ТАБИ»):
 * one tab per linked person (own profile, child / dependant); `extraTabs`
 * adds the forms of children who are not patients yet.
 */
export function PortalPatientSwitcherBanner({
  patients,
  selectedPatientId,
  lang,
  onSelect,
  extraTabs,
}: {
  patients: readonly PortalPatient[];
  selectedPatientId: string | null;
  lang?: PortalLang | string;
  onSelect: (patientId: string) => void;
  extraTabs?: ReactNode;
}) {
  const { portalLang } = usePortalLang();
  const effectiveLang = lang ? normalizePortalLang(lang, portalLang) : portalLang;
  const heading = switcherHeading(patients, effectiveLang);

  return (
    <nav
      aria-label={heading}
      data-testid="portal-patient-switcher"
      className="mb-4 flex gap-1 overflow-x-auto border-b border-border"
    >
      {patients.map((patient) => {
        const active = patient.id === selectedPatientId;
        const isGuardian = patient.access_kind === "guardian";
        return (
          <button
            key={patient.id}
            type="button"
            aria-current={active ? "page" : undefined}
            data-testid={`portal-patient-card-${patient.id}`}
            onClick={() => onSelect(patient.id)}
            className={portalProfileTabClass(active)}
          >
            <span
              aria-hidden="true"
              className={cn(
                "flex size-7 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold",
                active
                  ? "bg-primary text-primary-foreground"
                  : isGuardian
                    ? "bg-sky-100 text-sky-800 dark:bg-sky-950/60 dark:text-sky-200"
                    : "bg-muted text-foreground/80",
              )}
            >
              {personInitials(patient.name)}
            </span>
            <span className="min-w-0">
              <span className="block max-w-[14rem] truncate text-sm font-semibold leading-tight">{patient.name}</span>
              <span className="block text-[11px] leading-4 text-muted-foreground">
                {portalPatientRoleLabel(patient, effectiveLang)}
              </span>
            </span>
          </button>
        );
      })}
      {extraTabs}
    </nav>
  );
}

/**
 * Compact persistent profile switcher placed in the Patient Portal left sidebar
 * right below the user card, so switching to a child stays 1 click away even
 * while scrolled down or on `/account`.
 */
export function PortalSidebarPatientSwitcher({
  patients,
  selectedPatientId,
  lang,
  collapsed,
  onSelect,
}: {
  patients: readonly PortalPatient[];
  selectedPatientId: string | null;
  lang?: PortalLang | string;
  collapsed: boolean;
  onSelect: (patientId: string) => void;
}) {
  const { portalLang } = usePortalLang();
  const effectiveLang = lang ? normalizePortalLang(lang, portalLang) : portalLang;
  if (patients.length <= 1) return null;

  if (collapsed) {
    const nextPatient =
      patients.find((p) => p.id !== selectedPatientId) ?? patients[0];
    const switchLabel = portalText(effectiveLang, {
      de: `Zu ${nextPatient?.name ?? ""} wechseln`,
      ru: `Переключиться на: ${nextPatient?.name ?? ""}`,
      en: `Switch to ${nextPatient?.name ?? ""}`,
      es: `Cambiar a ${nextPatient?.name ?? ""}`,
    });
    return (
      <button
        type="button"
        onClick={() => nextPatient && onSelect(nextPatient.id)}
        title={switchLabel}
        aria-label={switchLabel}
        className="mx-auto mt-2 flex size-10 cursor-pointer items-center justify-center rounded-lg border border-primary/30 bg-primary/10 text-primary transition-colors hover:bg-primary/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring"
      >
        <ArrowLeftRight aria-hidden="true" className="size-4" />
      </button>
    );
  }

  return (
    <div
      data-testid="portal-sidebar-patient-switcher"
      className="mt-2.5 rounded-lg border border-primary/25 bg-primary/[0.04] p-2"
    >
      <div className="mb-1.5 flex items-center gap-1.5 px-1 text-[11px] font-semibold text-muted-foreground">
        <UsersRound aria-hidden="true" className="size-3.5 shrink-0 text-primary" />
        <span className="truncate">
          {portalText(effectiveLang, {
            de: "Profil im Portal",
            ru: "Кабинет профиля",
            en: "Portal profile",
            es: "Perfil del portal",
          })}
        </span>
      </div>
      <div className="space-y-1">
        {patients.map((patient) => {
          const active = patient.id === selectedPatientId;
          const isGuardian = patient.access_kind === "guardian";
          return (
            <button
              key={patient.id}
              type="button"
              aria-pressed={active}
              onClick={() => onSelect(patient.id)}
              className={cn(
                "flex min-w-0 w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring max-lg:min-h-11 max-lg:px-2.5 max-lg:py-2",
                active
                  ? "bg-card font-semibold text-foreground shadow-xs ring-1 ring-primary/40"
                  : "text-sidebar-foreground/85 hover:bg-card/80 hover:text-foreground",
              )}
            >
              <span
                aria-hidden="true"
                className={cn(
                  "flex size-6 shrink-0 items-center justify-center rounded-full text-[10px] font-semibold",
                  active
                    ? "bg-primary text-primary-foreground"
                    : isGuardian
                      ? "bg-sky-100 text-sky-800 dark:bg-sky-950/60 dark:text-sky-200"
                      : "bg-muted text-muted-foreground",
                )}
              >
                {personInitials(patient.name)}
              </span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-xs leading-tight">
                  {patient.name}
                </span>
                <span className="block truncate text-[10px] font-normal text-muted-foreground">
                  {portalPatientRoleLabel(patient, effectiveLang)}
                </span>
              </span>
              {active ? (
                <CheckCircle2 aria-hidden="true" className="size-3.5 shrink-0 text-primary" />
              ) : null}
            </button>
          );
        })}
      </div>
    </div>
  );
}
