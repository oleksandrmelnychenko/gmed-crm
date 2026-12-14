import { LANGUAGE_OPTIONS } from "@/components/ui/language-multi-select";
import { dateKeyToDate, formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import {
  formatUnknownValue,
  getLang,
  t as translateCatalog,
  uiText,
  useLanguageBound,
  type Lang,
} from "@/lib/i18n";
import type { PluralWords } from "@/lib/i18n/plural";
import {
  localizeDocumentCategory,
  localizeDocumentCode,
} from "@/lib/required-document-labels";
import {
  formatCostEstimateGenerationError,
  formatDocumentGenerationError,
  formatEnhancedDueDiligenceError,
} from "./document-bindings";
import { normalizeTemplateLanguage } from "./document-model";
import { categoriesWithoutSpecialties } from "./medical-specialty";
import type {
  CategoryOption,
  DocumentAccessCategory,
  DocumentDirection,
  DocumentFinancialStatus,
  DocumentItem,
  DocumentPaymentMethod,
  DocumentTemplate,
  DocumentTextExtraction,
  DocumentVariant,
  ProviderOption,
} from "./types";
import type { DocumentTranslationEditTarget } from "../ui/document-translation-dialog";

export function selectableCategories<
  T extends { key: string; selectable?: boolean; parent_key?: string | null },
>(
  categories: readonly T[],
  current: string | null | undefined,
): T[] {
  return orderCategoriesAsTree(
    categories.filter((category) => category.selectable !== false || category.key === current),
  );
}

export function pickerCategories<T extends CategoryOption>(
  categories: readonly T[],
  current: string | null | undefined,
): T[] {
  return selectableCategories(categoriesWithoutSpecialties(categories), current);
}

export function orderCategoriesAsTree<T extends { key: string; parent_key?: string | null }>(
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
  for (const category of categories) visit(category);
  return ordered;
}

export const ACTIVE_PORTAL_RELEASE_WORDS: PluralWords = {
  ru: ["активный портальный релиз", "активных портальных релиза", "активных портальных релизов"],
  de: ["aktive Portalfreigabe", "aktive Portalfreigaben"],
};

export const DEFAULT_GENERATE_TEMPLATE_ID = "patient_sticker_compact";
export const MAX_DOCUMENT_UPLOAD_BYTES = 25 * 1024 * 1024;

export type IntakeUploadStatus = "queued" | "uploading" | "uploaded" | "error";

/** Documents already in the archive like a file about to be uploaded. */
export type UploadDuplicates = { labels: string[]; sameContent: boolean };

export const NO_UPLOAD_DUPLICATES: UploadDuplicates = {
  labels: [],
  sameContent: false,
};

export type IntakeUploadItem = {
  /** Documents already stored with the same content or file name. */
  duplicates?: UploadDuplicates;
  error: string;
  file: File;
  id: string;
  status: IntakeUploadStatus;
};

export type DocumentPreviewData = {
  contentType: string;
  id: string;
  pdfData?: ArrayBuffer;
  title: string;
  url: string;
};

export type TranslationDialogTarget = {
  id: string;
  title: string;
  language: string | null;
  editing?: DocumentTranslationEditTarget | null;
};

const CONSENT_CHOICE_TEMPLATE_IDS = [
  "privacy_consents",
  "consent_data_release_child",
  "consent_data_release_single",
] as const;

export function isConsentChoiceTemplate(templateId: string | null | undefined): boolean {
  return (CONSENT_CHOICE_TEMPLATE_IDS as readonly string[]).includes(templateId ?? "");
}

export function documentTranslationActionLabel(lang: string): string {
  return lang === "de" ? "Übersetzen" : "Перевести";
}

export function runtimeTranslations(lang: Lang = getLang()) {
  return translateCatalog(lang);
}

export type DocumentsPageTranslations = ReturnType<typeof runtimeTranslations>;
export type DocumentsLocalizer = (key: string) => string;

export function buildDocumentsPageText(l: DocumentsLocalizer) {
  return {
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
}

export type DocumentsPageText = ReturnType<typeof buildDocumentsPageText>;

export function buildDocumentsPageMetaText(lang: Lang) {
  return {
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
        return lang === "ru"
          ? `Такой же файл уже есть: ${names}`
          : `Dieselbe Datei liegt bereits vor: ${names}`;
      }
      return lang === "ru"
        ? `Файл с таким именем уже есть: ${names}`
        : `Datei mit diesem Namen liegt bereits vor: ${names}`;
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
}

export type DocumentsPageMetaText = ReturnType<typeof buildDocumentsPageMetaText>;

export function formatRoleLabel(role: string | null | undefined, lang: Lang) {
  const tr = runtimeTranslations(lang);
  if (!role) return tr.common_unknown;
  const translated = tr[`role_${role}` as keyof typeof tr];
  return typeof translated === "string" ? translated : formatUnknownValue(role, tr);
}

export function uploadedDocumentLanguages(lang: Lang): string[] {
  const pinned = ["de", "en", "ru"];
  const rest = LANGUAGE_OPTIONS.map((item) => item.value)
    .filter((code) => !pinned.includes(code))
    .sort((a, b) => formatLanguageLabel(a, lang).localeCompare(formatLanguageLabel(b, lang), lang));
  return [...pinned, ...rest];
}

export function formatLanguageLabel(language: string | null | undefined, lang: Lang) {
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

export function optionLabel(
  option: { labelRu: string; labelDe: string },
  lang: Lang,
) {
  return lang === "ru" ? option.labelRu : option.labelDe;
}

export function documentCategoryOptionLabel(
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

export function documentCategoryValueLabel(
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

export function labelFromOptions<T extends string>(
  value: T | "" | null | undefined,
  options: Array<{ value: T; labelRu: string; labelDe: string }>,
  lang: Lang,
) {
  if (!value) return runtimeTranslations(lang).common_not_set;
  const option = options.find((item) => item.value === value);
  return option ? optionLabel(option, lang) : formatUnknownValue(value, runtimeTranslations(lang));
}

export const TRANSLATION_LANGUAGE_OPTIONS = ["de", "ru", "uk", "en"] as const;

export const DOCUMENT_DIRECTION_OPTIONS: Array<{
  value: DocumentDirection;
  labelRu: string;
  labelDe: string;
}> = [
  { value: "incoming", labelRu: "Входящий", labelDe: "Eingehend" },
  { value: "outgoing", labelRu: "Исходящий", labelDe: "Ausgehend" },
];

export const DOCUMENT_VARIANT_OPTIONS: Array<{
  value: DocumentVariant;
  labelRu: string;
  labelDe: string;
}> = [
  { value: "original", labelRu: "Оригинал", labelDe: "Original" },
  { value: "translation", labelRu: "Перевод", labelDe: "Übersetzung" },
];

export const DOCUMENT_ACCESS_CATEGORY_OPTIONS: Array<{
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

export const DOCUMENT_FINANCIAL_STATUS_OPTIONS: Array<{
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

export const DOCUMENT_PAYMENT_METHOD_OPTIONS: Array<{
  value: DocumentPaymentMethod;
  labelRu: string;
  labelDe: string;
}> = [
  { value: "cash", labelRu: "Наличные", labelDe: "Bar" },
  { value: "bank_transfer", labelRu: "Перевод", labelDe: "Überweisung" },
  { value: "card", labelRu: "Карта", labelDe: "Karte" },
  { value: "other", labelRu: "Другое", labelDe: "Sonstiges" },
];

export const TEMPLATE_GROUP_ORDER = [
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

export function templateGroupKey(template: DocumentTemplate): string {
  if (template.template_kind === "provider") return "provider";
  if (template.template_kind === "agency") return "agency";
  return template.category && TEMPLATE_GROUP_ORDER.includes(template.category)
    ? template.category
    : "generated";
}

export function templateGroupLabel(key: string, lang: "de" | "ru"): string {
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

export function groupTemplatesForSelect(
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

export function formatSensitivityLabel(value: string | null | undefined, lang: Lang) {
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

export function formatShareChannelLabel(channel: string | null | undefined, lang: Lang) {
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

export const INTERNAL_SHARE_CHANNEL_VALUES = [
  "email",
  "phone",
  "portal",
  "fax",
  "whatsapp",
  "other",
] as const;

export const DEFAULT_PROVIDER_SHARE_CHANNEL = "portal";

export function hasShareChannelValue(value?: string | null) {
  return Boolean(value?.trim());
}

export function providerHasPostalShareChannel(provider?: ProviderOption | null) {
  return (
    hasShareChannelValue(provider?.address_street) &&
    hasShareChannelValue(provider?.address_city) &&
    hasShareChannelValue(provider?.address_country)
  );
}

export function providerShareChannelValues(provider?: ProviderOption | null) {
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

export function shareChannelOptions(values: readonly string[], lang: Lang) {
  return values.map((value) => ({
    value,
    label: formatShareChannelLabel(value, lang),
  }));
}

export function documentRequiresProviderContext(document?: DocumentItem | null) {
  return Boolean(document?.order_id || document?.appointment_id);
}

export function shareProviderContextIds(documents: DocumentItem[]) {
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

export function singleContextId(documents: DocumentItem[], key: "order_id" | "appointment_id") {
  const ids = new Set(
    documents
      .map((document) => document[key])
      .filter((id): id is string => Boolean(id)),
  );
  return ids.size === 1 ? [...ids][0] : "";
}

export function formatCreateShareError(
  error: unknown,
  translations: DocumentsPageTranslations,
) {
  if (!(error instanceof Error)) return translations.documents_failed_create_share;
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

export function formatExtractionMethodLabel(method: string | null | undefined, lang: Lang) {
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

export function formatDateTime(value?: string | null) {
  const tr = runtimeTranslations();
  if (!value) return tr.common_not_set;
  return formatAppDateTime(value) || formatUnknownValue(value, tr);
}

export function formatGenerateDocumentError(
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

  return formatDocumentGenerationError(error, lang);
}

export function formatDate(value?: string | null) {
  const tr = runtimeTranslations();
  if (!value) return tr.common_not_set;
  const label = dateKeyToDate(value) ? formatAppDate(value) : "";
  return label || formatUnknownValue(value, tr);
}

export function formatFileSize(value?: number | null) {
  const tr = runtimeTranslations();
  if (!value || value <= 0) return tr.common_not_set;
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatTranslationStatusLabel(
  status: string,
  tr: DocumentsPageTranslations,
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

export function formatExtractionStatusLabel(
  status: string,
  tr: DocumentsPageTranslations,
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

export function extractionMessageKeyFromResponse(extraction: DocumentTextExtraction) {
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

export function formatExtractionMessageLabel(
  extraction: DocumentTextExtraction,
  tr: DocumentsPageTranslations,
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

export const STAFF_DOCUMENT_REALTIME_EVENTS = [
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

export type TranslationUpdateOptions = {
  assignedTo?: string | null;
  createTranslatedDocument?: boolean;
  includeWorkspaceFields?: boolean;
  translatedDocumentAutoName?: string | null;
};

export const DOCUMENT_PAGE_LANGUAGE_HELPERS = {
  formatDate,
  formatDateTime,
  formatFileSize,
};

export function useDocumentPageLanguageHelpers() {
  return useLanguageBound(DOCUMENT_PAGE_LANGUAGE_HELPERS);
}
