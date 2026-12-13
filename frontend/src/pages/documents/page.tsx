import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { HeadingMarker, SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  cloneElement,
  isValidElement,
  startTransition,
  useDeferredValue,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type DragEvent,
  type FormEvent,
  type ReactElement,
  type ReactNode,
} from "react";
import { PatientConsentEmbeddedEditor, printsConsentChoice, type ConsentEditorHandle } from "@/pages/patients/ui/sections/patient-consent-embedded-editor";
import { createPortal, flushSync } from "react-dom";
import { useLocation, useParams, useSearchParams } from "react-router-dom";
import {
  History,
  Inbox,
  ListFilter,
  ListTodo,
  CircleCheck,
  CircleX,
  ScanText,
  Tags,
  Link2,
  FileSearch,
  ArrowUpRight,
  Blocks,
  BookPlus,
  CalendarClock,
  ChevronDown,
  CircleAlert,
  ContactRound,
  Download,
  Eye,
  FileClock,
  FileOutput,
  FilePenLine,
  FileText,
  FileUp,
  FolderInput,
  UserRoundCheck,
  FolderPlus,
  Languages,
  Layers2,
  LayoutTemplate,
  ListChecks,
  ListTree,
  LoaderCircle,
  MessageSquare,
  MoreHorizontal,
  NotebookPen,
  RefreshCw,
  RotateCcw,
  ScanLine,
  Search,
  Send,
  Share2,
  SlidersHorizontal,
  TextQuote,
  Trash2,
  Undo2,
  Upload,
  X,
  type LucideIcon,
} from "lucide-react";

