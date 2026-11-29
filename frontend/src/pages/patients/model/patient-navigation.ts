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
  canViewPatientInvoicesSurface,
  canViewPatientOperationalSurface,
} from "./detail-model";

export type PatientNavigationItem = {
  key: string;
  label: string;
  group: string;
  groupLabel: string;
  /** Sub-tab keys grouped under this sidebar hub item. */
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

export function isPatientFinanceHubTab(tab: string | null | undefined): boolean {
  return Boolean(tab && PATIENT_FINANCE_HUB_TABS.includes(tab));
}

export function isPatientTeamHubTab(tab: string | null | undefined): boolean {
  return Boolean(tab && PATIENT_TEAM_HUB_TABS.includes(tab));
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

  // Finance & contracts hub (consolidates invoices, billing, finance, contracts)
  const financeHubKey = canInvoices
    ? "invoices"
    : canFinance
      ? "finance"
      : canContracts
        ? "contracts"
        : null;

  // Relations, team & history hub (consolidates relations, curators, workflow, timeline)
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
