import type { Lang, Translations } from "@/lib/i18n";
import { type Actor } from "@/lib/permissions";
import {
  canViewPatientAppointmentsSurface,
  canViewPatientAssignmentsSurface,
  canViewPatientCareHistorySurface,
  canViewPatientClinicalProfile,
  canViewPatientContractsSurface,
  canViewPatientDocumentsSurface,
  canViewPatientFinanceSurface,
  canViewPatientImaging,
  canViewPatientInvoicesSurface,
  canViewPatientOperationalSurface,
} from "./detail-model";

export type PatientNavigationItem = {
  key: string;
  label: string;
  group: string;
  groupLabel: string;
  matchesTabs?: readonly string[];
};

export const PATIENT_FINANCE_HUB_TABS: readonly string[] = [
  "invoices",
  "billing",
  "finance",
  "contracts",
];

export const PATIENT_TEAM_HUB_TABS: readonly string[] = [
  "relations",
  "curators",
  "workflow",
  "timeline",
];

const PATIENT_FINANCE_HUB_TAB_SET = new Set(PATIENT_FINANCE_HUB_TABS);
const PATIENT_TEAM_HUB_TAB_SET = new Set(PATIENT_TEAM_HUB_TABS);

export function isPatientFinanceHubTab(tab: string | null | undefined): boolean {
  return Boolean(tab && PATIENT_FINANCE_HUB_TAB_SET.has(tab));
}

export function isPatientTeamHubTab(tab: string | null | undefined): boolean {
  return Boolean(tab && PATIENT_TEAM_HUB_TAB_SET.has(tab));
}

export function patientNavItemMatchesTab(
  item: Pick<PatientNavigationItem, "key" | "matchesTabs">,
  currentTab: string | null | undefined,
): boolean {
  if (!currentTab) return false;
  if (item.key === currentTab) return true;
  return Boolean(item.matchesTabs?.includes(currentTab));
}

export function patientWorkspaceNavigation(
  actor: Actor,
  lang: Lang,
  t: Translations,
): PatientNavigationItem[] {
  const operational = canViewPatientOperationalSurface(actor);
  const care = canViewPatientCareHistorySurface(actor);
  const canAppointments = canViewPatientAppointmentsSurface(actor);
  const canAssignments = canViewPatientAssignmentsSurface(actor);
  const canClinical = canViewPatientClinicalProfile(actor);
  const canDocuments = canViewPatientDocumentsSurface(actor);
  const canInvoices = canViewPatientInvoicesSurface(actor);
  const canFinance = canViewPatientFinanceSurface(actor);
  const canContracts = canViewPatientContractsSurface(actor);
  const de = lang === "de";

  const financeHubKey = canInvoices
    ? "invoices"
    : canFinance
      ? "finance"
      : canContracts
        ? "contracts"
        : null;

  const teamHubKey = operational
    ? "relations"
    : canAssignments
      ? "curators"
      : care
        ? "timeline"
        : null;

  const groups: {
    key: string;
    label: string;
    items: Array<{
      key: string;
      label: string;
      visible: boolean;
      matchesTabs?: readonly string[];
    }>;
  }[] = [
    {
      key: "work",
      label: de ? "Kundenbetreuung" : "Работа с клиентом",
      items: [
        {
          key: "profile",
          label: de ? "Überblick & Profil" : "Обзор и профиль",
          visible: true,
        },
        {
          key: "orders",
          label: t.orders_title,
          visible: care,
        },
        {
          key: "appointments",
          label: t.appointments_title,
          visible: canAppointments,
        },
      ],
    },
    {
      key: "medical",
      label: de ? "Medizin & Dokumente" : "Медицина и документы",
      items: [
        {
          key: "clinical",
          label:
            t.uiText.patients_diagnoses_medications ??
            (de ? "Medizinisches Profil" : "Медицинская карта"),
          visible: canClinical,
        },
        {
          key: "imaging",
          label: de ? "Bilder" : "Снимки",
          visible: canViewPatientImaging(actor),
        },
        {
          key: "documents",
          label: t.documents_title,
          visible: canDocuments,
        },
      ],
    },
    {
      key: "finance_team",
      label: de ? "Finanzen & Team" : "Финансы и команда",
      items: [
        ...(financeHubKey
          ? [
              {
                key: financeHubKey,
                label: de ? "Finanzen & Verträge" : "Финансы и договоры",
                visible: true,
                matchesTabs: PATIENT_FINANCE_HUB_TABS,
              },
            ]
          : []),
        ...(teamHubKey
          ? [
              {
                key: teamHubKey,
                label: de
                  ? "Kontakte, Team & Verlauf"
                  : "Связи, команда и история",
                visible: true,
                matchesTabs: PATIENT_TEAM_HUB_TABS,
              },
            ]
          : []),
      ],
    },
  ];

  return groups.flatMap((group) =>
    group.items
      .filter((item) => item.visible)
      .map((item) => ({
        key: item.key,
        label: item.label,
        group: group.key,
        groupLabel: group.label,
        matchesTabs: item.matchesTabs,
      })),
  );
}
