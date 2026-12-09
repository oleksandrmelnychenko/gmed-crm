import { lazy, Suspense, useEffect, useMemo, useState, type ReactNode } from "react";
import {
  AlertTriangle,
  ArrowUpRight,
  CheckCircle2,
  ClipboardCheck,
  ClipboardList,
  ContactRound,
  FileDown,
  FileSignature,
  FileText,
  FolderOpen,
  IdCard,
  ListTodo,
  LoaderCircle,
  MapPin,
  NotebookPen,
  NotebookText,
  Pencil,
  Phone,
  PhoneCall,
  Plus,
  ReceiptText,
  Scale,
  ShieldCheck,
  type LucideIcon,
} from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { WritableScope } from "@/components/read-only-scope";
import { Badge } from "@/components/ui/badge";
import { Banner } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { languageLabel } from "@/components/ui/language-multi-select";
import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { EmailDomainWarning } from "@/components/email-domain-warning";
import { useLang, type Translations, useLanguageBound } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { cachedNumberFormat } from "@/lib/intl-cache";
import { formatMoneyLabel, formatMoneyRange } from "@/lib/money";
import {
  leadIntakeTypeFromLead,
  useLeadLabels,
} from "@/pages/leads/model/leads-model";
import { isPatientIdentityDocument } from "../../model/patient-identity-documents";
import { idDocumentTypeLabel } from "@/pages/leads/model/lead-gwg-statements";
import { fetchSpecializations } from "@/pages/providers/data/provider-api";
import {
  specializationLabelForValue,
  type SpecializationLabelItem,
} from "@/pages/providers/model/specialization-labels";
import { LinkedTasksSection, OPEN_PATIENT_TASK_CREATOR_EVENT } from "@/pages/concierge/linked-tasks-section";
import { identityDocumentLabels } from "../../model/identity-document-labels";
import type { ProfileEditorFocus } from "../../model/profile-validation";
import { nationalityNameForDisplay } from "../../model/nationalities";
import { PATIENT_RELATIONS_UPDATED_EVENT } from "../../data/patient-detail-mutations";

import {
  fetchPatientRelations,
} from "../../data/patient-detail-mutations";
import { usePatientDetailLabels } from "../../model/detail-model";
import type { DocumentItem, RelationItem } from "../../model/detail-tab-types";
import {
  DOCUMENT_BOUND_LEGAL_STATUS_ITEMS,
  complianceRevocationNote,
  complianceRevocationText,
  normalizePatientLegalStatusEvidence,
  patientHasDemoOnboarding,
  type PatientLegalStatus,
} from "../../model/legal-status";
import type { PatientOption as DocumentPatientOption } from "@/pages/documents/model/types";
import { LegalStatusDocumentItem } from "./legal-status-document-item";
import { patientFieldHidden, type PatientDetail } from "../../model/list-model";
import {
  createPatientLeadOrigin,
  leadConsentWay,
  leadConsentWayLabel,
  type LeadConsentWay,
  type LeadOriginSelectedWorkType,
} from "../../model/patient-lead-origin";
import { LegalStatusPill } from "../shared/legal-status-pill";
import { PatientFormSection, humanizeFunctionalLabel } from "../shared/patient-form-primitives";
import { PatientPayerSummaryCard } from "./patient-payer-summary";
import { PatientConsentChoicesCard, canReadPatientConsentChoices } from "./patient-consent-choices";
import { localizeRelationNotes, relationCitizenshipsLabel } from "./patient-relations-tab";

const loadPatientLegalStatusSheet = () => import("../sheets/patient-legal-status-sheet");
const loadPatientNotesSheet = () => import("../sheets/patient-notes-sheet");

// The generator of a missing consent or confidentiality release (owner decision 2026-10-12).
const LazyPatientDocumentGenerateDialog = lazy(async () => {
  const mod = await import("../sheets/patient-document-generate-dialog");
  return { default: mod.PatientDocumentGenerateDialog };
});

const LazyPatientLegalStatusSheet = lazy(async () => {
  const mod = await loadPatientLegalStatusSheet();
  return { default: mod.PatientLegalStatusSheet };
});

const LazyPatientNotesSheet = lazy(async () => {
  const mod = await loadPatientNotesSheet();
  return { default: mod.PatientNotesSheet };
});

type LocalizeFn = (key: string) => string;
type DateFormatter = (value?: string | null, fallback?: string) => string;
type StatusLabelFn = (status: string) => string;
type FieldValueFn = (value: string | string[] | null | undefined, fallback: string) => string;
type ToggleHandler = (open: boolean) => void;
type PatientProfileContact = NonNullable<PatientDetail["contacts"]>[number];
type LegalStatusChecklistItem = {
  key: string;
  label: string;
  done: boolean;
};

type LiveRelationsState = {
  patientId: string;
  status: "loading" | "loaded" | "unavailable";
  items: RelationItem[];
};

