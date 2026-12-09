import { ArrowLeftRight, CheckCircle2, UsersRound } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { StatusChip } from "@/components/ui/status-chip";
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

/**
 * Prominent top switcher for family/guardian logins in the Patient Portal.
 * Shows every linked person (parent + child/children) as an immediately
 * visible 1-click profile card, plus keeps `#portal-patient` accessible.
 */
export function PortalPatientSwitcherBanner({
  patients,
  selectedPatientId,
  lang,
  onSelect,
}: {
  patients: readonly PortalPatient[];
  selectedPatientId: string | null;
  lang?: PortalLang | string;
  onSelect: (patientId: string) => void;
}) {
  const { portalLang } = usePortalLang();
  const effectiveLang = lang ? normalizePortalLang(lang, portalLang) : portalLang;
  const heading = switcherHeading(patients, effectiveLang);
  const copy = portalText(effectiveLang, {
    de: {
      patient: "Patient / Patientin",
      selectPlaceholder: "Bitte auswählen",
      open: "Öffnen",
    },
    ru: {
      patient: "Пациент",
      selectPlaceholder: "Выберите пациента",
      open: "Открыть",
    },
    en: {
      patient: "Patient",
      selectPlaceholder: "Please select",
      open: "Open",
    },
    es: {
      patient: "Paciente",
      selectPlaceholder: "Seleccione un paciente",
      open: "Abrir",
    },
  });

  return (
    <section
      aria-label={heading}
      data-testid="portal-patient-switcher"
      className="mb-4 rounded-xl border border-primary/25 bg-primary/[0.04] px-3.5 py-3 shadow-xs"
    >
      <div className="flex flex-col gap-2.5 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between sm:gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <UsersRound aria-hidden="true" className="size-4 shrink-0 text-primary" />
          <span className="min-w-0 break-words text-[13px] font-semibold text-foreground">{heading}</span>
          <StatusChip tone="neutral" className="py-0 text-[11px] leading-5 tabular-nums">
            {patients.length}
          </StatusChip>
        </div>

        <div className="flex w-full flex-col items-stretch gap-1.5 sm:w-auto sm:flex-row sm:items-center sm:gap-2">
          <label
            htmlFor="portal-patient"
            className="text-xs font-medium text-muted-foreground"
          >
            {copy.patient}
          </label>
          <NativeComboboxSelect
            id="portal-patient"
            className="h-11 w-full max-w-full rounded-lg border border-border bg-card px-3 text-base font-medium text-foreground sm:h-8 sm:w-auto sm:min-w-44 sm:px-2.5 sm:text-xs"
            value={selectedPatientId ?? ""}
            onChange={(event) => {
              if (event.target.value) onSelect(event.target.value);
            }}
          >
            <option value="" disabled>
              {copy.selectPlaceholder}
            </option>
            {patients.map((patient) => (
              <option key={patient.id} value={patient.id}>
                {patient.name} · {portalPatientRoleLabel(patient, effectiveLang)}
              </option>
            ))}
          </NativeComboboxSelect>
        </div>
      </div>

      <div
        role="group"
        aria-label={heading}
        className="mt-2.5 grid gap-2 sm:grid-cols-2 lg:flex lg:flex-wrap"
      >
        {patients.map((patient) => {
          const active = patient.id === selectedPatientId;
          const isGuardian = patient.access_kind === "guardian";
          const roleText = portalPatientRoleLabel(patient, effectiveLang);
          return (
            <button
              key={patient.id}
              type="button"
              aria-pressed={active}
              data-testid={`portal-patient-card-${patient.id}`}
              onClick={() => onSelect(patient.id)}
              className={cn(
                "group flex min-h-12 min-w-0 cursor-pointer items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-[background-color,border-color,box-shadow] duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:min-h-0 sm:py-2 lg:min-w-[15rem]",
                active
                  ? "border-primary bg-card shadow-sm ring-2 ring-primary/20"
                  : "border-border/80 bg-card/90 hover:border-primary/60 hover:bg-card",
              )}
            >
              <span
                aria-hidden="true"
                className={cn(
                  "flex size-8 shrink-0 items-center justify-center rounded-full text-xs font-semibold",
                  active
                    ? "bg-primary text-primary-foreground"
                    : isGuardian
                      ? "bg-sky-100 text-sky-800 dark:bg-sky-950/60 dark:text-sky-200"
                      : "bg-muted text-foreground/80",
                )}
              >
                {personInitials(patient.name)}
              </span>

              <span className="min-w-0 flex-1">
                <span className="block truncate text-[13px] font-semibold leading-tight text-foreground">
                  {patient.name}
                </span>
                <span className="mt-0.5 inline-flex flex-wrap items-center gap-1.5">
                  <span
                    className={cn(
                      "inline-flex items-center rounded-full border px-1.5 py-0 text-[10.5px] font-medium leading-4",
                      isGuardian
                        ? "border-sky-200 bg-sky-50 text-sky-800 dark:border-sky-900/60 dark:bg-sky-950/40 dark:text-sky-200"
                        : "border-border/60 bg-muted/40 text-muted-foreground",
                    )}
                  >
                    {roleText}
                  </span>
                </span>
              </span>

              {active ? (
                <CheckCircle2
                  aria-hidden="true"
                  className="size-4 shrink-0 text-primary"
                />
              ) : (
                <span className="inline-flex shrink-0 items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium text-primary/90 transition-colors group-hover:bg-primary/10">
                  <ArrowLeftRight aria-hidden="true" className="size-3" />
                  <span>{copy.open}</span>
                </span>
              )}
            </button>
          );
        })}
      </div>
    </section>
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