import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { createDocumentPreviewColumn } from "@/components/data-table/document-preview-column";
import { splitTranslationTree } from "@/components/data-table/document-translation-tree";
import type { ColumnDef } from "@/components/data-table/types";
import { DocumentsGrid } from "@/components/documents-grid";
import {
  isPatientConsentFormRow,
  parseSignatureStateFilter,
  signatureStateFilterOptions,
} from "./model/document-versions";
import {
  canChangePatientConsents,
  PatientConsentChangeHost,
  PatientConsentChangeRowButton,
} from "@/pages/patients/ui/sections/patient-consent-choices";
import {
  localizeDocumentCategory,
  localizeDocumentCode,
} from "@/lib/required-document-labels";
import {
  DOCUMENT_BINDING_FIELDS,
  documentTemplateUsesOrderServices,
  enhancedDueDiligenceBindingDefaults,
  formatCostEstimateGenerationError,
  formatDocumentGenerationError,
  formatEnhancedDueDiligenceError,
  hydrateDocumentBindings,
  isDesignedAgencyDocumentTemplate,
  isFixedLegalDocumentTemplate,
  isLeadOnlyDocumentTemplate,
  isTemplateForPatientAge,
  keepPatientPartyBindings,
  patientPartyBindingDefaults,
  validateEnhancedDueDiligenceBindings,
} from "@/pages/documents/model/document-bindings";
import { localizeTextBlock } from "@/pages/documents/model/text-block-labels";
import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import {
  EmptyCell,
  PageHeader,
  StatusBadge,
  TabLoader,
  checkboxClass,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  tokens,
  type StatusTone,
} from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { FilePicker } from "@/components/ui/file-picker";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { LANGUAGE_OPTIONS } from "@/components/ui/language-multi-select";
import {
  Sheet,
  SheetContent,
} from "@/components/ui/sheet";
import { ApiRequestError, clearApiCache } from "@/lib/api";
import { recordLoadErrorText } from "@/lib/section-load-error";
import { appDateKey, dateKeyToDate, formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { ReadOnlyScope } from "@/components/read-only-scope";
import {
  formatUnknownValue,
  getLang,
  t as translateCatalog,
  uiText,
  useLang,
  type Lang,
  useLanguageBound,
} from "@/lib/i18n";
import { pluralWord, type PluralWords } from "@/lib/i18n/plural";
import { formatDocumentSourceLabel } from "@/lib/document-source-labels";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { PatientDocumentsPage } from "@/pages/patients/portal-documents-page";
import { cn } from "@/lib/utils";
import { useProviderTaxonomyNodes } from "@/pages/providers/data/use-provider-taxonomy-nodes";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import {
  sensitivityBadge,
  statusBadge,
  translationStatusBadge,
  visibilityBadge,
} from "./appearance/status-appearance";
import {
  confirmDocumentShare,
  createBulkDocumentShares,
  createDocumentShare,
  createDocumentPreviewObjectUrl,
  createTranslationRequest,
  deleteStoredDocumentFile,
  downloadDocumentFile,
  fetchDocument,
  fetchDocumentDetailBundle,
  fetchDocumentIntakeQueue,
  fetchDocumentLookups,
  fetchDocumentShares,
  fetchDocumentVersions,
  fetchDocumentListPage,
  fetchPatientDocumentContext,
  fetchMachineTranslationCapability,
  createMachineTranslationDraft,
  fetchDocumentBlob,
  renderDocumentTranslationPdf,
  fetchDocumentUploadAccess,
  fetchTranslationRequestQueue,
  type TranslationQueueStatusFilter,
  fetchTranslationRequests,
  generateDocument,
  releaseDocumentToPortal,
  revokeDocumentPreviewObjectUrl,
  revokeDocumentPortalRelease,
  revokeDocumentShare,
  runDocumentTextExtraction,
  updateDocument,
  updateTranslationRequest,
  uploadDocument,
} from "./data/document-api";
import {
  STATUS_OPTIONS,
  VISIBILITY_OPTIONS,
  buildStandardDocumentNameFromMetadata,
  buildGeneratedDocumentManualTextDraft,
  isFreeTextDocumentTemplate,
  buildGenerateDocumentPayload,
  buildDocumentsPath,
  canAccessDocumentIntakeQueue,
  canManageDocuments,
  canRequestTranslations,
  canShareDocumentWithRole,
  formatDocumentUploadError,
  isTranslationAssigneeRole,
  sortTranslationAssignees,
  canViewTranslationQueue,
  canUpdateTranslations,
  canUploadDocuments,
  canViewDocumentShares,
  canViewDocuments,
  DOCUMENT_LANGUAGE_OPTIONS,
  detailToEditForm,
  documentTemplateRequiresOrder,
  documentTemplateSupportsAppointmentContext,
  documentTemplateSupportsOrderContext,
  emptyGenerateForm,
  emptyUploadForm,
  formatConfidenceLabel,
  formatBusinessDocumentNumber,
  formatVersionDocumentNumber,
  formatDocumentStatusLabel,
  formatVisibilityLabel,
  intakeOpenAction,
  intakeReviewNeedsClassification,
  isMedicalDocumentClassification,
  normalizeTemplateLanguage,
  offeredDocumentLanguage,
  patientDocumentAddresseeLabel,
  patientOptionLabel,
  resolveGeneratedDocumentAccessCategory,
  resolveTemplateLanguage,
  reviewEditForm,
  templateForDocument,
  withDocumentCategory,
  withMedicalSpecialty,
} from "./model/document-model";
import {
  reconcileTranslationWorkspaceDraftAfterSave,
  translationWorkspaceDraftFromRequest,
} from "./model/translation-workspace";
import type {
  AppointmentOption,
  CategoryOption,
  DocumentAccessCategory,
  DocumentDirection,
  DocumentFinancialStatus,
  DocumentItem,
  DocumentPaymentMethod,
  DocumentShare,
  DocumentStatus,
  DocumentTemplate,
  DocumentTextExtraction,
  DocumentVariant,
  DocumentVisibility,
  EditFormState,
  FiltersState,
  FrameworkContractOption,
  GenerateFormState,
  MachineTranslationCapability,
  OrderOption,
  PatientOption,
  ProviderOption,
  ShareFormState,
  StaffOption,
  TemplateTextBlock,
  TranslationRequest,
  TranslationWorkspaceDraft,
  UploadFormState,
} from "./model/types";
import { MarkComplianceSignedControl } from "./ui/mark-compliance-signed-control";
import { DocumentSignatureAction } from "./ui/document-signature-action";
import { OutdatedSignatureDocuments } from "./ui/signature-status";
import { isOutdatedCurrentVersion, outdatedDocumentIds } from "./model/outdated-document-version";
import {
  OutdatedDocumentChip,
  RenewOutdatedDocumentButton,
  useCanRenewOutdatedDocuments,
  useOutdatedDocumentRenewal,
} from "./ui/outdated-document-renewal";
import { parseValidityFilter, validityRenewalKind } from "./model/document-validity";
import {
  DocumentValidityAction,
  DocumentValidityChip,
  validityFilterOptions,
} from "./ui/document-validity";
import { DocumentPreviewSurface } from "./ui/document-preview-surface";
import { DetachDocumentButton } from "./ui/floating-viewer/detach-document-button";
import {
  DocumentTranslationDialog,
  type DocumentTranslationEditTarget,
  documentTranslationActionLabel,
} from "./ui/document-translation-dialog";
import { DocumentTemplateBindingFields } from "./ui/document-template-binding-fields";
import { DocumentWorkspaceNav } from "./ui/document-workspace-nav";
import {
  DocumentPortalVisibilityBadge,
  DocumentSourceInstitutionField,
} from "./ui/document-source-institution-field";
import { canManageTranslationGlossary } from "./data/translation-glossary-api";
import { QuickGlossaryEntryDialog } from "./ui/quick-glossary-entry-dialog";
import { TemplateImportDialog } from "./ui/template-import-dialog";
import { categoriesWithoutSpecialties, medicalSpecialties } from "./model/medical-specialty";
import {
  ScanBridgeError,
  fetchScanBridgeStatus,
  scanBridgeErrorMessage,
  scanViaBridge,
} from "./data/scan-bridge";

/**
 * The categories a picker offers: a legacy duplicate (medical_report,
 * conclusion, lab_analysis) only to the document already filed under it
 * (QA 2026-10-12 B-12).
 */
function selectableCategories<
  T extends { key: string; selectable?: boolean; parent_key?: string | null },
>(
  categories: readonly T[],
  current: string | null | undefined,
): T[] {
  return orderCategoriesAsTree(
    categories.filter((category) => category.selectable !== false || category.key === current),
  );
}

/** The category picker: specialties are their own field (owner 2026-12-13). */
function pickerCategories<T extends CategoryOption>(
  categories: readonly T[],
  current: string | null | undefined,
): T[] {
  return selectableCategories(categoriesWithoutSpecialties(categories), current);
}

function SpecialtySelect({
  value,
  categories,
  lang,
  onChange,
}: {
  value: string;
  categories: readonly CategoryOption[];
  lang: "de" | "ru";
  onChange: (value: string) => void;
}) {
  const specialties = medicalSpecialties(categories);
  return (
    <Field label={lang === "de" ? "Fachgebiet" : "Специализация"}>
      <NativeComboboxSelect
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className={selectClassName}
      >
        <option value="">{lang === "de" ? "Nicht angegeben" : "Не указана"}</option>
        {value && !specialties.some((item) => item.key === value) ? (
          <option value={value}>{value}</option>
        ) : null}
        {specialties.map((specialty) => (
          <option key={specialty.key} value={specialty.key}>
            {documentCategoryOptionLabel(specialty, lang, false)}
          </option>
        ))}
      </NativeComboboxSelect>
    </Field>
  );
}

/**
 * Each category followed by its subcategories and types, siblings in the
 * server's order: sorted by number alone, «PERS · Личные документы» sat
 * between the medical types (QA 2026-11-12 A-12).
 */
function orderCategoriesAsTree<T extends { key: string; parent_key?: string | null }>(
  categories: readonly T[],
): T[] {
  const keys = new Set(categories.map((category) => category.key));
  const children = new Map<string, T[]>();
  const roots: T[] = [];
  for (const category of categories) {
    const parent = category.parent_key;
    if (parent && parent !== category.key && keys.has(parent)) {
      const siblings = children.get(parent);
      if (siblings) siblings.push(category);
      else children.set(parent, [category]);
    } else {
      roots.push(category);
    }
  }
  const ordered: T[] = [];
  const seen = new Set<string>();
  const visit = (category: T) => {
    if (seen.has(category.key)) return;
    seen.add(category.key);
    ordered.push(category);
    for (const child of children.get(category.key) ?? []) visit(child);
  };
  roots.forEach(visit);
  // A cycle in the data leaves nothing out.
  for (const category of categories) visit(category);
  return ordered;
}

/** "1 активный портальный релиз", "2 … релиза", "5 … релизов" (QA 2026-10-12 B2-02). */
const ACTIVE_PORTAL_RELEASE_WORDS: PluralWords = {
  ru: ["активный портальный релиз", "активных портальных релиза", "активных портальных релизов"],
  de: ["aktive Portalfreigabe", "aktive Portalfreigaben"],
};
const selectClassName = shellSelectClassName;
const documentFilterControlClassName =
  "h-10 rounded-lg border-input bg-field text-base shadow-none md:h-8 lg:text-[13px] pointer-coarse:h-11 pointer-coarse:text-base";
const textareaClassName = shellTextareaClass;
const DEFAULT_GENERATE_TEMPLATE_ID = "patient_sticker_compact";
const documentSectionClassName = "border-0 bg-transparent p-0 shadow-none";
const documentPageActionClassName = "h-8 gap-1.5 rounded-lg max-lg:h-auto max-lg:whitespace-normal max-lg:py-1.5";
const MAX_DOCUMENT_UPLOAD_BYTES = 25 * 1024 * 1024;

type IntakeUploadStatus = "queued" | "uploading" | "uploaded" | "error";

/**
 * Documents the reader can see that were uploaded under the same file name
 * (client 2026-12-12): a hint, never a refusal, since the same name may be a
 * new version. Errors leave the hint out.
 */
/** Documents already in the archive like a file about to be uploaded. */
type UploadDuplicates = { labels: string[]; sameContent: boolean };

const NO_UPLOAD_DUPLICATES: UploadDuplicates = { labels: [], sameContent: false };

async function fileSha256(file: File): Promise<string | null> {
  try {
    if (!globalThis.crypto?.subtle) return null;
    const digest = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
    return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join("");
  } catch {
    return null;
  }
}

function duplicateLabel(document: DocumentItem): string {
  return [document.document_number, document.patient_name].filter(Boolean).join(" · ") || document.auto_name;
}

/**
 * The same content anywhere in the archive, whatever its name (owner
 * 2026-12-13); otherwise the same file name, which may be a new version
 * (client 2026-12-12). Both are warnings, never a refusal.
 */
async function documentsLikeFile(file: File): Promise<UploadDuplicates> {
  try {
    const sha256 = await fileSha256(file);
    if (sha256) {
      const page = await fetchDocumentListPage(`/documents?${new URLSearchParams({ content_sha256: sha256 }).toString()}`, 0);
      if (page.items.length > 0) {
        return { labels: page.items.slice(0, 3).map(duplicateLabel), sameContent: true };
      }
    }
    const name = file.name.trim();
    if (!name) return NO_UPLOAD_DUPLICATES;
    const page = await fetchDocumentListPage(`/documents?${new URLSearchParams({ search: name }).toString()}`, 0);
    const labels = page.items
      .filter((document) => document.original_filename?.trim().toLowerCase() === name.toLowerCase())
      .slice(0, 3)
      .map(duplicateLabel);
    return { labels, sameContent: false };
  } catch {
    return NO_UPLOAD_DUPLICATES;
  }
}

type IntakeUploadItem = {
  /** Documents already stored with the same content or file name. */
  duplicates?: UploadDuplicates;
  error: string;
  file: File;
  id: string;
  status: IntakeUploadStatus;
};

// The label helpers take the language of the rendering component (useLang):
// React Compiler would otherwise keep the old language after a live switch.
function runtimeTranslations(lang: Lang = getLang()) {
  return translateCatalog(lang);
}

function formatRoleLabel(role: string | null | undefined, lang: Lang) {
  const tr = runtimeTranslations(lang);
  if (!role) return tr.common_unknown;
  const translated = tr[`role_${role}` as keyof typeof tr];
  return typeof translated === "string" ? translated : formatUnknownValue(role, tr);
}

/** Languages of an uploaded document: every ISO 639-1 language, DE/EN/RU first (owner 2026-12-13). */
function uploadedDocumentLanguages(lang: Lang): string[] {
  const pinned = ["de", "en", "ru"];
  const rest = LANGUAGE_OPTIONS.map((item) => item.value)
    .filter((code) => !pinned.includes(code))
    .sort((a, b) => formatLanguageLabel(a, lang).localeCompare(formatLanguageLabel(b, lang), lang));
  return [...pinned, ...rest];
}

function formatLanguageLabel(language: string | null | undefined, lang: Lang) {
  const normalized = normalizeTemplateLanguage(language) ?? language?.trim().toLowerCase();
  switch (normalized) {
    case "de":
      return uiText("documents_language_de", lang);
    case "en":
      return uiText("documents_language_en", lang);
    case "uk":
      return uiText("documents_language_uk", lang);
    case "ru":
      return uiText("documents_language_ru", lang);
    case "de-ru":
      return lang === "ru" ? "Немецкий + русский" : "Deutsch + Russisch";
    default: {
      const option = normalized
        ? LANGUAGE_OPTIONS.find((item) => item.value === normalized)
        : undefined;
      if (option) {
        return lang === "ru" ? option.labelRu : option.labelDe;
      }
      return language
        ? formatUnknownValue(language, runtimeTranslations(lang))
        : runtimeTranslations(lang).common_not_set;
    }
  }
}

function optionLabel(
  option: { labelRu: string; labelDe: string },
  lang: Lang,
) {
  return lang === "ru" ? option.labelRu : option.labelDe;
}

function documentCategoryOptionLabel(
  category: CategoryOption,
  lang: string,
  showPath = false,
) {
  const language = lang === "de" ? "de" : "ru";
  const visible = localizeDocumentCategory(
    category,
    language,
    (key) => uiText(key, language),
    showPath,
  );
  return category.short_code ? `${category.short_code} · ${visible}` : visible;
}

function documentCategoryValueLabel(
  value: string | null | undefined,
  categories: CategoryOption[],
  lang: string,
  l: (key: string) => string,
) {
  if (!value) return runtimeTranslations(lang === "de" ? "de" : "ru").common_not_set;
  const category = categories.find((item) => item.key === value);
  return category
    ? documentCategoryOptionLabel(category, lang)
    : localizeDocumentCode(value, l);
}

function labelFromOptions<T extends string>(
  value: T | "" | null | undefined,
  options: Array<{ value: T; labelRu: string; labelDe: string }>,
  lang: Lang,
) {
  if (!value) return runtimeTranslations(lang).common_not_set;
  const option = options.find((item) => item.value === value);
  return option ? optionLabel(option, lang) : formatUnknownValue(value, runtimeTranslations(lang));
}

const TRANSLATION_LANGUAGE_OPTIONS = ["de", "ru", "uk", "en"] as const;
const DOCUMENT_DIRECTION_OPTIONS: Array<{
  value: DocumentDirection;
  labelRu: string;
  labelDe: string;
}> = [
  { value: "incoming", labelRu: "Входящий", labelDe: "Eingehend" },
  { value: "outgoing", labelRu: "Исходящий", labelDe: "Ausgehend" },
];
const DOCUMENT_VARIANT_OPTIONS: Array<{
  value: DocumentVariant;
  labelRu: string;
  labelDe: string;
}> = [
  { value: "original", labelRu: "Оригинал", labelDe: "Original" },
  { value: "translation", labelRu: "Перевод", labelDe: "Übersetzung" },
];
const DOCUMENT_ACCESS_CATEGORY_OPTIONS: Array<{
  value: DocumentAccessCategory;
  labelRu: string;
  labelDe: string;
}> = [
  { value: "internal", labelRu: "Внутренний", labelDe: "Intern" },
  { value: "patient", labelRu: "Пациент", labelDe: "Patient" },
  { value: "provider", labelRu: "Провайдер", labelDe: "Provider" },
  { value: "authority", labelRu: "Ведомство", labelDe: "Behörde" },
  { value: "financial", labelRu: "Финансовый", labelDe: "Finanziell" },
  { value: "medical", labelRu: "Медицинский", labelDe: "Medizinisch" },
  { value: "other", labelRu: "Другое", labelDe: "Sonstiges" },
];
const DOCUMENT_FINANCIAL_STATUS_OPTIONS: Array<{
  value: DocumentFinancialStatus;
  labelRu: string;
  labelDe: string;
}> = [
  { value: "open", labelRu: "Открыт", labelDe: "Offen" },
  { value: "in_progress", labelRu: "В работе", labelDe: "In Bearbeitung" },
  { value: "paid", labelRu: "Оплачен", labelDe: "Bezahlt" },
  { value: "overdue", labelRu: "Просрочен", labelDe: "Überfällig" },
  {
    value: "billed_to_patient",
    labelRu: "Выставлен пациенту",
    labelDe: "An Patient berechnet",
  },
  { value: "reimbursed", labelRu: "Возмещен", labelDe: "Erstattet" },
];
const DOCUMENT_PAYMENT_METHOD_OPTIONS: Array<{
  value: DocumentPaymentMethod;
  labelRu: string;
  labelDe: string;
}> = [
  { value: "cash", labelRu: "Наличные", labelDe: "Bar" },
  { value: "bank_transfer", labelRu: "Перевод", labelDe: "Überweisung" },
  { value: "card", labelRu: "Карта", labelDe: "Karte" },
  { value: "other", labelRu: "Другое", labelDe: "Sonstiges" },
];


const TEMPLATE_GROUP_ORDER = [
  "contract",
  "finance",
  "consent",
  "clinic_correspondence",
  "administrative",
  "medical",
  "generated",
  "agency",
  "provider",
];

function templateGroupKey(template: DocumentTemplate): string {
  if (template.template_kind === "provider") return "provider";
  if (template.template_kind === "agency") return "agency";
  // A category without a group of its own joins "generated": each one made
  // a group of its own under the same heading, repeated before every
  // template (QA 2026-11-12 A-10).
  return template.category && TEMPLATE_GROUP_ORDER.includes(template.category)
    ? template.category
    : "generated";
}

function templateGroupLabel(key: string, lang: "de" | "ru"): string {
  const labels: Record<string, { de: string; ru: string }> = {
    contract: { de: "Verträge", ru: "Договоры" },
    finance: { de: "Finanzen", ru: "Финансы" },
    consent: { de: "Einwilligungen", ru: "Согласия" },
    clinic_correspondence: { de: "Korrespondenz", ru: "Корреспонденция" },
    administrative: { de: "Administrativ", ru: "Административные" },
    medical: { de: "Medizinisch", ru: "Медицинские" },
    agency: { de: "Importierte Vorlagen", ru: "Импортированные шаблоны" },
    provider: { de: "Anbieter-Vorlagen", ru: "Шаблоны провайдеров" },
    generated: { de: "Generiert", ru: "Сгенерированные" },
  };
  const label = labels[key];
  if (label) return label[lang];
  return labels.generated[lang];
}

function groupTemplatesForSelect(
  templates: DocumentTemplate[],
): [string, DocumentTemplate[]][] {
  const groups = new Map<string, DocumentTemplate[]>();
  for (const template of templates) {
    const key = templateGroupKey(template);
    const bucket = groups.get(key);
    if (bucket) {
      bucket.push(template);
    } else {
      groups.set(key, [template]);
    }
  }
  return [...groups.entries()].sort(
    ([a], [b]) =>
      (TEMPLATE_GROUP_ORDER.indexOf(a) + 1 || 99) -
      (TEMPLATE_GROUP_ORDER.indexOf(b) + 1 || 99),
  );
}

function formatSensitivityLabel(value: string | null | undefined, lang: Lang) {
  const normalized = value?.trim().toLowerCase();
  switch (normalized) {
    case "general":
      return uiText("documents_sensitivity_general", lang);
    case "patient identity":
    case "patient_identity":
      return uiText("documents_sensitivity_patient_identity", lang);
    case "medical":
      return uiText("documents_sensitivity_medical", lang);
    case "financial":
      return uiText("documents_sensitivity_financial", lang);
    case "internal":
      return uiText("documents_sensitivity_internal", lang);
    case "service":
      return uiText("documents_sensitivity_service", lang);
    default:
      return value
        ? formatUnknownValue(value, runtimeTranslations(lang))
        : runtimeTranslations(lang).common_not_set;
  }
}

function formatShareChannelLabel(channel: string | null | undefined, lang: Lang) {
  const normalized = channel?.trim().toLowerCase();
  switch (normalized) {
    case "email":
      return uiText("documents_share_channel_email", lang);
    case "phone":
      return uiText("documents_share_channel_phone", lang);
    case "portal":
    case "patient_portal":
      return uiText("documents_share_channel_patient_portal", lang);
    case "postal_mail":
      return uiText("documents_share_channel_postal_mail", lang);
    case "fax":
      return uiText("documents_share_channel_fax", lang);
    case "whatsapp":
      return uiText("documents_share_channel_whatsapp", lang);
    case "other":
      return uiText("documents_share_channel_other", lang);
    default:
      return channel
        ? formatUnknownValue(channel, runtimeTranslations(lang))
        : runtimeTranslations(lang).common_not_set;
  }
}

const INTERNAL_SHARE_CHANNEL_VALUES = [
  "email",
  "phone",
  "portal",
  "fax",
  "whatsapp",
  "other",
] as const;

const DEFAULT_PROVIDER_SHARE_CHANNEL = "portal";

function hasShareChannelValue(value?: string | null) {
  return Boolean(value?.trim());
}

function providerHasPostalShareChannel(provider?: ProviderOption | null) {
  return (
    hasShareChannelValue(provider?.address_street) &&
    hasShareChannelValue(provider?.address_city) &&
    hasShareChannelValue(provider?.address_country)
  );
}

function providerShareChannelValues(provider?: ProviderOption | null) {
  if (!provider) {
    return ["email", "phone", DEFAULT_PROVIDER_SHARE_CHANNEL, "postal_mail"];
  }

  const values: string[] = [];
  if (hasShareChannelValue(provider.email)) values.push("email");
  if (hasShareChannelValue(provider.phone)) values.push("phone");
  values.push(DEFAULT_PROVIDER_SHARE_CHANNEL);
  if (providerHasPostalShareChannel(provider)) values.push("postal_mail");
  return values;
}

function shareChannelOptions(values: readonly string[], lang: Lang) {
  return values.map((value) => ({
    value,
    label: formatShareChannelLabel(value, lang),
  }));
}

function documentRequiresProviderContext(document?: DocumentItem | null) {
  return Boolean(document?.order_id || document?.appointment_id);
}

function shareProviderContextIds(documents: DocumentItem[]) {
  const constrainedDocuments = documents.filter(documentRequiresProviderContext);
  if (constrainedDocuments.length === 0) return null;

  const [firstDocument, ...remainingDocuments] = constrainedDocuments;
  let intersection = new Set(firstDocument.provider_context_ids ?? []);
  for (const document of remainingDocuments) {
    const ids = new Set(document.provider_context_ids ?? []);
    intersection = new Set([...intersection].filter((id) => ids.has(id)));
  }
  return intersection;
}

function singleContextId(documents: DocumentItem[], key: "order_id" | "appointment_id") {
  const ids = new Set(
    documents
      .map((document) => document[key])
      .filter((id): id is string => Boolean(id)),
  );
  return ids.size === 1 ? [...ids][0] : "";
}

function formatCreateShareError(
  error: unknown,
  translations: ReturnType<typeof runtimeTranslations>,
) {
  if (!(error instanceof Error)) return translations.documents_failed_create_share;
  // QA 2026-11-13 F-x8: the block after the consent withdrawal, translated.
  if (error.message.includes("revoked sharing with third parties")) {
    return translations.documents_share_third_party_revoked;
  }
  if (error.message.includes("Provider shares require a cover message")) {
    return translations.documents_share_message_required;
  }
  if (error.message.includes("Provider is not involved")) {
    return `${translations.documents_share_provider_not_in_context} ${translations.documents_share_provider_linking_steps}`;
  }
  if (
    error.message.includes("official registered channel") ||
    error.message.includes("does not have this channel registered")
  ) {
    return `${translations.documents_share_provider_channel_unavailable} ${translations.documents_share_provider_channel_fix}`;
  }
  if (error.message.includes("Medical documents can only be shared")) {
    return translations.documents_share_provider_medical_required;
  }
  if (error.message.includes("Medical data not released for interpreter")) {
    return translations.documents_share_user_medical_not_released;
  }
  if (error.message.includes("Role does not have access to this data category")) {
    return translations.documents_share_user_role_not_allowed;
  }
  if (error.message.includes("specialty does not match")) {
    return translations.documents_share_provider_specialty_mismatch;
  }
  if (
    error.message.includes("Cannot share internal-only documents") ||
    error.message.includes("Document not released for external sharing")
  ) {
    return translations.documents_share_external_release_required;
  }
  return error.message;
}

function formatExtractionMethodLabel(method: string | null | undefined, lang: Lang) {
  const normalized = method?.trim().toLowerCase();
  switch (normalized) {
    case "html_text":
      return uiText("documents_extraction_method_html_text", lang);
    case "pdf_text":
      return uiText("documents_extraction_method_pdf_text", lang);
    case "text_utf8":
      return uiText("documents_extraction_method_text_utf8", lang);
    case "windows_ocr":
      return uiText("documents_extraction_method_windows_ocr", lang);
    case "tesseract_cli":
      return uiText("documents_extraction_method_tesseract_cli", lang);
    case "ocr_unavailable":
      return uiText("documents_extraction_method_ocr_unavailable", lang);
    default:
      return method
        ? formatUnknownValue(method, runtimeTranslations(lang))
        : runtimeTranslations(lang).common_not_set;
  }
}

function formatDateTime(value?: string | null) {
  const tr = runtimeTranslations();
  if (!value) return tr.common_not_set;
  return formatAppDateTime(value) || formatUnknownValue(value, tr);
}

function formatGenerateDocumentError(
  error: unknown,
  l: (key: string) => string,
  lang: "de" | "ru",
) {
  const message = error instanceof Error ? error.message : "";

  const amlMessage = formatEnhancedDueDiligenceError(error, lang);
  if (amlMessage !== message) return amlMessage;

  const costEstimateMessage = formatCostEstimateGenerationError(error, lang);
  if (costEstimateMessage) return costEstimateMessage;

  if (message.includes("Treatment plan template requires at least one appointment")) {
    return l("documents_scope");
  }

  if (message.includes("Medication summary template requires at least one case")) {
    return l("documents_scope_2");
  }

  if (message.includes("Medication summary template requires recorded medication")) {
    return l("documents_scope_3");
  }

  if (message.includes("Framework contract template requires an existing framework contract")) {
    return l("documents_scope_4");
  }

  if (message.includes("Fixed legal templates do not support free-form text overrides")) {
    return l("documents_fixed_legal_text_override");
  }

  // Every other refusal in the user's language, never raw English
  // (QA 2026-10-11 B-19).
  return formatDocumentGenerationError(error, lang);
}

function formatDate(value?: string | null) {
  const tr = runtimeTranslations();
  if (!value) return tr.common_not_set;
  // Only calendar dates ("YYYY-MM-DD") are expected here.
  const label = dateKeyToDate(value) ? formatAppDate(value) : "";
  return label || formatUnknownValue(value, tr);
}

function formatFileSize(value?: number | null) {
  const tr = runtimeTranslations();
  if (!value || value <= 0) return tr.common_not_set;
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

function documentStatusTone(status: string): StatusTone {
  if (status === "active") return "success";
  if (status === "archived") return "neutral";
  return "warning";
}

function documentVisibilityTone(visibility: string): StatusTone {
  if (visibility === "patient_visible") return "success";
  if (visibility === "released_external") return "brand";
  if (visibility === "released_internal") return "info";
  return "neutral";
}

function documentSensitivityTone(value: string): StatusTone {
  const normalized = value.toLowerCase();
  if (normalized === "medical") return "error";
  if (normalized === "financial") return "warning";
  return "info";
}

function formatTranslationStatusLabel(
  status: string,
  tr: ReturnType<typeof runtimeTranslations>,
) {
  switch (status) {
    case "requested":
    case "pending":
      return tr.documents_translation_requested;
    case "in_progress":
      return tr.documents_translation_in_progress;
    case "completed":
      return tr.documents_translation_completed;
    case "cancelled":
      return tr.documents_translation_cancelled;
    default:
      return formatUnknownValue(status, tr);
  }
}

function translationRequestChevronTone(status: string) {
  switch (status) {
    case "completed":
      return "text-emerald-600";
    case "in_progress":
      return "text-sky-600";
    case "cancelled":
      return "text-rose-500";
    default:
      return "text-amber-600";
  }
}

function formatExtractionStatusLabel(
  status: string,
  tr: ReturnType<typeof runtimeTranslations>,
) {
  switch (status) {
    case "completed":
      return tr.documents_extraction_completed;
    case "failed":
      return tr.documents_extraction_failed;
    case "unsupported":
      return tr.documents_extraction_unsupported;
    case "not_started":
      return tr.documents_extraction_not_started;
    default:
      return formatUnknownValue(status, tr);
  }
}

function extractionMessageKeyFromResponse(extraction: DocumentTextExtraction) {
  const key = extraction.message_key?.trim();
  if (key) return key;

  const status = extraction.status?.trim().toLowerCase();
  const method = extraction.method?.trim().toLowerCase();
  if (status === "unsupported" && method === "ocr_unavailable") return "ocr_unavailable";
  if (status === "unsupported" && (method === "windows_ocr" || method === "tesseract_cli")) {
    return "ocr_no_text";
  }
  if (status === "failed" && (method === "windows_ocr" || method === "tesseract_cli")) {
    return "ocr_failed";
  }
  if (status === "unsupported" && method === "pdf_text") return "pdf_no_text";
  if (status === "failed" && method === "pdf_text") return "pdf_failed";
  if (status === "unsupported" && method === "html_text") return "html_no_text";
  if (status === "unsupported" && method === "text_utf8") return "text_no_text";
  if (status === "unsupported" && method === "unsupported_binary") return "unsupported_binary";
  if (status === "failed") return "failed";

  const message = extraction.message?.trim();
  switch (message) {
    case "Image OCR is not available in this environment. Enable Windows OCR support or install the tesseract CLI, otherwise manual transcription is required.":
      return "ocr_unavailable";
    case "OCR did not detect readable text in the image.":
      return "ocr_no_text";
    case "Image OCR failed.":
      return "ocr_failed";
    case "The PDF does not expose extractable text. Manual transcription is required.":
      return "pdf_no_text";
    case "PDF text extraction failed.":
      return "pdf_failed";
    case "No extractable text found in the HTML document.":
      return "html_no_text";
    case "No extractable text found in the uploaded document.":
      return "text_no_text";
    case "Text extraction is not supported for this document type.":
      return "unsupported_binary";
    case "Document text extraction failed.":
      return "failed";
    default:
      return "";
  }
}

function formatExtractionMessageLabel(
  extraction: DocumentTextExtraction,
  tr: ReturnType<typeof runtimeTranslations>,
) {
  switch (extractionMessageKeyFromResponse(extraction)) {
    case "ocr_unavailable":
      return tr.documents_extraction_message_ocr_unavailable;
    case "ocr_no_text":
      return tr.documents_extraction_message_ocr_no_text;
    case "ocr_failed":
      return tr.documents_extraction_message_ocr_failed;
    case "pdf_no_text":
      return tr.documents_extraction_message_pdf_no_text;
    case "pdf_failed":
      return tr.documents_extraction_message_pdf_failed;
    case "html_no_text":
      return tr.documents_extraction_message_html_no_text;
    case "text_no_text":
      return tr.documents_extraction_message_text_no_text;
    case "unsupported_binary":
      return tr.documents_extraction_message_unsupported_binary;
    case "failed":
      return tr.documents_extraction_message_failed;
    default:
      return extraction.message || "";
  }
}

const STAFF_DOCUMENT_REALTIME_EVENTS = [
  "document.uploaded",
  "document.payment_proof_uploaded",
  "document.generated",
  "document.updated",
  "document.deleted",
  "document.portal_released",
  "document.portal_revoked",
  "document.confirmed",
  "document.translation_requested",
  "document.translation_updated",
] as const;

type TranslationUpdateOptions = {
  assignedTo?: string | null;
  createTranslatedDocument?: boolean;
  includeWorkspaceFields?: boolean;
  translatedDocumentAutoName?: string | null;
};

export function DocumentsPage() {
  const { user } = useAuth();
  const { documentId } = useParams<{ documentId?: string }>();
  const location = useLocation();
  const isIntakePath = location.pathname === "/documents/intake";
  const isTranslationRequestsPath =
    location.pathname === "/documents/translation-requests";

  if (user?.role === "patient") {
    return <PatientDocumentsPage />;
  }

  const readOnly =
    !hasCapability(user, "documents.upload") && !hasCapability(user, "documents.manage");

  return (
    <ReadOnlyScope active={readOnly}>
      <StaffDocumentsPage
        routeDocumentId={
          isIntakePath || isTranslationRequestsPath ? undefined : documentId
        }
        routeMode={
          isIntakePath
            ? "intake"
            : isTranslationRequestsPath
              ? "translation-requests"
              : "documents"
        }
      />
    </ReadOnlyScope>
  );
}

type StaffDocumentsPageProps = {
  routeDocumentId?: string;
  routeMode?: "documents" | "intake" | "translation-requests";
};

function StaffDocumentsPage({
  routeDocumentId,
  routeMode = "documents",
}: StaffDocumentsPageProps) {
  const { formatDate, formatDateTime, formatFileSize } = useLanguageHelpers();
  const { user } = useAuth();
  const { t, lang } = useLang();
  const { staffGo } = useStaffNavigate();
  const l = (key: string) => t.uiText[key] ?? key;
  const [searchParams, setSearchParams] = useSearchParams();
  const text = {
    allPatients: l("documents_all_patients_filter"),
    allStatuses: l("documents_all_statuses_filter"),
    allVisibility: l("documents_all_visibility_filter"),
    allCategories: l("documents_all_categories_filter"),
    resetFilters: l("documents_reset_filters"),
    selectedDocuments: (count: number) =>
      l("documents_selected_documents_count").replace("{count}", String(count)),
    current: l("documents_current_badge"),
    historical: l("documents_historical_badge"),
    needsCategorization: l("documents_needs_categorization_badge"),
    suggested: (art: string, category: string) =>
      l("documents_suggested_line")
        .replace("{art}", art)
        .replace("{category}", category),
    suggestedClassification: l("documents_suggested_classification_label"),
    newVersion: l("documents_new_version"),
    pidFallback: l("documents_pid_fallback"),
    uploadDescription: l("documents_upload_description_staff"),
    completedAt: (value: string) =>
      l("documents_completed_at_inline").replace("{value}", value),
    revokedBadge: l("documents_revoked_badge"),
    translatedByWorkspace: (name: string) =>
      l("documents_translated_by_workspace_inline").replace("{name}", name),
    noAccessTitle: l("documents_no_access_title_staff"),
    noAccessText: l("documents_no_access_text_staff"),
    versionOf: (current: number, total: number) =>
      l("documents_version_of")
        .replace("{current}", String(current))
        .replace("{total}", String(total)),
    visibilityHeader: l("documents_visibility_header"),
  };
  const metaText = {
    intakeSpecificType:
      lang === "ru"
        ? "Выберите конкретный тип документа и категорию, чтобы завершить разбор."
        : "Wählen Sie einen konkreten Dokumenttyp und eine Kategorie, um die Prüfung abzuschließen.",
    operationalMetadata:
      lang === "ru" ? "Операционные данные" : "Operative Daten",
    direction: lang === "ru" ? "Направление" : "Richtung",
    variant: lang === "ru" ? "Вариант" : "Variante",
    documentLanguage: lang === "ru" ? "Язык документа" : "Dokumentsprache",
    accessCategory:
      lang === "ru" ? "Категория доступа" : "Zugriffskategorie",
    documentDate: lang === "ru" ? "Дата документа" : "Dokumentdatum",
    sourcePerson: lang === "ru" ? "Источник: персона" : "Quelle: Person",
    sourceInstitution:
      lang === "ru" ? "Источник: учреждение" : "Quelle: Institution",
    addresseePerson:
      lang === "ru" ? "Адресат: персона" : "Adressat: Person",
    addresseeInstitution:
      lang === "ru" ? "Адресат: учреждение" : "Adressat: Institution",
    financialStatus:
      lang === "ru" ? "Финансовый статус" : "Finanzstatus",
    validUntil: lang === "ru" ? "Действует до" : "Gültig bis",
    allDirections: lang === "ru" ? "Все направления" : "Alle Richtungen",
    allVariants: lang === "ru" ? "Все варианты" : "Alle Varianten",
    allAccessCategories:
      lang === "ru" ? "Все категории доступа" : "Alle Zugriffskategorien",
    allFinancialStatuses:
      lang === "ru" ? "Все фин. статусы" : "Alle Finanzstatus",
    paymentDueDate: lang === "ru" ? "Срок оплаты" : "Fällig am",
    paymentDate: lang === "ru" ? "Дата оплаты" : "Zahlungsdatum",
    paymentMethod: lang === "ru" ? "Метод оплаты" : "Zahlungsart",
    notFinancial: lang === "ru" ? "Не финансовый" : "Nicht finanziell",
    noPaymentMethod: lang === "ru" ? "Не указано" : "Nicht angegeben",
    finalGeneratedText:
      lang === "ru" ? "Финальный текст PDF" : "Finaler PDF-Text",
    documentTitle:
      lang === "ru" ? "Заголовок документа" : "Dokumenttitel",
    legalConsents:
      lang === "ru" ? "Согласия и подпись" : "Einwilligungen und Unterschrift",
    legalSignature:
      lang === "ru" ? "Подпись" : "Unterschrift",
    documentForm:
      lang === "ru" ? "Форма документа" : "Dokumentformular",
    resetGeneratedText:
      lang === "ru" ? "Вернуть текст шаблона" : "Vorlagentext wiederherstellen",
    clearGeneratedText:
      lang === "ru" ? "Очистить текст" : "Text leeren",
    freeTextRequired:
      lang === "ru"
        ? "Введите текст произвольного документа."
        : "Geben Sie den Text des freien Dokuments ein.",
    intakeUploadTitle:
      lang === "ru" ? "Загрузить входящие документы" : "Eingehende Dokumente hochladen",
    intakeDropTitle:
      lang === "ru"
        ? "Перетащите документы сюда"
        : "Dokumente hierher ziehen",
    intakeDropHint:
      lang === "ru"
        ? "Можно выбрать несколько файлов, до 25 МБ каждый."
        : "Mehrere Dateien möglich, bis zu 25 MB pro Datei.",
    intakeBrowse:
      lang === "ru" ? "Выбрать файлы" : "Dateien auswählen",
    intakeScan: lang === "ru" ? "Сканировать" : "Scannen",
    intakeScanning: lang === "ru" ? "Сканирование…" : "Scannen…",
    intakeNoFiles:
      lang === "ru" ? "Добавьте хотя бы один документ." : "Fügen Sie mindestens ein Dokument hinzu.",
    intakeTooLarge: (name: string) =>
      lang === "ru"
        ? `${name}: файл больше 25 МБ.`
        : `${name}: Datei ist größer als 25 MB.`,
    intakeDuplicate: (duplicates: UploadDuplicates) => {
      const names = duplicates.labels.join(", ");
      if (duplicates.sameContent) {
        return lang === "ru" ? `Такой же файл уже есть: ${names}` : `Dieselbe Datei liegt bereits vor: ${names}`;
      }
      return lang === "ru" ? `Файл с таким именем уже есть: ${names}` : `Datei mit diesem Namen liegt bereits vor: ${names}`;
    },
    intakeQueued: lang === "ru" ? "В очереди" : "Wartet",
    intakeUploading: lang === "ru" ? "Загружается" : "Wird hochgeladen",
    intakeUploaded: lang === "ru" ? "Ожидает проверки" : "Wartet auf Prüfung",
    intakeUploadFailed: lang === "ru" ? "Ошибка" : "Fehler",
    intakeUploadFailedNotice: (count: number, reason: string) =>
      lang === "ru"
        ? `Не удалось загрузить документов: ${count}. ${reason}`
        : `${count} Dokument(e) konnten nicht hochgeladen werden. ${reason}`,
    intakeUploadAction: (count: number) =>
      lang === "ru"
        ? `Загрузить (${count})`
        : `Hochladen (${count})`,
    intakeUploadedNotice: (count: number) =>
      lang === "ru"
        ? `Документы добавлены в очередь: ${count}.`
        : `Dokumente zur Warteschlange hinzugefügt: ${count}.`,
    intakeReviewRequired:
      lang === "ru"
        ? "Для завершения проверки выберите пациента, тип и категорию документа."
        : "Wählen Sie Patient, Dokumenttyp und Kategorie, um die Prüfung abzuschließen.",
  };
  const documentsFailedLoadDocumentsText = t.documents_failed_load_documents;
  const documentsFailedLoadIntakeQueueText = t.documents_failed_load_intake_queue;
  const documentsFailedLoadDocumentText = t.documents_failed_load_document;
  const canView = canViewDocuments(user);
  const canManage = canManageDocuments(user);
  // The concierge uploads only with the CEO's "all documents · upload"
  // rule (owner 2026-11-12); the page asks the server before it offers the
  // button, the upload route checks again.
  const uploadNeedsGrant = user?.role === "concierge" && canUploadDocuments(user);
  const [uploadGranted, setUploadGranted] = useState(false);
  const canUpload = canUploadDocuments(user) && (!uploadNeedsGrant || uploadGranted);
  // Importing templates: the CEO only (owner decision 2026-11-10); the
  // server checks the same (`document_template_imports.rs`).
  const canImportTemplates = user?.role === "ceo";
  const canManageIntake = canAccessDocumentIntakeQueue(user);
  const canViewProviders = hasCapability(user, "providers.view");
  const canRequestTranslation = canRequestTranslations(user);
  const canUpdateTranslation = canUpdateTranslations(user);
  const canManageGlossary = canManageTranslationGlossary(user?.role);
  const canViewQueue = canViewTranslationQueue(user);
  const canViewShares = canViewDocumentShares(user);

  const [quickGlossaryContext, setQuickGlossaryContext] = useState<{
    sourceLanguage: string | null;
    targetLanguage: string | null;
  } | null>(null);

  const [filters, setFilters] = useState<FiltersState>(() => ({
    search: searchParams.get("search") ?? "",
    patientId:
      searchParams.get("patient_id") ?? searchParams.get("patient") ?? "",
    orderId: searchParams.get("order_id") ?? searchParams.get("order") ?? "",
    appointmentId:
      searchParams.get("appointment_id") ??
      searchParams.get("appointment") ??
      "",
    status: searchParams.get("status") ?? "",
    visibility: searchParams.get("visibility") ?? "",
    art: searchParams.get("art") ?? "",
    category: searchParams.get("category") ?? "",
    dateFrom: searchParams.get("date_from") ?? "",
    dateTo: searchParams.get("date_to") ?? "",
    klinik: searchParams.get("klinik") ?? "",
    ursprung: searchParams.get("ursprung") ?? "",
    documentDirection: searchParams.get("document_direction") ?? "",
    documentVariant: searchParams.get("document_variant") ?? "",
    accessCategory: searchParams.get("access_category") ?? "",
    financialStatus: searchParams.get("financial_status") ?? "",
    validity: parseValidityFilter(searchParams.get("validity")),
    signatureState: parseSignatureStateFilter(searchParams.get("signature_state")),
    sort: searchParams.get("sort") === "document_date" ? "document_date" : "",
  }));
  // «Изменить согласия» from an Einverständniserklärung row (fix-98).
  const [consentChangePatientId, setConsentChangePatientId] = useState<string | null>(null);
  // The validity filter is a link staff share and open again
  // (`?validity=attention`, QA 2026-11-16 S3-7).
  const urlValidity = parseValidityFilter(searchParams.get("validity"));
  const urlValidityRef = useRef(urlValidity);
  urlValidityRef.current = urlValidity;
  useEffect(() => {
    // A link opened while the list is mounted (a notice, the back button);
    // the detail route keeps the list's filter as it is.
    if (routeDocumentId) return;
    setFilters((current) => (current.validity === urlValidity ? current : { ...current, validity: urlValidity }));
  }, [urlValidity, routeDocumentId]);
  useEffect(() => {
    if (routeDocumentId || urlValidityRef.current === filters.validity) return;
    setSearchParams((current) => {
      const next = new URLSearchParams(current);
      if (filters.validity) next.set("validity", filters.validity);
      else next.delete("validity");
      return next;
    }, { replace: true });
  }, [filters.validity, setSearchParams, routeDocumentId]);
  const deferredSearch = useDeferredValue(filters.search);
  const [mobileDocumentFiltersOpen, setMobileDocumentFiltersOpen] = useState(false);
  const legacyQueryDocumentId = searchParams.get("document") ?? "";
  const isIntakeRoute = routeMode === "intake";
  const isTranslationRequestsRoute = routeMode === "translation-requests";
  const isRouteDetail = Boolean(routeDocumentId);
  const legacyEmbedDetailOnly = searchParams.get("embed") === "detail";
  const embedDetailOnly = isRouteDetail || legacyEmbedDetailOnly;

  const [documents, setDocuments] = useState<DocumentItem[]>([]);
  // Older documents follow beyond the loaded pages (QA 2026-11-12 A-01).
  const [documentsHaveMore, setDocumentsHaveMore] = useState(false);
  // The rows the table counts: a translation sits under its source document,
  // so the hint names the same number as the table's footer (QA F-x1).
  const documentsListedCount = useMemo(
    () => splitTranslationTree(documents).roots.length,
    [documents],
  );
  const [documentsMoreBusy, setDocumentsMoreBusy] = useState(false);
  const [intakeQueue, setIntakeQueue] = useState<DocumentItem[]>([]);
  const [busy, setBusy] = useState(true);
  const [intakeBusy, setIntakeBusy] = useState(false);
  const [error, setError] = useState("");
  const [intakeError, setIntakeError] = useState("");
  const [notice, setNotice] = useState("");
  const [version, setVersion] = useState(0);
  // Selected documents filed with one patient at once (owner 2026-12-13:
  // uploaded lab letters «використати для пацієнта Anna»).
  const [assignPatientOpen, setAssignPatientOpen] = useState(false);
  const [assignPatientId, setAssignPatientId] = useState("");
  const [assignPatientBusy, setAssignPatientBusy] = useState(false);
  const [assignPatientError, setAssignPatientError] = useState("");
  // The next list load keeps the list on screen instead of the loader (reloadQuietly).
  const quietReloadRef = useRef(false);
  const [intakeActionId, setIntakeActionId] = useState("");

  const [patients, setPatients] = useState<PatientOption[]>([]);
  const [providers, setProviders] = useState<ProviderOption[]>([]);
  const taxonomyNodes = useProviderTaxonomyNodes();
  const [staff, setStaff] = useState<StaffOption[]>([]);
  const [categories, setCategories] = useState<CategoryOption[]>([]);
  const [arts, setArts] = useState<string[]>([]);

  const [uploadOpen, setUploadOpen] = useState(false);
  // Opened from an order (`?order=…&patient=…`): the upload dialog starts
  // with that order too, like the template dialog (QA 2026-12-08 T2-23).
  const [uploadForm, setUploadForm] = useState<UploadFormState>(() => ({
    ...emptyUploadForm(searchParams.get("patient") ?? ""),
    orderId: searchParams.get("patient")
      ? (searchParams.get("order") ?? searchParams.get("order_id") ?? "")
      : "",
  }));
  const [uploadOrders, setUploadOrders] = useState<OrderOption[]>([]);
  const [uploadAppointments, setUploadAppointments] = useState<
    AppointmentOption[]
  >([]);
  const [uploadBusy, setUploadBusy] = useState(false);
  const [uploadError, setUploadError] = useState("");
  const intakeFileInput = useRef<HTMLInputElement>(null);
  const [intakeUploadOpen, setIntakeUploadOpen] = useState(false);
  const [intakeUploadItems, setIntakeUploadItems] = useState<IntakeUploadItem[]>([]);
  const [intakeUploadBusy, setIntakeUploadBusy] = useState(false);
  const [intakeUploadError, setIntakeUploadError] = useState("");
  const [uploadDuplicates, setUploadDuplicates] = useState<UploadDuplicates>(NO_UPLOAD_DUPLICATES);
  const [intakeDragActive, setIntakeDragActive] = useState(false);
  const [intakeScanBusy, setIntakeScanBusy] = useState(false);
  const [scanBridgeReady, setScanBridgeReady] = useState(false);

  // Ask the local GMED Scan bridge only while the intake dialog is open,
  // so staff without the agent never get loopback requests.
  useEffect(() => {
    if (!intakeUploadOpen) return;
    let cancelled = false;
    void fetchScanBridgeStatus().then((status) => {
      if (!cancelled) setScanBridgeReady(Boolean(status?.scanner));
    });
    return () => {
      cancelled = true;
    };
  }, [intakeUploadOpen]);

  const [templateOpen, setTemplateOpen] = useState(false);
  const [templateImportOpen, setTemplateImportOpen] = useState(false);
  const [templates, setTemplates] = useState<DocumentTemplate[]>([]);
  const [templateTextBlocks, setTemplateTextBlocks] = useState<
    TemplateTextBlock[]
  >([]);
  // Opened from an order (`?order=…&patient=…`): the template dialog starts
  // with that order too, not only its patient (QA 2026-12-08 T1-14).
  const [generateForm, setGenerateForm] = useState<GenerateFormState>(() => ({
    ...emptyGenerateForm(searchParams.get("patient") ?? ""),
    orderId: searchParams.get("patient")
      ? (searchParams.get("order") ?? searchParams.get("order_id") ?? "")
      : "",
  }));
  const [generateOrders, setGenerateOrders] = useState<OrderOption[]>([]);
  const [generateAppointments, setGenerateAppointments] = useState<
    AppointmentOption[]
  >([]);
  const [generateFrameworkContracts, setGenerateFrameworkContracts] = useState<
    FrameworkContractOption[] | null
  >(null);
  // The adult forms are not offered for a minor, the child forms not for an
  // adult (QA 2026-10-12 B2-05, B3-06).
  const [generatePatientBirthDate, setGeneratePatientBirthDate] = useState<string | null>(null);
  const [generateBusy, setGenerateBusy] = useState(false);
  // The consent choices edited in the dialog of the Einverständniserklärung (owner 2026-11-16).
  const consentEditor = useRef<ConsentEditorHandle>(null);
  const [generateError, setGenerateError] = useState("");

  const [selectedId, setSelectedId] = useState(() =>
    routeDocumentId ?? (legacyEmbedDetailOnly ? legacyQueryDocumentId : ""),
  );
  const [selectedDocumentIds, setSelectedDocumentIds] = useState<string[]>([]);
  const [detail, setDetail] = useState<DocumentItem | null>(null);
  // Loads the selected document again when it is reopened before it loaded.
  const [detailReloadNonce, setDetailReloadNonce] = useState(0);
  const [detailVersions, setDetailVersions] = useState<DocumentItem[]>([]);
  const [translationRequests, setTranslationRequests] = useState<
    TranslationRequest[]
  >([]);
  const [translationQueue, setTranslationQueue] = useState<TranslationRequest[]>([]);
  const [translationQueueBusy, setTranslationQueueBusy] = useState(false);
  const [translationQueueError, setTranslationQueueError] = useState("");
  const [translationQueueStatus, setTranslationQueueStatus] = useState<TranslationQueueStatusFilter>("open");
  const [translationDrafts, setTranslationDrafts] = useState<
    Record<string, TranslationWorkspaceDraft>
  >({});
  const translationDraftsRef = useRef<Record<string, TranslationWorkspaceDraft>>(
    {},
  );
  const [textExtraction, setTextExtraction] =
    useState<DocumentTextExtraction | null>(null);
  const [detailBusy, setDetailBusy] = useState(false);
  const [detailError, setDetailError] = useState("");
  const [documentPreview, setDocumentPreview] = useState<{
    contentType: string;
    id: string;
    pdfData?: ArrayBuffer;
    title: string;
    url: string;
  } | null>(null);
  const [documentPreviewBusy, setDocumentPreviewBusy] = useState(false);
  const [documentPreviewError, setDocumentPreviewError] = useState("");
  const documentPreviewUrlRef = useRef<string | null>(null);
  const [editPreview, setEditPreview] = useState<{
    contentType: string;
    id: string;
    pdfData?: ArrayBuffer;
    title: string;
    url: string;
  } | null>(null);
  const [editPreviewBusy, setEditPreviewBusy] = useState(false);
  const [editPreviewError, setEditPreviewError] = useState("");
  const editPreviewUrlRef = useRef<string | null>(null);
  const [translationBusy, setTranslationBusy] = useState(false);
  const [translationError, setTranslationError] = useState("");
  const [machineTranslationCapability, setMachineTranslationCapability] =
    useState<MachineTranslationCapability | null>(null);
  const [translationDialog, setTranslationDialog] = useState<{
    id: string;
    title: string;
    language: string | null;
    editing?: DocumentTranslationEditTarget | null;
  } | null>(null);
  const [translationActionMenuOpen, setTranslationActionMenuOpen] = useState<string | null>(null);
  const [translationActionMenuPosition, setTranslationActionMenuPosition] =
    useState<{ left: number; top: number } | null>(null);
  const [textExtractionBusy, setTextExtractionBusy] = useState(false);
  const [textExtractionError, setTextExtractionError] = useState("");
  const [translationForm, setTranslationForm] = useState({
    requestedLanguage: "de",
    note: "",
  });
  const [translationRequestOpen, setTranslationRequestOpen] = useState(false);
  const [metadataEditOpen, setMetadataEditOpen] = useState(false);
  const [metadataEditMobilePane, setMetadataEditMobilePane] = useState<
    "details" | "preview"
  >("details");
  const [editForm, setEditForm] = useState<EditFormState | null>(null);
  // A medical category or type makes the document medical on the server
  // whatever the form sends, so the flag is shown set and cannot be cleared.
  const uploadMedicalLocked = isMedicalDocumentClassification(
    uploadForm.category,
    uploadForm.art,
    categories,
  );
  const editMedicalLocked = editForm
    ? isMedicalDocumentClassification(editForm.category, editForm.art, categories)
    : false;
  const [detailOrders, setDetailOrders] = useState<OrderOption[]>([]);
  const [detailAppointments, setDetailAppointments] = useState<
    AppointmentOption[]
  >([]);
  const [saveBusy, setSaveBusy] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const [deleteReason, setDeleteReason] = useState("");
  const [deleteTarget, setDeleteTarget] = useState<{
    fromIntake: boolean;
    id: string;
    name: string;
  } | null>(null);

  const [shares, setShares] = useState<DocumentShare[]>([]);
  const activeDocumentDetailId = routeDocumentId ?? selectedId;
  const [shareForm, setShareForm] = useState<ShareFormState>({
    targetType: "user",
    userId: "",
    providerId: "",
    channel: "email",
    message: "",
    requiresConfirmation: true,
  });
  const [shareBusy, setShareBusy] = useState(false);
  const [shareError, setShareError] = useState("");
  const [shareCreateOpen, setShareCreateOpen] = useState(false);
  const [portalBusy, setPortalBusy] = useState(false);
  const selectedShareProvider = useMemo(
    () =>
      providers.find((provider) => provider.id === shareForm.providerId) ?? null,
    [providers, shareForm.providerId],
  );
  function replaceDocumentPreview(
    nextPreview: typeof documentPreview,
  ) {
    const currentUrl = documentPreviewUrlRef.current;
    if (currentUrl && currentUrl !== nextPreview?.url) {
      revokeDocumentPreviewObjectUrl(currentUrl);
    }
    documentPreviewUrlRef.current = nextPreview?.url ?? null;
    setDocumentPreview(nextPreview);
  }

  function replaceEditPreview(nextPreview: typeof editPreview) {
    const currentUrl = editPreviewUrlRef.current;
    if (currentUrl && currentUrl !== nextPreview?.url) {
      revokeDocumentPreviewObjectUrl(currentUrl);
    }
    editPreviewUrlRef.current = nextPreview?.url ?? null;
    setEditPreview(nextPreview);
  }

  useEffect(() => () => {
    if (documentPreviewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(documentPreviewUrlRef.current);
      documentPreviewUrlRef.current = null;
    }
  }, []);

  useEffect(() => () => {
    if (editPreviewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(editPreviewUrlRef.current);
      editPreviewUrlRef.current = null;
    }
  }, []);

  useEffect(() => {
    if (documentPreviewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(documentPreviewUrlRef.current);
      documentPreviewUrlRef.current = null;
    }
    setDocumentPreview(null);
    setDocumentPreviewError("");
  }, [activeDocumentDetailId]);

  useEffect(() => {
    if (!canUpdateTranslation) return;
    let active = true;
    fetchMachineTranslationCapability()
      .then((capability) => {
        if (active) setMachineTranslationCapability(capability);
      })
      .catch(() => {
        if (active) setMachineTranslationCapability(null);
      });
    return () => {
      active = false;
    };
  }, [canUpdateTranslation]);

  useEffect(() => {
    if (!metadataEditOpen || !detail?.has_stored_file) {
      replaceEditPreview(null);
      setEditPreviewBusy(false);
      setEditPreviewError("");
      return;
    }

    let active = true;
    setEditPreviewBusy(true);
    setEditPreviewError("");
    void createDocumentPreviewObjectUrl(detail.id)
      .then((preview) => {
        if (!active) {
          revokeDocumentPreviewObjectUrl(preview.url);
          return;
        }
        replaceEditPreview({
          ...preview,
          id: detail.id,
          title: detail.original_filename ?? detail.auto_name,
        });
      })
      .catch((nextError) => {
        if (!active) return;
        setEditPreviewError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_open_preview,
        );
      })
      .finally(() => {
        if (active) setEditPreviewBusy(false);
      });

    return () => {
      active = false;
    };
  }, [detail?.auto_name, detail?.has_stored_file, detail?.id, detail?.original_filename, metadataEditOpen, t.documents_failed_open_preview]);

  const shareTargetDocuments = useMemo(() => {
    const targetIds =
      selectedDocumentIds.length > 1
        ? selectedDocumentIds
        : detail
          ? [detail.id]
          : [];
    if (targetIds.length === 0) return [];

    const documentById = new Map<string, DocumentItem>();
    for (const document of documents) documentById.set(document.id, document);
    for (const document of intakeQueue) documentById.set(document.id, document);
    if (detail) documentById.set(detail.id, detail);

    return targetIds
      .map((id) => documentById.get(id))
      .filter((document): document is DocumentItem => Boolean(document));
  }, [detail, documents, intakeQueue, selectedDocumentIds]);
  const shareProviderContextIdSet = useMemo(
    () => shareProviderContextIds(shareTargetDocuments),
    [shareTargetDocuments],
  );
  const shareContextOrderId = useMemo(
    () => singleContextId(shareTargetDocuments, "order_id"),
    [shareTargetDocuments],
  );
  const shareContextAppointmentId = useMemo(
    () => singleContextId(shareTargetDocuments, "appointment_id"),
    [shareTargetDocuments],
  );
  const shareContextOrderLabel = useMemo(() => {
    if (!shareContextOrderId) return "";
    return (
      shareTargetDocuments.find((document) => document.order_id === shareContextOrderId)
        ?.order_number || shareContextOrderId
    );
  }, [shareContextOrderId, shareTargetDocuments]);
  const shareContextAppointmentLabel = useMemo(() => {
    if (!shareContextAppointmentId) return "";
    return (
      shareTargetDocuments.find(
        (document) => document.appointment_id === shareContextAppointmentId,
      )?.appointment_title || shareContextAppointmentId
    );
  }, [shareContextAppointmentId, shareTargetDocuments]);
  const shareTargetsRequireMedicalProvider = useMemo(
    () => shareTargetDocuments.some((document) => document.is_medical),
    [shareTargetDocuments],
  );
  const shareProviderOptions = useMemo(
    () =>
      providers.filter((provider) => {
        if (
          shareTargetsRequireMedicalProvider &&
          provider.provider_type !== "medical"
        ) {
          return false;
        }
        return shareProviderContextIdSet
          ? shareProviderContextIdSet.has(provider.id)
          : true;
      }),
    [providers, shareProviderContextIdSet, shareTargetsRequireMedicalProvider],
  );
  // Only people the server accepts for every selected document's data category
  // (QA 2026-11-12 system-D F2: no interpreter for an unreleased medical
  // document, no concierge for medical data).
  const shareUserOptions = useMemo(
    () =>
      staff.filter((member) =>
        shareTargetDocuments.every((document) =>
          canShareDocumentWithRole(member.role, document),
        ),
      ),
    [shareTargetDocuments, staff],
  );
  const internalShareChannelOptions = useMemo(
    () => shareChannelOptions(INTERNAL_SHARE_CHANNEL_VALUES, lang),
    [lang],
  );
  const providerShareChannelOptions = useMemo(
    () => shareChannelOptions(providerShareChannelValues(selectedShareProvider), lang),
    [lang, selectedShareProvider],
  );

  useEffect(() => {
    if (
      shareForm.targetType !== "provider" ||
      !shareForm.providerId ||
      shareProviderOptions.some((provider) => provider.id === shareForm.providerId)
    ) {
      return;
    }
    setShareForm((current) => ({
      ...current,
      providerId: "",
      channel: DEFAULT_PROVIDER_SHARE_CHANNEL,
    }));
  }, [shareForm.providerId, shareForm.targetType, shareProviderOptions]);

  useEffect(() => {
    if (
      shareForm.targetType !== "user" ||
      !shareForm.userId ||
      shareUserOptions.some((member) => member.id === shareForm.userId)
    ) {
      return;
    }
    setShareForm((current) => ({ ...current, userId: "" }));
  }, [shareForm.targetType, shareForm.userId, shareUserOptions]);

  useDebouncedRealtimeSubscription(STAFF_DOCUMENT_REALTIME_EVENTS, (_event, events) => {
    if (!canView) return;
    clearApiCache("/documents");
    clearApiCache("/documents/intake-queue");
    clearApiCache("/documents/translation-requests");
    clearApiCache("/documents/translation-requests?status=pending,in_progress");
    for (const event of events) {
      if (event.entity_type === "document") {
        clearApiCache(`/documents/${event.entity_id}`);
      }
    }
    // A change elsewhere (e.g. the signed PDF arriving) keeps an open row dialog.
    quietReloadRef.current = true;
    startTransition(() => setVersion((current) => current + 1));
  }, 250);

  useEffect(() => {
    if (!translationActionMenuOpen) return;

    function handlePointer(event: MouseEvent) {
      const target = event.target as HTMLElement | null;
      if (!target?.closest("[data-translation-action-menu]")) {
        setTranslationActionMenuOpen(null);
        setTranslationActionMenuPosition(null);
      }
    }

    function handleKey(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setTranslationActionMenuOpen(null);
        setTranslationActionMenuPosition(null);
      }
    }

    function closeActionMenu() {
      setTranslationActionMenuOpen(null);
      setTranslationActionMenuPosition(null);
    }

    window.addEventListener("mousedown", handlePointer);
    window.addEventListener("keydown", handleKey);
    window.addEventListener("resize", closeActionMenu);
    window.addEventListener("scroll", closeActionMenu, true);
    return () => {
      window.removeEventListener("mousedown", handlePointer);
      window.removeEventListener("keydown", handleKey);
      window.removeEventListener("resize", closeActionMenu);
      window.removeEventListener("scroll", closeActionMenu, true);
    };
  }, [translationActionMenuOpen]);

  const selectedTemplate = useMemo(
    () =>
      templates.find((template) => template.id === generateForm.templateId) ??
      null,
    [generateForm.templateId, templates],
  );
  const selectedTemplateUsesDesignedRenderer = Boolean(
    selectedTemplate && isDesignedAgencyDocumentTemplate(selectedTemplate.id),
  );
  const selectedTemplateIsFixedLegal = Boolean(
    selectedTemplate && isFixedLegalDocumentTemplate(selectedTemplate.id),
  );
  const selectedTemplateIsFreeText = isFreeTextDocumentTemplate(
    selectedTemplate?.id,
  );
  const selectedTemplateBindingFields = selectedTemplate
    ? (DOCUMENT_BINDING_FIELDS[selectedTemplate.id] ?? [])
    : [];
  const selectedTemplateNeedsFrameworkContract =
    selectedTemplate?.id === "framework_contract";
  const selectedTemplateRequiresOrder = documentTemplateRequiresOrder(
    selectedTemplate?.id,
  );
  const selectedTemplateSupportsOrder =
    !selectedTemplateIsFixedLegal &&
    documentTemplateSupportsOrderContext(selectedTemplate?.id);
  const selectedTemplateSupportsAppointment =
    !selectedTemplateIsFixedLegal &&
    documentTemplateSupportsAppointmentContext(selectedTemplate?.id);
  const orderContextRequiredMessage =
    lang === "ru"
      ? "Выберите заказ для создания этого документа."
      : "Wählen Sie einen Auftrag aus, um dieses Dokument zu erstellen.";
  const selectedFrameworkContract = generateFrameworkContracts?.[0] ?? null;
  const generateBlockedByMissingFrameworkContract = Boolean(
    selectedTemplateNeedsFrameworkContract &&
      generateForm.patientId &&
      generateFrameworkContracts !== null &&
      generateFrameworkContracts.length === 0,
  );
  const currentDetailTemplate = useMemo(
    () => templateForDocument(templates, detail),
    [detail, templates],
  );
  // Outdated order documents (`terms_current: false`) of patients too, whose
  // lead wizard is frozen: the signature dialog says «Устарел», and one click
  // makes the new version and opens its signature dialog (owner 2026-11-15).
  const canRenewOutdated = useCanRenewOutdatedDocuments() && canManage;
  const pageOutdatedIds = useMemo(
    () => outdatedDocumentIds(detail ? [...documents, detail] : documents),
    [detail, documents],
  );
  const detailOutdated = Boolean(detail && isOutdatedCurrentVersion(detail));
  const detailValidityRenewal = detail ? validityRenewalKind(detail) : null;
  const outdatedRenewal = useOutdatedDocumentRenewal({
    onRenewed: (created) => {
      refresh();
      if (detail?.id !== created.id) openDocument(created.id);
      // «Передать клиенту» in the dialog: the open document's portal block
      // and header show the release at once (QA 2026-11-16 S3-8).
      else setDetailReloadNonce((value) => value + 1);
    },
    onNeedsForm: (previousId) => {
      const target = detail?.id === previousId ? detail : null;
      if (target) void openReplacementTemplate(target);
      else openDocument(previousId);
    },
  });
  // «Создать новую версию» from a card whose template needs manual input
  // lands here with `new_version=1`: the replacement form opens prefilled.
  const requestedNewVersion = searchParams.get("new_version") === "1";
  const newVersionOpened = useRef("");
  useEffect(() => {
    if (!requestedNewVersion || !canManage || !detail || !currentDetailTemplate) return;
    if (newVersionOpened.current === detail.id) return;
    if (!detail.is_latest_version || detail.status === "archived") return;
    newVersionOpened.current = detail.id;
    void openReplacementTemplate(detail);
    // openReplacementTemplate reads the current detail; it runs once per document.
  }, [requestedNewVersion, canManage, detail, currentDetailTemplate]);
  const canReviewSelectedDocument = Boolean(
    !canManage &&
      canManageIntake &&
      detail &&
      detail.ursprung === "interpreter_upload" &&
      detail.status === "draft",
  );
  const availableTemplateBlocks = useMemo(() => {
    const allowed = new Set(selectedTemplate?.text_block_keys ?? []);
    return templateTextBlocks.filter((block) => allowed.has(block.key));
  }, [selectedTemplate, templateTextBlocks]);
  const generatedManualTextDraft = useMemo(() => {
    if (!selectedTemplate) return "";
    const patient = patients.find((item) => item.id === generateForm.patientId);
    const order = generateOrders.find((item) => item.id === generateForm.orderId);
    const appointment = generateAppointments.find(
      (item) => item.id === generateForm.appointmentId,
    );
    const patientLabel = patient ? patientOptionLabel(patient) : "";
    const patientAddressee = patient
      ? patientDocumentAddresseeLabel(patient.id, patients)
      : "";
    return buildGeneratedDocumentManualTextDraft({
      template: selectedTemplate,
      form: generateForm,
      patientLabel,
      patientAddressee,
      orderNumber: order?.order_number,
      appointment,
      availableTemplateBlocks,
      lang,
      labels: {
        documentDate: metaText.documentDate,
        sourceInstitution: metaText.sourceInstitution,
        addresseePerson: metaText.addresseePerson,
        ordersPatient: t.orders_patient,
        ordersTitle: t.orders_title,
        appointmentsTitle: t.appointments_title,
        sectionBindings: t.documents_section_bindings,
        textBlocks: t.documents_text_blocks,
      },
      formatDisplayDate: formatDate,
    });
  }, [
    availableTemplateBlocks,
    generateAppointments,
    generateForm,
    generateOrders,
    lang,
    metaText.addresseePerson,
    metaText.documentDate,
    metaText.sourceInstitution,
    patients,
    selectedTemplate,
    t.appointments_title,
    t.documents_section_bindings,
    t.documents_text_blocks,
    t.orders_patient,
    t.orders_title,
  ]);
  const displayedGeneratedManualText = generateForm.manualTextDirty
    ? generateForm.manualText
    : generatedManualTextDraft;
  const activePortalShares = useMemo(
    () =>
      shares.filter(
        (share) => share.target_user_role === "patient" && !share.revoked_at,
      ),
    [shares],
  );
  const confirmedPortalShares = useMemo(
    () => activePortalShares.filter((share) => share.confirmed).length,
    [activePortalShares],
  );
  const hasActivePatientPortalUser = Boolean(
    detail?.has_active_patient_portal_user,
  );
  // An archived version or a document whose file was deleted is not handed
  // out (the server refuses it too).
  const selectedDocumentReleasable = Boolean(
    detail?.has_stored_file && detail.status !== "archived",
  );
  // A draft can be signed but never released to the portal (server 422).
  const selectedDocumentIsDraft = detail?.status === "draft";
  const canReleaseSelectedDocumentToPortal = Boolean(
    detail?.patient_id &&
      hasActivePatientPortalUser &&
      selectedDocumentReleasable &&
      !selectedDocumentIsDraft,
  );
  const portalBlockedByMissingActiveUser = Boolean(
    detail?.patient_id && !hasActivePatientPortalUser,
  );

  useEffect(() => {
    setSelectedId(
      routeDocumentId ?? (legacyEmbedDetailOnly ? legacyQueryDocumentId : ""),
    );
  }, [legacyEmbedDetailOnly, legacyQueryDocumentId, routeDocumentId]);

  useEffect(() => {
    if (routeDocumentId || legacyEmbedDetailOnly || !legacyQueryDocumentId) {
      return;
    }

    const next = new URLSearchParams(searchParams);
    next.delete("document");
    next.delete("embed");
    const search = next.toString();
    staffGo(`/documents/${legacyQueryDocumentId}${search ? `?${search}` : ""}`);
  }, [
    legacyEmbedDetailOnly,
    legacyQueryDocumentId,
    routeDocumentId,
    searchParams,
    staffGo,
  ]);

  const documentsPath = useMemo(
    () => buildDocumentsPath({ ...filters, search: deferredSearch }),
    [deferredSearch, filters],
  );

  useEffect(() => {
    if (!uploadNeedsGrant) return;
    let active = true;
    fetchDocumentUploadAccess()
      .then((access) => {
        if (active) setUploadGranted(access.can_upload === true);
      })
      .catch(() => {
        if (active) setUploadGranted(false);
      });
    return () => {
      active = false;
    };
  }, [uploadNeedsGrant]);

  useEffect(() => {
    if (!canView) return;
    let active = true;
    async function loadLookups() {
      const lookups = await fetchDocumentLookups(canManage, canViewProviders);
      if (!active) return;
      startTransition(() => {
        setPatients(lookups.patients);
        setProviders(lookups.providers);
        setStaff(lookups.staff);
        setCategories(lookups.categories);
        setArts(lookups.arts);
        setTemplates(lookups.templates);
        setTemplateTextBlocks(lookups.textBlocks);
      });
    }
    void loadLookups();
    return () => {
      active = false;
    };
  }, [canManage, canView, canViewProviders]);

  // An imported template was activated or disabled: "generate from template"
  // offers the new list at once.
  function reloadTemplateCatalog() {
    clearApiCache("/documents/templates");
    void fetchDocumentLookups(canManage, canViewProviders)
      .then((lookups) => setTemplates(lookups.templates))
      .catch(() => undefined);
  }

  useEffect(() => {
    if (!canView) return;
    let active = true;
    const quiet = quietReloadRef.current;
    quietReloadRef.current = false;
    async function loadDocuments() {
      if (!quiet) setBusy(true);
      setError("");
      try {
        const page = await fetchDocumentListPage(documentsPath, 0);
        if (!active) return;
        startTransition(() => {
          setDocuments(page.items);
          setDocumentsHaveMore(page.has_more);
        });
      } catch (nextError) {
        if (!active) return;
        setDocuments([]);
        setDocumentsHaveMore(false);
        setError(
          nextError instanceof Error
            ? nextError.message
            : documentsFailedLoadDocumentsText,
        );
      } finally {
        if (active) setBusy(false);
      }
    }
    void loadDocuments();
    return () => {
      active = false;
    };
  }, [canView, documentsFailedLoadDocumentsText, documentsPath, version]);

  async function loadMoreDocuments() {
    if (documentsMoreBusy) return;
    setDocumentsMoreBusy(true);
    try {
      const page = await fetchDocumentListPage(documentsPath, documents.length);
      setDocuments((current) => {
        const known = new Set(current.map((document) => document.id));
        return [...current, ...page.items.filter((document) => !known.has(document.id))];
      });
      setDocumentsHaveMore(page.has_more);
    } catch (nextError) {
      setError(
        nextError instanceof Error ? nextError.message : documentsFailedLoadDocumentsText,
      );
    } finally {
      setDocumentsMoreBusy(false);
    }
  }

  useEffect(() => {
    if (!canManageIntake) {
      setIntakeQueue([]);
      setIntakeBusy(false);
      setIntakeError("");
      setIntakeActionId("");
      return;
    }
    let active = true;
    async function loadIntakeQueue() {
      setIntakeBusy(true);
      setIntakeError("");
      try {
        const rows = await fetchDocumentIntakeQueue();
        if (!active) return;
        startTransition(() => setIntakeQueue(rows));
      } catch (nextError) {
        if (!active) return;
        setIntakeQueue([]);
        setIntakeError(
          nextError instanceof Error
            ? nextError.message
            : documentsFailedLoadIntakeQueueText,
        );
      } finally {
        if (active) setIntakeBusy(false);
      }
    }
    void loadIntakeQueue();
    return () => {
      active = false;
    };
  }, [canManageIntake, documentsFailedLoadIntakeQueueText, version]);

  useEffect(() => {
    if (!canViewQueue) {
      setTranslationQueue([]);
      setTranslationQueueBusy(false);
      setTranslationQueueError("");
      return;
    }
    let active = true;
    async function loadTranslationQueue() {
      setTranslationQueueBusy(true);
      setTranslationQueueError("");
      try {
        const rows = await fetchTranslationRequestQueue(translationQueueStatus);
        if (!active) return;
        startTransition(() => setTranslationQueue(rows));
      } catch (nextError) {
        if (!active) return;
        setTranslationQueue([]);
        setTranslationQueueError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_load_document,
        );
      } finally {
        if (active) setTranslationQueueBusy(false);
      }
    }
    void loadTranslationQueue();
    return () => {
      active = false;
    };
  }, [
    canViewQueue,
    translationQueueStatus,
    t.documents_failed_load_document,
    version,
  ]);

  useEffect(() => {
    setSelectedDocumentIds((current) =>
      current.filter((id) => documents.some((item) => item.id === id)),
    );
  }, [documents]);

  useEffect(() => {
    if (!canView || !activeDocumentDetailId) {
      setDetail(null);
      setDetailVersions([]);
      setTranslationRequests([]);
      setTranslationDrafts({});
      setTextExtraction(null);
      setEditForm(null);
      setShares([]);
      return;
    }
    let active = true;
    async function loadDetail() {
      setDetailBusy(true);
      setDetailError("");
      setTranslationError("");
      setTextExtractionError("");
      try {
        const {
          detail: documentResponse,
          shares: shareResponse,
          versions: versionResponse,
          translationRequests: translationResponse,
          textExtraction: extractionResponse,
        } = await fetchDocumentDetailBundle(activeDocumentDetailId, canViewShares);
        if (!active) return;
        setDetail(documentResponse);
        setDetailVersions(versionResponse);
        setTranslationRequests(translationResponse);
        setTextExtraction(extractionResponse);
        setEditForm(reviewEditForm(documentResponse));
        setShares(shareResponse);
      } catch (nextError) {
        if (!active) return;
        setDetail(null);
        setDetailVersions([]);
        setTranslationRequests([]);
        setTranslationDrafts({});
        setTextExtraction(null);
        setEditForm(null);
        setShares([]);
        // A missing, malformed or another person's document reads alike, in the
        // user's language (QA 2026-11-12, B S3-2: "Document not found").
        setDetailError(
          nextError instanceof ApiRequestError && nextError.status !== undefined
            ? recordLoadErrorText(nextError)
            : nextError instanceof Error
              ? nextError.message
              : documentsFailedLoadDocumentText,
        );
      } finally {
        if (active) setDetailBusy(false);
      }
    }
    void loadDetail();
    return () => {
      active = false;
    };
  }, [
    activeDocumentDetailId,
    canViewShares,
    canView,
    documentsFailedLoadDocumentText,
    detailReloadNonce,
  ]);

  useEffect(() => {
    if (!uploadOpen || !uploadForm.patientId) {
      setUploadOrders([]);
      setUploadAppointments([]);
      return;
    }
    let active = true;
    async function loadUploadContext() {
      const { orders: orderRows, appointments: appointmentRows } =
        await fetchPatientDocumentContext(uploadForm.patientId);
      if (!active) return;
      setUploadOrders(orderRows);
      setUploadAppointments(appointmentRows);
    }
    void loadUploadContext();
    return () => {
      active = false;
    };
  }, [uploadForm.patientId, uploadOpen]);

  useEffect(() => {
    // Seed a draft for each request, but KEEP any existing draft so unsaved
    // edits (source language/text, translated text, notes) survive a refresh of
    // translationRequests — realtime events, the assignee auto-save, or a reload
    // would otherwise wipe in-progress work before "Save workspace" runs.
    const next: Record<string, TranslationWorkspaceDraft> = {};
    for (const request of translationRequests) {
      next[request.id] =
        translationDraftsRef.current[request.id] ??
        translationWorkspaceDraftFromRequest(request);
    }
    translationDraftsRef.current = next;
    setTranslationDrafts(next);
  }, [translationRequests]);

  useEffect(() => {
    if (templates.length === 0) return;
    setGenerateForm((current) => {
      const fallbackTemplate =
        templates.find((template) => template.id === DEFAULT_GENERATE_TEMPLATE_ID) ??
        templates[0];
      const nextTemplate =
        templates.find((template) => template.id === current.templateId) ??
        fallbackTemplate;
      const allowedBlocks = new Set(nextTemplate.text_block_keys);
      return {
        ...current,
        templateId: nextTemplate.id,
        status: current.templateId
          ? current.status
          : nextTemplate.default_status,
        visibility: current.templateId
          ? current.visibility
          : nextTemplate.default_visibility,
        language: current.templateId
          ? current.language
          : resolveTemplateLanguage(current.patientId, nextTemplate, patients),
        documentLanguage: current.templateId
          ? current.documentLanguage
          : resolveTemplateLanguage(current.patientId, nextTemplate, patients),
        accessCategory: current.templateId
          ? current.accessCategory
          : resolveGeneratedDocumentAccessCategory(
              nextTemplate,
              current.accessCategory,
            ),
        autoName: current.autoName || nextTemplate.default_auto_name,
        textBlockKeys: current.textBlockKeys.filter((key) =>
          allowedBlocks.has(key),
        ),
      };
    });
  }, [patients, templates]);

  useEffect(() => {
    if (!templateOpen || !generateForm.patientId) {
      setGenerateOrders([]);
      setGenerateAppointments([]);
      setGenerateFrameworkContracts(null);
      setGeneratePatientBirthDate(null);
      return;
    }
    let active = true;
    async function loadGenerateContext() {
      const {
        orders: orderRows,
        appointments: appointmentRows,
        frameworkContracts,
        profile,
      } = await fetchPatientDocumentContext(generateForm.patientId);
      if (!active) return;
      setGenerateOrders(orderRows);
      setGenerateAppointments(appointmentRows);
      setGenerateFrameworkContracts(frameworkContracts);
      setGeneratePatientBirthDate(profile?.birth_date ?? null);
      setGenerateForm((current) =>
        current.patientId === generateForm.patientId
          ? {
              ...current,
              bindings: {
                ...patientPartyBindingDefaults(profile),
                ...current.bindings,
              },
            }
          : current,
      );
    }
    void loadGenerateContext();
    return () => {
      active = false;
    };
  }, [generateForm.patientId, templateOpen]);

  useEffect(() => {
    if (!generateForm.replaceDocumentId) return;
    if (
      detail?.id === generateForm.replaceDocumentId &&
      detail.patient_id === generateForm.patientId &&
      currentDetailTemplate?.id === selectedTemplate?.id
    ) {
      return;
    }
    setGenerateForm((current) =>
      current.replaceDocumentId
        ? { ...current, replaceDocumentId: "" }
        : current,
    );
  }, [
    detail?.id,
    detail?.patient_id,
    currentDetailTemplate?.id,
    generateForm.patientId,
    generateForm.replaceDocumentId,
    selectedTemplate?.id,
  ]);

  useEffect(() => {
    if (!detail || !editForm?.patientId || !canManage) {
      setDetailOrders([]);
      setDetailAppointments([]);
      return;
    }
    const patientId = editForm.patientId;
    let active = true;
    async function loadDetailContext() {
      const { orders: orderRows, appointments: appointmentRows } =
        await fetchPatientDocumentContext(patientId);
      if (!active) return;
      setDetailOrders(orderRows);
      setDetailAppointments(appointmentRows);
    }
    void loadDetailContext();
    return () => {
      active = false;
    };
  }, [canManage, detail, editForm?.patientId]);

  function refresh() {
    startTransition(() => setVersion((current) => current + 1));
  }

  // The same list again while it stays mounted. The loader swap unmounted every
  // row with its signature dialog: one reopened right after a finished signature
  // closed by itself while that signature's reload ran (CI nightly 2026-12-10).
  function reloadQuietly() {
    quietReloadRef.current = true;
    refresh();
  }

  /** The list and the open document: a signature adds a version (QA T1-13). */
  function refreshWithDetail() {
    reloadQuietly();
    setDetailReloadNonce((value) => value + 1);
  }

  function closeDocumentOverlayLayers() {
    setTemplateOpen(false);
    setUploadOpen(false);
    setIntakeUploadOpen(false);
    setTranslationRequestOpen(false);
    setMetadataEditOpen(false);
    setShareCreateOpen(false);
    setDeleteOpen(false);
    setDeleteTarget(null);
    setSelectedId("");
  }

  function openDocument(id: string) {
    flushSync(closeDocumentOverlayLayers);
    const next = new URLSearchParams(searchParams);
    next.delete("document");
    next.delete("embed");
    if (
      isTranslationRequestsRoute ||
      searchParams.get("from") === "translation-requests"
    ) {
      next.set("from", "translation-requests");
    } else if (isIntakeRoute || searchParams.get("from") === "intake") {
      next.set("from", "intake");
    } else {
      next.delete("from");
    }
    const search = next.toString();
    staffGo(`/documents/${id}${search ? `?${search}` : ""}`);
  }

  function openIntakeDocument(id: string) {
    if (!canManage) {
      openDocument(id);
      return;
    }
    setSaveError("");
    const action = intakeOpenAction(selectedId, detail?.id, id);
    if (action === "reset-form" && detail) {
      setEditForm(reviewEditForm(detail));
    } else if (action === "reload") {
      setDetailReloadNonce((value) => value + 1);
    } else {
      setDetail(null);
      setEditForm(null);
      setSelectedId(id);
    }
    setMetadataEditOpen(true);
  }

  function requestDocumentDeletion(
    document: Pick<DocumentItem, "id" | "auto_name" | "original_filename" | "deletion_protected">,
    fromIntake = false,
  ) {
    if (document.deletion_protected) return;
    setDeleteError("");
    setDeleteReason("");
    setDeleteTarget({
      fromIntake,
      id: document.id,
      name: document.original_filename ?? document.auto_name,
    });
    setDeleteOpen(true);
  }

  function toggleDocumentSelection(id: string, checked: boolean) {
    setSelectedDocumentIds((current) => {
      if (checked) {
        return current.includes(id) ? current : [...current, id];
      }
      return current.filter((value) => value !== id);
    });
  }

  function addIntakeUploadFiles(files: Iterable<File>) {
    const incoming = Array.from(files);
    if (incoming.length === 0) return;

    setIntakeUploadError("");
    setIntakeUploadItems((current) => {
      const existing = new Set(
        current.map(
          (item) =>
            `${item.file.name}:${item.file.size}:${item.file.lastModified}`,
        ),
      );
      const additions = incoming.flatMap((file) => {
        const fingerprint = `${file.name}:${file.size}:${file.lastModified}`;
        if (existing.has(fingerprint)) return [];
        existing.add(fingerprint);
        return [{
          id: `${fingerprint}:${crypto.randomUUID()}`,
          file,
          status: file.size > MAX_DOCUMENT_UPLOAD_BYTES ? "error" as const : "queued" as const,
          error:
            file.size > MAX_DOCUMENT_UPLOAD_BYTES
              ? metaText.intakeTooLarge(file.name)
              : "",
        }];
      });
      void findIntakeDuplicates(additions);
      return [...current, ...additions];
    });
  }

  // A file name the archive already holds is flagged, not refused: the same
  // name may be a new version (client 2026-12-12).
  async function findIntakeDuplicates(items: IntakeUploadItem[]) {
    for (const item of items) {
      const duplicates = await documentsLikeFile(item.file);
      if (duplicates.labels.length === 0) continue;
      setIntakeUploadItems((current) =>
        current.map((entry) => (entry.id === item.id ? { ...entry, duplicates } : entry)),
      );
    }
  }

  async function handleIntakeScan() {
    if (intakeScanBusy || intakeUploadBusy) return;
    setIntakeScanBusy(true);
    setIntakeUploadError("");
    try {
      const status = await fetchScanBridgeStatus();
      setScanBridgeReady(Boolean(status?.scanner));
      if (!status) throw new ScanBridgeError("unreachable", "");
      if (!status.scanner) throw new ScanBridgeError("no_scanner", "");
      if (status.busy) throw new ScanBridgeError("busy", "");
      addIntakeUploadFiles([await scanViaBridge()]);
    } catch (scanError) {
      setIntakeUploadError(scanBridgeErrorMessage(scanError, lang));
    } finally {
      setIntakeScanBusy(false);
    }
  }

  function handleIntakeDrop(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    setIntakeDragActive(false);
    if (intakeUploadBusy) return;
    addIntakeUploadFiles(event.dataTransfer.files);
  }

  async function handleIntakeBatchUpload(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const uploadable = intakeUploadItems.filter(
      (item) => item.status === "queued" || (item.status === "error" && item.file.size <= MAX_DOCUMENT_UPLOAD_BYTES),
    );
    if (uploadable.length === 0) {
      setIntakeUploadError(metaText.intakeNoFiles);
      return;
    }

    setIntakeUploadBusy(true);
    setIntakeUploadError("");
    let cursor = 0;
    let completed = 0;
    let failed = 0;
    const failureMessages = new Set<string>();
    const worker = async () => {
      while (cursor < uploadable.length) {
        const item = uploadable[cursor];
        cursor += 1;
        setIntakeUploadItems((current) =>
          current.map((candidate) =>
            candidate.id === item.id
              ? { ...candidate, status: "uploading", error: "" }
              : candidate,
          ),
        );
        try {
          const formData = new FormData();
          formData.append("file", item.file);
          formData.append("manual_intake", "true");
          await uploadDocument(formData);
          completed += 1;
          setIntakeUploadItems((current) =>
            current.map((candidate) =>
              candidate.id === item.id
                ? { ...candidate, status: "uploaded", error: "" }
                : candidate,
            ),
          );
        } catch (nextError) {
          failed += 1;
          const failureMessage =
            nextError instanceof Error
              ? nextError.message
              : t.documents_failed_upload;
          failureMessages.add(failureMessage);
          setIntakeUploadItems((current) =>
            current.map((candidate) =>
              candidate.id === item.id
                ? {
                    ...candidate,
                    status: "error",
                    error: failureMessage,
                  }
                : candidate,
            ),
          );
        }
      }
    };

    try {
      await Promise.all(
        Array.from(
          { length: Math.min(3, uploadable.length) },
          () => worker(),
        ),
      );
      if (completed > 0) {
        setNotice(metaText.intakeUploadedNotice(completed));
        refresh();
      }
      if (failed > 0) {
        setIntakeUploadError(
          metaText.intakeUploadFailedNotice(
            failed,
            Array.from(failureMessages).join(" "),
          ),
        );
      }
    } finally {
      setIntakeUploadBusy(false);
    }
  }

  function handleUploadFileChange(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0] ?? null;
    setUploadForm((current) => ({
      ...current,
      file,
    }));
    setUploadDuplicates(NO_UPLOAD_DUPLICATES);
    if (file) {
      void documentsLikeFile(file).then((duplicates) => {
        setUploadDuplicates((current) => (duplicates.labels.length > 0 ? duplicates : current));
      });
    }
  }

  async function handleUpload(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!uploadForm.file) {
      setUploadError(t.documents_file_required);
      return;
    }
    const constrainedUpload = !canManage;
    const isInterpreterRole =
      user?.role === "interpreter" || user?.role === "teamlead_interpreter";
    if (constrainedUpload && isInterpreterRole && !uploadForm.patientId) {
      setUploadError(
        lang === "de"
          ? "Bitte wählen Sie zuerst einen zugewiesenen Patienten aus, bevor Sie das Dokument hochladen."
          : "Выберите привязанного пациента перед загрузкой документа.",
      );
      return;
    }
    if (
      !uploadForm.patientId &&
      !uploadForm.orderId &&
      !uploadForm.appointmentId
    ) {
      setUploadError(t.documents_link_context_required);
      return;
    }
    setUploadBusy(true);
    setUploadError("");
    try {
      const formData = new FormData();
      formData.append("file", uploadForm.file);
      if (uploadForm.patientId)
        formData.append("patient_id", uploadForm.patientId);
      if (uploadForm.orderId) formData.append("order_id", uploadForm.orderId);
      if (uploadForm.appointmentId)
        formData.append("appointment_id", uploadForm.appointmentId);
      const uploadAutoName =
        uploadForm.autoName.trim() ||
        buildStandardDocumentNameFromMetadata({
          category: uploadForm.category,
          medicalSpecialty: uploadForm.medicalSpecialty,
          art: uploadForm.art,
          isMedical: uploadForm.isMedical,
          documentDate: uploadForm.documentDate,
          fallbackDocumentDate: new Date(),
          sourcePerson: uploadForm.sourcePerson,
          sourceInstitution: uploadForm.sourceInstitution,
          legacySource: uploadForm.ursprung,
          legacySourceInstitution: uploadForm.klinik,
          addresseePerson: uploadForm.addresseePerson,
          addresseeInstitution: uploadForm.addresseeInstitution,
          patientAddressee: patientDocumentAddresseeLabel(
            uploadForm.patientId,
            patients,
          ),
        });
      if (uploadAutoName) formData.append("auto_name", uploadAutoName);
      if (!uploadForm.autoName.trim()) {
        formData.append("auto_name_generated", "true");
      }
      if (uploadForm.art.trim()) formData.append("art", uploadForm.art.trim());
      if (uploadForm.category) formData.append("category", uploadForm.category);
      if (uploadForm.medicalSpecialty) {
        formData.append("medical_specialty", uploadForm.medicalSpecialty);
      }
      formData.append(
        "status",
        constrainedUpload && user?.role === "interpreter"
          ? "draft"
          : uploadForm.status,
      );
      formData.append(
        "visibility",
        constrainedUpload ? "internal" : uploadForm.visibility,
      );
      if (uploadForm.isMedical || uploadMedicalLocked) formData.append("is_medical", "true");
      if (uploadForm.klinik.trim())
        formData.append("klinik", uploadForm.klinik.trim());
      if (!constrainedUpload && uploadForm.ursprung.trim())
        formData.append("ursprung", uploadForm.ursprung.trim());
      formData.append("document_direction", uploadForm.documentDirection);
      formData.append("document_variant", uploadForm.documentVariant);
      if (uploadForm.documentLanguage.trim())
        formData.append("document_language", uploadForm.documentLanguage.trim());
      formData.append("access_category", uploadForm.accessCategory);
      if (uploadForm.documentDate)
        formData.append("document_date", uploadForm.documentDate);
      if (uploadForm.sourcePerson.trim())
        formData.append("source_person", uploadForm.sourcePerson.trim());
      if (uploadForm.sourceProviderId.trim())
        formData.append("source_provider_id", uploadForm.sourceProviderId.trim());
      if (uploadForm.sourceInstitution.trim())
        formData.append("source_institution", uploadForm.sourceInstitution.trim());
      if (uploadForm.addresseePerson.trim())
        formData.append("addressee_person", uploadForm.addresseePerson.trim());
      if (uploadForm.addresseeInstitution.trim())
        formData.append(
          "addressee_institution",
          uploadForm.addresseeInstitution.trim(),
        );
      if (!constrainedUpload && uploadForm.financialStatus)
        formData.append("financial_status", uploadForm.financialStatus);
      if (!constrainedUpload && uploadForm.paymentDueDate)
        formData.append("payment_due_date", uploadForm.paymentDueDate);
      if (!constrainedUpload && uploadForm.paymentDate)
        formData.append("payment_date", uploadForm.paymentDate);
      if (!constrainedUpload && uploadForm.paymentMethod)
        formData.append("payment_method", uploadForm.paymentMethod);
      if (uploadForm.notes.trim())
        formData.append("notes", uploadForm.notes.trim());
      if (uploadForm.validUntil)
        formData.append("valid_until", uploadForm.validUntil);
      if (uploadForm.replacesDocumentId)
        formData.append("replaces_document_id", uploadForm.replacesDocumentId);
      const response = await uploadDocument(formData);
      const constrainedMedicalUpload =
        constrainedUpload && (uploadForm.isMedical || uploadMedicalLocked);
      setNotice(
        constrainedMedicalUpload
          ? lang === "de"
            ? "Das Dokument wurde als Entwurf zur Prüfung an Teamlead / Manager hochgeladen."
            : "Документ загружен в черновик на проверку тимлиду / менеджеру."
          : constrainedUpload
            ? t.documents_uploaded_internal_review
            : response.needs_categorization
              ? t.documents_uploaded_to_intake
              : t.documents_uploaded,
      );
      setUploadOpen(false);
      refresh();
      if (response.auto_naming_status === "queued") {
        window.setTimeout(refresh, 3_500);
        window.setTimeout(refresh, 10_000);
      }
      if (response.id && !constrainedMedicalUpload) openDocument(response.id);
    } catch (nextError) {
      setUploadError(formatDocumentUploadError(nextError, lang, t.documents_failed_upload));
    } finally {
      setUploadBusy(false);
    }
  }

  async function handleAssignSelectedToPatient(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!assignPatientId || assignPatientBusy || selectedDocumentIds.length === 0) return;
    // Only unfiled documents move: one already with a patient or a lead is
    // never re-filed from this bulk action.
    const selectedSet = new Set(selectedDocumentIds);
    const unfiledIds = documents
      .filter((item) => selectedSet.has(item.id) && !item.patient_id && !item.lead_id)
      .map((item) => item.id);
    const skipped = selectedDocumentIds.length - unfiledIds.length;
    setAssignPatientBusy(true);
    setAssignPatientError("");
    const failedIds: string[] = [];
    let firstError = "";
    let filed = 0;
    // One request per document: each keeps the server's access checks and audit row.
    for (const documentId of unfiledIds) {
      try {
        await updateDocument(documentId, { patient_id: assignPatientId });
        filed += 1;
      } catch (assignError) {
        failedIds.push(documentId);
        if (!firstError) {
          firstError = assignError instanceof Error ? assignError.message : String(assignError);
        }
      }
    }
    setAssignPatientBusy(false);
    setSelectedDocumentIds(failedIds);
    startTransition(() => setVersion((current) => current + 1));
    const patient = patients.find((item) => item.id === assignPatientId);
    const patientName = patient ? patientOptionLabel(patient) : "";
    const skippedText =
      skipped > 0
        ? lang === "de"
          ? ` Übersprungen (schon zugeordnet): ${skipped}.`
          : ` Пропущено (уже привязаны): ${skipped}.`
        : "";
    if (failedIds.length === 0) {
      setAssignPatientOpen(false);
      setAssignPatientId("");
      setNotice(
        (lang === "de"
          ? `${filed} Dokumente ${patientName} zugeordnet.`
          : `Привязано к пациенту ${patientName}: ${filed}.`) + skippedText,
      );
      return;
    }
    setAssignPatientError(
      (lang === "de"
        ? `Zugeordnet: ${filed}, nicht zugeordnet: ${failedIds.length}. ${firstError}`
        : `Привязано: ${filed}, не привязано: ${failedIds.length}. ${firstError}`) + skippedText,
    );
  }

  async function handleApplyClassificationSuggestion(item: DocumentItem) {
    if (!item.classification_suggestion) return;
    setIntakeActionId(item.id);
    setNotice("");
    setError("");
    try {
      await updateDocument(item.id, {
        art: item.classification_suggestion.art,
        category: item.classification_suggestion.category,
        is_medical: item.classification_suggestion.is_medical,
        status:
          item.ursprung === "interpreter_upload" && item.status === "draft"
            ? "active"
            : undefined,
      });
      setNotice(
        item.ursprung === "interpreter_upload" && item.status === "draft"
          ? t.documents_classification_applied_released
          : t.documents_classification_applied,
      );
      refresh();
    } catch (nextError) {
      setError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_apply_classification,
      );
    } finally {
      setIntakeActionId("");
    }
  }

  function updateBindingField(key: string, value: string) {
    setGenerateError("");
    setGenerateForm((current) => ({
      ...current,
      bindings: { ...current.bindings, [key]: value },
    }));
  }

  function applyGenerateTemplate(templateId: string) {
    const template = templates.find((item) => item.id === templateId);
    setGenerateError("");
    setGenerateForm((current) => {
      if (!template) {
        return {
          ...current,
          templateId,
          replaceDocumentId: "",
          textBlockKeys: [],
          manualText: "",
          manualTextDirty: false,
          bindings: {},
        };
      }
      const previousTemplate = templates.find(
        (item) => item.id === current.templateId,
      );
      const allowedBlocks = new Set(template.text_block_keys);
      const nextLanguage = resolveTemplateLanguage(
        current.patientId,
        template,
        patients,
      );
      return {
        ...current,
        templateId,
        autoName:
          !current.autoName ||
          current.autoName === previousTemplate?.default_auto_name
            ? template.default_auto_name
            : current.autoName,
        status: template.default_status,
        visibility: template.default_visibility,
        language: template.supported_languages.includes(current.language)
          ? current.language
          : nextLanguage,
        documentLanguage: template.supported_languages.includes(
          current.documentLanguage,
        )
          ? current.documentLanguage
          : nextLanguage,
        accessCategory: resolveGeneratedDocumentAccessCategory(
          template,
          current.accessCategory,
        ),
        replaceDocumentId:
          detail &&
          current.replaceDocumentId === detail.id &&
          detail.patient_id === current.patientId &&
          currentDetailTemplate?.id === template.id
            ? current.replaceDocumentId
            : "",
        textBlockKeys: current.textBlockKeys.filter((key) =>
          allowedBlocks.has(key),
        ),
        manualText: "",
        manualTextDirty: false,
        bindings:
          template.id === current.templateId
            ? current.bindings
            : {
                ...keepPatientPartyBindings(current.bindings),
                ...(template.id === "enhanced_due_diligence"
                  ? enhancedDueDiligenceBindingDefaults()
                  : {}),
              },
      };
    });
  }

  async function openReplacementTemplate(document: DocumentItem) {
    const template = templateForDocument(templates, document);
    if (!template || !document.patient_id) {
      setNotice(t.documents_not_linked_template);
      return;
    }
    let extractedText =
      detail?.id === document.id ? textExtraction?.extracted_text : null;
    if (
      detail?.id === document.id &&
      !extractedText &&
      document.has_stored_file &&
      (document.mime_type?.startsWith("application/pdf") ||
        document.mime_type?.startsWith("text/") ||
        document.mime_type?.startsWith("text/html"))
    ) {
      setTextExtractionBusy(true);
      setTextExtractionError("");
      try {
        const response = await runDocumentTextExtraction(document.id);
        setTextExtraction(response);
        extractedText = response.extracted_text;
      } catch (nextError) {
        setTextExtractionError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_extract,
        );
      } finally {
        setTextExtractionBusy(false);
      }
    }
    setGenerateForm({
      templateId: template.id,
      patientId: document.patient_id,
      orderId: document.order_id ?? "",
      appointmentId: document.appointment_id ?? "",
      replaceDocumentId: document.id,
      autoName: document.auto_name,
      status:
        document.status === "archived"
          ? template.default_status
          : (document.status as DocumentStatus),
      visibility: (document.visibility as DocumentVisibility) ?? "patient_visible",
      language: resolveTemplateLanguage(document.patient_id, template, patients),
      titleOverride: "",
      introduction: "",
      closingNote: "",
      klinik: document.klinik ?? "",
      ursprung: document.ursprung ?? "",
      documentDirection: document.document_direction ?? "outgoing",
      documentVariant: document.document_variant ?? "original",
      documentLanguage:
        offeredDocumentLanguage(document.document_language) ??
        resolveTemplateLanguage(document.patient_id, template, patients),
      accessCategory:
        document.access_category ??
        resolveGeneratedDocumentAccessCategory(template, "internal"),
      documentDate: document.document_date ?? appDateKey(),
      sourcePerson: document.source_person ?? "",
      sourceInstitution: document.source_institution ?? document.klinik ?? "GMED",
      addresseePerson:
        document.addressee_person ??
        patientDocumentAddresseeLabel(document.patient_id, patients),
      addresseeInstitution: document.addressee_institution ?? "",
      financialStatus: document.financial_status ?? "",
      paymentDueDate: document.payment_due_date ?? "",
      paymentDate: document.payment_date ?? "",
      paymentMethod: document.payment_method ?? "",
      notes: document.notes ?? "",
      textBlockKeys: [],
      manualText: document.generated_manual_text ?? "",
      manualTextDirty: Boolean(document.generated_manual_text?.trim()),
      bindings: hydrateDocumentBindings(
        template.id,
        document.generated_bindings,
        extractedText,
      ),
    });
    setGenerateError("");
    setTemplateOpen(true);
  }

  async function handleGenerateDocument(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selectedTemplate) {
      setGenerateError(t.documents_choose_template);
      return;
    }
    if (!generateForm.patientId) {
      setGenerateError(t.documents_patient_context_required);
      return;
    }
    if (selectedTemplateRequiresOrder && !generateForm.orderId) {
      setGenerateError(orderContextRequiredMessage);
      return;
    }
    if (
      selectedTemplateIsFreeText &&
      !displayedGeneratedManualText.trim()
    ) {
      setGenerateError(metaText.freeTextRequired);
      return;
    }
    if (selectedTemplate.id === "enhanced_due_diligence") {
      const amlError = validateEnhancedDueDiligenceBindings(
        generateForm.bindings,
        lang,
      );
      if (amlError) {
        setGenerateError(amlError);
        return;
      }
    }
    if (generateBlockedByMissingFrameworkContract) {
      setGenerateError(l("documents_scope_4"));
      return;
    }

    setGenerateBusy(true);
    setGenerateError("");
    try {
      // The changed consent choice is saved first; the form then prints it.
      if (printsConsentChoice(selectedTemplate.id) && consentEditor.current && !(await consentEditor.current.commit())) {
        return;
      }
      const response = await generateDocument(
        buildGenerateDocumentPayload({
          template: selectedTemplate,
          form: generateForm,
          patients,
          displayedManualText: displayedGeneratedManualText,
        }),
      );
      setTemplateOpen(false);
      setNotice(
        t.documents_generated_version.replace(
          "{version}",
          String(response.version_number ?? 1),
        ),
      );
      refresh();
      if (response.id) {
        openDocument(response.id);
        try {
          const preview = await createDocumentPreviewObjectUrl(response.id);
          replaceDocumentPreview({
            ...preview,
            id: response.id,
            title:
              response.original_filename ||
              response.auto_name ||
              selectedTemplate.label,
          });
        } catch {
          // The generated document remains selected even when inline preview is
          // unavailable, so the operator can retry from the document details.
        }
      }
    } catch (nextError) {
      setGenerateError(
        formatGenerateDocumentError(nextError, l, lang) || t.documents_failed_generate,
      );
    } finally {
      setGenerateBusy(false);
    }
  }

  async function handleOpenPreview() {
    if (!detail) return;
    if (detail.ursprung === "manual_intake" && canManage) {
      replaceDocumentPreview(null);
      setSaveError("");
      setMetadataEditOpen(true);
      return;
    }
    setDocumentPreviewBusy(true);
    setDocumentPreviewError("");
    try {
      const preview = await createDocumentPreviewObjectUrl(detail.id);
      replaceDocumentPreview({
        ...preview,
        id: detail.id,
        title: detail.original_filename ?? detail.auto_name,
      });
      setNotice(t.documents_preview_opened);
    } catch (nextError) {
      setDocumentPreviewError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_open_preview,
      );
    } finally {
      setDocumentPreviewBusy(false);
    }
  }

  async function handleGridDocumentPreview(id: string, title: string) {
    setDocumentPreviewBusy(true);
    setDocumentPreviewError("");
    setError("");
    try {
      // A saved translation opens in the translation editor: the original
      // document on the left, the editable translated text on the right.
      const translatedItem = documents.find((item) => item.id === id) ?? (detail?.id === id ? detail : null);
      if (canUpdateTranslation && translatedItem?.translation_source_document_id) {
        let initialText = translatedItem.generated_manual_text ?? "";
        if (!initialText.trim()) {
          const { blob, contentType } = await fetchDocumentBlob(id, true);
          if (contentType.split(";", 1)[0]?.trim().toLowerCase() === "text/plain") {
            initialText = await blob.text();
          }
        }
        setTranslationDialog({
          id: translatedItem.translation_source_document_id,
          title,
          language: null,
          editing: {
            translatedDocumentId: id,
            initialText,
            targetLanguage: translatedItem.document_language ?? "ru",
            sourceLanguage: null,
          },
        });
        return;
      }
      const preview = await createDocumentPreviewObjectUrl(id);
      replaceDocumentPreview({
        ...preview,
        id,
        title,
      });
      setNotice(t.documents_preview_opened);
    } catch (nextError) {
      const message =
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_open_preview;
      setDocumentPreviewError(message);
      setError(message);
    } finally {
      setDocumentPreviewBusy(false);
    }
  }

  // Older plain-text translations become a branded PDF (next version of the
  // same translated document); the preview then switches to the PDF.
  async function handleRenderTranslationPdf(documentId: string) {
    setDocumentPreviewBusy(true);
    setDocumentPreviewError("");
    try {
      const rendered = await renderDocumentTranslationPdf(documentId);
      clearApiCache("/documents");
      setVersion((current) => current + 1);
      await handleGridDocumentPreview(rendered.id, rendered.original_filename);
    } catch (nextError) {
      const message =
        nextError instanceof Error ? nextError.message : t.documents_failed_open_preview;
      setDocumentPreviewError(message);
      setError(message);
    } finally {
      setDocumentPreviewBusy(false);
    }
  }

  async function reloadTranslationRequests(documentId: string) {
    const rows = await fetchTranslationRequests(documentId);
    setTranslationRequests(rows);
  }

  function updateTranslationDraft(
    requestId: string,
    patch: Partial<TranslationWorkspaceDraft>,
  ) {
    const nextDraft: TranslationWorkspaceDraft = {
      assignedTo: translationDraftsRef.current[requestId]?.assignedTo ?? null,
      note: translationDraftsRef.current[requestId]?.note ?? "",
      sourceLanguage: translationDraftsRef.current[requestId]?.sourceLanguage ?? "",
      sourceText: translationDraftsRef.current[requestId]?.sourceText ?? "",
      translatedText: translationDraftsRef.current[requestId]?.translatedText ?? "",
      ...patch,
    };
    translationDraftsRef.current = {
      ...translationDraftsRef.current,
      [requestId]: nextDraft,
    };
    setTranslationDrafts((current) => ({
      ...current,
      [requestId]: nextDraft,
    }));
  }

  async function handleCreateTranslationRequest(
    event: FormEvent<HTMLFormElement>,
  ) {
    event.preventDefault();
    if (!detail) return;
    setTranslationBusy(true);
    setTranslationError("");
    try {
      await createTranslationRequest(detail.id, {
        requested_language: translationForm.requestedLanguage,
        note: translationForm.note.trim() || null,
      });
      await reloadTranslationRequests(detail.id);
      clearApiCache("/documents/translation-requests");
      clearApiCache("/documents/translation-requests?status=pending,in_progress");
      setVersion((current) => current + 1);
      setTranslationForm({ requestedLanguage: "de", note: "" });
      setTranslationRequestOpen(false);
      setNotice(t.documents_translation_created);
    } catch (nextError) {
      setTranslationError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_create_translation,
      );
    } finally {
      setTranslationBusy(false);
    }
  }

  async function handleRunTextExtraction() {
    if (!detail) return;
    setTextExtractionBusy(true);
    setTextExtractionError("");
    try {
      const response = await runDocumentTextExtraction(detail.id);
      setTextExtraction(response);
      await reloadTranslationRequests(detail.id);
      setNotice(t.documents_extraction_updated);
    } catch (nextError) {
      setTextExtractionError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_extract,
      );
    } finally {
      setTextExtractionBusy(false);
    }
  }

  async function handleUpdateTranslationRequest(
    requestId: string,
    status: string,
    patch?: Partial<TranslationWorkspaceDraft>,
    successMessage?: string,
    options?: TranslationUpdateOptions,
  ) {
    if (!detail) return;
    setTranslationBusy(true);
    setTranslationError("");
    try {
      const existingDraft = translationDraftsRef.current[requestId];
      const currentRequest = translationRequests.find(
        (request) => request.id === requestId,
      );
      const assignedToProvided =
        Boolean(options && "assignedTo" in options) ||
        Boolean(patch && "assignedTo" in patch);
      const assignedTo =
        options && "assignedTo" in options
          ? (options.assignedTo ?? null)
          : patch && "assignedTo" in patch
            ? (patch.assignedTo ?? null)
            : existingDraft?.assignedTo ?? currentRequest?.assigned_to ?? null;
      const draft: TranslationWorkspaceDraft = {
        assignedTo,
        note: patch?.note ?? existingDraft?.note ?? currentRequest?.note ?? "",
        sourceLanguage:
          patch?.sourceLanguage ??
          existingDraft?.sourceLanguage ??
          currentRequest?.source_language ??
          "",
        sourceText:
          patch?.sourceText ??
          existingDraft?.sourceText ??
          currentRequest?.source_text ??
          "",
        translatedText:
          patch?.translatedText ??
          existingDraft?.translatedText ??
          currentRequest?.translated_text ??
          "",
      };
      const shouldSendWorkspaceFields =
        options?.includeWorkspaceFields === true || status === "completed";
      const updatedRequest = await updateTranslationRequest(requestId, {
        status,
        ...(shouldSendWorkspaceFields
          ? {
              note: draft.note.trim() || null,
              source_language: draft.sourceLanguage || null,
              source_text: draft.sourceText.trim() || null,
              translated_text: draft.translatedText.trim() || null,
            }
          : {}),
        assigned_to: assignedToProvided ? draft.assignedTo : undefined,
        create_translated_document: options?.createTranslatedDocument || undefined,
        translated_document_auto_name: options?.translatedDocumentAutoName || undefined,
      });
      setTranslationRequests((current) => {
        const hasRequest = current.some(
          (request) => request.id === updatedRequest.id,
        );
        if (!hasRequest) {
          return [updatedRequest, ...current];
        }
        return current.map((request) =>
          request.id === updatedRequest.id ? updatedRequest : request,
        );
      });
      // Preserve any field the user kept editing while this save was in flight:
      // only fields unchanged since dispatch take the freshly-saved server value.
      // Assignee-only actions intentionally do not send workspace text, so they
      // must not hydrate those local draft fields back from the server response.
      const serverDraft = translationWorkspaceDraftFromRequest(updatedRequest);
      const liveDraft = translationDraftsRef.current[updatedRequest.id];
      const nextDraft = reconcileTranslationWorkspaceDraftAfterSave({
        draftAtDispatch: draft,
        liveDraft,
        serverDraft,
        includeWorkspaceFields: shouldSendWorkspaceFields,
      });
      updateTranslationDraft(
        updatedRequest.id,
        nextDraft,
      );
      clearApiCache("/documents/translation-requests");
      clearApiCache("/documents/translation-requests?status=pending,in_progress");
      setVersion((current) => current + 1);
      setNotice(
        successMessage ??
          t.documents_translation_marked.replace(
            "{status}",
            formatTranslationStatusLabel(status, t).toLocaleLowerCase(),
          ),
      );
    } catch (nextError) {
      setTranslationError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_update_translation,
      );
    } finally {
      setTranslationBusy(false);
    }
  }

  async function handleUpdateQueuedTranslationRequest(
    request: TranslationRequest,
    status: string,
    options?: TranslationUpdateOptions,
  ) {
    setTranslationQueueBusy(true);
    setTranslationQueueError("");
    try {
      await updateTranslationRequest(request.id, {
        status,
        assigned_to:
          options && "assignedTo" in options ? options.assignedTo : undefined,
        create_translated_document: options?.createTranslatedDocument || undefined,
        translated_document_auto_name: options?.translatedDocumentAutoName || undefined,
      });
      clearApiCache("/documents/translation-requests");
      clearApiCache("/documents/translation-requests?status=pending,in_progress");
      if (detail?.id === request.document_id) {
        await reloadTranslationRequests(detail.id);
      }
      setVersion((current) => current + 1);
      setNotice(
        t.documents_translation_marked.replace(
          "{status}",
          formatTranslationStatusLabel(status, t).toLocaleLowerCase(),
        ),
      );
    } catch (nextError) {
      setTranslationQueueError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_update_translation,
      );
    } finally {
      setTranslationQueueBusy(false);
    }
  }

  async function handleSaveTranslationWorkspace(requestId: string) {
    const request = translationRequests.find((item) => item.id === requestId);
    if (!request) return;
    await handleUpdateTranslationRequest(
      requestId,
      request.status,
      undefined,
      t.documents_translation_workspace_saved,
      {
        includeWorkspaceFields: true,
        createTranslatedDocument:
          request.status === "completed" &&
          (request.request_source === "patient_portal" || Boolean(request.translated_document_id)),
      },
    );
  }

  function handleUseExtractedTextForTranslation(requestId: string) {
    if (!textExtraction?.extracted_text) return;
    updateTranslationDraft(requestId, {
      sourceText: textExtraction.extracted_text,
    });
  }

  async function handleMachineTranslationDraft(requestId: string) {
    const draft = translationDraftsRef.current[requestId];
    const sourceText = draft?.sourceText.trim() ?? "";
    if (!sourceText) {
      setTranslationError(t.documents_machine_translation_source_required);
      return;
    }
    if (
      draft?.translatedText.trim() &&
      !window.confirm(t.documents_machine_translation_replace_confirm)
    ) {
      return;
    }
    setTranslationBusy(true);
    setTranslationError("");
    try {
      const result = await createMachineTranslationDraft(requestId, {
        source_text: sourceText,
        source_language: draft?.sourceLanguage || null,
      });
      // The draft only fills the editable field. Responsibility for the
      // translated text is recorded when the interpreter saves the workspace.
      updateTranslationDraft(requestId, {
        translatedText: result.translated_text,
        ...(!draft?.sourceLanguage && result.detected_source_language
          ? { sourceLanguage: result.detected_source_language }
          : {}),
      });
      setNotice(t.documents_machine_translation_inserted);
    } catch (nextError) {
      setTranslationError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_machine_translation_failed,
      );
    } finally {
      setTranslationBusy(false);
    }
  }

  async function handleSave(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!detail || !editForm) {
      setSaveError(t.documents_save_data_unavailable);
      return;
    }
    if (canManage && (!editForm.autoName.trim() || !editForm.art.trim())) {
      setSaveError(t.documents_save_name_type_required);
      return;
    }
    if (!canManage && !canReviewSelectedDocument) {
      setSaveError(t.documents_save_forbidden);
      return;
    }
    if (!editForm.art.trim()) {
      setSaveError(t.documents_save_type_required);
      return;
    }
    const isManualIntakeReview = detail.ursprung === "manual_intake";
    if (
      isManualIntakeReview &&
      (!editForm.patientId || !editForm.art.trim() || !editForm.category)
    ) {
      setSaveError(metaText.intakeReviewRequired);
      return;
    }
    setSaveBusy(true);
    setSaveError("");
    try {
      const payload = canManage
        ? {
            patient_id: editForm.patientId || null,
            order_id: editForm.orderId || null,
            appointment_id: editForm.appointmentId || null,
            auto_name: editForm.autoName.trim(),
            art: editForm.art.trim(),
            category: editForm.category || null,
            medical_specialty: editForm.medicalSpecialty || null,
            status: isManualIntakeReview ? "active" : editForm.status,
            visibility: editForm.visibility,
            is_medical: editForm.isMedical || editMedicalLocked,
            klinik: editForm.klinik.trim() || null,
            ursprung: editForm.ursprung.trim() || null,
            document_direction: editForm.documentDirection,
            document_variant: editForm.documentVariant,
            document_language: editForm.documentLanguage.trim() || null,
            access_category: editForm.accessCategory,
            document_date: editForm.documentDate || null,
            source_person: editForm.sourcePerson.trim() || null,
            source_provider_id: editForm.sourceProviderId.trim() || null,
            source_institution: editForm.sourceInstitution.trim() || null,
            addressee_person: editForm.addresseePerson.trim() || null,
            addressee_institution: editForm.addresseeInstitution.trim() || null,
            financial_status: editForm.financialStatus || null,
            payment_due_date: editForm.paymentDueDate || null,
            payment_date: editForm.paymentDate || null,
            payment_method: editForm.paymentMethod || null,
            notes: editForm.notes.trim() || null,
            valid_until: editForm.validUntil || null,
          }
        : {
            art: editForm.art.trim(),
            category: editForm.category || null,
            medical_specialty: editForm.medicalSpecialty || null,
            is_medical: editForm.isMedical || editMedicalLocked,
            status: "active",
            notes: editForm.notes.trim() || null,
          };
      await updateDocument(detail.id, payload);
      setNotice(
        canManage
          ? t.documents_metadata_updated_notice
          : t.documents_review_released_notice,
      );
      if (canManage) setMetadataEditOpen(false);
      refresh();
      try {
        const fresh = await fetchDocument(detail.id);
        setDetail(fresh);
        setEditForm(detailToEditForm(fresh));
      } catch (refetchError) {
        if (
          !canManage &&
          refetchError instanceof ApiRequestError &&
          refetchError.status === 403
        ) {
          staffGo("/documents/intake");
        } else {
          throw refetchError;
        }
      }
    } catch (nextError) {
      setSaveError(
        nextError instanceof Error ? nextError.message : t.documents_failed_save,
      );
    } finally {
      setSaveBusy(false);
    }
  }

  async function handleCreateShare(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const targetDocumentIds =
      selectedDocumentIds.length > 1
        ? selectedDocumentIds
        : detail
          ? [detail.id]
          : [];
    if (targetDocumentIds.length === 0) return;
    if (shareForm.targetType === "user" && !shareForm.userId) {
      setShareError(t.documents_choose_user_target);
      return;
    }
    if (shareForm.targetType === "provider" && !shareForm.providerId) {
      setShareError(t.documents_choose_provider_target);
      return;
    }
    if (
      shareForm.targetType === "provider" &&
      shareProviderContextIdSet &&
      !shareProviderContextIdSet.has(shareForm.providerId)
    ) {
      setShareError(
        shareProviderOptions.length === 0
          ? t.documents_share_provider_context_empty
          : `${t.documents_share_provider_not_in_context} ${t.documents_share_provider_linking_steps}`,
      );
      return;
    }
    if (shareForm.targetType === "provider" && !shareForm.message.trim()) {
      setShareError(t.documents_share_message_required);
      return;
    }
    if (
      shareForm.targetType === "provider" &&
      !providerShareChannelOptions.some((option) => option.value === shareForm.channel)
    ) {
      setShareError(
        `${t.documents_share_provider_channel_unavailable} ${t.documents_share_provider_channel_fix}`,
      );
      return;
    }
    setShareBusy(true);
    setShareError("");
    try {
      const payload =
        shareForm.targetType === "user"
          ? {
              shared_with_user_id: shareForm.userId,
              channel: shareForm.channel || null,
              message: shareForm.message.trim() || null,
              requires_confirmation: shareForm.requiresConfirmation,
            }
          : {
              shared_with_provider_id: shareForm.providerId,
              channel: shareForm.channel || null,
              message: shareForm.message.trim() || null,
              requires_confirmation: shareForm.requiresConfirmation,
            };
      if (targetDocumentIds.length > 1) {
        await createBulkDocumentShares(targetDocumentIds, payload);
      } else {
        await createDocumentShare(targetDocumentIds[0], payload);
      }
      if (detail) {
        setShares(await fetchDocumentShares(detail.id));
      }
      setShareForm({
        targetType: "user",
        userId: "",
        providerId: "",
        channel: "email",
        message: "",
        requiresConfirmation: true,
      });
      setShareCreateOpen(false);
      setNotice(
        targetDocumentIds.length > 1
          ? t.documents_shared_count.replace(
              "{count}",
              String(targetDocumentIds.length),
            )
          : t.documents_share_created_notice,
      );
      refresh();
    } catch (nextError) {
      setShareError(formatCreateShareError(nextError, t));
    } finally {
      setShareBusy(false);
    }
  }

  async function handleRevokeShare(shareId: string) {
    if (!detail) return;
    await revokeDocumentShare(detail.id, shareId);
    setShares(await fetchDocumentShares(detail.id));
    setNotice(t.documents_share_revoked_notice);
    refresh();
  }

  async function handleConfirmShare(shareId: string) {
    if (!detail) return;
    await confirmDocumentShare(detail.id, shareId);
    if (canManage) {
      setShares(await fetchDocumentShares(detail.id));
    }
    setNotice(t.documents_share_confirmed_notice);
    refresh();
  }

  async function handleReleaseToPortal() {
    if (!detail) return;
    if (!detail.patient_id) {
      setShareError(t.documents_link_patient_before_portal);
      return;
    }
    if (!detail.has_active_patient_portal_user) {
      setShareError(t.documents_link_active_patient_portal_user);
      return;
    }
    setPortalBusy(true);
    setShareError("");
    try {
      await releaseDocumentToPortal(detail.id);
      const [fresh, freshShares] = await Promise.all([
        fetchDocument(detail.id),
        fetchDocumentShares(detail.id),
      ]);
      setDetail(fresh);
      setEditForm(detailToEditForm(fresh));
      setShares(freshShares);
      setNotice(t.documents_portal_released_notice);
      refresh();
    } catch (nextError) {
      setShareError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_release_portal,
      );
    } finally {
      setPortalBusy(false);
    }
  }

  async function handleRevokePortalRelease() {
    if (!detail) return;
    setPortalBusy(true);
    setShareError("");
    try {
      await revokeDocumentPortalRelease(detail.id);
      const [fresh, freshShares] = await Promise.all([
        fetchDocument(detail.id),
        fetchDocumentShares(detail.id),
      ]);
      setDetail(fresh);
      setEditForm(detailToEditForm(fresh));
      setShares(freshShares);
      setNotice(t.documents_portal_release_revoked_notice);
      refresh();
    } catch (nextError) {
      setShareError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_revoke_portal,
      );
    } finally {
      setPortalBusy(false);
    }
  }

  async function handleDeleteStoredFile() {
    const targetId = deleteTarget?.id ?? detail?.id;
    if (!targetId) return;
    if (!deleteReason.trim()) {
      setDeleteError(t.documents_delete_file_reason_required);
      return;
    }

    setDeleteBusy(true);
    setDeleteError("");
    try {
      const response = await deleteStoredDocumentFile(targetId, deleteReason.trim());

      const [freshShares, freshVersions] = await Promise.all([
        canManage && detail?.id === targetId
          ? fetchDocumentShares(targetId).catch(() => [])
          : Promise.resolve([]),
        detail?.id === targetId
          ? fetchDocumentVersions(targetId).catch(() => [])
          : Promise.resolve([]),
      ]);

      if (detail?.id === targetId) {
        setDetail(response.document);
        setEditForm(detailToEditForm(response.document));
        setShares(freshShares);
        setDetailVersions(freshVersions);
        // The extracted text went with the file: no stale "Completed" card
        // until a reload (QA 2026-10-12 B2-13).
        setTextExtraction(null);
      }
      if (deleteTarget?.fromIntake) {
        setMetadataEditOpen(false);
        setSelectedId("");
      }
      setDeleteOpen(false);
      setDeleteTarget(null);
      setDeleteReason("");
      setNotice(t.documents_file_deleted_notice);
      refresh();
    } catch (nextError) {
      // The file may already be removed (409 Conflict). Reconcile to the real
      // state: if the stored file is already gone, treat it as success.
      const fresh = await fetchDocument(targetId).catch(() => null);
      if (fresh && !fresh.has_stored_file) {
        if (detail?.id === targetId) {
          setDetail(fresh);
          setEditForm(detailToEditForm(fresh));
          setTextExtraction(null);
        }
        if (deleteTarget?.fromIntake) {
          setMetadataEditOpen(false);
          setSelectedId("");
        }
        setDeleteOpen(false);
        setDeleteTarget(null);
        setDeleteReason("");
        setNotice(t.documents_file_deleted_notice);
        refresh();
      } else {
        setDeleteError(
          nextError instanceof ApiRequestError && ["document_signature_file_protected", "document_delivery_protected"].includes(String(nextError.body?.error))
            ? lang === "de"
              ? "Diese Datei wurde bereits versendet oder unterschrieben (auch elektronisch) und kann nicht gelöscht werden."
              : "Этот файл уже отправлялся или подписывался (в том числе электронно) и не может быть удалён."
            : nextError instanceof Error
              ? nextError.message
              : t.documents_failed_delete_file,
        );
      }
    } finally {
      setDeleteBusy(false);
    }
  }

  if (!canView) {
    return (
      <div className="rounded-xl border border-border/50 bg-card p-8">
        <h1 className="text-2xl font-semibold tracking-tight text-foreground">
          {text.noAccessTitle}
        </h1>
        <p className="mt-3 text-sm text-muted-foreground">
          {text.noAccessText}
        </p>
      </div>
    );
  }

  return (
    <OutdatedSignatureDocuments.Provider value={pageOutdatedIds}>
    <div className="space-y-4">
      {canRenewOutdated ? outdatedRenewal.dialog : null}
      <DocumentWorkspaceNav
        showTranslationQueue={canViewQueue}
        showIntakeQueue={canManageIntake}
      />
      {!embedDetailOnly ? (
        <>
      <PageHeader
        title={
          <SectionHeading icon={isTranslationRequestsRoute ? Languages : isIntakeRoute ? Inbox : FileText}>
            {isTranslationRequestsRoute ? t.documents_translation_requests : isIntakeRoute ? t.documents_intake_queue : t.documents_title}
          </SectionHeading>
        }
        actions={
          <>
            <Button
              variant="outline"
              size="sm"
              className={documentPageActionClassName}
              onClick={refresh}
            >
              <RefreshCw className="size-3.5" />
              {t.documents_refresh}
            </Button>
            {canManage ? (
              <Button
                variant="outline"
                size="sm"
                className={documentPageActionClassName}
                onClick={() => {
	                  setGenerateForm((current) => ({
	                    ...current,
	                    replaceDocumentId: "",
	                    manualText: "",
	                    manualTextDirty: false,
	                  }));
                  setTemplateOpen(true);
                }}
              >
                <FileText className="size-3.5" />
                {t.documents_generate_from_template}
              </Button>
            ) : null}
            {canImportTemplates ? (
              <Button
                variant="outline"
                size="sm"
                className={documentPageActionClassName}
                onClick={() => setTemplateImportOpen(true)}
              >
                <FileUp className="size-3.5" />
                {lang === "ru" ? "Импорт шаблона" : "Vorlage importieren"}
              </Button>
            ) : null}
            {canUpload ? (
              <Button
                size="sm"
                className={documentPageActionClassName}
                onClick={() => {
                  if (isIntakeRoute && canManage) {
                    setIntakeUploadItems([]);
                    setIntakeUploadError("");
                    setIntakeUploadOpen(true);
                    return;
                  }
                  setUploadForm((current) => ({ ...current, replacesDocumentId: "", replacesDocumentName: "" }));
                  setUploadOpen(true);
                }}
              >
                <FolderPlus className="size-3.5" />
                {t.documents_upload}
              </Button>
            ) : null}
          </>
        }
      />
      {error ? <Banner tone="error">{error}</Banner> : null}
      {notice ? <Banner tone="success">{notice}</Banner> : null}

      {isIntakeRoute && !canManageIntake ? (
        <Banner tone="warning">
          {l("documents_intake")}
        </Banner>
      ) : null}

      {isIntakeRoute && canManageIntake ? (
        <DocumentSection className={documentSectionClassName}>
          {intakeError ? <Banner tone="error">{intakeError}</Banner> : null}
          <DocumentIntakeQueueTable
            actionId={intakeActionId}
            canDelete={canManage}
            emptyText={t.documents_no_intake_pending}
            l={l}
            loading={intakeBusy}
            onApplySuggestion={handleApplyClassificationSuggestion}
            onDeleteDocument={(item) => requestDocumentDeletion(item, true)}
            onOpenDocument={openIntakeDocument}
            onPreviewDocument={(id, title) =>
              void handleGridDocumentPreview(id, title)
            }
            rows={intakeQueue}
            selectedId={selectedId}
            t={t}
            text={text}
          />
        </DocumentSection>
      ) : null}

      {isTranslationRequestsRoute && canViewQueue ? (
        <DocumentSection className={documentSectionClassName}>
          {translationQueueError ? <Banner tone="error">{translationQueueError}</Banner> : null}
          <div role="group" aria-label={t.users_status} className="grid grid-cols-2 gap-1 rounded-xl border border-border/60 bg-card p-1.5 sm:flex sm:w-fit sm:max-w-full sm:flex-wrap">
            {([
              ["open", t.documents_translation_queue_open, ListTodo],
              ["completed", t.documents_translation_completed, CircleCheck],
              ["cancelled", t.documents_translation_cancelled, CircleX],
              ["all", t.documents_translation_queue_all, ListFilter],
            ] as const).map(([status, label, Icon]) => (
              <Button
                key={status}
                type="button"
                variant="ghost"
                size="sm"
                className="min-h-9 rounded-lg sm:min-h-8"
                data-workspace-tab
                data-readonly="exempt"
                aria-pressed={translationQueueStatus === status}
                onClick={() => setTranslationQueueStatus(status)}
              >
                <Icon aria-hidden="true" />{label}
                {translationQueueStatus === status && <HeadingMarker />}
              </Button>
            ))}
          </div>
          <DocumentTranslationRequestsTable
            canUpdateTranslation={canUpdateTranslation}
            canTakeOverAssigned={user?.role !== "interpreter"}
            currentUserId={user?.id ?? null}
            distributionStaff={user?.role === "teamlead_interpreter" ? staff : undefined}
            emptyText={translationQueueStatus === "open" ? t.documents_translation_queue_empty : t.common_no_results}
            l={l}
            loading={translationQueueBusy}
            onOpenDocument={openDocument}
            onPreviewDocument={(id, title) =>
              void handleGridDocumentPreview(id, title)
            }
            onUpdateRequest={handleUpdateQueuedTranslationRequest}
            rows={translationQueue}
            t={t}
          />
        </DocumentSection>
      ) : null}

      {!isIntakeRoute && !isTranslationRequestsRoute ? (
      <DocumentSection
        className={documentSectionClassName}
      >
        <div className="relative z-30 space-y-2 rounded-xl border border-border bg-card p-3">
          <div className="grid grid-cols-2 gap-2 md:gap-1.5 xl:grid-cols-6">
            <div className="relative col-span-2 xl:col-span-2">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={filters.search}
                data-readonly="exempt"
                onChange={(event) =>
                  setFilters((current) => ({
                    ...current,
                    search: event.target.value,
                  }))
                }
                className={cn(documentFilterControlClassName, "pl-8")}
                placeholder={t.common_search}
              />
            </div>
            <NativeComboboxSelect
              value={filters.patientId}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  patientId: event.target.value,
                  orderId: "",
                  appointmentId: "",
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName, "col-span-2 md:col-span-1")}
            >
              <option value="">{text.allPatients}</option>
              {patients.map((patient) => (
                <option key={patient.id} value={patient.id}>
                  {patientOptionLabel(patient)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.status}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  status: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{text.allStatuses}</option>
              {STATUS_OPTIONS.map((status) => (
                <option key={status} value={status}>
                  {formatDocumentStatusLabel(status, t)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.visibility}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  visibility: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{text.allVisibility}</option>
              {VISIBILITY_OPTIONS.map((value) => (
                <option key={value} value={value}>
                  {formatVisibilityLabel(value, t)}
                </option>
              ))}
            </NativeComboboxSelect>
            <Input
              value={filters.art}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({ ...current, art: event.target.value }))
              }
              list="documents-art-options"
              className={cn(documentFilterControlClassName, "col-span-2 md:col-span-1")}
              placeholder={t.operations_document_type}
            />
          </div>
          <Button
            type="button"
            variant="ghost"
            className="h-10 w-fit aria-expanded:bg-transparent md:hidden"
            aria-expanded={mobileDocumentFiltersOpen}
            onClick={() => setMobileDocumentFiltersOpen((current) => !current)}
          >
            <SlidersHorizontal className="size-4" />
            {t.table_filter}
          </Button>
          <div className={cn("space-y-2 md:block", !mobileDocumentFiltersOpen && "hidden md:block")}>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 md:gap-1.5 xl:grid-cols-4">
            <Input
              value={filters.orderId}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  orderId: event.target.value,
                }))
              }
              className={documentFilterControlClassName}
              placeholder={t.orders_title}
            />
            <Input
              value={filters.appointmentId}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  appointmentId: event.target.value,
                }))
              }
              className={documentFilterControlClassName}
              placeholder={t.appointments_title}
            />
            <Input
              type="date"
              value={filters.dateFrom}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  dateFrom: event.target.value,
                }))
              }
              aria-label={t.documents_date_from}
              className={documentFilterControlClassName}
            />
            <Input
              type="date"
              value={filters.dateTo}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  dateTo: event.target.value,
                }))
              }
              aria-label={t.documents_date_to}
              className={documentFilterControlClassName}
            />
          </div>
          <div className="grid grid-cols-2 gap-2 md:grid-cols-2 md:gap-1.5 xl:grid-cols-4">
            <NativeComboboxSelect
              value={filters.category}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  category: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{text.allCategories}</option>
              {categories.map((category) => (
                <option key={category.key} value={category.key}>
                  {documentCategoryOptionLabel(category, lang, true)}
                </option>
              ))}
            </NativeComboboxSelect>
            <Input
              value={filters.klinik}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  klinik: event.target.value,
                }))
              }
              className={documentFilterControlClassName}
              placeholder={t.documents_clinic}
            />
            <Input
              value={filters.ursprung}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  ursprung: event.target.value,
                }))
              }
              className={documentFilterControlClassName}
              placeholder={t.documents_source}
            />
            <NativeComboboxSelect
              value={filters.documentDirection}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  documentDirection: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{metaText.allDirections}</option>
              {DOCUMENT_DIRECTION_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {optionLabel(option, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.documentVariant}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  documentVariant: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{metaText.allVariants}</option>
              {DOCUMENT_VARIANT_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {optionLabel(option, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.accessCategory}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  accessCategory: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{metaText.allAccessCategories}</option>
              {DOCUMENT_ACCESS_CATEGORY_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {optionLabel(option, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.financialStatus}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  financialStatus: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{metaText.allFinancialStatuses}</option>
              {DOCUMENT_FINANCIAL_STATUS_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {optionLabel(option, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
            {/* Optional «Gültig bis» (owner 2026-11-15): expired / expiring documents. */}
            <NativeComboboxSelect
              value={filters.validity}
              data-readonly="exempt"
              aria-label={metaText.validUntil}
              data-testid="documents-validity-filter"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  validity: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              {validityFilterOptions(lang).map((option) => (
                <option key={option.value || "all"} value={option.value}>
                  {option.label}
                </option>
              ))}
            </NativeComboboxSelect>
            {/* Signature state of the current version (fix-98). */}
            <NativeComboboxSelect
              value={filters.signatureState ?? ""}
              data-readonly="exempt"
              aria-label={lang === "de" ? "Unterschrift" : "Подпись"}
              data-testid="documents-signature-state-filter"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  signatureState: parseSignatureStateFilter(event.target.value),
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              {signatureStateFilterOptions(lang).map((option) => (
                <option key={option.value || "all"} value={option.value}>
                  {option.label}
                </option>
              ))}
            </NativeComboboxSelect>
            {/* Order of the list (client 2026-12-12): upload or document date. */}
            <NativeComboboxSelect
              value={filters.sort ?? ""}
              data-readonly="exempt"
              aria-label={lang === "de" ? "Sortierung" : "Сортировка"}
              data-testid="documents-sort"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  sort: event.target.value === "document_date" ? "document_date" : "",
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{lang === "de" ? "Nach Upload" : "По загрузке"}</option>
              <option value="document_date">{lang === "de" ? "Nach Dokumentdatum" : "По дате документа"}</option>
            </NativeComboboxSelect>
            <Button
              variant="ghost"
              size="sm"
              className="col-span-2 h-10 w-fit justify-self-end px-2 text-[13px] md:col-span-1 md:h-8"
              onClick={() =>
                setFilters({
                  search: "",
                  patientId: "",
                  orderId: "",
                  appointmentId: "",
                  status: "",
                  visibility: "",
                  art: "",
                  category: "",
                  dateFrom: "",
                  dateTo: "",
                  klinik: "",
                  ursprung: "",
                  documentDirection: "",
                  documentVariant: "",
                  accessCategory: "",
                  financialStatus: "",
                  validity: "",
                  signatureState: "",
                  sort: "",
                })
              }
            >
              <RotateCcw className="size-3.5" />
              {text.resetFilters}
            </Button>
          </div>
          </div>
        </div>
        <datalist id="documents-art-options">
          {arts.map((art) => (
            <option key={art} value={art} label={localizeDocumentCode(art, l)} />
          ))}
        </datalist>
        {selectedDocumentIds.length > 0 ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/50 bg-muted/25 px-4 py-3 text-sm text-foreground">
            <span>{text.selectedDocuments(selectedDocumentIds.length)}</span>
            <div className="flex flex-wrap gap-2">
              {canManage ? (
                <Button
                  type="button"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg"
                  onClick={() => {
                    setAssignPatientError("");
                    setAssignPatientOpen(true);
                  }}
                >
                  <UserRoundCheck className="size-3.5" />
                  {lang === "de" ? "Patient zuordnen" : "Привязать к пациенту"}
                </Button>
              ) : null}
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg"
                onClick={() =>
                  setSelectedDocumentIds(documents.map((item) => item.id))
                }
              >
                {t.documents_select_all_shown}
              </Button>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-8 rounded-lg"
                onClick={() => setSelectedDocumentIds([])}
              >
                {t.documents_clear_selection}
              </Button>
            </div>
          </div>
        ) : null}

        {busy ? (
          <TabLoader />
        ) : documents.length === 0 ? (
          <EmptyCell>{t.documents_no_documents_match}</EmptyCell>
        ) : (
          <DocumentsGrid
            rowActions={(item) => (
              <div className="flex items-center justify-end gap-1">
                <DocumentPortalVisibilityBadge
                  document={item}
                  lang={lang}
                  compact
                />
                {canChangePatientConsents(user?.role) &&
                isPatientConsentFormRow(item, item.patient_id) &&
                item.patient_id ? (
                  <PatientConsentChangeRowButton
                    title={localizeDocumentCode(item.auto_name, l)}
                    onOpen={() => setConsentChangePatientId(item.patient_id ?? null)}
                  />
                ) : null}
              </div>
            )}
            rowActionsWidth={canChangePatientConsents(user?.role) ? 76 : 40}
            onSigned={reloadQuietly}
            onTranslateDocument={
              canUpdateTranslation
                ? (id, title, language) => setTranslationDialog({ id, title, language })
                : undefined
            }
            translateLabel={documentTranslationActionLabel(lang)}
            documents={documents}
            paginated
            showSelection={canManage}
            paginationResetKey={documentsPath}
            selectedDocumentIds={selectedDocumentIds}
            selectedId={selectedId}
            labels={{
              selectBulkShare: t.documents_select_bulk_share,
              preview: t.documents_preview,
              filename: t.documents_filename,
              patient: t.orders_patient,
              category: t.documents_category,
              status: t.users_status,
              visibility: text.visibilityHeader,
              uploadedBy: t.documents_uploaded_by,
              unclassified: t.documents_unclassified,
              current: text.current,
              pidFallback: text.pidFallback,
              notSet: t.common_not_set,
              unknownUploader: t.documents_unknown_uploader,
              needsCategorization: text.needsCategorization,
              lead: l("documents_grid_lead"),
            }}
            localizeCode={(value) => localizeDocumentCode(value, l)}
            onSelectionChange={setSelectedDocumentIds}
            onToggleSelection={toggleDocumentSelection}
            onOpenDocument={openDocument}
            onPreviewDocument={(id, title) =>
              void handleGridDocumentPreview(id, title)
            }
            statusBadge={statusBadge}
            visibilityBadge={visibilityBadge}
            sensitivityBadge={sensitivityBadge}
            formatStatusLabel={(value) => formatDocumentStatusLabel(value, t)}
            formatVisibilityLabel={(value, portalReleased, status) =>
              formatVisibilityLabel(value, t, portalReleased, status)
            }
            formatSensitivityLabel={(value) => formatSensitivityLabel(value, lang)}
            formatDateTime={formatDateTime}
          />
        )}
        {canChangePatientConsents(user?.role) ? (
          <PatientConsentChangeHost
            patientId={consentChangePatientId}
            onClose={() => setConsentChangePatientId(null)}
            onChanged={refresh}
          />
        ) : null}
        {!busy && documentsHaveMore ? (
          <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/70 bg-muted/30 px-3 py-2 text-xs text-muted-foreground">
            <span>
              {l("documents_list_more_hint").replace("{count}", String(documentsListedCount))}
            </span>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-lg bg-card"
              disabled={documentsMoreBusy}
              onClick={() => void loadMoreDocuments()}
            >
              {l("documents_list_load_more")}
            </Button>
          </div>
        ) : null}
      </DocumentSection>
      ) : null}
        </>
      ) : null}

      <Dialog
        open={templateOpen}
        dirty={false}
        disablePointerDismissal
        onOpenChange={(nextOpen, eventDetails) => {
          if (nextOpen || eventDetails.reason === "escape-key") {
            setTemplateOpen(nextOpen);
          }
        }}
      >
        <DialogContent
          className="flex h-[90dvh] w-[calc(100vw-1rem)] max-w-none flex-col gap-0 overflow-hidden rounded-lg p-0 sm:pb-0 sm:h-[min(88dvh,52rem)] sm:w-[min(96vw,84rem)] sm:max-w-[84rem]"
          showCloseButton={false}
        >
          <form
            onSubmit={handleGenerateDocument}
            // The app shows its own errors under the fields, never the
            // browser's bubble (QA verify2 C S3-3).
            noValidate
            className="flex min-h-0 flex-1 flex-col"
          >
            <DialogHeader className="relative shrink-0 border-b border-border px-5 py-4 pr-12">
              <DialogTitle>
                <SectionHeading icon={generateForm.replaceDocumentId ? FileClock : FileOutput}>
                  {generateForm.replaceDocumentId ? text.newVersion : t.documents_generate_title}
                </SectionHeading>
              </DialogTitle>
              {generateForm.replaceDocumentId && detail?.id === generateForm.replaceDocumentId ? (
                <DialogDescription className="wrap-anywhere text-xs">{localizeDocumentCode(detail.auto_name, l)}</DialogDescription>
              ) : null}
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="absolute right-3 top-3"
                disabled={generateBusy}
                title={t.common_close}
                aria-label={t.common_close}
                onClick={() => setTemplateOpen(false)}
              >
                <X className="size-4" />
              </Button>
            </DialogHeader>
            <div className="min-h-0 flex-1 overflow-y-auto bg-muted/20 p-4 md:p-5">
              <div className="mx-auto max-w-[1080px] space-y-4">
                {generateError ? (
                  <Banner tone="error">{generateError}</Banner>
                ) : null}

                <DocumentSheetSection icon={LayoutTemplate} title={t.documents_section_template}>
                  <div className="space-y-4">
                    {selectedTemplate ? (
                      <div className="border-y border-border bg-muted/30 px-4 py-3 text-sm text-foreground">
                        <p className="font-semibold">{selectedTemplate.label}</p>
                        <p className="mt-1 text-muted-foreground">
                          {selectedTemplate.description}
                        </p>
                      </div>
                    ) : null}
                    {selectedTemplate && printsConsentChoice(selectedTemplate.id) && generateForm.patientId ? (
                      <PatientConsentEmbeddedEditor key={generateForm.patientId} patientId={generateForm.patientId} handle={consentEditor} />
                    ) : null}
                    {selectedTemplateNeedsFrameworkContract &&
                    generateForm.patientId &&
                    generateFrameworkContracts !== null ? (
                      <Banner
                        tone={
                          generateBlockedByMissingFrameworkContract
                            ? "warning"
                            : "success"
                        }
                      >
                        <div className="flex flex-wrap items-center justify-between gap-3">
                          <span>
                            {generateBlockedByMissingFrameworkContract
                              ? l("documents_scope_4")
                              : `${t.contracts_framework}: ${
                                  selectedFrameworkContract?.contract_number ??
                                  t.common_not_set
                                }`}
                          </span>
                          {generateBlockedByMissingFrameworkContract ? (
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-8 rounded-lg"
                              onClick={() => {
                                setTemplateOpen(false);
                                staffGo(`/contracts?patient=${generateForm.patientId}`);
                              }}
                            >
                              {l("patients_create_framework_contract")}
                            </Button>
                          ) : null}
                        </div>
                      </Banner>
                    ) : null}
                    <div className="grid gap-4 md:grid-cols-2">
              <Field label={t.documents_section_template} required>
                <NativeComboboxSelect
                  value={generateForm.templateId}
                  onChange={(event) =>
                    applyGenerateTemplate(event.target.value)
                  }
                  className={selectClassName}
                >
                  <option value="">{t.documents_select_template}</option>
                  {groupTemplatesForSelect(
                    // The dialog generates for a patient: the lead's own
                    // templates are not offered (QA 2026-10-11 B-19).
                    templates.filter(
                      (template) =>
                        template.id === generateForm.templateId ||
                        (!isLeadOnlyDocumentTemplate(template) &&
                          isTemplateForPatientAge(
                            template.id,
                            generatePatientBirthDate,
                            appDateKey(),
                          )),
                    ),
                  ).map(([groupKey, items]) => (
                    <optgroup key={groupKey} label={templateGroupLabel(groupKey, lang)}>
                      {items.map((template) => (
                        <option key={template.id} value={template.id}>
                          {template.provider_name
                            ? `${template.label} · ${template.provider_name}`
                            : template.label}
                        </option>
                      ))}
                    </optgroup>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={t.patients_languages} required>
                <NativeComboboxSelect
                  value={generateForm.language}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      language: event.target.value,
                    }))
                  }
                  className={selectClassName}
                  disabled={!selectedTemplate}
                >
                  {(selectedTemplate?.supported_languages ?? ["de"]).map(
                    (language) => (
                      <option key={language} value={language}>
                        {formatLanguageLabel(language, lang)}
                      </option>
                    ),
                  )}
                </NativeComboboxSelect>
              </Field>
              <Field label={t.documents_filename}>
                <Input
                  value={generateForm.autoName}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      autoName: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
                    </div>
                  </div>
                </DocumentSheetSection>

                <DocumentSheetSection icon={ContactRound} title={t.documents_section_context}>
                  <div className="grid gap-4 md:grid-cols-2">
              <Field label={t.orders_patient} required>
                <NativeComboboxSelect
                  value={generateForm.patientId}
                  onChange={(event) => {
                    const patientId = event.target.value;
                    setGenerateForm((current) => ({
                      ...current,
                      patientId,
                      orderId: "",
                      appointmentId: "",
                      replaceDocumentId: "",
                      bindings:
                        selectedTemplate?.id === "enhanced_due_diligence"
                          ? enhancedDueDiligenceBindingDefaults()
                          : {},
                      language: resolveTemplateLanguage(
                        patientId,
                        selectedTemplate,
                        patients,
                      ),
                    }));
                  }}
                  className={selectClassName}
                >
                  <option value="">{t.documents_select_patient}</option>
                  {patients.map((patient) => (
                    <option key={patient.id} value={patient.id}>
                      {patientOptionLabel(patient)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              {selectedTemplateSupportsOrder ? (
              <div className="space-y-1">
              <Field label={t.orders_title} required={selectedTemplateRequiresOrder}>
                <NativeComboboxSelect
                  value={generateForm.orderId}
                  onChange={(event) => {
                    const orderId = event.target.value;
                    setGenerateError("");
                    setGenerateForm((current) => ({
                      ...current,
                      orderId,
                      bindings: orderId
                        ? {
                            ...current.bindings,
                            service_lines_text: "",
                            estimate_total: "",
                          }
                        : current.bindings,
                    }));
                  }}
                  className={selectClassName}
                  disabled={!generateForm.patientId}
                >
                  <option value="" disabled={selectedTemplateRequiresOrder}>
                    {selectedTemplateRequiresOrder
                      ? lang === "ru"
                        ? "Выберите заказ"
                        : "Auftrag auswählen"
                      : t.documents_patient_wide_context}
                  </option>
                  {generateOrders.map((order) => (
                    <option key={order.id} value={order.id}>
                      {order.order_number} · {order.patient_pid}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              {selectedTemplateRequiresOrder &&
              !generateForm.orderId &&
              generateError === orderContextRequiredMessage ? (
                <p className="text-xs text-destructive">
                  {orderContextRequiredMessage}
                </p>
              ) : null}
              </div>
              ) : null}
              {selectedTemplateSupportsAppointment ? (
              <Field label={t.appointments_title}>
                <NativeComboboxSelect
                  value={generateForm.appointmentId}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      appointmentId: event.target.value,
                    }))
                  }
                  className={selectClassName}
                  disabled={!generateForm.patientId}
                >
                  <option value="">{t.documents_all_appointments_scope}</option>
                  {generateAppointments.map((appointment) => (
                    <option key={appointment.id} value={appointment.id}>
                      {appointment.title} · {formatDate(appointment.date)}
                      {appointment.time_start
                        ? ` · ${appointment.time_start}`
                        : ""}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              ) : null}
                  </div>
                </DocumentSheetSection>

                <DocumentSheetSection icon={SlidersHorizontal} title={t.documents_section_parameters}>
                  <div className="grid gap-4 md:grid-cols-2">
              {!selectedTemplateUsesDesignedRenderer ? (
                <>
              <Field label={t.users_status}>
                <NativeComboboxSelect
                  value={generateForm.status}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      status: event.target.value as DocumentStatus,
                    }))
                  }
                  className={selectClassName}
                >
                  {STATUS_OPTIONS.map((status) => (
                    <option key={status} value={status}>
                      {formatDocumentStatusLabel(status, t)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={text.visibilityHeader}>
                <NativeComboboxSelect
                  value={generateForm.visibility}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      visibility: event.target.value as DocumentVisibility,
                    }))
                  }
                  className={selectClassName}
                >
                  {VISIBILITY_OPTIONS.map((value) => (
                    <option key={value} value={value}>
                      {formatVisibilityLabel(value, t)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
                </>
              ) : null}
              {selectedTemplateUsesDesignedRenderer ? (
                <Field label={metaText.documentDate}>
                  <Input
                    type="date"
                    value={generateForm.documentDate}
                    onChange={(event) =>
                      setGenerateForm((current) => ({
                        ...current,
                        documentDate: event.target.value,
                      }))
                    }
                    className={shellInputClassName}
                  />
                </Field>
              ) : null}
              {!selectedTemplateUsesDesignedRenderer ? (
                <>
              <Field label={metaText.documentTitle}>
                <Input
                  value={generateForm.titleOverride}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      titleOverride: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                  placeholder={t.patients_notes}
                />
              </Field>
              <Field label={t.common_provider}>
                <DocumentProviderCombobox
                  value={generateForm.klinik}
                  providers={providers}
                  onValueChange={(value) =>
                    setGenerateForm((current) => ({
                      ...current,
                      klinik: value,
                    }))
                  }
                />
              </Field>
              <Field label={t.documents_source}>
                <Input
                  value={generateForm.ursprung}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      ursprung: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                  placeholder={t.documents_default_template_source.replace(
                    "{id}",
                    selectedTemplate?.id ?? "{id}",
                  )}
                />
              </Field>
              <Field label={metaText.direction}>
                <NativeComboboxSelect
                  value={generateForm.documentDirection}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      documentDirection: event.target.value as DocumentDirection,
                    }))
                  }
                  className={selectClassName}
                >
                  {DOCUMENT_DIRECTION_OPTIONS.map((option) => (
                    <option key={option.value} value={option.value}>
                      {optionLabel(option, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={metaText.variant}>
                <NativeComboboxSelect
                  value={generateForm.documentVariant}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      documentVariant: event.target.value as DocumentVariant,
                    }))
                  }
                  className={selectClassName}
                >
                  {DOCUMENT_VARIANT_OPTIONS.map((option) => (
                    <option key={option.value} value={option.value}>
                      {optionLabel(option, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={metaText.documentLanguage}>
                <NativeComboboxSelect
                  value={generateForm.documentLanguage}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      documentLanguage: event.target.value,
                    }))
                  }
                  className={selectClassName}
                >
                  {DOCUMENT_LANGUAGE_OPTIONS.map((language) => (
                    <option key={language} value={language}>
                      {formatLanguageLabel(language, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={metaText.accessCategory}>
                <NativeComboboxSelect
                  value={generateForm.accessCategory}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      accessCategory: event.target.value as DocumentAccessCategory,
                    }))
                  }
                  className={selectClassName}
                >
                  {DOCUMENT_ACCESS_CATEGORY_OPTIONS.map((option) => (
                    <option key={option.value} value={option.value}>
                      {optionLabel(option, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={metaText.documentDate}>
                <Input
                  type="date"
                  value={generateForm.documentDate}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      documentDate: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={metaText.sourcePerson}>
                <Input
                  value={generateForm.sourcePerson}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      sourcePerson: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={metaText.sourceInstitution}>
                <Input
                  value={generateForm.sourceInstitution}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      sourceInstitution: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={metaText.addresseePerson}>
                <Input
                  value={generateForm.addresseePerson}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      addresseePerson: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={metaText.addresseeInstitution}>
                <Input
                  value={generateForm.addresseeInstitution}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      addresseeInstitution: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={metaText.financialStatus}>
                <NativeComboboxSelect
                  value={generateForm.financialStatus}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      financialStatus: event.target.value as DocumentFinancialStatus | "",
                    }))
                  }
                  className={selectClassName}
                >
                  <option value="">{metaText.notFinancial}</option>
                  {DOCUMENT_FINANCIAL_STATUS_OPTIONS.map((option) => (
                    <option key={option.value} value={option.value}>
                      {optionLabel(option, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={metaText.paymentDueDate}>
                <Input
                  type="date"
                  value={generateForm.paymentDueDate}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      paymentDueDate: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={metaText.paymentDate}>
                <Input
                  type="date"
                  value={generateForm.paymentDate}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      paymentDate: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={metaText.paymentMethod}>
                <NativeComboboxSelect
                  value={generateForm.paymentMethod}
                  onChange={(event) =>
                    setGenerateForm((current) => ({
                      ...current,
                      paymentMethod: event.target.value as DocumentPaymentMethod | "",
                    }))
                  }
                  className={selectClassName}
                >
                  <option value="">{metaText.noPaymentMethod}</option>
                  {DOCUMENT_PAYMENT_METHOD_OPTIONS.map((option) => (
                    <option key={option.value} value={option.value}>
                      {optionLabel(option, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
                </>
              ) : null}
                  </div>
                </DocumentSheetSection>
                {selectedTemplateBindingFields.length > 0 ? (
                  <DocumentSheetSection
                    icon={FilePenLine}
                    title={
                      selectedTemplate?.id === "privacy_consents"
                        ? metaText.legalConsents
                        : selectedTemplate?.id === "confidentiality_release"
                          ? metaText.legalSignature
                          : selectedTemplateUsesDesignedRenderer
                            ? metaText.documentForm
                            : t.documents_section_bindings
                    }
                  >
                    <DocumentTemplateBindingFields
                      fields={selectedTemplateBindingFields}
                      bindings={generateForm.bindings}
                      lang={lang}
                      templateId={selectedTemplate?.id ?? ""}
                      patientId={generateForm.patientId}
                      useOrderServices={documentTemplateUsesOrderServices(
                        selectedTemplate?.id ?? "",
                        generateForm.orderId,
                      )}
                      onChange={updateBindingField}
                    />
                  </DocumentSheetSection>
                ) : null}
                {availableTemplateBlocks.length > 0 ? (
                  <DocumentSheetSection icon={Blocks} title={t.documents_text_blocks}>
                    <div className="space-y-4">
                      <div className="grid gap-3 md:grid-cols-2">
                  {availableTemplateBlocks.map((block) => {
                    const checked = generateForm.textBlockKeys.includes(
                      block.key,
                    );
                    const blockText = localizeTextBlock(block.key, lang, block);
                    return (
                      <label
                        htmlFor={`template-block-${block.key}`}
                        key={block.key}
                        aria-label={blockText.label}
                        className="flex gap-3 rounded-lg border border-border/60 bg-card px-4 py-3 text-sm text-foreground"
                      >
                        <input
                          id={`template-block-${block.key}`}
                          type="checkbox"
                          checked={checked}
                          onChange={(event) =>
                            setGenerateForm((current) => ({
                              ...current,
                              textBlockKeys: event.target.checked
                                ? [...current.textBlockKeys, block.key]
                                : current.textBlockKeys.filter(
                                    (item) => item !== block.key,
                                  ),
                            }))
                          }
                          className={cn(checkboxClass, "mt-0.5")}
                        />
                        <span>
                          <span className="block font-medium text-foreground">
                            {blockText.label}
                          </span>
                          <span className="mt-1 block text-xs text-muted-foreground">
                            {blockText.description}
                          </span>
                        </span>
                      </label>
                    );
                  })}
                      </div>
                    </div>
                  </DocumentSheetSection>
                ) : null}

                {selectedTemplateUsesDesignedRenderer ? (
                  <DocumentSheetSection icon={NotebookPen} title={t.documents_section_additional}>
                    <Field label={t.documents_internal_note}>
                      <textarea
                        value={generateForm.notes}
                        onChange={(event) =>
                          setGenerateForm((current) => ({
                            ...current,
                            notes: event.target.value,
                          }))
                        }
                        className={cn(textareaClassName, "min-h-[96px]")}
                        placeholder={t.patients_notes}
                      />
                    </Field>
                  </DocumentSheetSection>
                ) : (
                <DocumentSheetSection icon={TextQuote} title={t.documents_section_text_notes}>
                  <div className="grid gap-4 md:grid-cols-2">
                    <Field label={t.documents_introduction}>
                      <textarea
                        value={generateForm.introduction}
                        onChange={(event) =>
                          setGenerateForm((current) => ({
                            ...current,
                            introduction: event.target.value,
                          }))
                        }
                        className={textareaClassName}
                        placeholder={t.documents_introduction_placeholder}
                      />
                    </Field>
                    <Field label={t.documents_closing_note}>
                      <textarea
                        value={generateForm.closingNote}
                        onChange={(event) =>
                          setGenerateForm((current) => ({
                            ...current,
                            closingNote: event.target.value,
                          }))
                        }
                        className={textareaClassName}
                        placeholder={t.documents_closing_note_placeholder}
                      />
                    </Field>
                  </div>
                  <div className="pt-1">
                    <Field
                      label={metaText.finalGeneratedText}
                      required={selectedTemplateIsFreeText}
                      action={(
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="h-7 rounded-md px-2 text-xs font-medium text-muted-foreground hover:text-foreground"
                          disabled={!displayedGeneratedManualText.trim()}
                          onClick={() =>
                            setGenerateForm((current) => ({
                              ...current,
                              manualText: "",
                              manualTextDirty: selectedTemplateIsFreeText,
                            }))
                          }
                        >
                          {selectedTemplateIsFreeText
                            ? metaText.clearGeneratedText
                            : metaText.resetGeneratedText}
                        </Button>
                      )}
                    >
                      <textarea
                        value={displayedGeneratedManualText}
                        onChange={(event) =>
                          setGenerateForm((current) => ({
                            ...current,
                            manualText: event.target.value,
                            manualTextDirty: true,
                          }))
                        }
                        className={cn(
                          textareaClassName,
                          "min-h-[260px] leading-relaxed",
                        )}
                      />
                    </Field>
                  </div>
                  <Field label={t.documents_internal_note}>
                    <textarea
                      value={generateForm.notes}
                      onChange={(event) =>
                        setGenerateForm((current) => ({
                          ...current,
                          notes: event.target.value,
                        }))
                      }
                      className={cn(textareaClassName, "min-h-[120px]")}
                      placeholder={t.patients_notes}
                    />
                  </Field>
                </DocumentSheetSection>
                )}
              </div>
            </div>
            <div className="flex shrink-0 flex-col-reverse gap-2 border-t border-border bg-card px-5 py-4 pb-[max(1rem,env(safe-area-inset-bottom))] sm:flex-row sm:justify-end">
              <Button
                type="button"
                variant="outline"
                disabled={generateBusy}
                onClick={() => setTemplateOpen(false)}
              >
                {t.common_cancel}
              </Button>
              <Button
                type="submit"
                disabled={
                  generateBusy ||
                  templates.length === 0 ||
                  generateBlockedByMissingFrameworkContract
                }
              >
                {generateBusy ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : (
                  <FileText className="size-4" />
                )}
                {generateBusy
                  ? t.documents_generating
                  : t.documents_generate_document}
              </Button>
            </div>
          </form>
        </DialogContent>
      </Dialog>

      {canManage ? (
        <Dialog
          open={assignPatientOpen}
          onOpenChange={(open) => {
            if (assignPatientBusy) return;
            setAssignPatientOpen(open);
            if (!open) setAssignPatientError("");
          }}
        >
          <AdminDialogScaffold
            icon={UserRoundCheck}
            title={lang === "de" ? "Patient zuordnen" : "Привязать к пациенту"}
            description={text.selectedDocuments(selectedDocumentIds.length)}
            onSubmit={(event) => void handleAssignSelectedToPatient(event)}
            maxWidthClassName="sm:max-w-md"
            footer={
              <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-3">
                <Button
                  type="button"
                  variant="outline"
                  disabled={assignPatientBusy}
                  onClick={() => setAssignPatientOpen(false)}
                >
                  {t.common_close}
                </Button>
                <Button
                  type="submit"
                  disabled={assignPatientBusy || !assignPatientId || selectedDocumentIds.length === 0}
                >
                  {assignPatientBusy ? <LoaderCircle className="size-4 animate-spin" /> : <UserRoundCheck className="size-4" />}
                  {lang === "de" ? "Zuordnen" : "Привязать"}
                </Button>
              </div>
            }
          >
            <Field label={t.orders_patient}>
              <NativeComboboxSelect
                value={assignPatientId}
                onChange={(event) => setAssignPatientId(event.target.value)}
                className={selectClassName}
              >
                <option value="">{t.documents_no_patient}</option>
                {patients.map((patient) => (
                  <option key={patient.id} value={patient.id}>
                    {patientOptionLabel(patient)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
            {assignPatientError ? <Banner tone="error">{assignPatientError}</Banner> : null}
          </AdminDialogScaffold>
        </Dialog>
      ) : null}

      {canManage ? (
        <Dialog
          open={intakeUploadOpen}
          onOpenChange={(open) => {
            if (intakeUploadBusy) return;
            setIntakeUploadOpen(open);
            if (!open) {
              setIntakeDragActive(false);
              setIntakeUploadError("");
            }
          }}
        >
          <AdminDialogScaffold
            icon={FolderInput}
            title={metaText.intakeUploadTitle}
            onSubmit={handleIntakeBatchUpload}
            maxWidthClassName="sm:max-w-lg"
            footer={
              <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-3">
                <Button
                  type="button"
                  variant="outline"
                  disabled={intakeUploadBusy}
                  onClick={() => setIntakeUploadOpen(false)}
                >
                  {t.common_close}
                </Button>
                <Button
                  type="submit"
                  disabled={
                    intakeUploadBusy ||
                    !intakeUploadItems.some(
                      (item) =>
                        item.status === "queued" ||
                        (item.status === "error" && item.file.size <= MAX_DOCUMENT_UPLOAD_BYTES),
                    )
                  }
                >
                  {intakeUploadBusy ? (
                    <LoaderCircle className="size-4 animate-spin" />
                  ) : (
                    <FolderPlus className="size-4" />
                  )}
                  {metaText.intakeUploadAction(
                    intakeUploadItems.filter((item) => item.status !== "uploaded").length,
                  )}
                </Button>
              </div>
            }
          >
            {intakeUploadError ? (
              <Banner tone="error">{intakeUploadError}</Banner>
            ) : null}
            <div
              className={cn(
                "flex flex-col items-center justify-center rounded-lg border border-dashed px-4 py-5 text-center transition-colors motion-reduce:transition-none",
                intakeDragActive
                  ? "border-ring bg-accent"
                  : "border-input bg-card",
                intakeUploadBusy && "pointer-events-none opacity-60",
              )}
              onDragEnter={(event) => {
                event.preventDefault();
                setIntakeDragActive(true);
              }}
              onDragOver={(event) => event.preventDefault()}
              onDragLeave={(event) => {
                if (event.currentTarget.contains(event.relatedTarget as Node)) return;
                setIntakeDragActive(false);
              }}
              onDrop={handleIntakeDrop}
            >
              <Upload aria-hidden="true" className="mb-2 size-5 text-muted-foreground" />
              <p className="text-sm font-semibold text-foreground">
                {metaText.intakeDropTitle}
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                {metaText.intakeDropHint}
              </p>
              <Input
                ref={intakeFileInput}
                id="intake-document-files"
                type="file"
                multiple
                disabled={intakeUploadBusy}
                hidden
                onChange={(event) => {
                  if (event.target.files) addIntakeUploadFiles(event.target.files);
                  event.target.value = "";
                }}
              />
              <div className="mt-3 flex flex-wrap items-center justify-center gap-2">
                <Button type="button" variant="outline" size="sm" disabled={intakeUploadBusy} onClick={() => intakeFileInput.current?.click()}>
                  {metaText.intakeBrowse}
                </Button>
                <Button
                  type="button"
                  variant={scanBridgeReady ? "default" : "outline"}
                  size="sm"
                  disabled={intakeUploadBusy || intakeScanBusy}
                  onClick={() => void handleIntakeScan()}
                >
                  {intakeScanBusy ? (
                    <LoaderCircle className="size-3.5 animate-spin" />
                  ) : (
                    <ScanLine className="size-3.5" />
                  )}
                  {intakeScanBusy ? metaText.intakeScanning : metaText.intakeScan}
                </Button>
              </div>
            </div>

            {intakeUploadItems.length > 0 ? (
              <div className="overflow-hidden rounded-lg border border-border bg-card">
                {intakeUploadItems.map((item) => {
                  const statusLabel =
                    item.status === "queued"
                      ? metaText.intakeQueued
                      : item.status === "uploading"
                        ? metaText.intakeUploading
                        : item.status === "uploaded"
                          ? metaText.intakeUploaded
                          : metaText.intakeUploadFailed;
                  return (
                    <div
                      key={item.id}
                      className="flex items-start gap-3 border-b border-border/60 px-4 py-3 last:border-b-0"
                    >
                      <FileText className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-sm font-medium text-foreground">
                          {item.file.name}
                        </p>
                        <p className="mt-0.5 text-xs text-muted-foreground">
                          {formatFileSize(item.file.size)}
                          {item.error ? ` · ${item.error}` : ""}
                        </p>
                        {item.duplicates?.labels.length && item.status !== "uploaded" ? (
                          <p data-testid="intake-duplicate-warning" className="mt-0.5 text-xs text-amber-700">
                            {metaText.intakeDuplicate(item.duplicates)}
                          </p>
                        ) : null}
                      </div>
                      <Badge
                        variant="outline"
                        className={cn(
                          "shrink-0 rounded-full text-[10px]",
                          item.status === "uploaded" && "border-emerald-200 bg-emerald-50 text-emerald-700",
                          item.status === "uploading" && "border-blue-200 bg-blue-50 text-blue-700",
                          item.status === "error" && "border-destructive/30 bg-destructive/5 text-destructive",
                        )}
                      >
                        {item.status === "uploading" ? (
                          <LoaderCircle className="mr-1 size-3 animate-spin" />
                        ) : null}
                        {statusLabel}
                      </Badge>
                      {item.status !== "uploading" && item.status !== "uploaded" ? (
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-sm"
                          className="shrink-0 rounded-md"
                          aria-label={t.common_delete}
                          onClick={() =>
                            setIntakeUploadItems((current) =>
                              current.filter((candidate) => candidate.id !== item.id),
                            )
                          }
                        >
                          <X className="size-3.5" />
                        </Button>
                      ) : null}
                    </div>
                  );
                })}
              </div>
            ) : null}
          </AdminDialogScaffold>
        </Dialog>
      ) : null}

      {canImportTemplates ? (
        <TemplateImportDialog
          open={templateImportOpen}
          onOpenChange={setTemplateImportOpen}
          onCatalogChanged={reloadTemplateCatalog}
        />
      ) : null}

      <Sheet open={uploadOpen} onOpenChange={setUploadOpen}>
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[760px]">
          <form onSubmit={handleUpload} className="flex flex-1 min-h-0 flex-col">
            <AdminSheetScaffold
              icon={FileUp}
              title={uploadForm.replacesDocumentId ? text.newVersion : t.documents_upload}
              description={uploadForm.replacesDocumentId ? uploadForm.replacesDocumentName : text.uploadDescription}
              footer={(
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.documents_upload}
                  submittingLabel={t.documents_uploading}
                  submitting={uploadBusy}
                  onCancel={() => setUploadOpen(false)}
                />
              )}
            >
              <div className="space-y-4 rounded-xl">
                {uploadError ? <Banner tone="error">{uploadError}</Banner> : null}

                <DocumentSheetSection icon={FileUp} title={t.documents_section_file}>
                  <div className="grid gap-4 md:grid-cols-2">
                    <Field label={t.documents_section_file} required>
                      <FilePicker
                        selected={uploadForm.file}
                        onChange={handleUploadFileChange}
                      />
                      {uploadForm.file && uploadDuplicates.labels.length > 0 ? (
                        <p data-testid="upload-duplicate-warning" className="mt-1 text-xs text-amber-700">
                          {metaText.intakeDuplicate(uploadDuplicates)}
                        </p>
                      ) : null}
                    </Field>
                    <Field label={t.documents_filename}>
                      <Input
                        value={uploadForm.autoName}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            autoName: event.target.value,
                          }))
                        }
                        className={shellInputClassName}
                      />
                    </Field>
                  </div>
                </DocumentSheetSection>

                <DocumentSheetSection icon={ContactRound} title={t.documents_section_context}>
                  <div className="grid gap-4 md:grid-cols-2">
                    <Field
                      label={t.orders_patient}
                      required={
                        !canManage &&
                        (user?.role === "interpreter" ||
                          user?.role === "teamlead_interpreter")
                      }
                    >
                      <NativeComboboxSelect
                        value={uploadForm.patientId}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            patientId: event.target.value,
                            orderId: "",
                            appointmentId: "",
                          }))
                        }
                        className={selectClassName}
                        disabled={Boolean(uploadForm.replacesDocumentId)}
                      >
                        <option value="">{t.documents_select_patient}</option>
                        {patients.map((patient) => (
                          <option key={patient.id} value={patient.id}>
                            {patientOptionLabel(patient)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={t.orders_title}>
                      <NativeComboboxSelect
                        value={uploadForm.orderId}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            orderId: event.target.value,
                          }))
                        }
                        className={selectClassName}
                        disabled={!uploadForm.patientId}
                      >
                        <option value="">{t.documents_optional_order_link}</option>
                        {uploadOrders.map((order) => (
                          <option key={order.id} value={order.id}>
                            {order.order_number} · {order.patient_pid}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={t.appointments_title}>
                      <NativeComboboxSelect
                        value={uploadForm.appointmentId}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            appointmentId: event.target.value,
                          }))
                        }
                        className={selectClassName}
                        disabled={!uploadForm.patientId}
                      >
                        <option value="">{t.documents_optional_appointment_link}</option>
                        {uploadAppointments.map((appointment) => (
                          <option key={appointment.id} value={appointment.id}>
                            {appointment.title} · {formatDate(appointment.date)}
                            {appointment.time_start
                              ? ` · ${appointment.time_start}`
                              : ""}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                  </div>
                </DocumentSheetSection>

                <DocumentSheetSection icon={FileText} title={t.documents_section_document}>
                  <div className="grid gap-4 md:grid-cols-2">
                    <Field label={t.operations_document_type}>
                      <NativeComboboxSelect
                        value={uploadForm.art}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            art: event.target.value,
                          }))
                        }
                        className={selectClassName}
                      >
                        <option value="">{t.documents_auto_classification_optional}</option>
                        {arts.map((art) => (
                          <option key={art} value={art}>
                            {localizeDocumentCode(art, l)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={t.documents_category}>
                      <NativeComboboxSelect
                        value={uploadForm.category}
                        onChange={(event) => {
                          const categoryKey = event.target.value;
                          setUploadForm((current) =>
                            withDocumentCategory(current, categoryKey, categories),
                          );
                        }}
                        className={selectClassName}
                      >
                        <option value="">{t.documents_no_category}</option>
                        {pickerCategories(categories, uploadForm.category).map((category) => (
                          <option key={category.key} value={category.key}>
                            {documentCategoryOptionLabel(category, lang, true)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <SpecialtySelect
                      value={uploadForm.medicalSpecialty}
                      categories={categories}
                      lang={lang}
                      onChange={(value) =>
                        setUploadForm((current) => withMedicalSpecialty(current, value))
                      }
                    />
                    {canManage ? (
                      <Field label={t.users_status}>
                        <NativeComboboxSelect
                          value={uploadForm.status}
                          onChange={(event) =>
                            setUploadForm((current) => ({
                              ...current,
                              status: event.target.value as DocumentStatus,
                            }))
                          }
                          className={selectClassName}
                        >
                          {STATUS_OPTIONS.map((status) => (
                            <option key={status} value={status}>
                              {formatDocumentStatusLabel(status, t)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                    ) : null}
                    {canManage ? (
                      <Field label={text.visibilityHeader}>
                        <NativeComboboxSelect
                          value={uploadForm.visibility}
                          onChange={(event) =>
                            setUploadForm((current) => ({
                              ...current,
                              visibility: event.target.value as DocumentVisibility,
                            }))
                          }
                          className={selectClassName}
                        >
                          {VISIBILITY_OPTIONS.map((value) => (
                            <option key={value} value={value}>
                              {formatVisibilityLabel(value, t)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                    ) : null}
                    <Field label={t.common_provider}>
                      <DocumentProviderCombobox
                        value={uploadForm.klinik}
                        providers={providers}
                        onValueChange={(value) =>
                          setUploadForm((current) => ({
                            ...current,
                            klinik: value,
                          }))
                        }
                      />
                    </Field>
                    {canManage ? (
                      <Field label={t.documents_source}>
                        <Input
                          value={uploadForm.ursprung}
                          onChange={(event) =>
                            setUploadForm((current) => ({
                              ...current,
                              ursprung: event.target.value,
                            }))
                          }
                          className={shellInputClassName}
                        />
                      </Field>
                    ) : null}
                    <Field label={metaText.direction}>
                      <NativeComboboxSelect
                        value={uploadForm.documentDirection}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            documentDirection: event.target.value as DocumentDirection,
                          }))
                        }
                        className={selectClassName}
                      >
                        {DOCUMENT_DIRECTION_OPTIONS.map((option) => (
                          <option key={option.value} value={option.value}>
                            {optionLabel(option, lang)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={metaText.variant}>
                      <NativeComboboxSelect
                        value={uploadForm.documentVariant}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            documentVariant: event.target.value as DocumentVariant,
                          }))
                        }
                        className={selectClassName}
                      >
                        {DOCUMENT_VARIANT_OPTIONS.map((option) => (
                          <option key={option.value} value={option.value}>
                            {optionLabel(option, lang)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={metaText.documentLanguage}>
                      <NativeComboboxSelect
                        value={uploadForm.documentLanguage}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            documentLanguage: event.target.value,
                          }))
                        }
                        className={selectClassName}
                      >
                        <option value="">{t.common_not_set}</option>
                        {uploadedDocumentLanguages(lang).map((language) => (
                          <option key={language} value={language}>
                            {formatLanguageLabel(language, lang)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    {canManage ? (
                      <Field label={metaText.accessCategory}>
                        <NativeComboboxSelect
                          value={uploadForm.accessCategory}
                          onChange={(event) =>
                            setUploadForm((current) => ({
                              ...current,
                              accessCategory: event.target.value as DocumentAccessCategory,
                            }))
                          }
                          className={selectClassName}
                        >
                          {DOCUMENT_ACCESS_CATEGORY_OPTIONS.map((option) => (
                            <option key={option.value} value={option.value}>
                              {optionLabel(option, lang)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                    ) : null}
                    <Field label={metaText.documentDate}>
                      <Input
                        type="date"
                        value={uploadForm.documentDate}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            documentDate: event.target.value,
                          }))
                        }
                        className={shellInputClassName}
                      />
                    </Field>
                    <Field label={metaText.validUntil}>
                      <Input
                        type="date"
                        value={uploadForm.validUntil}
                        data-testid="document-upload-valid-until"
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            validUntil: event.target.value,
                          }))
                        }
                        className={shellInputClassName}
                      />
                    </Field>
                    <Field label={metaText.sourcePerson}>
                      <Input
                        value={uploadForm.sourcePerson}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            sourcePerson: event.target.value,
                          }))
                        }
                        className={shellInputClassName}
                      />
                    </Field>
                    <DocumentSourceInstitutionField
                      id="documents-upload-source-institution"
                      label={metaText.sourceInstitution}
                      lang={lang}
                      providers={providers}
                      sourceProviderId={uploadForm.sourceProviderId}
                      sourceInstitution={uploadForm.sourceInstitution}
                      resetKey={uploadOpen ? uploadForm.replacesDocumentId || "new" : "closed"}
                      inputClassName={shellInputClassName}
                      selectClassName={shellSelectClassName}
                      onChange={({ sourceProviderId, sourceInstitution }) =>
                        setUploadForm((current) => ({
                          ...current,
                          sourceProviderId,
                          sourceInstitution,
                        }))
                      }
                    />
                    <Field label={metaText.addresseePerson}>
                      <Input
                        value={uploadForm.addresseePerson}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            addresseePerson: event.target.value,
                          }))
                        }
                        className={shellInputClassName}
                      />
                    </Field>
                    <Field label={metaText.addresseeInstitution}>
                      <Input
                        value={uploadForm.addresseeInstitution}
                        onChange={(event) =>
                          setUploadForm((current) => ({
                            ...current,
                            addresseeInstitution: event.target.value,
                          }))
                        }
                        className={shellInputClassName}
                      />
                    </Field>
                    {canManage ? (
                      <>
                        <Field label={metaText.financialStatus}>
                          <NativeComboboxSelect
                            value={uploadForm.financialStatus}
                            onChange={(event) =>
                              setUploadForm((current) => ({
                                ...current,
                                financialStatus: event.target.value as DocumentFinancialStatus | "",
                              }))
                            }
                            className={selectClassName}
                          >
                            <option value="">{metaText.notFinancial}</option>
                            {DOCUMENT_FINANCIAL_STATUS_OPTIONS.map((option) => (
                              <option key={option.value} value={option.value}>
                                {optionLabel(option, lang)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </Field>
                        <Field label={metaText.paymentDueDate}>
                          <Input
                            type="date"
                            value={uploadForm.paymentDueDate}
                            onChange={(event) =>
                              setUploadForm((current) => ({
                                ...current,
                                paymentDueDate: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <Field label={metaText.paymentDate}>
                          <Input
                            type="date"
                            value={uploadForm.paymentDate}
                            onChange={(event) =>
                              setUploadForm((current) => ({
                                ...current,
                                paymentDate: event.target.value,
                              }))
                            }
                            className={shellInputClassName}
                          />
                        </Field>
                        <Field label={metaText.paymentMethod}>
                          <NativeComboboxSelect
                            value={uploadForm.paymentMethod}
                            onChange={(event) =>
                              setUploadForm((current) => ({
                                ...current,
                                paymentMethod: event.target.value as DocumentPaymentMethod | "",
                              }))
                            }
                            className={selectClassName}
                          >
                            <option value="">{metaText.noPaymentMethod}</option>
                            {DOCUMENT_PAYMENT_METHOD_OPTIONS.map((option) => (
                              <option key={option.value} value={option.value}>
                                {optionLabel(option, lang)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </Field>
                      </>
                    ) : null}
                  </div>
                  <label className="flex items-center gap-3 rounded-lg border border-border/60 bg-muted/25 px-4 py-3 text-sm text-foreground">
                    <input
                      type="checkbox"
                      checked={uploadForm.isMedical || uploadMedicalLocked}
                      disabled={uploadMedicalLocked}
                      onChange={(event) =>
                        setUploadForm((current) => ({
                          ...current,
                          isMedical: event.target.checked,
                        }))
                      }
                      className={checkboxClass}
                    />
                    {t.documents_mark_medical_data}
                  </label>
                </DocumentSheetSection>

                <DocumentSheetSection icon={NotebookPen} title={t.documents_section_additional}>
                  <Field label={t.patients_notes}>
                    <textarea
                      value={uploadForm.notes}
                      onChange={(event) =>
                        setUploadForm((current) => ({
                          ...current,
                          notes: event.target.value,
                        }))
                      }
                      className={cn(textareaClassName, "min-h-[120px]")}
                    />
                  </Field>
                </DocumentSheetSection>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet
        open={translationRequestOpen}
        onOpenChange={(open) => {
          setTranslationRequestOpen(open);
          if (!open) setTranslationError("");
        }}
      >
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[560px]">
          <form
            onSubmit={handleCreateTranslationRequest}
            className="flex flex-1 min-h-0 flex-col"
          >
            <AdminSheetScaffold
              icon={Languages}
              title={t.documents_request_translation}
              description={t.documents_translation_requests}
              footer={(
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.documents_request_translation}
                  submittingLabel={t.documents_request_translation}
                  submitting={translationBusy}
                  onCancel={() => setTranslationRequestOpen(false)}
                />
              )}
            >
              {translationError ? <Banner tone="error">{translationError}</Banner> : null}
              <section className="space-y-4 rounded-lg border border-border bg-card p-4">
                <Field label={t.patients_languages} required>
                  <NativeComboboxSelect
                    value={translationForm.requestedLanguage}
                    onChange={(event) =>
                      setTranslationForm((current) => ({
                        ...current,
                        requestedLanguage: event.target.value,
                      }))
                    }
                    className={selectClassName}
                  >
                    {TRANSLATION_LANGUAGE_OPTIONS.map((language) => (
                      <option key={language} value={language}>
                        {formatLanguageLabel(language, lang)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
                <Field label={t.patients_notes}>
                  <textarea
                    value={translationForm.note}
                    onChange={(event) =>
                      setTranslationForm((current) => ({
                        ...current,
                        note: event.target.value,
                      }))
                    }
                    className={textareaClassName}
                    placeholder={t.documents_translation_note_placeholder}
                  />
                </Field>
              </section>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet
        open={shareCreateOpen}
        onOpenChange={(open) => {
          setShareCreateOpen(open);
          if (!open) setShareError("");
        }}
      >
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[640px]">
          <form onSubmit={handleCreateShare} className="flex flex-1 min-h-0 flex-col">
            <AdminSheetScaffold
              icon={Share2}
              title={t.documents_create_share}
              description={t.documents_share}
              footer={(
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.documents_create_share}
                  submittingLabel={t.documents_sharing}
                  submitting={shareBusy}
                  onCancel={() => setShareCreateOpen(false)}
                />
              )}
            >
              <div className="space-y-4 rounded-xl">
                {shareError ? <Banner tone="error">{shareError}</Banner> : null}
                {selectedDocumentIds.length > 1 ? (
                  <div className="rounded-xl border border-sky-200 bg-sky-50/80 px-4 py-3 text-sm font-medium text-sky-900">
                    {t.documents_sharing_selected.replace(
                      "{count}",
                      String(selectedDocumentIds.length),
                    )}
                  </div>
                ) : null}

                <DocumentSheetSection icon={Send} title={t.documents_section_recipient}>
                  <div className="space-y-4">
                    <div className="inline-flex flex-wrap gap-1 rounded-xl border border-border bg-muted/25 p-1">
                      <Button
                        type="button"
                        variant={shareForm.targetType === "user" ? "default" : "outline"}
                        className="h-9 rounded-lg"
                        onClick={() =>
                          setShareForm((current) => ({
                            ...current,
                            targetType: "user",
                            providerId: "",
                            message: "",
                          }))
                        }
                      >
                        {t.documents_internal_user}
                      </Button>
                      <Button
                        type="button"
                        variant={shareForm.targetType === "provider" ? "default" : "outline"}
                        className="h-9 rounded-lg"
                        onClick={() =>
                          setShareForm((current) => ({
                            ...current,
                            targetType: "provider",
                            userId: "",
                            channel: providerShareChannelValues(
                              shareProviderOptions.find(
                                (provider) => provider.id === current.providerId,
                              ),
                            ).includes(current.channel)
                              ? current.channel
                              : DEFAULT_PROVIDER_SHARE_CHANNEL,
                          }))
                        }
                      >
                        {t.documents_provider_target}
                      </Button>
                    </div>
                    <div className="grid gap-4 md:grid-cols-2">
                      {shareForm.targetType === "user" ? (
                        <Field label={t.patients_assign_owner} required>
                          <NativeComboboxSelect
                            value={shareForm.userId}
                            onChange={(event) =>
                              setShareForm((current) => ({
                                ...current,
                                userId: event.target.value,
                              }))
                            }
                            className={selectClassName}
                            disabled={shareUserOptions.length === 0}
                          >
                            <option value="">
                              {shareUserOptions.length === 0 && staff.length > 0
                                ? t.documents_share_no_allowed_users
                                : t.documents_select_user}
                            </option>
                            {shareUserOptions.map((item) => (
                              <option key={item.id} value={item.id}>
                                {item.name} · {formatRoleLabel(item.role, lang)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </Field>
                      ) : (
                        <Field label={t.common_provider} required>
                          <ProviderSelectWithTaxonomyFilter
                            value={shareForm.providerId}
                            providers={shareProviderOptions}
                            taxonomyNodes={taxonomyNodes}
                            providerPlaceholder={t.documents_select_provider}
                            taxonomyPlaceholder={t.providers_category}
                            taxonomyAllLabel={t.providers_all}
                            providerDisabled={
                              Boolean(shareProviderContextIdSet) &&
                              shareProviderOptions.length === 0
                            }
                            containerClassName="grid-cols-1 sm:grid-cols-2"
                            taxonomySelectClassName={selectClassName}
                            providerSelectClassName={selectClassName}
                            providerLabel={(item) =>
                              `${item.name} - ${item.address_city || t.documents_no_city}`
                            }
                            onChange={(providerId) =>
                              setShareForm((current) => {
                                const provider = providers.find((item) => item.id === providerId);
                                const channels = providerShareChannelValues(provider);
                                return {
                                  ...current,
                                  providerId,
                                  channel: channels.includes(current.channel)
                                    ? current.channel
                                    : channels[0] ?? DEFAULT_PROVIDER_SHARE_CHANNEL,
                                };
                              })
                            }
                          />
                          {shareProviderContextIdSet ? (
                            <ShareProviderContextPanel
                              hasEligibleProviders={shareProviderOptions.length > 0}
                              orderId={shareContextOrderId}
                              orderLabel={shareContextOrderLabel}
                              appointmentId={shareContextAppointmentId}
                              appointmentLabel={shareContextAppointmentLabel}
                              translations={t}
                              onOpenOrderServices={() => {
                                setShareCreateOpen(false);
                                staffGo(`/orders/${shareContextOrderId}?section=services`);
                              }}
                              onOpenAppointment={() => {
                                setShareCreateOpen(false);
                                staffGo(
                                  `/appointments?appointment=${shareContextAppointmentId}&detailTab=overview`,
                                );
                              }}
                            />
                          ) : null}
                        </Field>
                      )}
                      <Field label={t.documents_share_channel} required>
                        <NativeComboboxSelect
                          value={shareForm.channel}
                          onChange={(event) =>
                            setShareForm((current) => ({
                              ...current,
                              channel: event.target.value,
                            }))
                          }
                          className={selectClassName}
                        >
                          {(shareForm.targetType === "provider"
                            ? providerShareChannelOptions
                            : internalShareChannelOptions
                          ).map((option) => (
                            <option key={option.value} value={option.value}>
                              {option.label}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                    </div>
                  </div>
                </DocumentSheetSection>

                <DocumentSheetSection icon={MessageSquare} title={t.documents_section_message}>
                  <Field
                    label={t.documents_share_message}
                    required={shareForm.targetType === "provider"}
                  >
                    <textarea
                      value={shareForm.message}
                      onChange={(event) =>
                        setShareForm((current) => ({
                          ...current,
                          message: event.target.value,
                        }))
                      }
                      placeholder={t.documents_share_message_placeholder}
                      className={cn(textareaClassName, "min-h-[140px]")}
                    />
                  </Field>
                </DocumentSheetSection>

                <DocumentSheetSection icon={ListChecks} title={t.documents_section_confirmation}>
                  <label className="flex items-center gap-3 rounded-lg border border-border/60 bg-muted/25 px-4 py-3 text-sm text-foreground">
                    <input
                      type="checkbox"
                      checked={shareForm.requiresConfirmation}
                      onChange={(event) =>
                        setShareForm((current) => ({
                          ...current,
                          requiresConfirmation: event.target.checked,
                        }))
                      }
                      className={checkboxClass}
                    />
                    {t.documents_require_confirmation}
                  </label>
                </DocumentSheetSection>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      {canManage && editForm ? (
        <Dialog
          open={metadataEditOpen}
          onOpenChange={(open) => {
            if (saveBusy) return;
            setMetadataEditOpen(open);
            if (!open) setMetadataEditMobilePane("details");
          }}
        >
          <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col gap-0 overflow-hidden rounded-xl p-0 sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),68rem)] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:pb-0 sm:w-[min(98vw,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))] sm:max-w-[1680px]">
            <DialogHeader className="sr-only">
              <DialogTitle>{t.documents_edit_metadata_title}</DialogTitle>
              <DialogDescription>
                {t.documents_edit_metadata_title}
              </DialogDescription>
            </DialogHeader>
            <div className="shrink-0 border-b border-border/70 bg-background px-4 py-2.5 pr-14 lg:hidden">
              <div
                role="tablist"
                aria-label={t.documents_edit_metadata_title}
                className="grid grid-cols-2 gap-1 rounded-lg border border-border/70 bg-muted/50 p-1"
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={metadataEditMobilePane === "details"}
                  data-testid="metadata-edit-pane-details"
                  onClick={() => setMetadataEditMobilePane("details")}
                  className={cn(
                    "inline-flex min-h-10 items-center justify-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors pointer-coarse:min-h-11",
                    metadataEditMobilePane === "details"
                      ? "bg-card text-foreground shadow-xs ring-1 ring-border/70"
                      : "text-muted-foreground hover:text-foreground",
                  )}
                >
                  <FilePenLine className="size-3.5 shrink-0" />
                  <span className="truncate">{lang === "de" ? "Details" : "Детали"}</span>
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={metadataEditMobilePane === "preview"}
                  data-testid="metadata-edit-pane-preview"
                  onClick={() => setMetadataEditMobilePane("preview")}
                  className={cn(
                    "inline-flex min-h-10 items-center justify-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition-colors pointer-coarse:min-h-11",
                    metadataEditMobilePane === "preview"
                      ? "bg-card text-foreground shadow-xs ring-1 ring-border/70"
                      : "text-muted-foreground hover:text-foreground",
                  )}
                >
                  <FileSearch className="size-3.5 shrink-0" />
                  <span className="truncate">
                    {lang === "de" ? "Vorschau & Aktionen" : "Просмотр и действия"}
                  </span>
                </button>
              </div>
            </div>
            <form
              onSubmit={handleSave}
              className="grid min-h-0 flex-1 grid-cols-1 lg:grid-cols-[minmax(0,1.08fr)_minmax(360px,0.92fr)]"
            >
              <div
                className={cn(
                  "min-h-0 min-w-0 flex-col overflow-hidden border-border/70 lg:flex lg:border-r",
                  metadataEditMobilePane === "details" ? "flex" : "hidden",
                )}
              >
                <AdminSheetScaffold
                  icon={FilePenLine}
                  title={t.documents_edit_metadata_title}
                  footer={(
                    <SheetFormFooter
                      cancelLabel={t.common_cancel}
                      submitLabel={t.documents_save_metadata}
                      submittingLabel={t.patients_saving}
                      submitting={saveBusy}
                      submitDisabled={
                        !editForm.autoName.trim() ||
                        !editForm.art.trim() ||
                        (detail?.ursprung === "manual_intake" &&
                          (!editForm.patientId ||
                            intakeReviewNeedsClassification(editForm.art, editForm.category)))
                      }
                      onCancel={() => setMetadataEditOpen(false)}
                    />
                  )}
                >
                {detail?.ursprung === "manual_intake" && !detail.deletion_protected ? (
                  <div className="flex justify-end">
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="shrink-0 border-destructive/30 bg-background text-destructive hover:bg-destructive/10 hover:text-destructive"
                      disabled={deleteBusy}
                      onClick={() => detail && requestDocumentDeletion(detail, true)}
                    >
                      <Trash2 className="size-3.5" />
                      {t.common_delete}
                    </Button>
                  </div>
                ) : null}
                {saveError ? <Banner tone="error">{saveError}</Banner> : null}
                <div className="space-y-4 rounded-xl">
                  <DocumentSheetSection icon={ListTree} title={t.documents_section_metadata}>
                    <div className="grid gap-4 md:grid-cols-2">
                  <Field label={t.orders_patient}>
                    <NativeComboboxSelect
                      value={editForm.patientId}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                patientId: event.target.value,
                                orderId: "",
                                appointmentId: "",
                              }
                            : current,
                        )
                      }
                      className={selectClassName}
                    >
                      <option value="">{t.documents_no_patient}</option>
                      {patients.map((patient) => (
                        <option key={patient.id} value={patient.id}>
                          {patientOptionLabel(patient)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={t.orders_title}>
                    <NativeComboboxSelect
                      value={editForm.orderId}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, orderId: event.target.value }
                            : current,
                        )
                      }
                      className={selectClassName}
                      disabled={!editForm.patientId}
                    >
                      <option value="">{t.documents_no_order}</option>
                      {detailOrders.map((order) => (
                        <option key={order.id} value={order.id}>
                          {order.order_number} · {order.patient_pid}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={t.appointments_title}>
                    <NativeComboboxSelect
                      value={editForm.appointmentId}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                appointmentId: event.target.value,
                              }
                            : current,
                        )
                      }
                      className={selectClassName}
                      disabled={!editForm.patientId}
                    >
                      <option value="">{t.documents_no_appointment}</option>
                      {detailAppointments.map((appointment) => (
                        <option
                          key={appointment.id}
                          value={appointment.id}
                        >
                          {appointment.title} · {formatDate(appointment.date)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                    </div>
                  </DocumentSheetSection>

                  {detail && canManage ? (
                    <MarkComplianceSignedControl
                      key={detail.id}
                      documentId={detail.id}
                      patientId={detail.patient_id}
                      document={detail}
                      onDone={() => refresh()}
                    />
                  ) : null}

                  <DocumentSheetSection icon={FileText} title={t.documents_section_document}>
                    <div className="grid gap-4 md:grid-cols-2">
                  <Field label={t.documents_filename} required>
                    <Input
                      value={editForm.autoName}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, autoName: event.target.value }
                            : current,
                        )
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <Field label={t.operations_document_type} required>
                    <NativeComboboxSelect
                      value={editForm.art}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, art: event.target.value }
                            : current,
                        )
                      }
                      className={selectClassName}
                    >
                      {[...new Set([editForm.art, ...arts])]
                        .filter(Boolean)
                        .map((art) => (
                          <option key={art} value={art}>
                            {localizeDocumentCode(art, l)}
                          </option>
                        ))}
                    </NativeComboboxSelect>
                    {detail?.ursprung === "manual_intake" &&
                    intakeReviewNeedsClassification(editForm.art, editForm.category) ? (
                      <p className="mt-1 text-xs text-amber-700">{metaText.intakeSpecificType}</p>
                    ) : null}
                  </Field>
                  <Field label={t.documents_category}>
                    <NativeComboboxSelect
                      value={editForm.category}
                      onChange={(event) => {
                        const categoryKey = event.target.value;
                        setEditForm((current) =>
                          current
                            ? withDocumentCategory(current, categoryKey, categories)
                            : current,
                        );
                      }}
                      className={selectClassName}
                    >
                      <option value="">{t.documents_no_category}</option>
                      {pickerCategories(categories, editForm.category).map((category) => (
                        <option key={category.key} value={category.key}>
                          {documentCategoryOptionLabel(category, lang, true)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <SpecialtySelect
                    value={editForm.medicalSpecialty}
                    categories={categories}
                    lang={lang}
                    onChange={(value) =>
                      setEditForm((current) =>
                        current ? withMedicalSpecialty(current, value) : current,
                      )
                    }
                  />
                    </div>
                  </DocumentSheetSection>

                  <DocumentSheetSection icon={Eye} title={t.documents_section_status_visibility}>
                    <div className="grid gap-4 md:grid-cols-2">
                  <Field label={t.users_status}>
                    <NativeComboboxSelect
                      value={editForm.status}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                status: event.target.value as DocumentStatus,
                              }
                            : current,
                        )
                      }
                      className={selectClassName}
                    >
                      {STATUS_OPTIONS.map((status) => (
                        <option key={status} value={status}>
                          {formatDocumentStatusLabel(status, t)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={text.visibilityHeader}>
                    <NativeComboboxSelect
                      value={editForm.visibility}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                visibility: event.target.value as DocumentVisibility,
                              }
                            : current,
                        )
                      }
                      className={selectClassName}
                    >
                      {VISIBILITY_OPTIONS.map((value) => (
                        <option key={value} value={value}>
                          {formatVisibilityLabel(value, t)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={t.common_provider}>
                    <DocumentProviderCombobox
                      value={editForm.klinik}
                      providers={providers}
                      onValueChange={(value) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, klinik: value }
                            : current,
                        )
                      }
                    />
                  </Field>
                  <Field label={t.documents_source}>
                    <Input
                      value={
                        detail?.ursprung === "manual_intake"
                          ? formatDocumentSourceLabel(editForm.ursprung, t)
                          : editForm.ursprung
                      }
                      disabled={detail?.ursprung === "manual_intake"}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, ursprung: event.target.value }
                            : current,
                        )
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <Field label={metaText.direction}>
                    <NativeComboboxSelect
                      value={editForm.documentDirection}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                documentDirection: event.target.value as DocumentDirection,
                              }
                            : current,
                        )
                      }
                      className={selectClassName}
                    >
                      {DOCUMENT_DIRECTION_OPTIONS.map((option) => (
                        <option key={option.value} value={option.value}>
                          {optionLabel(option, lang)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={metaText.variant}>
                    <NativeComboboxSelect
                      value={editForm.documentVariant}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                documentVariant: event.target.value as DocumentVariant,
                              }
                            : current,
                        )
                      }
                      className={selectClassName}
                    >
                      {DOCUMENT_VARIANT_OPTIONS.map((option) => (
                        <option key={option.value} value={option.value}>
                          {optionLabel(option, lang)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={metaText.documentLanguage}>
                    <NativeComboboxSelect
                      value={editForm.documentLanguage}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, documentLanguage: event.target.value }
                            : current,
                        )
                      }
                      className={selectClassName}
                      missingValueLabel={(value) => formatLanguageLabel(value, lang)}
                    >
                      <option value="">{t.common_not_set}</option>
                      {uploadedDocumentLanguages(lang).map((language) => (
                        <option key={language} value={language}>
                          {formatLanguageLabel(language, lang)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={metaText.accessCategory}>
                    <NativeComboboxSelect
                      value={editForm.accessCategory}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                accessCategory: event.target.value as DocumentAccessCategory,
                              }
                            : current,
                        )
                      }
                      className={selectClassName}
                    >
                      {DOCUMENT_ACCESS_CATEGORY_OPTIONS.map((option) => (
                        <option key={option.value} value={option.value}>
                          {optionLabel(option, lang)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={metaText.documentDate}>
                    <Input
                      type="date"
                      value={editForm.documentDate}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, documentDate: event.target.value }
                            : current,
                        )
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <Field label={metaText.validUntil}>
                    <Input
                      type="date"
                      value={editForm.validUntil}
                      data-testid="document-edit-valid-until"
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, validUntil: event.target.value }
                            : current,
                        )
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <Field label={metaText.sourcePerson}>
                    <Input
                      value={editForm.sourcePerson}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, sourcePerson: event.target.value }
                            : current,
                        )
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <DocumentSourceInstitutionField
                    id="documents-edit-source-institution"
                    label={metaText.sourceInstitution}
                    lang={lang}
                    providers={providers}
                    sourceProviderId={editForm.sourceProviderId}
                    sourceInstitution={editForm.sourceInstitution}
                    resetKey={detail?.id ?? "none"}
                    inputClassName={shellInputClassName}
                    selectClassName={shellSelectClassName}
                    onChange={({ sourceProviderId, sourceInstitution }) =>
                      setEditForm((current) =>
                        current
                          ? { ...current, sourceProviderId, sourceInstitution }
                          : current,
                      )
                    }
                  />
                  <Field label={metaText.addresseePerson}>
                    <Input
                      value={editForm.addresseePerson}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, addresseePerson: event.target.value }
                            : current,
                        )
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <Field label={metaText.addresseeInstitution}>
                    <Input
                      value={editForm.addresseeInstitution}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                addresseeInstitution: event.target.value,
                              }
                            : current,
                        )
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <Field label={metaText.financialStatus}>
                    <NativeComboboxSelect
                      value={editForm.financialStatus}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                financialStatus: event.target.value as DocumentFinancialStatus | "",
                              }
                            : current,
                        )
                      }
                      className={selectClassName}
                    >
                      <option value="">{metaText.notFinancial}</option>
                      {DOCUMENT_FINANCIAL_STATUS_OPTIONS.map((option) => (
                        <option key={option.value} value={option.value}>
                          {optionLabel(option, lang)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={metaText.paymentDueDate}>
                    <Input
                      type="date"
                      value={editForm.paymentDueDate}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, paymentDueDate: event.target.value }
                            : current,
                        )
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <Field label={metaText.paymentDate}>
                    <Input
                      type="date"
                      value={editForm.paymentDate}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, paymentDate: event.target.value }
                            : current,
                        )
                      }
                      className={shellInputClassName}
                    />
                  </Field>
                  <Field label={metaText.paymentMethod}>
                    <NativeComboboxSelect
                      value={editForm.paymentMethod}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? {
                                ...current,
                                paymentMethod: event.target.value as DocumentPaymentMethod | "",
                              }
                            : current,
                        )
                      }
                      className={selectClassName}
                    >
                      <option value="">{metaText.noPaymentMethod}</option>
                      {DOCUMENT_PAYMENT_METHOD_OPTIONS.map((option) => (
                        <option key={option.value} value={option.value}>
                          {optionLabel(option, lang)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                    </div>
                    <label className="flex items-center gap-3 rounded-lg border border-border/60 bg-muted/25 px-4 py-3 text-sm text-foreground">
                      <input
                        type="checkbox"
                        checked={editForm.isMedical || editMedicalLocked}
                        disabled={editMedicalLocked}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current
                              ? {
                                  ...current,
                                  isMedical: event.target.checked,
                                }
                              : current,
                          )
                        }
                        className={checkboxClass}
                      />
                      {t.documents_mark_medical_data}
                    </label>
                  </DocumentSheetSection>

                  <DocumentSheetSection icon={NotebookPen} title={t.documents_section_additional}>
                    <Field label={t.patients_notes}>
                      <textarea
                        value={editForm.notes}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current
                              ? { ...current, notes: event.target.value }
                              : current,
                          )
                        }
                        className={cn(textareaClassName, "min-h-[140px]")}
                      />
                    </Field>
                  </DocumentSheetSection>
                </div>
                </AdminSheetScaffold>
              </div>
              <aside
                className={cn(
                  "min-h-0 min-w-0 flex-col bg-muted lg:flex",
                  metadataEditMobilePane === "preview" ? "flex" : "hidden",
                )}
              >
                <div className="flex shrink-0 flex-wrap items-start justify-between gap-3 border-b border-border/70 bg-background px-4 py-3 lg:pr-14">
                  <div className="min-w-0">
                    <h3 className="wrap-anywhere"><SectionHeading icon={FileSearch}>
                      {detail?.original_filename ?? detail?.auto_name ?? t.documents_preview}
                    </SectionHeading></h3>
                    <p className="truncate text-xs text-muted-foreground">
                      {editPreview?.contentType ?? detail?.mime_type ?? ""}
                    </p>
                  </div>
                  {detail?.has_stored_file ? (
                    <div className="flex flex-wrap items-center gap-2">
                    {canUpdateTranslation ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                        onClick={() =>
                          setTranslationDialog({
                            id: detail.id,
                            title: detail.original_filename || detail.auto_name,
                            language: detail.document_language ?? null,
                          })
                        }
                      >
                        <Languages className="size-3.5" />
                        {documentTranslationActionLabel(lang)}
                      </Button>
                    ) : null}
                    {canUpdateTranslation && detail.translation_source_document_id ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                        onClick={() =>
                          setTranslationDialog({
                            id: detail.translation_source_document_id as string,
                            title: detail.original_filename || detail.auto_name,
                            language: null,
                            editing: {
                              translatedDocumentId: detail.id,
                              initialText:
                                detail.generated_manual_text ?? textExtraction?.extracted_text ?? "",
                              targetLanguage: detail.document_language ?? "ru",
                              sourceLanguage: null,
                            },
                          })
                        }
                      >
                        <FileText className="size-3.5" />
                        {lang === "de" ? "Übersetzung bearbeiten" : "Редактировать перевод"}
                      </Button>
                    ) : null}
                    {detail.status !== "archived" ? (
                      <DocumentSignatureAction documentId={detail.id} title={detail.original_filename || detail.auto_name} onDone={refreshWithDetail} />
                    ) : null}
                    <DetachDocumentButton
                      className="size-10 rounded-lg pointer-coarse:size-11 lg:pointer-fine:size-8"
                      documentId={detail.id}
                      title={detail.original_filename ?? localizeDocumentCode(detail.auto_name, l)}
                    />
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                      onClick={() =>
                        void downloadDocumentFile(
                          detail.id,
                          detail.original_filename ?? detail.auto_name,
                        )
                      }
                    >
                      <Download className="size-3.5" />
                      {t.documents_download}
                    </Button>
                    </div>
                  ) : null}
                </div>
                <div className="flex min-h-0 flex-1 items-center justify-center overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] p-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
                  {editPreviewBusy ? (
                    <div className="flex items-center gap-2 text-sm text-muted-foreground">
                      <LoaderCircle className="size-4 animate-spin" />
                      {t.common_loading}
                    </div>
                  ) : editPreviewError ? (
                    <Banner tone="error">{editPreviewError}</Banner>
                  ) : editPreview ? (
                    <DocumentPreviewSurface
                      preview={editPreview}
                      title={editPreview.title || t.documents_preview}
                      className="h-full min-h-[260px] w-full lg:min-h-[560px]"
                      />
                  ) : (
                    <p className="max-w-sm text-center text-sm text-muted-foreground">
                      {detail?.has_stored_file
                        ? t.documents_failed_open_preview
                        : t.documents_file_removed}
                    </p>
                  )}
                </div>
              </aside>
            </form>
          </DialogContent>
        </Dialog>
      ) : null}

      <Dialog
        open={deleteOpen}
        onOpenChange={(open) => {
          setDeleteOpen(open);
          if (!open) {
            setDeleteError("");
            setDeleteReason("");
            setDeleteTarget(null);
          }
        }}
      >
        <AdminDialogScaffold
          icon={Trash2}
          title={t.documents_delete_file}
          description={deleteTarget?.name || undefined}
          maxWidthClassName="sm:max-w-xl"
          onSubmit={(event) => {
            event.preventDefault();
            void handleDeleteStoredFile();
          }}
          footer={
            <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-3">
              <Button
                type="button"
                variant="outline"
                disabled={deleteBusy}
                onClick={() => {
                  setDeleteOpen(false);
                  setDeleteError("");
                  setDeleteReason("");
                  setDeleteTarget(null);
                }}
              >
                {t.common_cancel}
              </Button>
              <Button
                type="submit"
                variant="destructive"
                disabled={deleteBusy}
              >
                {deleteBusy ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : (
                  <Trash2 className="size-4" />
                )}
                {deleteBusy ? t.documents_deleting : t.documents_delete_file_confirm}
              </Button>
            </div>
          }
        >
          {deleteError ? <Banner tone="error">{deleteError}</Banner> : null}
          <Banner tone="warning">{t.documents_delete_file_hint}</Banner>
          <Field label={t.documents_delete_file_reason} required>
            <textarea
              value={deleteReason}
              onChange={(event) => setDeleteReason(event.target.value)}
              placeholder={t.documents_delete_file_reason_placeholder}
              className={textareaClassName}
            />
          </Field>
        </AdminDialogScaffold>
      </Dialog>

      <Dialog
        open={Boolean(documentPreview)}
        onOpenChange={(open) => {
          if (!open) {
            replaceDocumentPreview(null);
          }
        }}
      >
        <DialogContent
          className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] max-w-none flex-col gap-0 overflow-hidden rounded-xl p-0 sm:h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:pb-0 duration-0 data-closed:animate-none data-open:animate-none sm:w-[min(94vw,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))] lg:w-[min(78vw,1500px)] sm:max-w-[1500px]"
        >
          <DialogHeader className="shrink-0 border-b border-border/70 px-4 py-3 sm:px-5 sm:py-4">
            <div className="flex min-w-0 flex-wrap items-start justify-between gap-4 pr-14">
              <div className="min-w-0">
                <DialogTitle className="truncate text-base">
                  <SectionHeading icon={FileSearch}>{documentPreview?.title ?? t.documents_preview}</SectionHeading>
                </DialogTitle>
                <DialogDescription className="truncate">
                  {documentPreview?.contentType ?? ""}
                </DialogDescription>
              </div>
              {documentPreview ? (
                <div className="flex flex-wrap items-center gap-2">
                {canUpdateTranslation && documentPreview.contentType.toLowerCase().startsWith("text/plain") ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    disabled={documentPreviewBusy}
                    onClick={() => void handleRenderTranslationPdf(documentPreview.id)}
                  >
                    <FileText className="size-3.5" />
                    {lang === "de" ? "PDF erstellen" : "Сформировать PDF"}
                  </Button>
                ) : null}
                {canUpdateTranslation ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    onClick={() =>
                      setTranslationDialog({
                        id: documentPreview.id,
                        title: documentPreview.title,
                        language: null,
                      })
                    }
                  >
                    <Languages className="size-3.5" />
                    {documentTranslationActionLabel(lang)}
                  </Button>
                ) : null}
                <DocumentSignatureAction documentId={documentPreview.id} title={documentPreview.title} onDone={reloadQuietly} />
                <DetachDocumentButton
                  className="size-10 rounded-lg pointer-coarse:size-11 lg:pointer-fine:size-8"
                  documentId={documentPreview.id}
                  title={documentPreview.title}
                  list={documents
                    .filter((item) => item.has_stored_file !== false)
                    .map((item) => ({ id: item.id, title: item.original_filename ?? localizeDocumentCode(item.auto_name, l) }))}
                  onDetached={() => replaceDocumentPreview(null)}
                />
                <Button
                  type="button"
                  variant="default"
                  size="sm"
                  className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() =>
                    void downloadDocumentFile(documentPreview.id, documentPreview.title)
                  }
                >
                  <Download className="size-3.5" />
                  {t.documents_download}
                </Button>
                </div>
              ) : null}
            </div>
          </DialogHeader>
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] bg-muted p-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
            {documentPreview ? (
              <DocumentPreviewSurface
                preview={documentPreview}
                title={documentPreview.title || t.documents_preview}
                className="h-full min-h-[260px] w-full lg:min-h-[560px]"
                />
            ) : null}
          </div>
        </DialogContent>
      </Dialog>

      <DocumentTranslationDialog
        documentId={translationDialog?.id ?? null}
        title={translationDialog?.title ?? ""}
        documentLanguage={translationDialog?.language ?? null}
        editing={translationDialog?.editing ?? null}
        open={Boolean(translationDialog)}
        onOpenChange={(open) => {
          if (!open) setTranslationDialog(null);
        }}
        onSaved={() => refresh()}
      />

      <QuickGlossaryEntryDialog
        open={Boolean(quickGlossaryContext)}
        onOpenChange={(open) => {
          if (!open) setQuickGlossaryContext(null);
        }}
        lang={lang}
        defaultSourceLanguage={quickGlossaryContext?.sourceLanguage}
        defaultTargetLanguage={quickGlossaryContext?.targetLanguage}
      />

      {(() => {
        const documentTitle = detail ? localizeDocumentCode(detail.auto_name, l) : "";
        const detailContent = (
            <DocumentDetailState
              busy={detailBusy}
              error={detailError}
              errorContent={
                <div className="pt-5">
                  <Banner tone="error">{detailError}</Banner>
                </div>
              }
              loadingLabel={t.documents_loading_document}
            >
              {detail ? (
              <div className={cn("space-y-3", !embedDetailOnly && "pt-3")}>
                <header className="@container rounded-xl border border-border bg-card px-4 py-3">
                  <div className="flex flex-col gap-x-6 gap-y-3 @5xl:flex-row @5xl:items-center @5xl:justify-between">
                    <div className="flex min-w-0 flex-col gap-1.5 @5xl:flex-1">
                      <PageHeader
                        title={
                          <span className="flex min-w-0 max-w-full items-start gap-2 lg:items-center" title={documentTitle}>
                            <FileText aria-hidden="true" className="mt-0.5 size-4 shrink-0 lg:mt-0" />
                            <span className="min-w-0 wrap-anywhere whitespace-normal lg:truncate">{documentTitle}</span>
                            <span className="flex self-center"><HeadingMarker /></span>
                          </span>
                        }
                      />
                      {detail.original_filename ? (
                        <p className="max-w-full wrap-anywhere text-sm font-medium text-foreground">{detail.original_filename}</p>
                      ) : null}
                      <div className="flex min-w-0 max-w-full flex-wrap items-baseline gap-x-3 gap-y-1 text-xs leading-5 text-muted-foreground">
                        <span className="min-w-0 wrap-anywhere">{[detail.mime_type, formatFileSize(detail.file_size)].filter(Boolean).join(" · ")}</span>
                        <span className="min-w-0 wrap-anywhere font-mono tabular-nums">
                          {detail.document_number
                            ? `${formatBusinessDocumentNumber(detail.document_number)} · `
                            : ""}
                          {text.versionOf(detail.version_number, detail.version_count)}
                          {detail.is_latest_version ? ` · ${text.current}` : ` · ${text.historical}`}
                        </span>
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5">
                        <StatusBadge tone={documentStatusTone(detail.status)}>
                          {formatDocumentStatusLabel(detail.status, t)}
                        </StatusBadge>
                        <StatusBadge tone={documentVisibilityTone(detail.visibility)}>
                          {formatVisibilityLabel(
                            detail.visibility,
                            t,
                            detail.has_active_portal_release,
                            detail.status,
                          )}
                        </StatusBadge>
                        <DocumentPortalVisibilityBadge
                          document={detail}
                          lang={lang}
                        />
                        <StatusBadge tone={documentSensitivityTone(detail.data_sensitivity)}>
                          {formatSensitivityLabel(detail.data_sensitivity, lang)}
                        </StatusBadge>
                      </div>
                    </div>
                    <div className="flex min-w-0 flex-wrap items-center gap-1.5 @5xl:max-w-[60%] @5xl:justify-end">
                      {canUpdateTranslation && detail.translation_source_document_id ? (
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="shrink-0"
                          onClick={() =>
                            setTranslationDialog({
                              id: detail.translation_source_document_id as string,
                              title: detail.original_filename || detail.auto_name,
                              language: null,
                              editing: {
                                translatedDocumentId: detail.id,
                                initialText:
                                  detail.generated_manual_text ?? textExtraction?.extracted_text ?? "",
                                targetLanguage: detail.document_language ?? "ru",
                                sourceLanguage: null,
                              },
                            })
                          }
                        >
                          <FileText className="size-3.5" />
                          {lang === "de" ? "Übersetzung bearbeiten" : "Редактировать перевод"}
                        </Button>
                      ) : null}
                      {canUpdateTranslation && detail.has_stored_file ? (
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="shrink-0"
                          onClick={() =>
                            setTranslationDialog({
                              id: detail.id,
                              title: detail.original_filename || detail.auto_name,
                              language: detail.document_language ?? null,
                            })
                          }
                        >
                          <Languages className="size-3.5" />
                          {documentTranslationActionLabel(lang)}
                        </Button>
                      ) : null}
                      {/* Nothing to sign without a file or on an archived version. */}
                      {selectedDocumentReleasable ? (
                        <DocumentSignatureAction documentId={detail.id} title={detail.original_filename || detail.auto_name} onDone={refreshWithDetail} />
                      ) : null}
                      {/* The order changed after this PDF was made: one click makes
                          the new version from the current data (owner 2026-11-15).
                          The signature button already says «Устарел» (QA S3-3). */}
                      {detailOutdated && !selectedDocumentReleasable ? <OutdatedDocumentChip className="shrink-0" /> : null}
                      {canRenewOutdated && detailOutdated ? (
                        <RenewOutdatedDocumentButton
                          documentId={detail.id}
                          busyId={outdatedRenewal.busyId}
                          onRenew={(id) => void outdatedRenewal.renew(id)}
                        />
                      ) : null}
                      {/* Optional «Gültig bis» (owner 2026-11-15): status and the
                          same action as in the patient card and the order:
                          «Продлить срок до …» for an estimate, «Создать новую
                          версию» for another template document, «Загрузить
                          новый» for a scan (the next version of it). */}
                      <DocumentValidityChip document={detail} className="shrink-0" />
                      {!detailOutdated && detailValidityRenewal ? (
                        <DocumentValidityAction
                          document={detail}
                          busyId={outdatedRenewal.busyId}
                          onRenew={canRenewOutdated && detail.patient_id ? (id) => void outdatedRenewal.renew(id, "expired") : undefined}
                          onExtend={canRenewOutdated && detail.patient_id ? (id, date) => outdatedRenewal.extend(id, date) : undefined}
                          onUploadNew={canUpload && canRenewOutdated ? () => {
                            setUploadForm({
                              ...emptyUploadForm(detail.patient_id ?? ""),
                              orderId: detail.order_id ?? "",
                              appointmentId: detail.appointment_id ?? "",
                              art: detail.art,
                              category: detail.category ?? "",
                              isMedical: Boolean(detail.is_medical),
                              visibility: (detail.visibility as UploadFormState["visibility"]) ?? "internal",
                              sourceProviderId: detail.source_provider_id ?? "",
                              sourceInstitution:
                                detail.source_institution ?? detail.source_provider_name ?? "",
                              replacesDocumentId: detail.id,
                              replacesDocumentName: detail.original_filename || detail.auto_name,
                            });
                            setUploadOpen(true);
                          } : undefined}
                        />
                      ) : null}
                      {/* The server only replaces the newest, non-archived version;
                          beside a one-click new version it would be a second
                          button for the same thing (QA S3-3). */}
                      {canManage &&
                      currentDetailTemplate &&
                      detail.is_latest_version &&
                      detail.status !== "archived" &&
                      !detail.manual_version_locked &&
                      !(canRenewOutdated && (detailOutdated || detailValidityRenewal === "new_version")) ? (
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          onClick={() => void openReplacementTemplate(detail)}
                        >
                          <FileUp className="size-3.5" />
                          {text.newVersion}
                        </Button>
                      ) : null}
                      {detail.has_stored_file &&
                      (detail.mime_type?.startsWith("text/html") ||
                        detail.mime_type?.startsWith("application/pdf")) ? (
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          disabled={documentPreviewBusy}
                          onClick={() => void handleOpenPreview()}
                        >
                          {documentPreviewBusy ? (
                            <LoaderCircle className="size-3.5 animate-spin" />
                          ) : (
                            <Eye className="size-3.5" />
                          )}
                          {documentPreviewBusy ? t.common_loading : t.documents_preview}
                        </Button>
                      ) : null}
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label={t.documents_download}
                        title={t.documents_download}
                        disabled={!detail.has_stored_file}
                        onClick={() =>
                          void downloadDocumentFile(
                            detail.id,
                            detail.original_filename ?? detail.auto_name,
                          )
                        }
                      >
                        <Download className="size-4" />
                      </Button>
                      {canManage && detail.has_stored_file && !detail.deletion_protected ? (
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-sm"
                          className="text-destructive hover:text-destructive"
                          aria-label={t.documents_delete_file}
                          title={t.documents_delete_file}
                          onClick={() => requestDocumentDeletion(detail)}
                        >
                          <Trash2 className="size-4" />
                        </Button>
                      ) : null}
                      {canManage && editForm ? (
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          onClick={() => {
                            setSaveError("");
                            setMetadataEditOpen(true);
                          }}
                        >
                          <FilePenLine className="size-3.5" />
                          {l("documents_text")}
                        </Button>
                      ) : null}
                    </div>
                  </div>
                </header>

                {!detail.has_stored_file && detail.file_deleted_at ? (
                  <Banner tone="warning">
                    <div className="space-y-1">
                      <div>
                        {t.documents_file_deleted_banner.replace(
                          "{datetime}",
                          formatDateTime(detail.file_deleted_at),
                        )}
                        {detail.file_deleted_by_name
                          ? ` · ${t.documents_file_deleted_by.replace(
                              "{name}",
                              detail.file_deleted_by_name,
                            )}`
                          : ""}
                      </div>
                      {detail.file_delete_reason ? (
                        <div className="text-xs">
                          {t.documents_delete_file_reason}:{" "}
                          {detail.file_delete_reason}
                        </div>
                      ) : null}
                    </div>
                  </Banner>
                ) : null}

                {documentPreviewError ? (
                  <Banner tone="error">{documentPreviewError}</Banner>
                ) : null}

                <section className="overflow-hidden rounded-xl bg-card">
                  <div className="grid xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_310px]">
                    <DocumentMetaPanel
                      className="border-b border-border/70 xl:border-b-0 xl:border-r"
                      icon={Link2}
                      title={l("documents_links")}
                    >
                      <DocumentMetaHighlight
                        label={t.orders_patient}
                        value={
                          detail.patient_name || t.common_not_set
                        }
                        accessory={
                          detail.patient_name ? (
                            <span className="rounded-full bg-card px-2 py-1 font-mono text-[11px] font-medium text-muted-foreground ring-1 ring-border/80">
                              {detail.patient_pid ?? text.pidFallback}
                            </span>
                          ) : null
                        }
                      >
                        <div className="mt-2 space-y-1.5">
                          <DocumentMetaFact
                            label={t.orders_title}
                            value={detail.order_number || t.common_not_set}
                          />
                          <DocumentMetaFact
                            label={t.appointments_title}
                            value={detail.appointment_title || t.common_not_set}
                          />
                        </div>
                      </DocumentMetaHighlight>
                    </DocumentMetaPanel>

                    <DocumentMetaPanel
                      className="border-b border-border/70 xl:border-b-0 xl:border-r"
                      icon={Tags}
                      title={l("documents_classification")}
                    >
                      <DocumentMetaHighlight
                        label={l("documents_document_type")}
                        value={detail.art ? localizeDocumentCode(detail.art, l) : t.common_not_set}
                      >
                        <div className="mt-2 space-y-1.5">
                          <DocumentMetaFact
                            label={t.documents_category}
                            value={documentCategoryValueLabel(detail.category, categories, lang, l)}
                          />
                          <DocumentMetaFact
                            label={t.common_provider}
                            value={detail.klinik || t.common_not_set}
                          />
                          <DocumentMetaFact
                            label={t.documents_source}
                            value={formatDocumentSourceLabel(detail.ursprung, t)}
                          />
                          <DocumentMetaFact
                            label={metaText.direction}
                            value={labelFromOptions(
                              detail.document_direction,
                              DOCUMENT_DIRECTION_OPTIONS,
                              lang,
                            )}
                          />
                          <DocumentMetaFact
                            label={metaText.variant}
                            value={labelFromOptions(
                              detail.document_variant,
                              DOCUMENT_VARIANT_OPTIONS,
                              lang,
                            )}
                          />
                          <DocumentMetaFact
                            label={metaText.documentLanguage}
                            value={formatLanguageLabel(detail.document_language, lang)}
                          />
                          <DocumentMetaFact
                            label={metaText.accessCategory}
                            value={labelFromOptions(
                              detail.access_category,
                              DOCUMENT_ACCESS_CATEGORY_OPTIONS,
                              lang,
                            )}
                          />
                          <DocumentMetaFact
                            label={metaText.documentDate}
                            value={formatDate(detail.document_date)}
                          />
                          <DocumentMetaFact
                            label={metaText.validUntil}
                            value={detail.valid_until ? formatDate(detail.valid_until) : t.common_not_set}
                          />
                          <DocumentMetaFact
                            label={metaText.sourcePerson}
                            value={
                              // Technical origin keys, no person (QA 2026-11-01).
                              ["manual_intake", "clinical_document_import"].includes(
                                detail.source_person?.trim().toLowerCase() ?? "",
                              )
                                ? t.common_not_set
                                : detail.source_person || t.common_not_set
                            }
                          />
                          <DocumentMetaFact
                            label={metaText.sourceInstitution}
                            value={
                              detail.source_provider_name ||
                              detail.source_institution ||
                              t.common_not_set
                            }
                          />
                          <DocumentMetaFact
                            label={metaText.addresseePerson}
                            value={detail.addressee_person || t.common_not_set}
                          />
                          <DocumentMetaFact
                            label={metaText.addresseeInstitution}
                            value={detail.addressee_institution || t.common_not_set}
                          />
                          <DocumentMetaFact
                            label={metaText.financialStatus}
                            value={
                              // The same words as the edit form (QA 2026-11-12 A-12).
                              detail.financial_status
                                ? labelFromOptions(
                                    detail.financial_status,
                                    DOCUMENT_FINANCIAL_STATUS_OPTIONS,
                                    lang,
                                  )
                                : metaText.notFinancial
                            }
                          />
                          <DocumentMetaFact
                            label={metaText.paymentDueDate}
                            value={formatDate(detail.payment_due_date)}
                          />
                          <DocumentMetaFact
                            label={metaText.paymentDate}
                            value={formatDate(detail.payment_date)}
                          />
                          <DocumentMetaFact
                            label={metaText.paymentMethod}
                            value={labelFromOptions(
                              detail.payment_method,
                              DOCUMENT_PAYMENT_METHOD_OPTIONS,
                              lang,
                            )}
                          />
                        </div>
                      </DocumentMetaHighlight>
                    </DocumentMetaPanel>

                    <aside className="p-3">
                      <div className="mb-3">
                        <h3><SectionHeading icon={Layers2}>{t.documents_version_chain}</SectionHeading></h3>
                        <p className="mt-1.5 flex min-w-0 items-baseline gap-1.5">
                          <span className="text-lg font-semibold leading-6 tracking-tight text-foreground">
                            {l("common_version_prefix")}{detail.version_number}
                          </span>
                          <span className="text-xs font-medium text-muted-foreground">
                            {l("documents_of")} {detail.version_count}
                          </span>
                        </p>
                      </div>
                      <div className="space-y-1.5">
                        <DetailField
                          label={t.documents_uploaded_by}
                          value={detail.uploaded_by_name || t.documents_unknown_uploader}
                        />
                        <DetailField
                          label={t.users_created}
                          value={formatDateTime(detail.created_at)}
                        />
                        <DetailField
                          label={t.documents_updated}
                          value={formatDateTime(detail.updated_at)}
                        />
                      </div>
                    </aside>
                  </div>

                  {detail.notes ? (
                    <div className="border-t border-border/70 p-3">
                      <div className="flex w-full flex-col gap-2">
                        <div className="w-full">
                          <div className="mb-2 flex items-center gap-2.5">
                            <SectionHeading icon={NotebookPen}>{t.patients_notes}</SectionHeading>
                          </div>
                          <p className="w-full whitespace-pre-wrap text-[13.5px] font-normal leading-6 text-muted-foreground">
                            {detail.notes}
                          </p>
                        </div>
                      </div>
                    </div>
                  ) : null}
                </section>

                {detailVersions.length > 0 ? (
                  <SectionCard
                    icon={History}
                    title={t.documents_version_history}
                  >
                    <div className="space-y-1">
                      {detailVersions.map((version) => {
                        const selected = version.id === detail.id;
                        const filename =
                          version.original_filename ||
                          localizeDocumentCode(version.art, l) ||
                          t.common_not_set;

                        return (
                          <button
                            key={version.id}
                            type="button"
                            data-workspace-tab
                            aria-current={selected ? "page" : undefined}
                            onClick={() => openDocument(version.id)}
                            className="grid w-full grid-cols-[auto_minmax(0,1fr)] items-start gap-x-2.5 gap-y-1 px-3 py-2 text-left sm:grid-cols-[auto_minmax(0,1fr)_auto]"
                          >
                            <Badge variant="outline" className="row-span-2 tabular-nums">{l("common_version_prefix")}{version.version_number}</Badge>
                            <span className="flex min-w-0 items-center gap-2 text-sm font-semibold text-foreground">
                              <FileClock aria-hidden="true" className="size-4 shrink-0" />
                              <span className="min-w-0 wrap-anywhere">{localizeDocumentCode(version.auto_name, l)}</span>
                              {selected && <HeadingMarker />}
                            </span>
                            <span className="col-start-2 row-start-2 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs font-normal text-muted-foreground">
                              <time dateTime={version.created_at} className="tabular-nums">{formatDateTime(version.created_at)}</time>
                              <span className="min-w-0 wrap-anywhere">{filename}</span>
                            </span>
                            <StatusBadge tone={version.is_latest_version ? "success" : "neutral"} className="col-start-2 justify-self-start sm:col-start-3 sm:row-start-1">
                              {version.is_latest_version ? text.current : t.documents_archived}
                            </StatusBadge>
                          </button>
                        );
                      })}
                    </div>
                  </SectionCard>
                ) : null}

                <SectionCard
                  icon={ScanText}
                  title={t.documents_text_extraction}
                  accessory={
                    canRequestTranslation && detail.has_stored_file ? (
                      <Button
                        type="button"
                        size="sm"
                        className="h-8 rounded-lg"
                        disabled={textExtractionBusy}
                        onClick={() => void handleRunTextExtraction()}
                      >
                        {textExtractionBusy ? (
                          <LoaderCircle className="size-3.5 animate-spin" />
                        ) : (
                          <RefreshCw className="size-3.5" />
                        )}
                        {t.documents_run_extraction}
                      </Button>
                    ) : null
                  }
                >
                  {textExtractionError ? (
                    <Banner tone="error">{textExtractionError}</Banner>
                  ) : null}
                  {!detail.has_stored_file && detail.file_deleted_at ? (
                    <p className="px-1 py-1 text-sm text-muted-foreground">
                      {uiText("documents_text_removed_with_file", lang)}
                    </p>
                  ) : null}
                  <div className="space-y-2.5">
                    {textExtraction && formatExtractionMessageLabel(textExtraction, t) ? (
                      <div className="px-1 py-1 text-sm text-amber-900">
                        {formatExtractionMessageLabel(textExtraction, t)}
                      </div>
                    ) : null}
                    {textExtraction?.extracted_text ? (
                      <div className="px-1 pt-1">
                        <div className="mb-2 flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-1">
                          <div className="flex min-w-0 items-center gap-2">
                            <Label className="text-sm font-medium text-foreground">
                              {t.documents_extracted_text}
                            </Label>
                          </div>
                          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                            <span
                              className={cn(
                                "size-1.5 rounded-full",
                                (textExtraction?.status ?? "not_started") === "completed" && "bg-emerald-500",
                                (textExtraction?.status ?? "not_started") === "failed" && "bg-rose-500",
                                (textExtraction?.status ?? "not_started") === "unsupported" && "bg-amber-500",
                                (textExtraction?.status ?? "not_started") === "not_started" && "bg-muted-foreground/35",
                              )}
                            />
                            <span className="font-medium text-foreground">
                              {formatExtractionStatusLabel(
                                textExtraction?.status ?? "not_started",
                                t,
                              )}
                            </span>
                            {textExtraction?.method ? (
                              <>
                                <span className="size-1 rounded-full bg-muted-foreground/35" />
                                <span>{formatExtractionMethodLabel(textExtraction.method, lang)}</span>
                              </>
                            ) : null}
                            <span className="size-1 rounded-full bg-muted-foreground/35" />
                            <span>
                              {textExtraction?.extracted_at
                                ? t.documents_last_processed.replace(
                                    "{datetime}",
                                    formatDateTime(textExtraction.extracted_at),
                                  )
                                : t.documents_no_extraction_run}
                            </span>
                            {textExtraction?.extracted_by_name ? (
                              <>
                                <span className="size-1 rounded-full bg-muted-foreground/35" />
                                <span>{textExtraction.extracted_by_name}</span>
                              </>
                            ) : null}
                          </div>
                        </div>
                        <textarea
                          readOnly
                          value={textExtraction.extracted_text}
                          className={cn(textareaClassName, "min-h-[320px] leading-relaxed")}
                        />
                      </div>
                    ) : (
                      <div className="space-y-2 px-1 py-1">
                        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                          <span
                            className={cn(
                              "size-1.5 rounded-full",
                              (textExtraction?.status ?? "not_started") === "completed" && "bg-emerald-500",
                              (textExtraction?.status ?? "not_started") === "failed" && "bg-rose-500",
                              (textExtraction?.status ?? "not_started") === "unsupported" && "bg-amber-500",
                              (textExtraction?.status ?? "not_started") === "not_started" && "bg-muted-foreground/35",
                            )}
                          />
                          <span className="font-medium text-foreground">
                            {formatExtractionStatusLabel(
                              textExtraction?.status ?? "not_started",
                              t,
                            )}
                          </span>
                          {textExtraction?.method ? (
                            <>
                              <span className="size-1 rounded-full bg-muted-foreground/35" />
                              <span>{formatExtractionMethodLabel(textExtraction.method, lang)}</span>
                            </>
                          ) : null}
                        </div>
                        <div className="flex items-center gap-3 py-4 text-sm text-muted-foreground">
                          <span className="size-2 rounded-full bg-muted-foreground/35" />
                          <span>{t.documents_no_extracted_text}</span>
                        </div>
                      </div>
                    )}
                  </div>
                </SectionCard>

                {detail.patient_id ? (
                  <SectionCard
                    icon={Languages}
                    title={t.documents_translation_requests}
                    accessory={
                      <div className="flex flex-wrap items-center justify-end gap-2">
                        <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
                          <span className="font-semibold tabular-nums text-foreground">
                            {translationRequests.length}
                          </span>
                          {/* The card title already says it (QA 2026-11-12 A-12). */}
                          {l("documents_translation_requests_total")}
                        </span>
                        <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
                          <span className="font-semibold tabular-nums text-amber-700">
                            {translationRequests.filter((request) => request.status === "pending").length}
                          </span>
                          {formatTranslationStatusLabel("requested", t)}
                        </span>
                        <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
                          <span className="font-semibold tabular-nums text-sky-700">
                            {translationRequests.filter((request) => request.status === "in_progress").length}
                          </span>
                          {formatTranslationStatusLabel("in_progress", t)}
                        </span>
                        <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
                          <span className="font-semibold tabular-nums text-emerald-700">
                            {translationRequests.filter((request) => request.status === "completed").length}
                          </span>
                          {formatTranslationStatusLabel("completed", t)}
                        </span>
                        {/* A document without its file is neither translated nor
                            shared (QA 2026-10-12 B2-13). */}
                        {canRequestTranslation && detail?.has_stored_file ? (
                          <Button
                            type="button"
                            size="sm"
                            className="h-8 rounded-lg"
                            onClick={() => {
                              setTranslationError("");
                              setTranslationRequestOpen(true);
                            }}
                          >
                            <FileText className="size-3.5" />
                            {t.documents_request_translation}
                          </Button>
                        ) : null}
                      </div>
                    }
                  >
                    {translationError ? (
                      <Banner tone="error">{translationError}</Banner>
                    ) : null}
                    {translationRequests.length === 0 ? (
                      <div className="flex items-center gap-3 rounded-lg px-3 py-4 text-sm text-muted-foreground">
                        <span className="size-2.5 shrink-0 rounded-full bg-muted-foreground/35" />
                        <span>{t.documents_no_translation_requests}</span>
                      </div>
                    ) : (
                      <div className="space-y-0">
                        {translationRequests.map((request) => {
                          const draft =
                            translationDrafts[request.id] ??
                            translationWorkspaceDraftFromRequest(request);
                          const canEditWorkspace =
                            canUpdateTranslation && request.status !== "cancelled";
                          const canActOnTranslation =
                            canUpdateTranslation &&
                            request.status !== "completed" &&
                            request.status !== "cancelled";
                          const canReopenTranslation =
                            (user?.role === "ceo" || user?.role === "teamlead_interpreter") &&
                            (request.status === "completed" || request.status === "cancelled");
                          const portalNeedsDocument =
                            request.request_source === "patient_portal" &&
                            !request.translated_document_id;
                          const canShowTranslationActionMenu =
                            canActOnTranslation ||
                            canReopenTranslation ||
                            Boolean(request.translated_document_id);
                          const actionMenuButtonClass =
                            "h-8 w-full justify-start rounded-md px-2.5 text-xs font-medium text-foreground hover:bg-muted hover:text-foreground";

                          return (
                            <details
                              key={request.id}
                              className={cn(
                                "group relative pl-9",
                                request.status === "cancelled" && "opacity-75",
                              )}
                            >
                              <summary className="relative grid cursor-pointer list-none gap-2 rounded-lg px-3 py-3 pr-12 transition hover:bg-muted group-open:bg-muted group-open:ring-1 group-open:ring-border/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
                                <div className="absolute -left-9 bottom-0 top-0 flex w-8 items-start justify-center pt-3">
                                  <span
                                    className={cn(
                                      "inline-flex size-7 shrink-0 items-center justify-center transition-colors",
                                      translationRequestChevronTone(request.status),
                                    )}
                                  >
                                    <ChevronDown className="size-3.5 transition-transform group-open:rotate-180" />
                                  </span>
                                </div>
                                {canShowTranslationActionMenu ? (
                                  <div
                                    data-translation-action-menu
                                    role="presentation"
                                    className="absolute right-3 top-3 z-20"
                                    onClick={(event) => {
                                      event.preventDefault();
                                      event.stopPropagation();
                                    }}
                                    onKeyDown={(event) => event.stopPropagation()}
                                  >
                                    <Button
                                      type="button"
                                      variant="ghost"
                                      size="icon-sm"
                                      className="size-10 rounded-full bg-card text-muted-foreground shadow-sm ring-1 ring-border/60 hover:bg-muted hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                                      aria-label={t.documents_actions}
                                      aria-expanded={translationActionMenuOpen === request.id}
                                      onClick={(event) => {
                                        if (translationActionMenuOpen === request.id) {
                                          setTranslationActionMenuOpen(null);
                                          setTranslationActionMenuPosition(null);
                                          return;
                                        }

                                        const rect = event.currentTarget.getBoundingClientRect();
                                        const menuWidth = 240;
                                        const estimatedMenuHeight = 200;
                                        const openUpward =
                                          rect.bottom + 8 + estimatedMenuHeight >
                                          window.innerHeight - 16;
                                        const top = openUpward
                                          ? Math.max(8, rect.top - estimatedMenuHeight - 8)
                                          : rect.bottom + 8;
                                        setTranslationActionMenuPosition({
                                          left: Math.max(
                                            8,
                                            Math.min(
                                              window.innerWidth - menuWidth - 8,
                                              rect.right - menuWidth,
                                            ),
                                          ),
                                          top,
                                        });
                                        setTranslationActionMenuOpen(request.id);
                                      }}
                                    >
                                      <MoreHorizontal className="size-4" />
                                    </Button>
                                    {translationActionMenuOpen === request.id &&
                                    translationActionMenuPosition &&
                                    typeof document !== "undefined"
                                      ? createPortal(
                                      <div
                                        data-translation-action-menu
                                        className="fixed z-[9999] w-60 rounded-lg border border-border/60 bg-card p-1.5 shadow-xl"
                                        style={{
                                          left: translationActionMenuPosition.left,
                                          top: translationActionMenuPosition.top,
                                        }}
                                      >
                                        <span className="absolute -top-1.5 right-3 size-3 rotate-45 border-l border-t border-border/60 bg-card" />
                                        {request.translated_document_id ? (
                                          <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            className={actionMenuButtonClass}
                                            disabled={translationBusy}
                                            onClick={() => {
                                              setTranslationActionMenuOpen(null);
                                              setTranslationActionMenuPosition(null);
                                              openDocument(request.translated_document_id!);
                                            }}
                                          >
                                            {t.documents_open_translation}
                                          </Button>
                                        ) : null}
                                        {canActOnTranslation && request.status !== "in_progress" ? (
                                          <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            className={actionMenuButtonClass}
                                            disabled={translationBusy}
                                            onClick={() => {
                                              setTranslationActionMenuOpen(null);
                                              setTranslationActionMenuPosition(null);
                                              void handleUpdateTranslationRequest(
                                                request.id,
                                                "in_progress",
                                                undefined,
                                                undefined,
                                                { assignedTo: request.assigned_to ?? user?.id ?? null },
                                              );
                                            }}
                                          >
                                            {t.documents_translation_start}
                                          </Button>
                                        ) : null}
                                        {canActOnTranslation ? (
                                          <>
                                            {!portalNeedsDocument ? (
                                              <Button
                                                type="button"
                                                variant="ghost"
                                                size="sm"
                                                className={actionMenuButtonClass}
                                                disabled={translationBusy}
                                                onClick={() => {
                                                  setTranslationActionMenuOpen(null);
                                                  setTranslationActionMenuPosition(null);
                                                  void handleUpdateTranslationRequest(
                                                    request.id,
                                                    "completed",
                                                  );
                                                }}
                                              >
                                                {t.documents_translation_complete}
                                              </Button>
                                            ) : null}
                                            <Button
                                              type="button"
                                              variant="ghost"
                                              size="sm"
                                              className={actionMenuButtonClass}
                                              disabled={translationBusy || !draft.translatedText.trim()}
                                              onClick={() => {
                                                setTranslationActionMenuOpen(null);
                                                setTranslationActionMenuPosition(null);
                                                void handleUpdateTranslationRequest(
                                                  request.id,
                                                  "completed",
                                                  undefined,
                                                  t.documents_translation_completed_document_notice,
                                                  { createTranslatedDocument: true },
                                                );
                                              }}
                                            >
                                              {t.documents_translation_complete_with_document}
                                            </Button>
                                            <Button
                                              type="button"
                                              variant="ghost"
                                              size="sm"
                                              className={actionMenuButtonClass}
                                              disabled={translationBusy}
                                              onClick={() => {
                                                setTranslationActionMenuOpen(null);
                                                setTranslationActionMenuPosition(null);
                                                void handleUpdateTranslationRequest(
                                                  request.id,
                                                  "cancelled",
                                                );
                                              }}
                                            >
                                              {t.documents_translation_cancel}
                                            </Button>
                                          </>
                                        ) : null}
                                        {canReopenTranslation ? (
                                          <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            className={actionMenuButtonClass}
                                            disabled={translationBusy}
                                            onClick={() => {
                                              setTranslationActionMenuOpen(null);
                                              setTranslationActionMenuPosition(null);
                                              void handleUpdateTranslationRequest(
                                                request.id,
                                                request.status === "completed" ? "in_progress" : "pending",
                                              );
                                            }}
                                          >
                                            {lang === "de" ? "Wieder öffnen" : "Открыть снова"}
                                          </Button>
                                        ) : null}
                                      </div>,
                                      document.body,
                                    )
                                      : null}
                                  </div>
                                ) : null}
                                <div className="grid min-w-0 gap-2 lg:grid-cols-[minmax(0,1fr)_auto] lg:items-start">
                                  <div className="min-w-0">
                                    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                                      <p className="max-w-full break-words text-[15px] font-semibold leading-5 text-foreground">
                                        {request.requested_by_name ||
                                          t.documents_unknown_requester}
                                      </p>
                                      <span className="size-1 rounded-full bg-muted-foreground/35" />
                                      <span className="text-xs tabular-nums text-muted-foreground">
                                        {formatDateTime(request.requested_at)}
                                      </span>
                                      {request.completed_at ? (
                                        <>
                                          <span className="size-1 rounded-full bg-muted-foreground/35" />
                                          <span className="text-xs tabular-nums text-muted-foreground">
                                            {formatTranslationStatusLabel("completed", t)}{" "}
                                            {formatDateTime(request.completed_at)}
                                          </span>
                                        </>
                                      ) : null}
                                    </div>
                                    <div className="mt-1.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                                      <span>
                                        {t.documents_assigned}:{" "}
                                        <span className="font-medium text-foreground">
                                          {request.assigned_to_name ?? t.documents_unassigned}
                                        </span>
                                      </span>
                                      {request.translated_by_name ? (
                                        <>
                                          <span className="size-1 rounded-full bg-muted-foreground/35" />
                                          <span>
                                            {l("documents_workspace_label")}{" "}
                                            <span className="font-medium text-foreground">
                                              {request.translated_by_name}
                                            </span>
                                          </span>
                                        </>
                                      ) : null}
                                    </div>
                                  </div>
                                  <div className="flex min-w-0 flex-wrap justify-start gap-1.5 lg:max-w-[420px] lg:justify-end lg:pr-1">
                                    <Badge
                                      variant="outline"
                                      className={cn(
                                        "rounded-full",
                                        translationStatusBadge(request.status),
                                      )}
                                    >
                                      {formatTranslationStatusLabel(
                                        request.status,
                                        t,
                                      )}
                                    </Badge>
                                    <Badge
                                      variant="outline"
                                      className="rounded-full border-0 bg-muted px-2 py-0.5 text-[10px] font-medium text-muted-foreground"
                                    >
                                      {formatLanguageLabel(request.requested_language, lang)}
                                    </Badge>
                                    {request.translated_document_name ? (
                                      <Badge
                                        variant="outline"
                                        className="max-w-[220px] truncate rounded-full border-0 bg-sky-50 px-2 py-0.5 text-[10px] font-medium text-sky-700"
                                      >
                                        {request.translated_document_name}
                                      </Badge>
                                    ) : null}
                                  </div>
                                </div>
                              </summary>
                              <div
                                aria-hidden="true"
                                className="ml-20 flex h-3 items-center px-3"
                              >
                                <span className="h-px w-12 bg-gradient-to-r from-transparent via-border/70 to-border/70" />
                                <span className="size-1.5 rounded-full bg-border" />
                                <span className="h-px flex-1 bg-gradient-to-r from-border/70 to-transparent" />
                              </div>
                              <div className="mb-2 ml-20 overflow-hidden rounded-lg bg-muted p-2 shadow-sm">
                                {request.translated_document_id ? (
                                  <div className="flex items-center gap-3 px-3 py-2">
                                    <div className="min-w-0">
                                      <p className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                                        {t.documents_ready_document}
                                      </p>
                                      <p className="mt-1 break-words text-sm font-medium text-foreground">
                                        {request.translated_document_name ?? t.documents_translated_text}
                                      </p>
                                    </div>
                                  </div>
                                ) : null}
                                {canEditWorkspace ? (
                                  <div>
                                    <div className="grid gap-3 px-3 py-3 xl:grid-cols-[minmax(24rem,1fr)_auto] xl:items-end">
                                      <div className="grid gap-3 md:grid-cols-2">
                                        <Field label={t.documents_source_language}>
                                          <NativeComboboxSelect
                                            value={draft.sourceLanguage}
                                            onChange={(event) =>
                                              updateTranslationDraft(request.id, {
                                                sourceLanguage: event.target.value,
                                              })
                                            }
                                            className={selectClassName}
                                          >
                                            <option value="">{t.common_not_set}</option>
                                            {LANGUAGE_OPTIONS.map((language) => (
                                              <option key={language.value} value={language.value}>
                                                {formatLanguageLabel(language.value, lang)}
                                              </option>
                                            ))}
                                          </NativeComboboxSelect>
                                        </Field>
                                        <Field label={t.documents_assignee}>
                                          <NativeComboboxSelect
                                            value={draft.assignedTo ?? ""}
                                            onChange={(event) => {
                                              const assignedTo =
                                                event.target.value || null;
                                              updateTranslationDraft(request.id, {
                                                assignedTo,
                                              });
                                              void handleUpdateTranslationRequest(
                                                request.id,
                                                request.status === "pending" && assignedTo ? "in_progress" : request.status,
                                                { assignedTo },
                                                t.documents_assignee_updated,
                                                { assignedTo },
                                              );
                                            }}
                                            className={selectClassName}
                                            disabled={translationBusy}
                                          >
                                            <option value="">{t.documents_unassigned}</option>
                                            {staff
                                              .filter(
                                                (member) =>
                                                  isTranslationAssigneeRole(
                                                    member.role,
                                                    Boolean(detail.is_medical),
                                                  ) || member.id === draft.assignedTo,
                                              )
                                              .map((member) => (
                                                <option key={member.id} value={member.id}>
                                                  {member.name.trim()
                                                    ? `${member.name.trim()} / ${formatRoleLabel(member.role, lang)}`
                                                    : formatRoleLabel(member.role, lang)}
                                                </option>
                                              ))}
                                          </NativeComboboxSelect>
                                        </Field>
                                      </div>
                                      <div className="flex flex-wrap items-center gap-2 lg:justify-end">
                                        {textExtraction?.extracted_text ? (
                                          <Button
                                            type="button"
                                            variant="outline"
                                            className="h-8 rounded-lg bg-card"
                                            disabled={translationBusy}
                                            onClick={() =>
                                              handleUseExtractedTextForTranslation(
                                                request.id,
                                              )
                                            }
                                          >
                                            {t.documents_use_extracted_text}
                                          </Button>
                                        ) : null}
                                        {canActOnTranslation ? (
                                          <Button
                                            type="button"
                                            variant="outline"
                                            className="h-8 rounded-lg bg-card"
                                            disabled={
                                              translationBusy ||
                                              !machineTranslationCapability?.external_calls_enabled ||
                                              !draft.sourceText.trim()
                                            }
                                            title={
                                              machineTranslationCapability?.status === "blocked"
                                                ? t.documents_machine_translation_blocked
                                                : machineTranslationCapability?.external_calls_enabled
                                                  ? undefined
                                                  : t.documents_machine_translation_unavailable
                                            }
                                            onClick={() =>
                                              void handleMachineTranslationDraft(request.id)
                                            }
                                          >
                                            {t.documents_machine_translation_draft}
                                          </Button>
                                        ) : null}
                                        {canManageGlossary ? (
                                          <Button
                                            type="button"
                                            variant="outline"
                                            className="h-8 gap-1.5 rounded-lg bg-card"
                                            disabled={translationBusy}
                                            data-testid="translation-save-to-glossary"
                                            onClick={() =>
                                              setQuickGlossaryContext({
                                                sourceLanguage:
                                                  draft.sourceLanguage ||
                                                  request.source_language ||
                                                  "de",
                                                targetLanguage:
                                                  request.requested_language || "ru",
                                              })
                                            }
                                          >
                                            <BookPlus
                                              aria-hidden="true"
                                              className="size-3.5"
                                            />
                                            {lang === "de"
                                              ? "Korrektur ins Glossar"
                                              : "Сохранить правку в словарь"}
                                          </Button>
                                        ) : null}
                                        <Button
                                          type="button"
                                          variant="outline"
                                          className="h-8 rounded-lg bg-card"
                                          disabled={translationBusy}
                                          onClick={() =>
                                            void handleSaveTranslationWorkspace(
                                              request.id,
                                            )
                                          }
                                        >
                                          {t.documents_save_workspace}
                                        </Button>
                                      </div>
                                    </div>
                                    <div className="grid lg:grid-cols-2">
                                      <div className="px-3 py-3 lg:pr-4">
                                        <Field label={t.documents_source_text}>
                                          <textarea
                                            value={draft.sourceText}
                                            onChange={(event) =>
                                              updateTranslationDraft(request.id, {
                                                sourceText: event.target.value,
                                              })
                                            }
                                            className={cn(textareaClassName, "min-h-[260px]")}
                                            placeholder={t.documents_source_text_placeholder}
                                          />
                                        </Field>
                                      </div>
                                      <div className="px-3 py-3 lg:pl-4">
                                        <Field label={t.documents_translated_text}>
                                          <textarea
                                            value={draft.translatedText}
                                            onChange={(event) =>
                                              updateTranslationDraft(request.id, {
                                                translatedText: event.target.value,
                                              })
                                            }
                                            className={cn(textareaClassName, "min-h-[260px]")}
                                            placeholder={t.documents_translated_text_placeholder}
                                          />
                                        </Field>
                                      </div>
                                    </div>
                                    <div className="px-3 py-3">
                                      <Field label={t.patients_notes}>
                                        <textarea
                                          value={draft.note}
                                          onChange={(event) =>
                                            updateTranslationDraft(request.id, {
                                              note: event.target.value,
                                            })
                                          }
                                          className={cn(textareaClassName, "min-h-[92px]")}
                                          placeholder={t.documents_translation_note_placeholder}
                                        />
                                      </Field>
                                    </div>
                                  </div>
                                ) : (
                                  <div>
                                    {request.note ? (
                                      <div className="px-3 py-3">
                                        <p className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                                          {t.patients_notes}
                                        </p>
                                        <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                                          {request.note}
                                        </p>
                                      </div>
                                    ) : null}
                                    {request.source_text || request.translated_text ? (
                                      <div className="grid lg:grid-cols-2">
                                        {request.source_text ? (
                                          <div className="px-3 py-3 lg:pr-4">
                                            <p className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                                              {t.documents_source_text}
                                            </p>
                                            <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                                              {request.source_text}
                                            </p>
                                          </div>
                                        ) : null}
                                        {request.translated_text ? (
                                          <div className="px-3 py-3 lg:pl-4">
                                            <p className="text-[11.5px] font-medium leading-tight text-muted-foreground">
                                              {t.documents_translated_text}
                                            </p>
                                            <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                                              {request.translated_text}
                                            </p>
                                          </div>
                                        ) : null}
                                      </div>
                                    ) : null}
                                  </div>
                                )}
                              </div>
                            </details>
                          );
                        })}
                      </div>
                    )}
                  </SectionCard>
                ) : null}

                {canReviewSelectedDocument && editForm ? (
                  <SectionCard
                    icon={ListChecks}
                    title={t.documents_interpreter_review}
                  >
                    {saveError ? (
                      <Banner tone="error">{saveError}</Banner>
                    ) : null}
                    <form onSubmit={handleSave} className="space-y-4">
                      {detail.classification_suggestion ? (
                        <div className="rounded-lg border border-sky-200 bg-sky-50 px-4 py-3 text-sm text-sky-900">
                          {text.suggestedClassification}:{" "}
                          <span className="font-medium">
                            {localizeDocumentCode(detail.classification_suggestion.art, l)} ·{" "}
                            {documentCategoryValueLabel(
                              detail.classification_suggestion.category,
                              categories,
                              lang,
                              l,
                            )}
                          </span>
                        </div>
                      ) : null}
                      <div className="grid gap-4 md:grid-cols-2">
                        <Field label={t.operations_document_type} required>
                          <NativeComboboxSelect
                            value={editForm.art}
                            onChange={(event) =>
                              setEditForm((current) =>
                                current
                                  ? { ...current, art: event.target.value }
                                  : current,
                              )
                            }
                            className={selectClassName}
                          >
                            {[...new Set([editForm.art, ...arts])]
                              .filter(Boolean)
                              .map((art) => (
                                <option key={art} value={art}>
                                  {localizeDocumentCode(art, l)}
                                </option>
                              ))}
                          </NativeComboboxSelect>
                        </Field>
                        <Field label={t.documents_classification_category}>
                          <NativeComboboxSelect
                            value={editForm.category}
                            onChange={(event) => {
                              const categoryKey = event.target.value;
                              setEditForm((current) =>
                                current
                                  ? withDocumentCategory(current, categoryKey, categories)
                                  : current,
                              );
                            }}
                            className={selectClassName}
                          >
                            <option value="">{t.documents_choose_category}</option>
                            {pickerCategories(categories, editForm.category).map((category) => (
                              <option key={category.key} value={category.key}>
                                {documentCategoryOptionLabel(category, lang, true)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </Field>
                        <SpecialtySelect
                          value={editForm.medicalSpecialty}
                          categories={categories}
                          lang={lang}
                          onChange={(value) =>
                            setEditForm((current) =>
                              current ? withMedicalSpecialty(current, value) : current,
                            )
                          }
                        />
                      </div>
                      <label className="flex items-center gap-3 rounded-lg border border-border/60 bg-muted/25 px-4 py-3 text-sm text-foreground">
                        <input
                          type="checkbox"
                          checked={editForm.isMedical || editMedicalLocked}
                          disabled={editMedicalLocked}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current
                                ? {
                                    ...current,
                                    isMedical: event.target.checked,
                                  }
                                : current,
                            )
                          }
                          className={checkboxClass}
                        />
                        {t.documents_mark_medical_data}
                      </label>
                      <Field label={t.documents_review_notes}>
                          <textarea
                            value={editForm.notes}
                            onChange={(event) =>
                              setEditForm((current) =>
                                current
                                  ? { ...current, notes: event.target.value }
                                  : current,
                              )
                            }
                            className={cn(textareaClassName, "min-h-[120px]")}
                            placeholder={t.documents_review_notes}
                          />
                      </Field>
                      <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-rose-200/70 bg-rose-50/40 px-4 py-3 text-sm text-rose-900/80">
                        <span>{t.documents_release_internal_hint}</span>
                        <Button
                          type="submit"
                          className="rounded-xl"
                          disabled={saveBusy}
                        >
                          {saveBusy ? (
                            <LoaderCircle className="mr-2 size-4 animate-spin" />
                          ) : null}
                          {saveBusy
                            ? t.documents_releasing
                            : t.documents_release_reviewed_document}
                        </Button>
                      </div>
                    </form>
                  </SectionCard>
                ) : null}

                {/* The portal releases are read with the shares: a role that
                    does not see the shares saw "0 active releases" next to a
                    released badge (QA 2026-11-12 A-07). */}
                {canViewShares ? (
                <SectionCard
                  icon={ContactRound}
                  title={t.documents_patient_portal}
                  accessory={
                    <div className="flex flex-wrap items-center justify-end gap-2">
                      <span
                        className={cn(
                          "inline-flex items-center rounded-full bg-card px-2.5 py-1 text-[11px] font-medium shadow-sm",
                          hasActivePatientPortalUser
                            ? "text-emerald-700"
                            : detail.patient_id
                              ? "text-amber-700"
                              : "text-muted-foreground",
                        )}
                      >
                        {hasActivePatientPortalUser
                          ? t.documents_active_patient_portal_user
                          : detail.patient_id
                            ? t.documents_no_active_patient_portal_user
                            : t.documents_not_portal_eligible}
                      </span>
                      <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
                        <span className="font-semibold tabular-nums text-foreground">
                          {activePortalShares.length}
                        </span>
                        {pluralWord(lang, activePortalShares.length, ACTIVE_PORTAL_RELEASE_WORDS)}
                      </span>
                      <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
                        <span className="font-semibold tabular-nums text-emerald-700">
                          {confirmedPortalShares}
                        </span>
                        {t.documents_confirmed_recipients}
                      </span>
                      {canManage ? (
                        <>
                          <Button
                            type="button"
                            size="sm"
                            className="h-8 rounded-lg"
                            disabled={
                              portalBusy || !canReleaseSelectedDocumentToPortal
                            }
                            onClick={() => void handleReleaseToPortal()}
                          >
                            {portalBusy ? (
                              <LoaderCircle className="size-3.5 animate-spin" />
                            ) : null}
                            {activePortalShares.length > 0
                              ? t.documents_refresh_portal_release
                              : t.documents_release_to_portal}
                          </Button>
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="h-8 rounded-lg border-transparent bg-card shadow-sm hover:border-transparent"
                            disabled={portalBusy || activePortalShares.length === 0}
                            onClick={() => void handleRevokePortalRelease()}
                          >
                            {portalBusy ? (
                              <LoaderCircle className="size-3.5 animate-spin" />
                            ) : null}
                            {t.documents_revoke_portal_release}
                          </Button>
                        </>
                      ) : null}
                    </div>
                  }
                >
                  {!detail.patient_id ||
                  portalBlockedByMissingActiveUser ||
                  !selectedDocumentReleasable ||
                  selectedDocumentIsDraft ||
                  !canManage ? (
                    <div className="rounded-lg bg-amber-50/70 px-4 py-3 text-sm text-amber-900/80">
                      {!selectedDocumentReleasable ? (
                        <p className="font-medium text-amber-700">
                          {uiText("documents_release_unavailable_archived", lang)}
                        </p>
                      ) : selectedDocumentIsDraft ? (
                        <p className="font-medium text-amber-700" data-testid="document-release-unavailable-draft">
                          {t.documents_release_unavailable_draft}
                        </p>
                      ) : null}
                      {!detail.patient_id ? (
                        <p className="font-medium text-amber-700">
                          {t.documents_link_patient_before_portal}
                        </p>
                      ) : null}
                      {portalBlockedByMissingActiveUser ? (
                        <p className="font-medium text-amber-700">
                          {t.documents_link_active_patient_portal_user}
                        </p>
                      ) : null}
                      {!canManage ? (
                        <p className="font-medium text-muted-foreground">
                          {t.documents_only_ceo_pm_portal}
                        </p>
                      ) : null}
                    </div>
                  ) : null}

                  <div className="space-y-1">
                    {activePortalShares.length === 0 ? (
                      <div className="flex items-center gap-3 rounded-lg px-3 py-4 text-sm text-muted-foreground">
                        <span className="size-2.5 shrink-0 rounded-full bg-muted-foreground/35" />
                        <span>
                          {t.documents_no_active_portal_releases}
                        </span>
                      </div>
                    ) : (
                      activePortalShares.map((share, index) => (
                        <div
                          key={share.id}
                          className="group grid gap-3 rounded-lg px-3 py-2.5 transition hover:bg-emerald-50/45 sm:grid-cols-[minmax(0,1fr)_auto]"
                        >
                          <div className="flex min-w-0 gap-3">
                            <div className="relative flex w-5 shrink-0 justify-center">
                              {index < activePortalShares.length - 1 ? (
                                <span
                                  aria-hidden="true"
                                  className="absolute bottom-[-14px] top-5 w-px bg-emerald-100 transition group-hover:bg-emerald-200"
                                />
                              ) : null}
                              <span
                                className={cn(
                                  "relative mt-1 size-2.5 rounded-full ring-4 ring-white",
                                  share.confirmed
                                    ? "bg-emerald-500"
                                    : "bg-sky-500",
                                )}
                              />
                            </div>
                            <div className="min-w-0">
                              <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
                                <p className="min-w-0 break-words text-sm font-semibold text-foreground">
                                  {share.target_user_name ||
                                    t.documents_patient_portal_user}
                                </p>
                                <span className="text-[11px] tabular-nums text-muted-foreground">
                                  {formatDateTime(share.shared_at)}
                                </span>
                              </div>
                              <p className="mt-1 text-xs leading-5 text-muted-foreground">
                                {t.documents_portal_released_at.replace(
                                  "{datetime}",
                                  formatDateTime(share.shared_at),
                                )}
                              </p>
                              {share.confirmed ? (
                                <span className="mt-1.5 inline-flex text-xs font-medium text-emerald-700">
                                  {t.documents_portal_confirmed_by_patient}
                                </span>
                              ) : null}
                            </div>
                          </div>
                          <div className="flex items-start pl-8 sm:justify-end sm:pl-0">
                            <DocumentShareStateBadge
                              share={share}
                              t={t}
                              text={text}
                            />
                          </div>
                        </div>
                      ))
                    )}
                  </div>
                </SectionCard>
                ) : null}

                {canViewShares ? (
                  <SectionCard
                    icon={Share2}
                    title={t.documents_share}
                    accessory={
                      <div className="flex flex-wrap items-center justify-end gap-2">
                        <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
                          <span className="font-semibold tabular-nums text-foreground">
                            {shares.length}
                          </span>
                          {t.documents_total}
                        </span>
                        <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
                          <span className="font-semibold tabular-nums text-emerald-700">
                            {shares.filter((share) => !share.revoked_at).length}
                          </span>
                          {t.common_active}
                        </span>
                        <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
                          <span className="font-semibold tabular-nums text-amber-700">
                            {shares.filter(
                              (share) =>
                                !share.revoked_at &&
                                !share.confirmed &&
                                share.requires_confirmation,
                            ).length}
                          </span>
                          {t.documents_waiting_confirmation}
                        </span>
                        {canManage && detail?.has_stored_file && detail.status !== "archived" ? (
                          <Button
                            type="button"
                            size="sm"
                            className="h-8 rounded-lg"
                            onClick={() => {
                              setShareError("");
                              setShareCreateOpen(true);
                            }}
                          >
                            <Share2 className="size-3.5" />
                            {t.documents_create_share}
                          </Button>
                        ) : null}
                      </div>
                    }
                  >
                    {shareError ? (
                      <Banner tone="error">{shareError}</Banner>
                    ) : null}

                    {shares.length === 0 ? (
                      <div className="flex items-center gap-3 rounded-lg px-3 py-4 text-sm text-muted-foreground">
                        <span className="size-2.5 shrink-0 rounded-full bg-muted-foreground/35" />
                        <span>{t.documents_no_shares_yet}</span>
                      </div>
                    ) : (
                      <div className="overflow-hidden rounded-lg">
                        <div className="hidden grid-cols-[minmax(170px,0.7fr)_minmax(150px,150px)_minmax(360px,1.4fr)] gap-4 px-3 py-2 text-[11px] font-medium text-muted-foreground lg:grid">
                          <span>{t.documents_section_recipient}</span>
                          <span className="border-l border-border/50 px-3">
                            {t.users_status}
                          </span>
                          <span className="border-l border-border/50 px-3">
                            {t.documents_access}
                          </span>
                        </div>
                        {shares.map((share) => {
                          const isProviderShare = Boolean(share.provider_name);
                          const targetName =
                            share.provider_name ||
                            share.target_user_name ||
                            t.documents_unknown_target;
                          const targetKind = isProviderShare
                            ? t.documents_provider_target
                            : share.target_user_role
                              ? formatRoleLabel(share.target_user_role, lang)
                              : t.common_not_set;
                          const canCurrentUserConfirm =
                            !share.confirmed &&
                            !share.revoked_at &&
                            share.shared_with_user_id === user?.id;
                          return (
                            <div
                              key={share.id}
                              className={cn(
                                "group grid gap-3 border-t border-border/50 px-3 py-3 transition first:border-t-0 hover:bg-muted lg:grid-cols-[minmax(170px,0.7fr)_minmax(150px,150px)_minmax(360px,1.4fr)] lg:items-center lg:gap-4",
                                share.revoked_at && "opacity-70",
                              )}
                            >
                              <div className="flex min-w-0 items-center">
                                <div className="min-w-0">
                                  <p className="min-w-0 truncate text-[15px] font-semibold leading-5 text-foreground">
                                    {targetName}
                                  </p>
                                  <p className="mt-1 flex min-w-0 items-center gap-1.5 truncate text-xs tabular-nums text-muted-foreground">
                                    <CalendarClock className="size-3.5 shrink-0" />
                                    <span className="truncate">
                                      {formatDateTime(share.shared_at)}
                                    </span>
                                  </p>
                                </div>
                              </div>
                              <div className="flex min-w-0 flex-wrap items-center gap-1.5 lg:border-l lg:border-border/50 lg:px-3">
                                <Badge
                                  variant="outline"
                                  className={cn(
                                    "rounded-full border-0 px-2 py-0.5 text-[10px] font-medium",
                                    isProviderShare
                                      ? "bg-sky-50 text-sky-700"
                                      : "bg-[var(--brand)]/10 text-[var(--brand)]",
                                  )}
                                >
                                  {targetKind}
                                </Badge>
                                <DocumentShareStateBadge
                                  share={share}
                                  t={t}
                                  text={text}
                                />
                              </div>
                              <div className="min-w-0 lg:border-l lg:border-border/50 lg:px-3">
                                <div className="flex min-w-0 flex-col gap-2 lg:flex-row lg:items-start lg:justify-between">
                                  <div className="min-w-0">
                                    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                                      <span className="min-w-0 truncate text-xs font-medium text-foreground/80">
                                        {t.documents_shared_by.replace(
                                          "{name}",
                                          share.shared_by_name || t.common_unknown,
                                        )}
                                      </span>
                                      {share.channel ? (
                                        <>
                                        <span className="size-1 rounded-full bg-border" />
                                        <Badge
                                          variant="outline"
                                          className="rounded-full border-0 bg-sky-50 px-2 py-0.5 text-[10px] font-medium text-sky-700"
                                        >
                                          {formatShareChannelLabel(share.channel, lang)}
                                        </Badge>
                                        </>
                                      ) : null}
                                    </div>
                                    {share.message ? (
                                      <p className="mt-1.5 line-clamp-2 text-[13px] leading-5 text-muted-foreground">
                                        {share.message}
                                      </p>
                                    ) : null}
                                  </div>
                                  <div className="flex shrink-0 flex-wrap items-center gap-2 lg:ml-auto lg:justify-end">
                                    {canCurrentUserConfirm ? (
                                      <Button
                                        type="button"
                                        size="sm"
                                        className="h-8 rounded-lg"
                                        onClick={() => void handleConfirmShare(share.id)}
                                      >
                                        {t.common_confirm}
                                      </Button>
                                    ) : null}
                                    {canManage && !share.revoked_at ? (
                                      <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        className="h-7 gap-1.5 rounded-md border-transparent px-2.5 text-[11.5px] text-rose-700 hover:bg-rose-50 hover:text-rose-800"
                                        onClick={() => void handleRevokeShare(share.id)}
                                      >
                                        <Undo2 className="size-3.5" />
                                        {t.documents_revoke}
                                      </Button>
                                    ) : null}
                                  </div>
                                </div>
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </SectionCard>
                ) : null}
              </div>
              ) : activeDocumentDetailId ? (
                <div className="pt-5">
                  <Banner tone="warning">{documentsFailedLoadDocumentText}</Banner>
                </div>
              ) : null}
            </DocumentDetailState>
        );
        return (
          <>
            {embedDetailOnly ? (
              <div className="space-y-4">{detailContent}</div>
            ) : null}
          </>
        );
      })()}
    </div>
    </OutdatedSignatureDocuments.Provider>
  );
}

type DocumentsPageTranslations = ReturnType<typeof runtimeTranslations>;
type DocumentsLocalizer = (key: string) => string;
type DocumentsPageText = {
  pidFallback: string;
  suggested: (art: string, category: string) => string;
  suggestedClassification: string;
};

function DocumentIntakeQueueTable({
  actionId,
  canDelete,
  emptyText,
  l,
  loading,
  onApplySuggestion,
  onDeleteDocument,
  onOpenDocument,
  onPreviewDocument,
  rows,
  selectedId,
  t,
  text,
}: {
  actionId: string;
  canDelete: boolean;
  emptyText: string;
  l: DocumentsLocalizer;
  loading: boolean;
  onApplySuggestion: (item: DocumentItem) => Promise<void>;
  onDeleteDocument: (item: DocumentItem) => void;
  onOpenDocument: (id: string) => void;
  onPreviewDocument: (id: string, title: string) => void;
  rows: DocumentItem[];
  selectedId: string;
  t: DocumentsPageTranslations;
  text: DocumentsPageText;
}) {
  const { formatDateTime } = useLanguageHelpers();
  const intakeQueuePagination = useDataTablePagination(
    rows,
    String(rows.length),
  );
  const columns = useMemo<ColumnDef<DocumentItem>[]>(
    () => [
      createDocumentPreviewColumn<DocumentItem>({
        getId: (item) => item.id,
        getTitle: (item) =>
          item.original_filename ?? localizeDocumentCode(item.auto_name, l),
        label: t.documents_preview,
        onPreview: (item) =>
          onPreviewDocument(
            item.id,
            item.original_filename ?? localizeDocumentCode(item.auto_name, l),
          ),
        canSign: (item) => item.has_stored_file && item.status !== "archived",
      }),
      {
        id: "document",
        label: t.documents_filename,
        accessor: (item) =>
          `${formatVersionDocumentNumber(item.document_number)} ${localizeDocumentCode(item.auto_name, l)} ${item.original_filename ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        required: true,
        pinned: "left",
        width: 280,
        render: (item) => (
          <div
            className="flex min-w-0 items-center gap-1.5"
            title={item.original_filename ?? undefined}
          >
            {item.document_number ? (
              <span className="shrink-0 font-mono text-xs tabular-nums text-foreground">
                {formatVersionDocumentNumber(item.document_number)}
              </span>
            ) : null}
            <span className="truncate text-xs font-medium text-foreground">
              {localizeDocumentCode(item.auto_name, l)}
            </span>
            {!item.has_stored_file && item.file_deleted_at ? (
              <span className="shrink-0 rounded-full bg-muted px-1.5 py-0.5 font-mono text-[10px] font-medium text-muted-foreground">
                {t.documents_file_removed}
              </span>
            ) : null}
          </div>
        ),
      },
      {
        id: "patient",
        label: t.orders_patient,
        accessor: (item) =>
          `${item.patient_pid ?? ""} ${item.patient_name ?? ""} ${item.lead_name ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        width: 220,
        render: (item) =>
          item.patient_name || item.patient_pid ? (
            <div className="flex min-w-0 items-center" title={item.patient_pid ?? undefined}>
              <span className="truncate font-mono text-xs text-foreground">
                {item.patient_name ?? item.patient_pid ?? t.common_not_set}
              </span>
            </div>
          ) : item.lead_name ? (
            // A lead-cabinet upload names its lead, as the document list does
            // (QA 2026-10-12 B2-12).
            <span className="block truncate text-xs text-foreground" title={item.lead_name}>
              {l("documents_grid_lead")}: {item.lead_name}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">
              {t.documents_unlinked_document}
            </span>
          ),
      },
      {
        id: "suggestion",
        label: text.suggestedClassification,
        accessor: (item) =>
          item.classification_suggestion
            ? `${item.classification_suggestion.art} ${item.classification_suggestion.category} ${item.classification_suggestion.confidence}`
            : "",
        searchable: true,
        sortable: true,
        width: 330,
        render: (item) => {
          const suggestion = item.classification_suggestion;
          if (!suggestion) {
            return (
              <span className="block truncate text-xs text-foreground">
                {t.documents_no_auto_classification}
              </span>
            );
          }

          return (
            <div
              className="flex min-w-0 items-center gap-1.5"
              title={suggestion.rationale ?? undefined}
            >
              <span className="truncate text-xs font-medium text-foreground">
                {text.suggested(
                  localizeDocumentCode(suggestion.art, l),
                  localizeDocumentCode(suggestion.category, l),
                )}
              </span>
              <span className="shrink-0 rounded-full bg-muted px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground">
                {formatConfidenceLabel(suggestion.confidence, t)}
              </span>
            </div>
          );
        },
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (item) => `${item.status} ${item.ursprung ?? ""}`.trim(),
        sortable: true,
        width: 150,
        render: (item) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <Badge
              variant="outline"
              className="shrink-0 rounded-full border-amber-200 bg-amber-50 text-[10px] text-amber-700"
            >
              {t.documents_needs_review}
            </Badge>
            <span className="truncate text-xs text-foreground">
              {[formatDocumentStatusLabel(item.status, t), item.ursprung ? formatDocumentSourceLabel(item.ursprung, t) : null]
                .filter(Boolean)
                .join(" / ")}
            </span>
          </div>
        ),
      },
      {
        id: "updated_at",
        label: t.documents_updated,
        accessor: (item) => item.updated_at,
        filterType: "date",
        sortable: true,
        width: 180,
        render: (item) => (
          <span className="text-xs text-foreground">
            {formatDateTime(item.updated_at)}
          </span>
        ),
      },
      {
        id: "actions",
        label: t.users_actions,
        accessor: () => "",
        sortable: false,
        filterType: undefined,
        width: 220,
        render: (item) => (
          <div className="flex items-center gap-1.5">
            {item.classification_suggestion ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-7 max-w-full overflow-hidden rounded-md px-2 text-xs"
                disabled={actionId === item.id}
                onClick={(event) => {
                  event.stopPropagation();
                  void onApplySuggestion(item);
                }}
              >
                {actionId === item.id ? (
                  <LoaderCircle className="size-3 shrink-0 animate-spin" />
                ) : null}
                <span className="truncate">
                  {item.ursprung === "interpreter_upload" && item.status === "draft"
                    ? t.documents_apply_and_release
                    : t.documents_apply_suggestion}
                </span>
              </Button>
            ) : item.ursprung === "manual_intake" ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-7 rounded-md px-2 text-xs"
                onClick={(event) => {
                  event.stopPropagation();
                  onOpenDocument(item.id);
                }}
              >
                {t.documents_open_document}
              </Button>
            ) : null}
            {canDelete && item.ursprung === "manual_intake" && !item.deletion_protected ? (
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="size-7 shrink-0 rounded-md text-destructive hover:bg-destructive/10 hover:text-destructive"
                aria-label={t.common_delete}
                title={t.common_delete}
                onClick={(event) => {
                  event.stopPropagation();
                  onDeleteDocument(item);
                }}
              >
                <Trash2 className="size-3.5" />
              </Button>
            ) : null}
          </div>
        ),
      },
    ],
    [
      actionId,
      canDelete,
      l,
      onApplySuggestion,
      onDeleteDocument,
      onOpenDocument,
      onPreviewDocument,
      t,
      text,
    ],
  );

  return (
    <DataTableSurface
      rows={intakeQueuePagination.pagedRows}
      columns={columns}
      rowId={(item) => item.id}
      activeRowId={selectedId || null}
      defaultDensity="compact"
      dictionary={t as unknown as Record<string, string>}
      loading={loading}
      loadingState={<TabLoader />}
      emptyState={<span>{emptyText}</span>}
      tableClassName="min-h-[360px]"
      toolbarAfter={
        <DataTablePager
          pageIndex={intakeQueuePagination.pageIndex}
          pageSize={intakeQueuePagination.pageSize}
          totalPages={intakeQueuePagination.totalPages}
          totalRows={intakeQueuePagination.totalRows}
          previousLabel={t.pagination_previous}
          nextLabel={t.pagination_next}
          onPageChange={intakeQueuePagination.onPageChange}
        />
      }
      onRowClick={(item) => onOpenDocument(item.id)}
      rowAccent={() => "bg-amber-500"}
      footer={({ filteredCount, totalCount }) => (
        <span className="tabular-nums">
          {filteredCount === totalCount
            ? `${totalCount}`
            : `${filteredCount} / ${totalCount}`}
        </span>
      )}
    />
  );
}

/** A request shown only for distribution does not open its document. */
function openableDocumentColumn(column: ColumnDef<TranslationRequest>): ColumnDef<TranslationRequest> {
  return {
    ...column,
    render: (request) =>
      request.can_open_document === false ? null : column.render?.(request),
  };
}

function DocumentTranslationRequestsTable({
  canUpdateTranslation,
  canTakeOverAssigned,
  currentUserId,
  distributionStaff,
  emptyText,
  l,
  loading,
  onOpenDocument,
  onPreviewDocument,
  onUpdateRequest,
  rows,
  t,
}: {
  canUpdateTranslation: boolean;
  /** Interpreters may only take requests that are not assigned to someone else. */
  canTakeOverAssigned: boolean;
  currentUserId: string | null;
  /**
   * The team lead distributes open requests (owner 2026-11-12): instead of
   * «Назначить мне» each open row gets a translator picker. The server keeps
   * the assignee rules (a medical document only to CEO, PM or interpreter).
   */
  distributionStaff?: StaffOption[];
  emptyText: string;
  l: DocumentsLocalizer;
  loading: boolean;
  onOpenDocument: (id: string) => void;
  onPreviewDocument: (id: string, title: string) => void;
  onUpdateRequest: (
    request: TranslationRequest,
    status: string,
    options?: TranslationUpdateOptions,
  ) => Promise<void>;
  rows: TranslationRequest[];
  t: DocumentsPageTranslations;
}) {
  const { formatDateTime } = useLanguageHelpers();
  const { lang } = useLang();
  const translationRequestsPagination = useDataTablePagination(
    rows,
    String(rows.length),
  );
  const columns = useMemo<ColumnDef<TranslationRequest>[]>(
    () => [
      openableDocumentColumn(
        createDocumentPreviewColumn<TranslationRequest>({
          getId: (request) => request.document_id,
          getTitle: (request) => request.document_name ?? request.document_id,
          label: t.documents_preview,
          onPreview: (request) =>
            onPreviewDocument(
              request.document_id,
              request.document_name ?? request.document_id,
            ),
        }),
      ),
      {
        id: "document",
        label: t.documents_filename,
        accessor: (request) =>
          `${request.document_name ?? request.document_id} ${request.document_category ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        required: true,
        pinned: "left",
        width: 280,
        render: (request) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="truncate text-xs text-foreground">
              {request.document_name || request.document_id}
            </span>
          </div>
        ),
      },
      {
        id: "category",
        label: t.documents_category,
        accessor: (request) => request.document_category ?? "",
        searchable: true,
        sortable: true,
        width: 200,
        render: (request) =>
          request.document_category ? (
            <span
              className="inline-flex max-w-full truncate rounded-md border border-sky-200 bg-sky-50 px-1.5 py-0.5 font-mono text-[11px] font-medium text-sky-700"
              title={localizeDocumentCode(request.document_category, l)}
            >
              {localizeDocumentCode(request.document_category, l)}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.documents_unclassified}</span>
          ),
      },
      {
        id: "patient",
        label: t.orders_patient,
        accessor: (request) =>
          `${request.patient_pid ?? ""} ${request.patient_name ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        width: 220,
        render: (request) =>
          request.patient_name || request.patient_pid ? (
            <div className="flex min-w-0 items-center" title={request.patient_pid ?? undefined}>
              <span className="truncate font-mono text-xs text-foreground">
                {request.patient_name ?? request.patient_pid ?? t.common_not_set}
              </span>
            </div>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (request) => request.status,
        sortable: true,
        width: 160,
        render: (request) => (
          <Badge
            variant="outline"
            className={cn("rounded-full text-[10px]", translationStatusBadge(request.status))}
          >
            {formatTranslationStatusLabel(request.status, t)}
          </Badge>
        ),
      },
      {
        id: "language",
        label: t.patients_languages,
        accessor: (request) => request.requested_language,
        searchable: true,
        sortable: true,
        width: 140,
        render: (request) => (
          <Badge
            variant="outline"
            className="rounded-full border-border/60 bg-card text-[10px] text-foreground"
          >
            {formatLanguageLabel(request.requested_language, lang)}
          </Badge>
        ),
      },
      {
        id: "requested_at",
        label: t.documents_requested,
        accessor: (request) => request.requested_at,
        filterType: "date",
        sortable: true,
        width: 158,
        render: (request) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="shrink-0 font-mono text-xs tabular-nums text-foreground">
              {formatDateTime(request.requested_at)}
            </span>
            <span className="truncate text-xs text-foreground">
              {formatDocumentSourceLabel(request.request_source, t)}
            </span>
          </div>
        ),
      },
      {
        id: "assigned",
        label: t.documents_assigned,
        accessor: (request) =>
          `${request.assigned_to_name ?? ""} ${request.translated_document_name ?? ""}`.trim(),
        searchable: true,
        sortable: true,
        width: 120,
        render: (request) => (
          <div
            className="min-w-0 truncate text-xs text-foreground"
            title={request.translated_document_name ?? undefined}
          >
            {request.assigned_to_name ?? t.common_not_set}
          </div>
        ),
      },
      {
        id: "note",
        label: t.documents_review_notes,
        accessor: (request) => request.note ?? "",
        searchable: true,
        width: 196,
        render: (request) => (
          <span className="block truncate text-xs text-foreground">
            {request.note || t.common_not_set}
          </span>
        ),
      },
      {
        id: "actions",
        label: t.users_actions,
        accessor: () => "",
        sortable: false,
        filterType: undefined,
        width: distributionStaff ? 240 : 180,
        render: (request) => {
          const open = request.status !== "completed" && request.status !== "cancelled";
          if (distributionStaff && canUpdateTranslation && open) {
            // Interpreters first, named as translators, with a search (QA F-x9).
            const options = sortTranslationAssignees(
              distributionStaff.filter(
                (member) =>
                  isTranslationAssigneeRole(member.role, Boolean(request.document_is_medical)) ||
                  member.id === request.assigned_to,
              ),
            );
            const roleLabel = (role: string) =>
              role === "interpreter"
                ? lang === "de" ? "Übersetzer/in" : "Переводчик"
                : formatRoleLabel(role, lang);
            return (
              <NativeComboboxSelect
                value={request.assigned_to ?? ""}
                aria-label={t.documents_assignee}
                searchPlaceholder={lang === "de" ? "Name suchen" : "Найти по имени"}
                className={cn(selectClassName, "h-7 text-[11px]")}
                disabled={loading}
                onClick={(event) => event.stopPropagation()}
                onChange={(event) => {
                  const assignedTo = event.target.value || null;
                  void onUpdateRequest(
                    request,
                    request.status === "pending" && assignedTo ? "in_progress" : request.status,
                    { assignedTo },
                  );
                }}
              >
                <option value="">{t.documents_unassigned}</option>
                {options.map((member) => (
                  <option key={member.id} value={member.id}>
                    {member.name.trim()
                      ? `${member.name.trim()} / ${roleLabel(member.role)}`
                      : roleLabel(member.role)}
                  </option>
                ))}
              </NativeComboboxSelect>
            );
          }
          const canAssign =
            canUpdateTranslation &&
            Boolean(currentUserId) &&
            request.status !== "completed" &&
            request.status !== "cancelled" &&
            request.assigned_to !== currentUserId &&
            (canTakeOverAssigned || !request.assigned_to);

          return canAssign && currentUserId ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-7 max-w-full overflow-hidden rounded-md px-2 text-[11px]"
              disabled={loading}
              onClick={(event) => {
                event.stopPropagation();
                void onUpdateRequest(
                  request,
                  request.status === "pending" ? "in_progress" : request.status,
                  { assignedTo: currentUserId },
                );
              }}
            >
              <span className="truncate">
                {t.documents_assign_to_me}
              </span>
            </Button>
          ) : null;
        },
      },
    ],
    [
      canTakeOverAssigned,
      canUpdateTranslation,
      currentUserId,
      distributionStaff,
      l,
      lang,
      loading,
      onPreviewDocument,
      onUpdateRequest,
      t,
    ],
  );

  return (
    <DataTableSurface
      rows={translationRequestsPagination.pagedRows}
      columns={columns}
      rowId={(request) => request.id}
      defaultDensity="compact"
      dictionary={t as unknown as Record<string, string>}
      loading={loading}
      loadingState={<TabLoader />}
      emptyState={<span>{emptyText}</span>}
      tableClassName="min-h-[360px]"
      toolbarAfter={
        <DataTablePager
          pageIndex={translationRequestsPagination.pageIndex}
          pageSize={translationRequestsPagination.pageSize}
          totalPages={translationRequestsPagination.totalPages}
          totalRows={translationRequestsPagination.totalRows}
          previousLabel={t.pagination_previous}
          nextLabel={t.pagination_next}
          onPageChange={translationRequestsPagination.onPageChange}
        />
      }
      onRowClick={(request) => {
        if (request.can_open_document !== false) onOpenDocument(request.document_id);
      }}
      rowAccent={(request) => {
        if (request.status === "completed") return "bg-emerald-500";
        if (request.status === "cancelled") return "bg-rose-500";
        if (request.status === "in_progress") return "bg-sky-500";
        return "bg-amber-500";
      }}
      footer={({ filteredCount, totalCount }) => (
        <span className="flex flex-wrap items-center gap-2">
        <span className="tabular-nums">
          {filteredCount === totalCount
            ? `${totalCount}`
            : `${filteredCount} / ${totalCount}`}
        </span>
          {rows.length >= 100 ? <span className="text-amber-700">{t.documents_translation_queue_truncated}</span> : null}
        </span>
      )}
    />
  );
}

function DocumentDetailState({
  busy,
  error,
  loadingLabel,
  errorContent,
  children,
}: {
  busy: boolean;
  error: string;
  loadingLabel: string;
  errorContent?: ReactNode;
  children: ReactNode;
}) {
  if (busy) {
    return (
      <div className="flex min-h-[280px] items-center justify-center text-sm text-muted-foreground">
        <LoaderCircle className="mr-2 size-4 animate-spin" />
        {loadingLabel}
      </div>
    );
  }

  if (error) {
    return <>{errorContent ?? null}</>;
  }

  return <>{children}</>;
}

function Banner({
  tone,
  children,
}: {
  tone: "error" | "success" | "warning";
  children: ReactNode;
}) {
  return (
    <div
      role={tone === "error" ? "alert" : "status"}
      aria-live={tone === "error" ? "assertive" : "polite"}
      className={cn(
        "rounded-lg border px-4 py-3 text-sm",
        tone === "error"
          ? "border-rose-200 bg-rose-50 text-rose-700"
          : tone === "warning"
            ? "border-amber-200 bg-amber-50 text-amber-700"
            : "border-emerald-200 bg-emerald-50 text-emerald-700",
      )}
    >
      {children}
    </div>
  );
}

function ShareProviderContextPanel({
  hasEligibleProviders,
  orderId,
  orderLabel,
  appointmentId,
  appointmentLabel,
  translations,
  onOpenOrderServices,
  onOpenAppointment,
}: {
  hasEligibleProviders: boolean;
  orderId: string;
  orderLabel: string;
  appointmentId: string;
  appointmentLabel: string;
  translations: ReturnType<typeof runtimeTranslations>;
  onOpenOrderServices: () => void;
  onOpenAppointment: () => void;
}) {
  const hasDirectNavigation = Boolean(orderId || appointmentId);

  return (
    <div
      className={cn(
        "mt-3 rounded-lg border p-3 text-xs",
        hasEligibleProviders
          ? "border-sky-200 bg-sky-50/80 text-sky-900"
          : "border-amber-200 bg-amber-50/80 text-amber-950",
      )}
    >
      <div className="flex items-start gap-2">
        <CircleAlert
          className={cn(
            "mt-0.5 size-4 shrink-0",
            hasEligibleProviders ? "text-sky-600" : "text-amber-600",
          )}
        />
        <div className="min-w-0 flex-1 space-y-2">
          <div className="space-y-1">
            <p className="font-semibold">
              {hasEligibleProviders
                ? translations.documents_share_provider_repair_available_title
                : translations.documents_share_provider_repair_title}
            </p>
            <p className={hasEligibleProviders ? "text-sky-800" : "text-amber-900"}>
              {hasEligibleProviders
                ? translations.documents_share_provider_repair_available_description
                : translations.documents_share_provider_repair_description}
            </p>
          </div>

          {orderLabel || appointmentLabel ? (
            <div className="flex flex-wrap gap-1.5">
              {orderLabel ? (
                <Badge
                  variant="outline"
                  className="max-w-full rounded-full border-current/25 bg-white/70 text-[11px] font-medium text-current"
                >
                  <span className="truncate">
                    {translations.orders_title}: {orderLabel}
                  </span>
                </Badge>
              ) : null}
              {appointmentLabel ? (
                <Badge
                  variant="outline"
                  className="max-w-full rounded-full border-current/25 bg-white/70 text-[11px] font-medium text-current"
                >
                  <span className="truncate">
                    {translations.appointments_title}: {appointmentLabel}
                  </span>
                </Badge>
              ) : null}
            </div>
          ) : null}

          <div className="space-y-1.5">
            <p>{translations.documents_share_provider_repair_order_step}</p>
            <p>{translations.documents_share_provider_repair_appointment_step}</p>
            <p>{translations.documents_share_provider_repair_after_step}</p>
          </div>

          {hasDirectNavigation ? (
            <div className="flex flex-wrap gap-2 pt-1">
              {orderId ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg border-current/25 bg-card/80 text-current hover:bg-card"
                  onClick={onOpenOrderServices}
                >
                  <ArrowUpRight className="size-3.5" />
                  {translations.documents_share_open_order_services}
                </Button>
              ) : null}
              {appointmentId ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg border-current/25 bg-card/80 text-current hover:bg-card"
                  onClick={onOpenAppointment}
                >
                  <ArrowUpRight className="size-3.5" />
                  {translations.documents_share_open_appointment}
                </Button>
              ) : null}
            </div>
          ) : (
            <p className={hasEligibleProviders ? "text-sky-800" : "text-amber-900"}>
              {translations.documents_share_provider_no_single_context}
            </p>
          )}
        </div>
      </div>
    </div>
  );
}

function DocumentSheetSection({
  icon,
  title,
  children,
}: {
  icon: LucideIcon;
  title: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="rounded-lg border border-border bg-card p-5">
      <h2 className={tokens.text.sectionTitle}><SectionHeading icon={icon}>{title}</SectionHeading></h2>
      <div className="mt-5">{children}</div>
    </section>
  );
}

function DocumentProviderCombobox({
  value,
  providers,
  onValueChange,
}: {
  value: string;
  providers: ProviderOption[];
  onValueChange: (value: string) => void;
}) {
  const { t } = useLang();

  return (
    <NativeComboboxSelect
      value={value}
      onChange={(event) => onValueChange(event.target.value)}
      className={selectClassName}
      searchPlaceholder={t.common_search_placeholder}
      emptyLabel={t.common_no_results}
      missingValueLabel={(missingValue) => missingValue}
    >
      <option value="">{t.documents_select_provider}</option>
      {providers.map((provider) => (
        <option
          key={provider.id}
          value={provider.name}
          data-search-text={[
            provider.name,
            provider.address_city,
            provider.address_country,
            provider.provider_type === "medical"
              ? t.providers_type_medical
              : t.providers_type_non_medical,
          ]
            .filter(Boolean)
            .join(" ")}
        >
          {provider.name}
          {provider.address_city ? ` · ${provider.address_city}` : ""}
          {` · ${
            provider.provider_type === "medical"
              ? t.providers_type_medical
              : t.providers_type_non_medical
          }`}
        </option>
      ))}
    </NativeComboboxSelect>
  );
}

function SectionCard({ title, accessory, children, icon }: {
  title: ReactNode;
  accessory?: ReactNode;
  children: ReactNode;
  icon: LucideIcon;
}) {
  return (
    <section className="overflow-hidden rounded-xl border border-border/60 bg-card shadow-sm">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 bg-card px-4 py-3">
        <h3><SectionHeading icon={icon}>{title}</SectionHeading></h3>
        {accessory ? (
          <div className="min-w-0 max-w-full">{accessory}</div>
        ) : null}
      </div>
      <div className="space-y-2.5 p-3.5">{children}</div>
    </section>
  );
}

function DocumentSection({
  accessory,
  children,
  className,
}: {
  accessory?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section
      className={cn(
        "space-y-3 rounded-xl border border-border/60 bg-card/70 p-3.5 shadow-sm",
        className,
      )}
    >
      {accessory ? (
        <div className="flex min-w-0 max-w-full justify-end">{accessory}</div>
      ) : null}
      <div className="space-y-3">{children}</div>
    </section>
  );
}

function DetailField({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="grid min-w-0 grid-cols-[92px_minmax(0,1fr)] items-baseline gap-3">
      <span className="min-w-0 text-[11px] font-medium leading-4 text-muted-foreground">
        {label}
      </span>
      <span className="min-w-0 break-words text-[13px] font-semibold leading-5 text-foreground">
        {value}
      </span>
    </div>
  );
}

function DocumentMetaPanel({
  icon,
  title,
  compact = false,
  className,
  children,
}: {
  icon: LucideIcon;
  title: ReactNode;
  compact?: boolean;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div className={cn("p-3", compact && "p-0", className)}>
      <div className={cn("flex items-center gap-2", compact ? "mb-1.5" : "mb-2")}>
        <SectionHeading icon={icon}>{title}</SectionHeading>
      </div>
      <div className="space-y-1">{children}</div>
    </div>
  );
}

function DocumentMetaHighlight({
  label,
  value,
  accessory,
  className,
  children,
}: {
  label: ReactNode;
  value: ReactNode;
  accessory?: ReactNode;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <div className={cn("py-1.5", className)}>
      <div className="flex min-w-0 items-start justify-between gap-4">
        <div className="min-w-0">
          <span className="text-[11px] font-medium leading-4 text-muted-foreground">
            {label}
          </span>
          <div className="mt-1 min-w-0 break-words text-[17px] font-semibold leading-6 tracking-tight text-foreground">
            {value}
          </div>
        </div>
        {accessory ? <div className="shrink-0 pt-1">{accessory}</div> : null}
      </div>
      {children}
    </div>
  );
}

function DocumentMetaFact({
  label,
  value,
}: {
  label: ReactNode;
  value: ReactNode;
}) {
  return (
    <div className="grid min-w-0 grid-cols-[92px_minmax(24px,1fr)_minmax(0,auto)] items-baseline gap-3">
      <span className="min-w-0 text-[11px] font-medium leading-4 text-muted-foreground">
        {label}
      </span>
      <span aria-hidden className="h-px min-w-6 bg-accent/80" />
      <span className="min-w-0 max-w-full break-words text-right text-[13px] font-semibold leading-5 text-foreground">
        {value}
      </span>
    </div>
  );
}

function DocumentShareStateBadge({
  share,
  t,
  text,
}: {
  share: DocumentShare;
  t: DocumentsPageTranslations;
  text: DocumentsPageText & { revokedBadge: string };
}) {
  if (share.revoked_at) {
    return (
      <Badge
        variant="outline"
        className="rounded-full border-0 bg-muted px-2 py-0.5 text-[10px] font-medium text-muted-foreground"
      >
        {text.revokedBadge}
      </Badge>
    );
  }

  if (share.confirmed) {
    return (
      <Badge
        variant="outline"
        className="rounded-full border-0 bg-emerald-50 px-2 py-0.5 text-[10px] font-medium text-emerald-700"
      >
        {t.documents_confirmed}
      </Badge>
    );
  }

  if (share.requires_confirmation) {
    return (
      <Badge
        variant="outline"
        className="rounded-full border-0 bg-amber-50 px-2 py-0.5 text-[10px] font-medium text-amber-700"
      >
        {t.documents_waiting_confirmation}
      </Badge>
    );
  }

  return (
    <Badge
      variant="outline"
      className="rounded-full border-0 bg-sky-50 px-2 py-0.5 text-[10px] font-medium text-sky-700"
    >
      {t.documents_released}
    </Badge>
  );
}

function Field({
  label,
  children,
  required = false,
  action,
}: {
  label: string;
  children: ReactNode;
  required?: boolean;
  action?: ReactNode;
}) {
  const generatedId = useId();
  let htmlFor: string | undefined;
  let content = children;
  if (isValidElement(children) && !Array.isArray(children)) {
    const element = children as ReactElement<{ id?: string }>;
    const childProps = element.props as { id?: string };
    const nextId = childProps.id ?? generatedId;
    htmlFor = nextId;
    content = cloneElement(element, { id: nextId });
  }
  return (
    <div className="flex flex-col gap-1.5">
      <div
        className={cn(
          "flex items-center gap-3",
          action ? "min-h-7 justify-between" : "",
        )}
      >
        <Label htmlFor={htmlFor} className="text-[11.5px] font-medium text-muted-foreground leading-tight">
          {label}
          {required ? <span className="ml-1 text-rose-600">*</span> : null}
        </Label>
        {action}
      </div>
      {content}
    </div>
  );
}

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  formatDate,
  formatDateTime,
  formatFileSize,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