function profileRecordString(record: Record<string, unknown>, key: string) {
  const value = record[key];
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

// The predicate lives in the model (the profile editor reads the scans too).
export { isPatientIdentityDocument };

function useLivePatientRelations(patientId: string): LiveRelationsState {
  const [state, setState] = useState<LiveRelationsState>({
    patientId,
    status: "loading",
    items: [],
  });

  useEffect(() => {
    let active = true;
    const load = () => {
      void fetchPatientRelations(patientId)
        .then((items) => {
          if (active) setState({ patientId, status: "loaded", items });
        })
        .catch(() => {
          if (active) setState({ patientId, status: "unavailable", items: [] });
        });
    };
    const handleRelationsUpdated = (event: Event) => {
      const updatedPatientId = (event as CustomEvent<{ patientId?: string }>).detail?.patientId;
      if (!updatedPatientId || updatedPatientId === patientId) load();
    };
    load();
    window.addEventListener(PATIENT_RELATIONS_UPDATED_EVENT, handleRelationsUpdated);

    return () => {
      active = false;
      window.removeEventListener(PATIENT_RELATIONS_UPDATED_EVENT, handleRelationsUpdated);
    };
  }, [patientId]);

  return state.patientId === patientId
    ? state
    : { patientId, status: "loading", items: [] };
}

/**
 * The specialisation catalogue, read only when the request names any: its
 * names are what the UI language shows («Allgemeinmedizin» stood in the RU
 * card although the catalogue has «Общая медицина», QA F-C7). Without access
 * the built-in names and the stored value stay.
 */
function useSpecializationCatalog(needed: boolean) {
  const [items, setItems] = useState<SpecializationLabelItem[]>([]);
  useEffect(() => {
    if (!needed) return;
    let active = true;
    void fetchSpecializations()
      .then((next) => {
        if (active) setItems(next);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [needed]);
  return items;
}

function intakeDiscoverySourceLabel(value: string | null, t: Translations) {
  if (!value) return null;
  const labels: Record<string, string> = {
    customer_referral: t.patient_profile_discovery_customer_referral,
    online: t.patient_profile_discovery_online,
    employee_referral: t.patient_profile_discovery_employee_referral,
    medical_referral: t.patient_profile_discovery_medical_referral,
    partner_referral: t.patient_profile_discovery_partner_referral,
    insurance_referral: t.patient_profile_discovery_insurance_referral,
    social_media: t.patient_profile_discovery_social_media,
    advertising: t.patient_profile_discovery_advertising,
    event: t.patient_profile_discovery_event,
    other: t.patient_profile_discovery_other,
  };
  return labels[value] ?? humanizeFunctionalLabel(value);
}

function intakeFlowDisplay(value: string | null, t: Translations) {
  if (!value) return null;
  const normalized = value.trim().toLowerCase().replace(/[\s-]+/g, "_");
  const german = t.lead_type_questionnaire === "Fragebogen";
  const labels: Record<string, string> = {
    eu: t.lead_option_location_eu,
    germany: t.lead_option_location_germany,
    eu_not_germany: t.lead_option_location_eu_not_germany,
    outside_eu: t.lead_option_location_outside_eu,
    medical: german ? "Medizinisch" : "Медицинский",
    contact: german ? "Kontaktformular" : "Контактная форма",
    standard: german ? "Standard" : "Стандартный",
  };
  return labels[normalized] ?? humanizeFunctionalLabel(value);
}

function selectedWorkTypeName(item: LeadOriginSelectedWorkType, lang: "de" | "ru") {
  const names = lang === "de"
    ? [item.nameDe, item.nameEn, item.nameRu, item.nameEs]
    : [item.nameRu, item.nameDe, item.nameEn, item.nameEs];
  return names.find((name) => name.trim()) ?? item.code;
}

function selectedWorkTypeNumber(value: number, lang: "de" | "ru") {
  return cachedNumberFormat(lang === "de" ? "de-DE" : "ru-RU", {
    minimumFractionDigits: 0,
    maximumFractionDigits: 2,
  }).format(value);
}

/** The price range of a work type, "250,00 – 1.000,00 €" (owner money format). */
function selectedWorkTypePriceRange(item: LeadOriginSelectedWorkType) {
  if (item.minPriceEur == null && item.maxPriceEur == null) return null;
  if (item.minPriceEur == null) return formatMoneyLabel(item.maxPriceEur);
  if (item.maxPriceEur == null) return formatMoneyLabel(item.minPriceEur);
  return formatMoneyRange(item.minPriceEur, item.maxPriceEur);
}

function ProfileDetailTile({
  label,
  value,
  done,
  children,
}: {
  label: ReactNode;
  value: ReactNode;
  done: boolean;
  children?: ReactNode;
}) {
  return (
    <article
      className={cn(
        "grid min-w-0 gap-2 border-b border-border/60 bg-card px-3 py-2 last:border-b-0 sm:grid-cols-[1.25rem_minmax(0,1fr)_auto] sm:items-center",
      )}
    >
      <div
        className={cn(
          "hidden size-5 shrink-0 items-center justify-center sm:flex",
          done ? "text-emerald-700" : "text-amber-700",
        )}
      >
        {children}
      </div>
      <p className="min-w-0 break-words text-sm font-medium leading-5 text-foreground">
        {label}
      </p>
      <div className="flex items-center justify-start sm:justify-end">
        <StatusChip tone={done ? "success" : "warning"}>
          {value}
        </StatusChip>
      </div>
    </article>
  );
}

function ProfileSummaryCard({
  icon,
  title,
  children,
  className,
  action,
}: {
  icon?: LucideIcon;
  title: ReactNode;
  children: ReactNode;
  className?: string;
  action?: ReactNode;
}) {
  return (
    <section className={cn("overflow-hidden rounded-lg border border-border/70 bg-card", className)}>
      <div className="flex min-w-0 items-center justify-between gap-3 border-b border-border/70 bg-muted/20 px-3.5 py-2.5">
        <div className="flex min-w-0 items-center gap-2">
          <h3 className="min-w-0 break-words text-[13px] font-semibold tracking-tight text-foreground"><SectionHeading icon={icon}>{title}</SectionHeading></h3>
        </div>
        {action ? <div className="shrink-0">{action}</div> : null}
      </div>
      <div className="divide-y divide-border/60">
        {children}
      </div>
    </section>
  );
}

function ProfileSummaryLine({
  label,
  value,
  onEdit,
  editLabel,
}: {
  label: ReactNode;
  value: ReactNode;
  onEdit?: () => void;
  editLabel?: string;
}) {
  return (
    <div
      className={cn(
        "group relative grid min-w-0 gap-1.5 px-3.5 py-2.5 sm:grid-cols-[minmax(10rem,0.4fr)_minmax(0,1fr)_auto] sm:items-center sm:gap-3",
        onEdit && "pr-12 pointer-coarse:pr-14 sm:pr-3.5",
      )}
    >
      <span className="min-w-0 break-words text-xs font-medium text-muted-foreground sm:text-[13px]">
        {label}
      </span>
      <span
        className={cn(
          "min-w-0 break-words text-sm font-medium leading-snug text-foreground",
          !onEdit && "sm:col-span-2",
        )}
      >
        {value}
      </span>
      {onEdit ? (
        <button
          type="button"
          onClick={onEdit}
          aria-label={editLabel}
          className="absolute right-2 top-1/2 inline-flex size-9 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground/70 opacity-0 transition hover:bg-muted hover:text-foreground focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring group-hover:opacity-100 group-focus-within:opacity-100 [@media(hover:none)]:opacity-100 pointer-coarse:opacity-100 pointer-coarse:size-11 lg:pointer-fine:size-6 sm:static sm:translate-y-0"
        >
          <Pencil className="size-3.5" />
        </button>
      ) : null}
    </div>
  );
}

function PatientEmergencyContactSummary({
  detail,
  fieldValue,
  formatDate,
  t,
}: {
  detail: PatientDetail;
  fieldValue: FieldValueFn;
  formatDate: DateFormatter;
  t: Translations;
}) {
  const { patientRelationTypeLabel } = usePatientDetailLabels();
  const { lang } = useLang();
  const liveRelations = useLivePatientRelations(detail.id);
  const emergencyRelations = liveRelations.items.filter((relation) => relation.is_emergency_contact);
  const hasStoredEmergencyContact = Boolean(
    detail.emergency_contact_name?.trim()
      || detail.emergency_contact_phone?.trim()
      || detail.emergency_contact_relation?.trim(),
  );

  if (liveRelations.status === "loaded" && emergencyRelations.length > 0) {
    return emergencyRelations.map((relation, index) => (
      <div key={relation.id} className={cn(index > 0 && "mt-2 border-t border-border pt-2")}>
        <ProfileSummaryLine
          label={t.patients_emergency_name}
          value={fieldValue(relation.related_display_name || relation.related_name, t.common_not_set)}
        />
        {relation.phone ? <ProfileSummaryLine label={t.patients_emergency_phone} value={relation.phone} /> : null}
        <ProfileSummaryLine
          label={t.patients_emergency_relation}
          value={patientRelationTypeLabel(relation.relation_type)}
        />
        {relation.birth_date ? (
          <ProfileSummaryLine label={t.patients_birth_date} value={formatDate(relation.birth_date)} />
        ) : null}
        {relationCitizenshipsLabel(relation, lang) ? (
          <ProfileSummaryLine label={t.patients_nationality} value={relationCitizenshipsLabel(relation, lang)} />
        ) : null}
        {relation.notes ? <ProfileSummaryLine label={t.patient_relation_notes} value={localizeRelationNotes(relation.notes, lang)} /> : null}
      </div>
    ));
  }

  if (hasStoredEmergencyContact) {
    return (
      <>
        <ProfileSummaryLine label={t.patients_emergency_name} value={fieldValue(detail.emergency_contact_name, t.common_not_set)} />
        <ProfileSummaryLine label={t.patients_emergency_phone} value={fieldValue(detail.emergency_contact_phone, t.common_not_set)} />
        <ProfileSummaryLine
          label={t.patients_emergency_relation}
          value={detail.emergency_contact_relation
            ? patientRelationTypeLabel(detail.emergency_contact_relation)
            : t.common_not_set}
        />
      </>
    );
  }

  if (liveRelations.status === "loading") {
    return (
      <div className="flex min-h-20 items-center justify-center text-muted-foreground">
        <LoaderCircle className="size-4 animate-spin" aria-label={t.common_loading} />
      </div>
    );
  }

  if (liveRelations.status === "loaded") {
    return <ProfileSummaryLine label={t.patients_emergency_name} value={t.common_not_set} />;
  }

  const leadOrigin = createPatientLeadOrigin(detail);
  const intakeContacts = leadOrigin.records("trusted_contacts");
  if (intakeContacts.length > 0) {
    return intakeContacts.map((contact, index) => {
      const contactId = profileRecordString(contact, "id") ?? `trusted-contact-${index + 1}`;
      const name = profileRecordString(contact, "name");
      const phone = profileRecordString(contact, "phone");
      const email = profileRecordString(contact, "email");
      const relation = profileRecordString(contact, "relation");
      const birthDate = profileRecordString(contact, "birth_date");
      const address = profileRecordString(contact, "address");
      return (
        <div key={contactId} className={cn(index > 0 && "mt-2 border-t border-border pt-2")}>
          <ProfileSummaryLine label={t.patients_emergency_name} value={fieldValue(name, t.common_not_set)} />
          {phone ? <ProfileSummaryLine label={t.patients_emergency_phone} value={phone} /> : null}
          {email ? <ProfileSummaryLine label={t.patient_profile_editor_email} value={email} /> : null}
          {relation ? (
            <ProfileSummaryLine
              label={t.patients_emergency_relation}
              value={patientRelationTypeLabel(relation)}
            />
          ) : null}
          {birthDate ? <ProfileSummaryLine label={t.patients_birth_date} value={formatDate(birthDate)} /> : null}
          {address ? <ProfileSummaryLine label={t.patient_profile_editor_address} value={address} /> : null}
        </div>
      );
    });
  }

  const intakeContact = leadOrigin.record("trusted_contact");
  const name = leadOrigin.string("trusted_contact_name") ?? profileRecordString(intakeContact, "name");
  const phone = leadOrigin.string("trusted_contact_phone") ?? profileRecordString(intakeContact, "phone");
  const email = leadOrigin.string("trusted_contact_email") ?? profileRecordString(intakeContact, "email");
  const relation = leadOrigin.string("trusted_contact_relation") ?? profileRecordString(intakeContact, "relation");
  const birthDate = leadOrigin.string("trusted_contact_birth_date") ?? profileRecordString(intakeContact, "birth_date");
  const address = leadOrigin.string("trusted_contact_address") ?? profileRecordString(intakeContact, "address");
  if (![name, phone, email, relation, birthDate, address].some(Boolean)) {
    return <ProfileSummaryLine label={t.patients_emergency_name} value={t.common_not_set} />;
  }

  return (
    <>
      <ProfileSummaryLine label={t.patients_emergency_name} value={fieldValue(name, t.common_not_set)} />
      {phone ? <ProfileSummaryLine label={t.patients_emergency_phone} value={phone} /> : null}
      {email ? <ProfileSummaryLine label={t.patient_profile_editor_email} value={email} /> : null}
      {relation ? (
        <ProfileSummaryLine label={t.patients_emergency_relation} value={patientRelationTypeLabel(relation)} />
      ) : null}
      {birthDate ? <ProfileSummaryLine label={t.patients_birth_date} value={formatDate(birthDate)} /> : null}
      {address ? <ProfileSummaryLine label={t.patient_profile_editor_address} value={address} /> : null}
    </>
  );
}

function ProfileActionCard({
  icon,
  title,
  disabled = false,
  busy = false,
  onClick,
}: {
  icon: LucideIcon;
  title: ReactNode;
  disabled?: boolean;
  busy?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      className="group grid w-full min-w-0 grid-cols-[minmax(0,1fr)_1.75rem] items-center gap-x-3 gap-y-1 rounded-lg border border-border bg-card px-3 py-2.5 text-left transition-colors hover:border-primary/40 hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/40 disabled:cursor-not-allowed disabled:opacity-60"
      onClick={onClick}
    >
      <SectionHeading icon={icon}>{title}</SectionHeading>
      <span className="col-start-2 row-start-1 flex size-5 items-center justify-center text-foreground">
        {busy ? (
          <LoaderCircle className="size-4 animate-spin" />
        ) : (
          <ArrowUpRight className="size-4 transition-transform duration-200 group-hover:-translate-y-0.5 group-hover:translate-x-0.5" />
        )}
      </span>
    </button>
  );
}

function ProfileRecordShell({
  children,
  aside,
}: {
  children: ReactNode;
  aside?: ReactNode;
}) {
  return (
    <article className="overflow-hidden rounded-lg border border-border/70 bg-card">
      <div className="grid gap-3 px-4 py-3 text-sm md:grid-cols-[minmax(0,1fr)_auto] md:items-start">
        <div className="min-w-0">{children}</div>
        {aside ? (
          <div className="flex shrink-0 justify-start md:min-w-[120px] md:justify-end">
            {aside}
          </div>
        ) : null}
      </div>
    </article>
  );
}

type PatientProfileTabProps = {
  profileControls: {
    canCreateTasks: boolean;
    canEditPatientProfile: boolean;
    /** Art. 18 restriction: the profile form stays closed, the server refuses its save. */
    profileLocked?: boolean;
    canExportPatientCompliance: boolean;
    canOpenComplianceWorkspace: boolean;
    canViewContracts: boolean;
    canViewDocuments: boolean;
    canViewInvoices: boolean;
    /** `leads.view`: the source lead opens as a link; otherwise it is plain text. */
    canViewLeads?: boolean;
    /**
     * `documents.manage`: with `canEditPatientProfile`, the paper signature
     * and the generator of DSGVO consent and the confidentiality release.
     */
    canManageDocuments?: boolean;
  };
  complianceExportBusy: boolean;
  detail: PatientDetail;
  fieldValue: FieldValueFn;
  formatDate: DateFormatter;
  genderLabel: (value: string | null | undefined, tr: Record<string, string>) => string;
  handleExportPatientCompliance: () => void | Promise<void>;
  id?: string;
  insuranceLabel: (value: string | null | undefined, tr: Record<string, string>) => string;
  l: LocalizeFn;
  legalStatus: PatientLegalStatus;
  legalStatusChecklist: LegalStatusChecklistItem[];
  legalStatusCompletion: {
    completed: number;
    total: number;
    ratio: number;
  };
  legalStatusSheetOpen: boolean;
  notesSheetOpen: boolean;
  onLegalStatusSheetOpenChange: ToggleHandler;
  onOpenTab: (tab: "orders" | "documents" | "contracts" | "invoices") => void;
  onNotesSheetOpenChange: ToggleHandler;
  openProfileEditor: (focus?: ProfileEditorFocus) => void;
  patientDetailStatusLabel: StatusLabelFn;
  reload: () => void;
  staffGo: (to: string) => void;
  t: Translations;
  tr: Record<string, string>;
};

function usePatientProfileTabContent({
  profileControls,
  complianceExportBusy,
  detail,
  fieldValue,
  formatDate,
  handleExportPatientCompliance,
  id,
  insuranceLabel,
  l,
  legalStatus,
  legalStatusChecklist,
  legalStatusCompletion,
  legalStatusSheetOpen,
  notesSheetOpen,
  onLegalStatusSheetOpenChange,
  onNotesSheetOpenChange,
  onOpenTab,
  openProfileEditor,
  patientDetailStatusLabel,
  reload,
  staffGo,
  t,
  tr,
}: PatientProfileTabProps) {
  const {
    knownLeadProgramServiceLabel,
    leadInsuranceCoverageLabel,
    leadLanguageLabel,
    leadLocationDetailedLabel,
    leadLocationLabel,
    leadMedicalRecordsLabel,
    leadPreferredLocationLabel,
    leadProgramServiceLabel,
    leadSourceLabel,
    leadTypeLabel,
    leadVisitTimingLabel,
  } = useLeadLabels();
  const { intakeDiscoverySourceLabel, intakeFlowDisplay } = useLanguageHelpers();
  // Country names follow a live language switch (React Compiler).
  const { lang } = useLang();
  const { user } = useAuth();
  const readsLinkedTasksOnly = user?.role === "ceo_assistant";
  const {
    canCreateTasks,
    canEditPatientProfile,
    profileLocked = false,
    canExportPatientCompliance,
    canOpenComplianceWorkspace,
    canViewContracts,
    canViewDocuments,
    canViewInvoices,
    canViewLeads = false,
    canManageDocuments = false,
  } = profileControls;
  const editAction = canEditPatientProfile && !profileLocked ? openProfileEditor : undefined;
  // A pencil opens the dialog at its own field (QA T6-12), not at the top.
  const editAt = (focus: ProfileEditorFocus) => (editAction ? () => editAction(focus) : undefined);
  // DSGVO consent and the confidentiality release follow signed documents
  // only (owner decision 2026-10-12): read-only, with the paper signature or
  // the generator for staff who may edit the card and manage its documents.
  const legalStatusEvidence = useMemo(
    () => normalizePatientLegalStatusEvidence(detail.legal_status_evidence, legalStatus),
    [detail.legal_status_evidence, legalStatus],
  );
  const canActOnLegalDocuments = canEditPatientProfile && canManageDocuments;
  // Why "compliance completed" is off after a revocation.
  const complianceNote = complianceRevocationNote(detail.legal_status);
  const complianceNoteText =
    complianceNote && !legalStatus.complianceCompleted
      ? complianceRevocationText(complianceNote, lang)
      : null;
  const [legalDocumentTemplateId, setLegalDocumentTemplateId] = useState<string | null>(null);
  const legalDocumentPatient = useMemo<DocumentPatientOption | undefined>(
    () =>
      id
        ? {
            id,
            patient_id: detail.patient_id,
            first_name: detail.first_name ?? undefined,
            last_name: detail.last_name ?? undefined,
            languages: detail.languages ?? undefined,
          }
        : undefined,
    [detail.first_name, detail.languages, detail.last_name, detail.patient_id, id],
  );
  const [identityDocumentsState, setIdentityDocumentsState] = useState<{
    patientId: string;
    documents: DocumentItem[] | null;
  }>({ patientId: id ?? "", documents: null });

  useEffect(() => {
    if (!id || !canViewDocuments) {
      setIdentityDocumentsState({ patientId: id ?? "", documents: [] });
      return;
    }
    let active = true;
    setIdentityDocumentsState({ patientId: id, documents: null });
    void apiFetch<DocumentItem[]>(`/patients/${id}/documents`)
      .then((documents) => {
        if (active) {
          setIdentityDocumentsState({
            patientId: id,
            documents: documents.filter(isPatientIdentityDocument),
          });
        }
      })
      .catch(() => {
        if (active) setIdentityDocumentsState({ patientId: id, documents: [] });
      });
    return () => {
      active = false;
    };
  }, [canViewDocuments, detail.updated_at, id]);

  const identityDocuments = identityDocumentsState.patientId === (id ?? "")
    ? identityDocumentsState.documents
    : null;

  function handleLegalStatusSheetOpenChange(open: boolean) {
    if (open) void loadPatientLegalStatusSheet();
    onLegalStatusSheetOpenChange(open);
  }

  function handleNotesSheetOpenChange(open: boolean) {
    if (open) void loadPatientNotesSheet();
    onNotesSheetOpenChange(open);
  }

  const leadOrigin = createPatientLeadOrigin(detail);
  const intakeSource = leadOrigin.string("source");
  const intakeSourceKind = leadOrigin.string("intake_source");
  const intakeFlow = leadOrigin.string("flow");
  const intakeLeadType = leadOrigin.string("lead_type") ?? leadIntakeTypeFromLead({
    lead_type: null,
    intake_source: intakeSourceKind,
    source: intakeSource,
    flow: intakeFlow,
  });
  const selectedProgram = leadOrigin.string("selected_program");
  const locationDetailed = leadOrigin.string("location_detailed");
  const location = leadOrigin.string("location");
  const preferredLocation = leadOrigin.string("preferred_location");
  const visitTiming = leadOrigin.string("visit_timing");
  const intakeMessage = leadOrigin.string("message");
  const primaryConcern = leadOrigin.string("primary_concern_text");
  const additionalConcerns = leadOrigin.string("additional_concerns");
  const internalNotes = leadOrigin.string("notes");
  const discoverySource = leadOrigin.string("discovery_source");
  const referrer = leadOrigin.string("referrer");
  const insuranceCoverage = leadOrigin.string("insurance_covers_germany");
  const medicalRecords = leadOrigin.string("has_medical_records");
  const requestedSpecialties = leadOrigin.strings("requested_specialties");
  const specializationCatalog = useSpecializationCatalog(requestedSpecialties.length > 0);
  const recordsInAcceptedLanguage = leadOrigin.boolean("records_in_accepted_language");
  const canTravel = leadOrigin.boolean("can_travel");
  const hasTravelDocuments = leadOrigin.boolean("has_travel_documents");
  const currentlyInTreatment = leadOrigin.boolean("currently_in_treatment");
  const hasTravelHealthRisk = leadOrigin.boolean("has_health_risk_for_travel");
  const wantsMembership = leadOrigin.boolean("wants_membership");
  const interpreterNeeded = leadOrigin.boolean("needs_interpreter");
  const emailConsent = leadOrigin.boolean("email_consent");
  const whatsappConsent = leadOrigin.boolean("whatsapp_consent");
  const automatedContactConsent = leadOrigin.boolean("consent_automated_contact");
  const healthcareConsent = leadOrigin.boolean("consent_healthcare");
  const privacyConsent = leadOrigin.boolean("consent_privacy_practices");
  // How each consent came (owner 2026-10-30): «на бумаге» only for the paper toggle, a consent
  // staff recorded in the client's form says so with the way the client gave it.
  const healthcareConsentWay = leadConsentWay(leadOrigin.value("consent_healthcare_way"));
  const privacyConsentWay = leadConsentWay(leadOrigin.value("consent_privacy_practices_way"));
  const consentOptOut = leadOrigin.boolean("consent_opt_out");
  const programDateFrom = leadOrigin.string("program_date_from")
    ?? (typeof leadOrigin.wizardState["program_date_from"] === "string" ? leadOrigin.wizardState["program_date_from"] : null);
  const programDateTo = leadOrigin.string("program_date_to")
    ?? (typeof leadOrigin.wizardState["program_date_to"] === "string" ? leadOrigin.wizardState["program_date_to"] : null);
  const profileLang = t.lead_type_questionnaire === "Fragebogen" ? "de" : "ru";
  const selectedWorkTypes = leadOrigin.selectedWorkTypes;
  const costEstimateAdditionalLanguage = leadOrigin.string("cost_estimate_additional_language");
  const requestedSpecialtiesValue = requestedSpecialties
    .map((value) => specializationLabelForValue(value, specializationCatalog, profileLang))
    .join(", ");
  const intakeSourceValue = [
    intakeSource ? leadSourceLabel(intakeSource, t) : null,
    intakeFlowDisplay(intakeFlow, t),
  ].filter(Boolean).join(" · ");
  const intakeLocationValue = [
    locationDetailed
      ? leadLocationDetailedLabel(locationDetailed, t)
      : location
        ? leadLocationLabel(location, t)
        : null,
    preferredLocation ? leadPreferredLocationLabel(preferredLocation, t) : null,
    visitTiming ? leadVisitTimingLabel(visitTiming, t) : null,
  ].filter(Boolean).join(" · ");
  const programPeriodValue = [
    programDateFrom ? formatDate(programDateFrom) : null,
    programDateTo ? formatDate(programDateTo) : null,
  ].filter(Boolean).join(" - ");
  const hasIntakeProfile = leadOrigin.hasData;
  const sourceLeadLabel = [
    leadOrigin.sourceLeadName,
    leadOrigin.sourceLeadDate ? formatDate(leadOrigin.sourceLeadDate) : null,
  ].filter(Boolean).join(" · ") || t.patient_profile_intake_open_lead;
  const booleanValue = (value: boolean | null) => (
    value == null ? t.common_not_set : value ? l("patients_yes") : l("patients_no")
  );
  /** «Есть · Записал сотрудник · лично» for a given consent with its way. */
  const consentValue = (value: boolean | null, way: LeadConsentWay | null) => {
    const wayLabel = value ? leadConsentWayLabel(way, (ru, de) => (profileLang === "de" ? de : ru)) : null;
    return wayLabel ? `${booleanValue(value)} · ${wayLabel}` : booleanValue(value);
  };
  // Groups the server leaves out for this role read "hidden", never "not set"
  // or a legal status that looks unstarted (QA B-14, 2026-10-11).
  const isHidden = (group: string) => patientFieldHidden(detail, group);
  const hiddenOr = (group: string, value: ReactNode) => (isHidden(group) ? t.access_hidden : value);
  // An ID card or a residence permit is not labelled "passport".
  const identityLabels = identityDocumentLabels(detail.id_document_type, lang, t);
  const legalStatusHidden = isHidden("legal_status");

  return (
    <div className="space-y-5 mt-4 min-h-[400px]">
      {/* The CEO assistant reads every task: it sees the patient's tasks without creating any here (concierge QA A F6). */}
      {(canCreateTasks || readsLinkedTasksOnly) && id ? (
        canCreateTasks ? (
          <WritableScope>
            <LinkedTasksSection
              patientId={id}
              patientName={[detail.first_name, detail.last_name].filter(Boolean).join(" ")}
              readOnly={false}
            />
          </WritableScope>
        ) : (
          <LinkedTasksSection
            patientId={id}
            patientName={[detail.first_name, detail.last_name].filter(Boolean).join(" ")}
            readOnly
          />
        )
      ) : null}

      <div className="space-y-3">
        <ProfileSummaryCard
          icon={ContactRound}
          title={t.patient_profile_personal_data}
        >
          <ProfileSummaryLine
            label={t.patients_nationality}
            value={hiddenOr("nationality", fieldValue(
              detail.citizenships?.length
                ? detail.citizenships.map((code) => countryNameForDisplay(code, lang)).join(", ")
                : nationalityNameForDisplay(detail.nationality, lang),
              t.common_not_set,
            ))}
            onEdit={editAt("citizenships")}
            editLabel={editPatientFieldLabel(t.patients_nationality, t.patient_profile_edit_field_aria)}
          />
          <ProfileSummaryLine
            label={t.patients_residence_country}
            value={hiddenOr("nationality", fieldValue(
              countryNameForDisplay(detail.residence_country, lang),
              t.common_not_set,
            ))}
            onEdit={editAt("residenceCountry")}
            editLabel={editPatientFieldLabel(t.patients_residence_country, t.patient_profile_edit_field_aria)}
          />
          <ProfileSummaryLine
            label={t.patients_languages}
            // Named as the language picker names them ("Немецкий (de)").
            value={hiddenOr("languages", fieldValue(
              detail.languages?.length
                ? detail.languages.map((code) => languageLabel(code, lang)).join(", ")
                : null,
              t.common_not_set,
            ))}
            onEdit={editAt("languages")}
            editLabel={editPatientFieldLabel(t.patients_languages, t.patient_profile_edit_field_aria)}
          />
          <ProfileSummaryLine
            label={t.patient_profile_functional_labels}
            value={hiddenOr(
              "functional_labels",
              detail.functional_labels?.length
                ? detail.functional_labels
                    .map((label) => humanizeFunctionalLabel(label))
                    .join(", ")
                : t.common_not_set,
            )}
            onEdit={editAt("functionalLabels")}
            editLabel={editPatientFieldLabel(t.patient_profile_functional_labels, t.patient_profile_edit_field_aria)}
          />
        </ProfileSummaryCard>

        <ProfileSummaryCard
          icon={Phone}
          title={t.patient_profile_contact}
        >
          {patientProfileContactRows(detail, t, l).map((contact) => (
            <ProfileSummaryLine
              key={contact.key}
              label={contact.label}
              value={(
                <span className="flex min-w-0 flex-col items-end gap-0.5">
                  <span>{hiddenOr(
                    contact.key === "phone_secondary" ? "contacts" : contact.key === "phone_primary" ? "phone" : contact.key,
                    fieldValue(contact.value, t.common_not_set),
                  )}</span>
                  <EmailDomainWarning
                    email={contact.value}
                    lang={lang}
                    enabled={contact.isEmail && !isHidden(contact.key)}
                    className="text-right text-[11px] leading-4"
                  />
                  {contact.note ? (
                    <span className="break-words text-[11px] font-normal leading-4 text-muted-foreground">
                      {contact.note}
                    </span>
                  ) : null}
                </span>
              )}
              onEdit={editAt("contacts")}
              editLabel={editPatientFieldLabel(String(contact.label), t.patient_profile_edit_field_aria)}
            />
          ))}
        </ProfileSummaryCard>

        <ProfileSummaryCard
          icon={ShieldCheck}
          title={t.patient_profile_insurance_and_payer}
        >
          <ProfileSummaryLine
            label={t.patients_insurance_type}
            value={hiddenOr("insurance", insuranceLabel(detail.insurance_type, tr))}
            onEdit={editAt("insuranceType")}
            editLabel={editPatientFieldLabel(t.patients_insurance_type, t.patient_profile_edit_field_aria)}
          />
          <ProfileSummaryLine
            label={t.patients_insurance_provider}
            value={hiddenOr("insurance", fieldValue(detail.insurance_provider, t.common_not_set))}
            onEdit={editAt("insuranceProvider")}
            editLabel={editPatientFieldLabel(t.patients_insurance_provider, t.patient_profile_edit_field_aria)}
          />
          <ProfileSummaryLine
            label={t.patients_insurance_number}
            value={isHidden("insurance_number")
              ? t.access_hidden
              : hiddenOr("insurance", fieldValue(detail.insurance_number, t.common_not_set))}
            onEdit={editAt("insuranceNumber")}
            editLabel={editPatientFieldLabel(t.patients_insurance_number, t.patient_profile_edit_field_aria)}
          />
        </ProfileSummaryCard>

        {canViewInvoices && id ? (
          <PatientPayerSummaryCard patientId={id} staffGo={staffGo} reloadKey={detail} />
        ) : null}

        {id && canReadPatientConsentChoices(user?.role) ? <PatientConsentChoicesCard patientId={id} /> : null}

        <ProfileSummaryCard
          icon={MapPin}
          title={t.patient_profile_address}
        >
          <ProfileSummaryLine
            label={t.patients_address_supplement}
            value={hiddenOr("address", fieldValue(detail.address_supplement, t.common_not_set))}
            onEdit={editAt("addressSupplement")}
            editLabel={editPatientFieldLabel(t.patients_address_supplement, t.patient_profile_edit_field_aria)}
          />
          <ProfileSummaryLine
            label={t.patients_address_street}
            value={hiddenOr("address", fieldValue(detail.address_street, t.common_not_set))}
            onEdit={editAt("addressStreet")}
            editLabel={editPatientFieldLabel(t.patients_address_street, t.patient_profile_edit_field_aria)}
          />
          <ProfileSummaryLine
            label={t.patients_address_city}
            value={hiddenOr("address", fieldValue(detail.address_city, t.common_not_set))}
            onEdit={editAt("addressCity")}
            editLabel={editPatientFieldLabel(t.patients_address_city, t.patient_profile_edit_field_aria)}
          />
          <ProfileSummaryLine
            label={t.patients_address_zip}
            value={hiddenOr("address", fieldValue(detail.address_zip, t.common_not_set))}
            onEdit={editAt("addressZip")}
            editLabel={editPatientFieldLabel(t.patients_address_zip, t.patient_profile_edit_field_aria)}
          />
          <ProfileSummaryLine
            label={t.patients_address_country}
            value={hiddenOr("address", fieldValue(
              countryNameForDisplay(detail.address_country, lang),
              t.common_not_set,
            ))}
            onEdit={editAt("addressCountry")}
            editLabel={editPatientFieldLabel(t.patients_address_country, t.patient_profile_edit_field_aria)}
          />
        </ProfileSummaryCard>

        <ProfileSummaryCard
          icon={PhoneCall}
          title={t.patient_profile_emergency_contact}
        >
          {isHidden("emergency_contact") ? (
            <ProfileSummaryLine label={t.patient_profile_emergency_contact} value={t.access_hidden} />
          ) : (
            <PatientEmergencyContactSummary
              detail={detail}
              fieldValue={fieldValue}
              formatDate={formatDate}
              t={t}
            />
          )}
        </ProfileSummaryCard>

        {hasIntakeProfile ? (
          <ProfileSummaryCard
            icon={ClipboardList}
            title={t.patient_profile_intake_data}
            action={leadOrigin.sourceLeadId && canViewLeads ? (
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                title={t.patient_profile_intake_open_lead}
                aria-label={t.patient_profile_intake_open_lead}
                onClick={() => staffGo(`/leads?lead=${encodeURIComponent(leadOrigin.sourceLeadId ?? "")}`)}
              >
                <ArrowUpRight className="size-3.5" />
              </Button>
            ) : null}
          >
            <ProfileSummaryLine
              label={t.patient_profile_intake_lead_type}
              value={fieldValue(leadTypeLabel(intakeLeadType, t), t.common_not_set)}
            />
            {leadOrigin.sourceLeadId ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_lead_id}
                value={canViewLeads ? (
                  <button
                    type="button"
                    className="max-w-full break-words text-right text-[var(--brand)] underline-offset-2 hover:underline"
                    title={t.patient_profile_intake_open_lead}
                    onClick={() => staffGo(`/leads?lead=${encodeURIComponent(leadOrigin.sourceLeadId ?? "")}`)}
                  >
                    {sourceLeadLabel}
                  </button>
                ) : sourceLeadLabel}
              />
            ) : null}
            <ProfileSummaryLine
              label={t.patient_profile_intake_source}
              value={fieldValue(intakeSourceValue, t.common_not_set)}
            />
            {leadOrigin.string("submitted_at") ? (
              <ProfileSummaryLine
                label={t.lead_submitted_at}
                value={formatDate(leadOrigin.string("submitted_at"))}
              />
            ) : null}
            {primaryConcern ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_primary_concern}
                value={primaryConcern}
              />
            ) : null}
            {additionalConcerns ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_additional_concerns}
                value={additionalConcerns}
              />
            ) : null}
            {requestedSpecialtiesValue ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_specialties}
                value={requestedSpecialtiesValue}
              />
            ) : null}
            {selectedProgram ? (
              <ProfileSummaryLine
                label={t.lead_selected_program}
                value={leadProgramServiceLabel(selectedProgram, t)}
              />
            ) : null}
            {programPeriodValue ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_program_period}
                value={programPeriodValue}
              />
            ) : null}
            <ProfileSummaryLine
              label={t.patient_profile_intake_location}
              value={fieldValue(intakeLocationValue, t.common_not_set)}
            />
            <ProfileSummaryLine
              label={t.patient_profile_intake_interpreter}
              value={interpreterNeeded == null ? t.common_not_set : interpreterNeeded ? l("patients_yes") : l("patients_no")}
            />
            <ProfileSummaryLine
              label={t.patient_profile_intake_message}
              value={fieldValue(intakeMessage, t.common_not_set)}
            />
            {internalNotes ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_internal_notes}
                value={internalNotes}
              />
            ) : null}
            {discoverySource ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_discovery}
                value={fieldValue(intakeDiscoverySourceLabel(discoverySource, t), t.common_not_set)}
              />
            ) : null}
            {referrer ? (
              <ProfileSummaryLine label={t.patient_profile_intake_referrer} value={referrer} />
            ) : null}
            {insuranceCoverage ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_insurance_coverage}
                value={leadInsuranceCoverageLabel(insuranceCoverage, t)}
              />
            ) : null}
            {medicalRecords ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_medical_records}
                value={leadMedicalRecordsLabel(medicalRecords, t)}
              />
            ) : null}
            {recordsInAcceptedLanguage != null ? (
              <ProfileSummaryLine
                label={t.patient_profile_intake_records_language}
                value={booleanValue(recordsInAcceptedLanguage)}
              />
            ) : null}
            {canTravel != null ? (
              <ProfileSummaryLine label={t.patient_profile_intake_can_travel} value={booleanValue(canTravel)} />
            ) : null}
            {hasTravelDocuments != null ? (
              <ProfileSummaryLine label={t.patient_profile_intake_travel_documents} value={booleanValue(hasTravelDocuments)} />
            ) : null}
            {currentlyInTreatment != null ? (
              <ProfileSummaryLine label={t.patient_profile_intake_current_treatment} value={booleanValue(currentlyInTreatment)} />
            ) : null}
            {hasTravelHealthRisk != null ? (
              <ProfileSummaryLine label={t.patient_profile_intake_travel_risk} value={booleanValue(hasTravelHealthRisk)} />
            ) : null}
            {wantsMembership != null ? (
              <ProfileSummaryLine label={t.patient_profile_intake_membership} value={booleanValue(wantsMembership)} />
            ) : null}
            {emailConsent != null ? (
              <ProfileSummaryLine label={t.lead_email_consent} value={booleanValue(emailConsent)} />
            ) : null}
            {whatsappConsent != null ? (
              <ProfileSummaryLine label={t.lead_whatsapp_consent} value={booleanValue(whatsappConsent)} />
            ) : null}
            {automatedContactConsent != null ? (
              <ProfileSummaryLine label={t.lead_consent_automated_contact} value={booleanValue(automatedContactConsent)} />
            ) : null}
            {healthcareConsent != null ? (
              <ProfileSummaryLine label={t.lead_consent_healthcare} value={consentValue(healthcareConsent, healthcareConsentWay)} />
            ) : null}
            {privacyConsent != null ? (
              <ProfileSummaryLine
                // «(на бумаге)» only for the wizard's paper toggle (owner 2026-10-30).
                label={privacyConsentWay?.via === "paper"
                  ? t.lead_consent_privacy_practices
                  : profileLang === "de" ? "Einwilligung zur Bearbeitung der Anfrage" : "Согласие на обработку запроса"}
                value={consentValue(privacyConsent, privacyConsentWay?.via === "paper" ? null : privacyConsentWay)}
              />
            ) : null}
            {consentOptOut != null ? (
              <ProfileSummaryLine label={t.lead_consent_opt_out} value={booleanValue(consentOptOut)} />
            ) : null}
            {selectedWorkTypes.length > 0
            || leadOrigin.serviceRequests.length > 0
            || costEstimateAdditionalLanguage ? (
              <div className="mt-2 border-t border-border pt-2 md:col-span-2">
                <p className="px-2 pb-1 text-[11px] font-medium text-muted-foreground">
                  {t.patient_profile_intake_services}
                </p>
                {costEstimateAdditionalLanguage ? (
                  <ProfileSummaryLine
                    label={profileLang === "de" ? "Zusätzliche Sprache" : "Дополнительный язык"}
                    value={leadLanguageLabel(costEstimateAdditionalLanguage, t)}
                  />
                ) : null}
                {selectedWorkTypes.length > 0 ? (
                  <div className="mt-1">
                    <p className="px-2 pb-1 text-[11px] font-medium text-muted-foreground">
                      {profileLang === "de" ? "Ausgewählte Leistungsarten" : "Выбранные виды работ"}
                    </p>
                    <div className="overflow-hidden rounded-md border border-border/60 bg-card">
                      {selectedWorkTypes.map((workType) => {
                        const priceRange = selectedWorkTypePriceRange(workType);
                        return (
                          <article
                            key={workType.id}
                            className="grid min-w-0 gap-1.5 border-b border-border/60 px-3 py-2.5 last:border-b-0 sm:grid-cols-[minmax(0,1fr)_auto_auto] sm:items-center sm:gap-4"
                          >
                            <p className="min-w-0 break-words text-sm font-semibold leading-5 text-foreground">
                              {selectedWorkTypeName(workType, profileLang)}
                            </p>
                            <span className="text-xs text-muted-foreground">
                              {workType.durationHours != null
                                ? `${profileLang === "de" ? "Dauer" : "Длительность"}: ${selectedWorkTypeNumber(workType.durationHours, profileLang)} ${profileLang === "de" ? "Std." : "ч"}`
                                : "—"}
                            </span>
                            <span className="font-mono text-xs font-medium tabular-nums text-foreground">
                              {priceRange ?? "—"}
                            </span>
                          </article>
                        );
                      })}
                    </div>
                  </div>
                ) : null}
                {leadOrigin.serviceRequests.length > 0 ? (
                  <div className="mt-1 divide-y divide-border/60">
                    {leadOrigin.serviceRequests.map((service) => (
                      <ProfileSummaryLine
                        key={service.value}
                        label={knownLeadProgramServiceLabel(service.value, t) ?? leadProgramServiceLabel(service.value, t)}
                        value={service.comment ?? t.patient_profile_intake_service_requested}
                      />
                    ))}
                  </div>
                ) : null}
              </div>
            ) : null}
          </ProfileSummaryCard>
        ) : null}

        <ProfileSummaryCard icon={IdCard} title={identityLabels.title}>
          {canViewDocuments ? (
            <ProfileSummaryLine
              label={l("required_doc_passport_scan")}
              // A role the passport is hidden from (the interpreter) reads
              // "Hidden", not "not set": the scans exist but are closed to it
              // (QA 2026-10-12 B2-13).
              value={isHidden("passport") ? t.access_hidden : identityDocuments == null ? (
                <LoaderCircle className="size-4 animate-spin text-muted-foreground" aria-label={t.common_loading} />
              ) : identityDocuments.length > 0 ? (
                <button
                  type="button"
                  className="inline-flex max-w-full items-center gap-2 text-left text-[var(--brand)] underline-offset-2 hover:underline"
                  title={identityDocuments[0]?.filename}
                  onClick={() => onOpenTab("documents")}
                >
                  <FileText className="size-4 shrink-0" />
                  <span className="truncate">{identityDocuments[0]?.filename}</span>
                  {identityDocuments.length > 1 ? (
                    <Badge variant="outline" className="h-5 rounded-full px-1.5 text-[10px]">
                      +{identityDocuments.length - 1}
                    </Badge>
                  ) : null}
                </button>
              ) : (
                t.common_not_set
              )}
            />
          ) : null}
          {/* The document read from the scan at the lead (type, authority,
              country, issue date) next to its number and validity. */}
          {detail.id_document_type ? (
            <ProfileSummaryLine
              label={lang === "de" ? "Dokumentart" : "Вид документа"}
              value={hiddenOr("passport", idDocumentTypeLabel(detail.id_document_type, lang === "de" ? (_ru, de) => de : (ru) => ru))}
            />
          ) : null}
          <ProfileSummaryLine
            label={identityLabels.number}
            value={hiddenOr("passport", fieldValue(detail.passport_number, t.common_not_set))}
          />
          {detail.id_issuing_authority ? (
            <ProfileSummaryLine
              label={lang === "de" ? "Ausstellende Behörde" : "Кем выдан"}
              value={hiddenOr("passport", detail.id_issuing_authority)}
            />
          ) : null}
          {detail.id_issuing_country ? (
            <ProfileSummaryLine
              label={lang === "de" ? "Ausstellungsstaat" : "Страна выдачи"}
              value={hiddenOr("passport", countryNameForDisplay(detail.id_issuing_country, lang) || detail.id_issuing_country)}
            />
          ) : null}
          {detail.id_issued_on ? (
            <ProfileSummaryLine
              label={lang === "de" ? "Ausstellungsdatum" : "Дата выдачи"}
              value={hiddenOr("passport", formatDate(detail.id_issued_on))}
            />
          ) : null}
          <ProfileSummaryLine
            label={t.patient_profile_editor_passport_expiry}
            value={
              isHidden("passport") ? t.access_hidden : detail.passport_expiry ? (
                <span className="inline-flex flex-wrap items-center justify-end gap-2">
                  <span>{formatDate(detail.passport_expiry)}</span>
                  {detail.passport_status === "expired" ||
                  detail.passport_status === "expiring" ? (
                    <span
                      className={cn(
                        "inline-flex items-center rounded-full border px-2 py-0.5 text-[10.5px] font-semibold",
                        detail.passport_status === "expired"
                          ? "border-rose-200 bg-rose-50 text-rose-700"
                          : "border-amber-200 bg-amber-50 text-amber-700",
                      )}
                    >
                      {detail.passport_status === "expired"
                        ? identityLabels.expired
                        : identityLabels.expiring}
                    </span>
                  ) : null}
                </span>
              ) : (
                t.common_not_set
              )
            }
          />
        </ProfileSummaryCard>
      </div>

      <PatientFormSection
        icon={Scale}
        className="patient-legal-section overflow-hidden"
        title={t.patients_legal_status}
        accessory={legalStatusHidden ? null : (
          <div className="flex flex-wrap items-center gap-2">
            <LegalStatusPill status={legalStatus} />
            {canEditPatientProfile && !profileLocked ? (
              <Button type="button" size="sm" className="h-8 rounded-lg gap-1.5" onClick={() => handleLegalStatusSheetOpenChange(true)}>
                <Pencil className="size-3.5" />
                {t.patient_profile_update_status}
              </Button>
            ) : null}
          </div>
        )}
      >
        {legalStatusHidden ? (
          <p className="rounded-lg border border-border/70 bg-card px-3 py-2.5 text-sm text-muted-foreground">
            {t.access_hidden}
          </p>
        ) : <>
        {patientHasDemoOnboarding(detail.legal_status) ? (
          <Banner tone="warning">
            <div data-testid="patient-demo-onboarding">
              <p className="font-medium">{lang === "de" ? "DEV · Aufnahme mit DEMO-Unterschriften abgeschlossen" : "DEV · Оформление завершено с DEMO-подписями"}</p>
            </div>
          </Banner>
        ) : null}
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2" data-testid="patient-legal-summary">
          {[
            {
              icon: ShieldCheck,
              label: t.patient_profile_contract_status,
              value: patientDetailStatusLabel(legalStatus.contractStatus),
              tone: (legalStatus.contractStatus === "signed" ? "success" : "warning") as StatusChipTone,
              iconClass: legalStatus.contractStatus === "signed"
                ? "text-emerald-700"
                : "text-amber-700",
            },
            {
              icon: CheckCircle2,
              label: t.patient_profile_done,
              value: `${legalStatusCompletion.completed}/${legalStatusCompletion.total}`,
              tone: (legalStatusCompletion.completed === legalStatusCompletion.total ? "success" : "warning") as StatusChipTone,
              iconClass: legalStatusCompletion.completed === legalStatusCompletion.total
                ? "text-emerald-700"
                : "text-amber-700",
            },
            {
              icon: ClipboardCheck,
              label: l("patients_compliance"),
              value: legalStatus.complianceCompleted ? t.common_completed : t.common_pending,
              tone: (legalStatus.complianceCompleted ? "success" : "warning") as StatusChipTone,
              iconClass: legalStatus.complianceCompleted
                ? "text-emerald-700"
                : "text-amber-700",
            },
            {
              icon: NotebookText,
              label: t.patient_profile_notes,
              value: legalStatus.notes ? l("patients_yes") : l("patients_no"),
              tone: "neutral" as StatusChipTone,
              iconClass: "text-muted-foreground",
            },
          ].map((metric) => {
            const Icon = metric.icon;
            return (
              <div
                key={String(metric.label)}
                className="flex min-w-0 max-w-full flex-wrap items-center gap-1.5"
              >
                <div className="flex min-w-0 items-center gap-1.5">
                  <Icon className={cn("size-4 shrink-0", metric.iconClass)} aria-hidden="true" />
                  <span className="min-w-0 break-words text-[13px] font-medium text-muted-foreground">{metric.label}</span>
                </div>
                <StatusChip tone={metric.tone}>{metric.value}</StatusChip>
              </div>
            );
          })}
        </div>

        <div className="overflow-hidden rounded-xl border border-border bg-card">
          {legalStatusChecklist.map((item) => {
            const documentBound = DOCUMENT_BOUND_LEGAL_STATUS_ITEMS.find(
              (entry) => entry.checklistKey === item.key,
            );
            if (documentBound) {
              return (
                <LegalStatusDocumentItem
                  key={item.key}
                  kind={documentBound.kind}
                  label={item.label}
                  evidence={legalStatusEvidence[documentBound.kind]}
                  lang={lang}
                  canAct={canActOnLegalDocuments}
                  onCreateDocument={setLegalDocumentTemplateId}
                  onSigned={reload}
                />
              );
            }
            return (
              <ProfileDetailTile
                key={item.key}
                label={
                  item.key === "compliance" && complianceNoteText ? (
                    <span className="space-y-0.5">
                      <span className="block">{item.label}</span>
                      <span
                        className="block text-xs font-normal text-muted-foreground"
                        data-testid="legal-status-compliance-note"
                      >
                        {complianceNoteText}
                      </span>
                    </span>
                  ) : (
                    item.label
                  )
                }
                value={item.done ? t.common_completed : t.common_pending}
                done={item.done}
              >
                {item.done ? (
                  <CheckCircle2 className="size-4" />
                ) : (
                  <AlertTriangle className="size-4" />
                )}
              </ProfileDetailTile>
            );
          })}
        </div>
        {id && canActOnLegalDocuments && legalDocumentTemplateId ? (
          <Suspense fallback={null}>
            <LazyPatientDocumentGenerateDialog
              open
              patientId={id}
              patient={legalDocumentPatient}
              initialTemplateId={legalDocumentTemplateId}
              onOpenChange={(open) => {
                if (!open) setLegalDocumentTemplateId(null);
              }}
              onGenerated={reload}
            />
          </Suspense>
        ) : null}

        {legalStatus.notes ? (
          <ProfileRecordShell
            aside={
              <Badge variant="outline" className="rounded-full border-sky-200 bg-sky-50 text-sky-700">
                {t.patient_profile_notes}
              </Badge>
            }
          >
            <p className="whitespace-pre-wrap text-sm leading-6 text-foreground">
              {legalStatus.notes}
            </p>
          </ProfileRecordShell>
        ) : null}
        </>}

        <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
          {canCreateTasks && id ? (
            <ProfileActionCard
              icon={ListTodo}
              title={l("patients_create_task_for_this_patient")}
              onClick={() => window.dispatchEvent(new CustomEvent(OPEN_PATIENT_TASK_CREATOR_EVENT, { detail: { patientId: id } }))}
            />
          ) : null}
          {canExportPatientCompliance ? (
            <ProfileActionCard
              icon={FileDown}
              title={t.patient_profile_dsgvo_export}
              disabled={complianceExportBusy}
              busy={complianceExportBusy}
              onClick={() => void handleExportPatientCompliance()}
            />
          ) : null}
          {canOpenComplianceWorkspace ? (
            <ProfileActionCard
              icon={ShieldCheck}
              title={t.patient_profile_open_dsgvo_workspace}
              onClick={() => window.open(`/admin/compliance?patient=${id}`, "_blank", "noopener,noreferrer")}
            />
          ) : null}
          {canViewDocuments ? (
            <ProfileActionCard
              icon={FolderOpen}
              title={t.patient_profile_open_documents}
              onClick={() => onOpenTab("documents")}
            />
          ) : null}
          {canViewContracts ? (
            <ProfileActionCard
              icon={FileSignature}
              title={t.patient_profile_open_contracts}
              onClick={() => onOpenTab("contracts")}
            />
          ) : null}
          {canViewInvoices ? (
            <ProfileActionCard
              icon={ReceiptText}
              title={t.patient_profile_open_invoices}
              onClick={() => onOpenTab("invoices")}
            />
          ) : null}
        </div>
      </PatientFormSection>

      {id && canEditPatientProfile && legalStatusSheetOpen ? (
        <Suspense fallback={null}>
          <LazyPatientLegalStatusSheet
            patientId={id}
            initial={legalStatus}
            evidence={legalStatusEvidence}
            complianceNote={complianceNote}
            open={legalStatusSheetOpen}
            onOpenChange={handleLegalStatusSheetOpenChange}
            onSaved={reload}
          />
        </Suspense>
      ) : null}


      <PatientFormSection
        icon={NotebookPen}
        className="overflow-hidden shadow-xs"
        title={t.patients_notes}
        accessory={
          canEditPatientProfile && !profileLocked ? (
            <Button
              type="button"
              size="sm"
              className="h-8 rounded-lg gap-1.5"
              onClick={() => handleNotesSheetOpenChange(true)}
            >
              {detail.notes ? <Pencil className="size-3.5" /> : <Plus className="size-3.5" />}
              {detail.notes ? t.patient_profile_edit : t.patient_profile_add}
            </Button>
          ) : null
        }
      >
        <div className="rounded-lg bg-muted/40 px-3 py-3">
          {isHidden("notes") ? (
            <p className="text-sm text-muted-foreground">{t.access_hidden}</p>
          ) : detail.notes ? (
            <p className="text-sm text-foreground whitespace-pre-wrap">{detail.notes}</p>
          ) : (
            <p className="text-sm text-muted-foreground">
              {t.patient_profile_no_notes_yet}
            </p>
          )}
        </div>
      </PatientFormSection>
      {id && canEditPatientProfile && notesSheetOpen ? (
        <Suspense fallback={null}>
          <LazyPatientNotesSheet
            patientId={id}
            initial={detail.notes ?? ""}
            open={notesSheetOpen}
            onOpenChange={handleNotesSheetOpenChange}
            onSaved={reload}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

export function PatientProfileTab(...args: Parameters<typeof usePatientProfileTabContent>) {
  return usePatientProfileTabContent(...args);
}

function editPatientFieldLabel(label: string, template: string) {
  return template.replace("{label}", label);
}

function patientContactTypeLabel(type: PatientProfileContact["contact_type"], l: LocalizeFn) {
  switch (type) {
    case "work":
      return l("providers_contact_type_work");
    case "other":
      return l("providers_contact_type_other");
    case "private":
    default:
      return l("providers_contact_type_private");
  }
}

function patientProfileContactRows(
  detail: PatientDetail,
  t: Translations,
  l: LocalizeFn,
) {
  const contacts = (detail.contacts ?? []).filter((contact) => contact.value.trim());
  if (contacts.length > 0) {
    return contacts.map((contact, index) => {
      const noteParts = (contact.notes ?? "")
        .split(";")
        .map((part) => part.trim())
        .filter(Boolean);
      const isWhatsApp = noteParts.includes("WhatsApp");
      const consentGranted = noteParts.includes("Questionnaire contact consent: granted");
      const consentDeclined = noteParts.includes("Questionnaire contact consent: declined");
      const retainedNotes = noteParts.filter((part) => ![
        "WhatsApp",
        "Questionnaire contact consent: granted",
        "Questionnaire contact consent: declined",
        "Mobile",
        "Home",
        "Work",
        "Other",
      ].includes(part));
      const kindLabel = isWhatsApp
        ? "WhatsApp"
        : contact.contact_kind === "email"
          ? t.field_email
          : t.field_phone;
      const typeLabel = patientContactTypeLabel(contact.contact_type, l);
      const primaryLabel = contact.is_primary ? ` · ${l("providers_contact_primary")}` : "";
      const consentLabel = consentGranted
        ? t.patient_profile_contact_consent_granted
        : consentDeclined
          ? t.patient_profile_contact_consent_declined
          : null;
      return {
        key: contact.id ?? `${contact.contact_kind}-${index}-${contact.value}`,
        label: `${kindLabel} · ${typeLabel}${primaryLabel}`,
        value: contact.value,
        isEmail: !isWhatsApp && contact.contact_kind === "email",
        note: [consentLabel, ...retainedNotes].filter(Boolean).join(" · ") || null,
      };
    });
  }

  return [
    {
      key: "phone_primary",
      label: t.patients_phone_primary,
      value: detail.phone_primary,
      isEmail: false,
      note: null,
    },
    {
      key: "phone_secondary",
      label: t.patients_phone_secondary,
      value: detail.phone_secondary,
      isEmail: false,
      note: null,
    },
    {
      key: "email",
      label: t.patients_email,
      value: detail.email,
      isEmail: true,
      note: null,
    },
  ];
}

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  intakeDiscoverySourceLabel,
  intakeFlowDisplay,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
