import { hasFormChanges } from "@/lib/form-changes";
import { FileInput, FilePenLine, FileText, LoaderCircle, Tags, Wallet, Workflow } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import {
  Field,
  checkboxClass,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { formatDocumentSourceLabel } from "@/lib/document-source-labels";
import { uiText, useLang } from "@/lib/i18n";
import { LANGUAGE_OPTIONS } from "@/components/ui/language-multi-select";
import { hasCapability } from "@/lib/permissions";
import {
  localizeDocumentCategory,
  localizeDocumentCode,
} from "@/lib/required-document-labels";
import { cn } from "@/lib/utils";
import {
  fetchDocument,
  fetchDocumentCategories,
  fetchDocumentVersions,
  releaseDocumentToPortal,
  updateDocument,
} from "@/pages/documents/data/document-api";
import { documentTypeOptions } from "@/pages/documents/model/document-type-options";
import {
  invoicePayerColumnLabel,
  type DocumentInvoicePayer,
} from "@/pages/documents/model/document-invoice-payer";
import { DocumentInvoicePayerBadge } from "@/pages/documents/ui/document-invoice-payer";
import { DocumentSourceInstitutionField } from "@/pages/documents/ui/document-source-institution-field";
import { useCanRenewOutdatedDocuments } from "@/pages/documents/ui/outdated-document-renewal";
import type {
  CategoryOption,
  DocumentAccessCategory,
  DocumentDirection,
  DocumentFinancialStatus,
  DocumentItem,
  DocumentPaymentMethod,
  DocumentStatus,
  DocumentVariant,
  DocumentVisibility,
  ProviderOption,
} from "@/pages/documents/model/types";

import { runWithFinally } from "../../model/async-task";
import { orderCategoryTree } from "../../model/document-category-tree";
import {
  categoriesWithoutSpecialties,
  medicalSpecialties,
  specialtyOfCategory,
} from "@/pages/documents/model/medical-specialty";
import {
  canOfferImmediatePortalRelease,
  formatPortalReleaseWarning,
  immediatePortalReleaseLabel,
  portalVisibilityHint,
} from "../../model/patient-document-portal-status";
import { FormSection } from "../shared/patient-form-primitives";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

type Copy = {
  title: string;
  description: string;
  loading: string;
  loadFailed: string;
  saveFailed: string;
  saved: string;
  cancel: string;
  save: string;
  saving: string;
  identity: string;
  name: string;
  type: string;
  typePlaceholder: string;
  category: string;
  noCategory: string;
  specialty: string;
  noSpecialty: string;
  medical: string;
  classification: string;
  status: string;
  visibility: string;
  direction: string;
  variant: string;
  language: string;
  access: string;
  documentDate: string;
  validUntil: string;
  notSet: string;
  source: string;
  sourcePerson: string;
  sourceInstitution: string;
  addresseePerson: string;
  addresseeInstitution: string;
  processing: string;
  clinic: string;
  origin: string;
  notes: string;
  finance: string;
  financialStatus: string;
  dueDate: string;
  paymentDate: string;
  paymentMethod: string;
};

const COPY: Record<"de" | "ru", Copy> = {
  de: {
    title: "Patientendokument bearbeiten",
    description:
      "Name, Dokumentart, vollständige Kategorie und weitere Metadaten ändern.",
    loading: "Dokument wird geladen …",
    loadFailed: "Das Dokument konnte nicht geladen werden.",
    saveFailed: "Das Dokument konnte nicht gespeichert werden.",
    saved: "Dokument aktualisiert",
    cancel: "Abbrechen",
    save: "Änderungen speichern",
    saving: "Wird gespeichert …",
    identity: "Benennung und Kategorie",
    name: "Einheitlicher Dokumentname",
    type: "Dokumentart",
    typePlaceholder: "z. B. Arztbrief oder Befund",
    category: "Kategorie",
    noCategory: "Nicht zugeordnet",
    specialty: "Fachgebiet",
    noSpecialty: "Nicht angegeben",
    medical: "Medizinisches Dokument",
    classification: "Klassifikation und Freigabe",
    status: "Status",
    visibility: "Sichtbarkeit",
    direction: "Richtung",
    variant: "Variante",
    language: "Dokumentsprache",
    access: "Zugriffskategorie",
    documentDate: "Dokumentdatum",
    validUntil: "Gültig bis",
    notSet: "Nicht festgelegt",
    source: "Verfasser, Institution und Adressat",
    sourcePerson: "Verfasser",
    sourceInstitution: "Erstellende Institution",
    addresseePerson: "Adressat",
    addresseeInstitution: "Adressaten-Institution",
    processing: "Weitere Angaben",
    clinic: "Klinik",
    origin: "Herkunft",
    notes: "Notizen",
    finance: "Finanzangaben",
    financialStatus: "Finanzstatus",
    dueDate: "Fälligkeitsdatum",
    paymentDate: "Zahlungsdatum",
    paymentMethod: "Zahlungsart",
  },
  ru: {
    title: "Редактировать документ пациента",
    description:
      "Измените название, тип, любую категорию и остальные метаданные документа.",
    loading: "Загружаем документ …",
    loadFailed: "Не удалось загрузить документ.",
    saveFailed: "Не удалось сохранить документ.",
    saved: "Документ обновлён",
    cancel: "Отмена",
    save: "Сохранить изменения",
    saving: "Сохраняем …",
    identity: "Название и категория",
    name: "Унифицированное название документа",
    type: "Тип документа",
    typePlaceholder: "Например: Arztbrief или Befund",
    category: "Категория",
    noCategory: "Не назначена",
    specialty: "Специализация",
    noSpecialty: "Не указана",
    medical: "Медицинский документ",
    classification: "Классификация и доступ",
    status: "Статус",
    visibility: "Видимость",
    direction: "Направление",
    variant: "Вариант",
    language: "Язык документа",
    access: "Категория доступа",
    documentDate: "Дата документа",
    validUntil: "Действует до",
    notSet: "Не указано",
    source: "Автор, учреждение и адресат",
    sourcePerson: "Автор / составитель",
    sourceInstitution: "Учреждение-составитель",
    addresseePerson: "Адресат",
    addresseeInstitution: "Учреждение-адресат",
    processing: "Дополнительные данные",
    clinic: "Клиника",
    origin: "Источник / происхождение",
    notes: "Примечания",
    finance: "Финансовые данные",
    financialStatus: "Финансовый статус",
    dueDate: "Срок оплаты",
    paymentDate: "Дата оплаты",
    paymentMethod: "Способ оплаты",
  },
};

const SPECIALTIES = [
  ["GASTRO", "Gastroenterologie", "Гастроэнтерология"],
  ["ONKO", "Onkologie", "Онкология"],
  ["KARDIO", "Kardiologie", "Кардиология"],
  ["KARDCH", "Kardiochirurgie", "Кардиохирургия"],
  ["DERMA", "Dermatologie", "Дерматология"],
  ["DERMCH", "Dermatologische Chirurgie", "Дерматологическая хирургия"],
  ["RAD", "Radiologie", "Радиология"],
  ["LAB", "Labor", "Лабораторные исследования"],
  ["HISTO/PATHO", "Histologie / Pathologie", "Гистология / патология"],
  ["NEURO", "Neurologie", "Неврология"],
  ["NEURCH", "Neurochirurgie", "Нейрохирургия"],
  ["CHIR", "Chirurgie", "Хирургия"],
  ["GYN", "Gynäkologie", "Гинекология"],
  ["GYNCH", "Gynäkologische Chirurgie", "Гинекологическая хирургия"],
  ["AUGE", "Ophthalmologie", "Офтальмология"],
  ["AUGCH", "Ophthalmologische Chirurgie", "Офтальмологическая хирургия"],
  ["HÄMAT", "Hämatologie", "Гематология"],
  ["URO", "Urologie", "Урология"],
  ["UROCH", "Urologische Chirurgie", "Урологическая хирургия"],
  ["SCHLAF", "Schlafmedizin", "Медицина сна"],
  ["ENDO", "Endokrinologie", "Эндокринология"],
  ["ENDOCH", "Endokrine Chirurgie", "Эндокринная хирургия"],
  ["VASK", "Gefäßchirurgie", "Сосудистая хирургия"],
  ["ORTHOL", "Orthopädie", "Ортопедия"],
  ["UNFAL", "Unfallchirurgie", "Травматология"],
  ["MKG", "Mund-Kiefer-Gesichtschirurgie", "Челюстно-лицевая хирургия"],
  ["DENT", "Zahnmedizin", "Стоматология"],
  ["KFO", "Kieferorthopädie", "Ортодонтия"],
  ["PLASTCHIR", "Plastische Chirurgie", "Пластическая хирургия"],
  ["PÄD", "Kinderheilkunde", "Педиатрия"],
  [
    "PHYSIO/REHA",
    "Physiotherapie / Rehabilitation",
    "Физиотерапия / реабилитация",
  ],
  ["HNO", "Hals-Nasen-Ohren-Heilkunde", "Оториноларингология"],
  ["INFEKT", "Infektiologie", "Инфектология"],
  ["ANA", "Anästhesie", "Анестезиология"],
  ["NEPHRO", "Nephrologie", "Нефрология"],
  ["PSYCH", "Psychiatrie", "Психиатрия"],
  ["PNEUMO/RESP", "Pneumologie", "Пульмонология"],
  ["PROKTO", "Proktologie", "Проктология"],
  ["RHEUM", "Rheumatologie", "Ревматология"],
  ["GER", "Geriatrie", "Гериатрия"],
  ["ALLMED", "Allgemeinmedizin", "Общая медицина"],
] as const;

const CANONICAL_SPECIALTY_KEYS: Record<string, string> = {
  KARDIO: "medical_kardio",
  GASTRO: "medical_gastro",
  URO: "medical_uro",
  LAB: "medical_lab",
  "HISTO/PATHO": "medical_patho_histo",
  RAD: "medical_radiology",
};

function specialtyKey(code: string) {
  return (
    CANONICAL_SPECIALTY_KEYS[code] ??
    `medical_${code
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "_")
      .replace(/^_+|_+$/g, "")}`
  );
}

function specialtyCategories(lang: "de" | "ru"): CategoryOption[] {
  return SPECIALTIES.map(([code, de, ru], index) => ({
    key: specialtyKey(code),
    label: lang === "de" ? de : ru,
    label_de: de,
    label_en: ru,
    is_medical: true,
    level: "subcategory",
    parent_key: "medical",
    short_code: code,
    access_category: "medical",
    sort_order: 400 + index,
  }));
}

function mergeCategories(
  categories: CategoryOption[],
  currentCategory: string,
  lang: "de" | "ru",
) {
  const merged = categories.filter(
    (category) => category.selectable !== false || category.key === currentCategory,
  );
  const knownKeys = new Set(categories.map((item) => item.key));
  const knownCodes = new Set(
    merged.map((item) => item.short_code?.toUpperCase()).filter(Boolean),
  );
  for (const specialty of specialtyCategories(lang)) {
    if (
      !knownKeys.has(specialty.key) &&
      !knownCodes.has(specialty.short_code?.toUpperCase())
    ) {
      merged.push(specialty);
      knownKeys.add(specialty.key);
    }
  }
  if (currentCategory && !knownKeys.has(currentCategory)) {
    merged.unshift({
      key: currentCategory,
      label: currentCategory,
      label_de: currentCategory,
      level: "type",
      sort_order: -1,
    });
  }
  return orderCategoryTree(merged);
}

function categoryLabel(
  category: CategoryOption & { depth: number },
  lang: "de" | "ru",
) {
  const label = localizeDocumentCategory(category, lang, (key) =>
    uiText(key, lang),
  );
  const prefix = category.short_code ? `${category.short_code} · ` : "";
  const indent = category.depth > 0 ? `${"—".repeat(category.depth)} ` : "";
  return `${indent}${prefix}${label}`;
}

const EMPTY_CODED_OPTIONS: Array<{ value: string; label: string }> = [];

function CodedTextField(props: {
  id: string;
  label: string;
  value: string;
  displayValue: (value: string) => string;
  options?: Array<{ value: string; label: string }>;
  placeholder?: string;
  required?: boolean;
  onChange: (value: string) => void;
}) {
  const { id, label, value, displayValue, placeholder, onChange } = props;
  const options = props.options ?? EMPTY_CODED_OPTIONS;
  const required = props.required ?? false;
  const [initial] = useState(() => ({ value, shown: displayValue(value) }));
  const [text, setText] = useState(initial.shown);
  const listId = options.length > 0 ? `${id}-options` : undefined;

  function change(next: string) {
    setText(next);
    if (next === initial.shown) {
      onChange(initial.value);
      return;
    }
    const picked = options.find((option) => option.label === next);
    onChange(picked ? picked.value : next);
  }

  return (
    <Field label={label} htmlFor={id}>
      <Input
        id={id}
        list={listId}
        value={text}
        onChange={(event) => change(event.target.value)}
        className={inputClass}
        placeholder={placeholder}
        required={required}
      />
      {listId ? (
        <datalist id={listId}>
          {options.map((option) => (
            <option key={option.value} value={option.label} />
          ))}
        </datalist>
      ) : null}
    </Field>
  );
}

type EditForm = {
  autoName: string;
  art: string;
  category: string;
  medicalSpecialty: string;
  status: DocumentStatus;
  visibility: DocumentVisibility;
  isMedical: boolean;
  klinik: string;
  ursprung: string;
  notes: string;
  documentDirection: DocumentDirection | "";
  documentVariant: DocumentVariant | "";
  documentLanguage: string;
  accessCategory: DocumentAccessCategory | "";
  documentDate: string;
  sourcePerson: string;
  sourceInstitution: string;
  sourceProviderId: string;
  addresseePerson: string;
  addresseeInstitution: string;
  financialStatus: DocumentFinancialStatus | "";
  paymentDueDate: string;
  paymentDate: string;
  paymentMethod: DocumentPaymentMethod | "";
  validUntil: string;
};

function formFromDocument(document: DocumentItem): EditForm {
  return {
    autoName: document.auto_name,
    art: document.art,
    category: document.category ?? "",
    medicalSpecialty: document.medical_specialty ?? "",
    status: document.status as DocumentStatus,
    visibility: document.visibility as DocumentVisibility,
    isMedical: document.is_medical,
    klinik: document.klinik ?? "",
    ursprung: document.ursprung ?? "",
    notes: document.notes ?? "",
    documentDirection: document.document_direction ?? "",
    documentVariant: document.document_variant ?? "",
    documentLanguage: document.document_language ?? "",
    accessCategory: document.access_category ?? "",
    documentDate: document.document_date ?? "",
    sourcePerson: document.source_person ?? "",
    sourceInstitution:
      document.source_institution ?? document.source_provider_name ?? "",
    sourceProviderId: document.source_provider_id ?? "",
    addresseePerson: document.addressee_person ?? "",
    addresseeInstitution: document.addressee_institution ?? "",
    financialStatus: document.financial_status ?? "",
    paymentDueDate: document.payment_due_date ?? "",
    paymentDate: document.payment_date ?? "",
    paymentMethod: document.payment_method ?? "",
    validUntil: document.valid_until ?? "",
  };
}

type PatientDocumentEditSheetProps = {
  open: boolean;
  documentId: string | null;
  onOpenChange: (open: boolean) => void;
  onSaved: () => void;
};

export function PatientDocumentEditSheet(props: PatientDocumentEditSheetProps) {
  return (
    <PatientDocumentEditSheetContent
      key={`${props.open ? "open" : "closed"}:${props.documentId ?? ""}`}
      {...props}
    />
  );
}

function PatientDocumentEditSheetContent({
  open,
  documentId,
  onOpenChange,
  onSaved,
}: PatientDocumentEditSheetProps) {
  const { user } = useAuth();
  const canViewProviders = hasCapability(user, "providers.view");
  const { lang, t } = useLang();
  const copy = COPY[lang];
  const [followed, setFollowed] = useState<{ from: string; to: string } | null>(null);
  const activeDocumentId =
    followed && documentId && followed.from === documentId ? followed.to : documentId;
  const [form, setForm] = useState<EditForm | null>(null);
  const [initialForm, setInitialForm] = useState<EditForm | null>(null);
  const [portalMeta, setPortalMeta] = useState<{
    patientId: string | null;
    hasActivePortalRelease: boolean;
    hasActivePortalUser: boolean;
  } | null>(null);
  const [invoicePayer, setInvoicePayer] = useState<DocumentInvoicePayer | null>(null);
  const [releaseToPortalNow, setReleaseToPortalNow] = useState(false);
  const canReleaseToPortal = useCanRenewOutdatedDocuments();
  const dirty = form !== null && initialForm !== null && hasFormChanges(form, initialForm);
  const canImmediateRelease =
    Boolean(portalMeta?.patientId) &&
    canReleaseToPortal &&
    form !== null &&
    canOfferImmediatePortalRelease({
      visibility: form.visibility,
      status: form.status,
      has_active_portal_release: portalMeta?.hasActivePortalRelease,
      has_active_patient_portal_user: portalMeta?.hasActivePortalUser,
    });
  const canSave = dirty || (releaseToPortalNow && canImmediateRelease);
  const [categories, setCategories] = useState<CategoryOption[]>([]);
  const [arts, setArts] = useState<string[]>([]);
  const [providers, setProviders] = useState<ProviderOption[]>([]);
  const loadKey =
    open && activeDocumentId
      ? `${activeDocumentId}:${canViewProviders ? "1" : "0"}`
      : "";
  const [settledLoadKey, setSettledLoadKey] = useState("");
  const loading = Boolean(loadKey) && settledLoadKey !== loadKey;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const loadFailedRef = useRef(copy.loadFailed);
  useEffect(() => {
    loadFailedRef.current = copy.loadFailed;
  }, [copy.loadFailed]);

  useEffect(() => {
    if (!loadKey || !activeDocumentId) return;
    let cancelled = false;
    const controller = new AbortController();
    void Promise.all([
      fetchDocument(activeDocumentId),
      fetchDocumentCategories(),
      canViewProviders
        ? apiFetch<ProviderOption[]>("/providers?active_only=true", {
            cacheTtlMs: 60_000,
            signal: controller.signal,
          }).catch(() => [])
        : Promise.resolve<ProviderOption[]>([]),
    ])
      .then(([document, lookups, nextProviders]) => {
        if (cancelled) return;
        const loadedForm = formFromDocument(document);
        setForm(loadedForm);
        setInitialForm(loadedForm);
        setPortalMeta({
          patientId: document.patient_id ?? null,
          hasActivePortalRelease: Boolean(document.has_active_portal_release),
          hasActivePortalUser: Boolean(document.has_active_patient_portal_user),
        });
        setInvoicePayer(document.invoice_paid_by ?? null);
        setCategories(lookups.categories);
        setArts(lookups.arts);
        setProviders(nextProviders);
        setReleaseToPortalNow(false);
        setError("");
      })
      .catch((nextError) => {
        if (cancelled) return;
        setError(
          nextError instanceof Error ? nextError.message : loadFailedRef.current,
        );
      })
      .finally(() => {
        if (!cancelled) setSettledLoadKey(loadKey);
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [activeDocumentId, canViewProviders, loadKey]);

  const mergedCategories = useMemo(
    () => mergeCategories(categories, form?.category ?? "", lang),
    [categories, form?.category, lang],
  );
  const categoryOptions = useMemo(
    () => orderCategoryTree(categoriesWithoutSpecialties(mergedCategories)),
    [mergedCategories],
  );
  const specialtyOptions = useMemo(() => {
    const specialties = medicalSpecialties(mergedCategories);
    const current = form?.medicalSpecialty ?? "";
    if (current && !specialties.some((item) => item.key === current)) {
      specialties.unshift({ key: current, label: current, label_de: current, depth: 0 });
    }
    return specialties;
  }, [form?.medicalSpecialty, mergedCategories]);
  const artOptions = useMemo(() => documentTypeOptions(arts, lang), [arts, lang]);
  const artLabel = (value: string) =>
    localizeDocumentCode(value, (key) => uiText(key, lang));
  const sourceLabel = (value: string) =>
    value.trim() ? formatDocumentSourceLabel(value, t) : "";

  async function handleSignatureDone() {
    onSaved();
    if (!activeDocumentId || !documentId) return;
    let versions: Awaited<ReturnType<typeof fetchDocumentVersions>>;
    try {
      versions = await fetchDocumentVersions(activeDocumentId);
    } catch {
      return;
    }
    const current =
      versions.find((version) => version.is_latest_version) ??
      [...versions].sort((left, right) => right.version_number - left.version_number)[0];
    if (current && current.id !== activeDocumentId) {
      setFollowed({ from: documentId, to: current.id });
    }
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!activeDocumentId || !form || !canSave || busy) return;
    if (!form.autoName.trim() || !form.art.trim()) {
      setError(copy.saveFailed);
      return;
    }
    const updatePayload = {
      auto_name: form.autoName.trim(),
      art: form.art.trim(),
      category: form.category || null,
      medical_specialty: form.medicalSpecialty || null,
      status: form.status,
      visibility: form.visibility,
      is_medical: form.isMedical,
      klinik: form.klinik.trim() || null,
      ursprung: form.ursprung.trim() || null,
      notes: form.notes.trim() || null,
      document_direction: form.documentDirection || null,
      document_variant: form.documentVariant || null,
      document_language: form.documentLanguage || null,
      access_category: form.accessCategory || null,
      document_date: form.documentDate || null,
      source_person: form.sourcePerson.trim() || null,
      source_provider_id: form.sourceProviderId.trim() || null,
      source_institution: form.sourceInstitution.trim() || null,
      addressee_person: form.addresseePerson.trim() || null,
      addressee_institution: form.addresseeInstitution.trim() || null,
      financial_status: form.financialStatus || null,
      payment_due_date: form.paymentDueDate || null,
      payment_date: form.paymentDate || null,
      payment_method: form.paymentMethod || null,
      valid_until: form.validUntil || null,
    };
    const shouldReleaseNow = releaseToPortalNow && canImmediateRelease;
    const releasedToastMessage =
      lang === "de"
        ? "Dokument gespeichert und im Patientenportal freigegeben."
        : "Документ сохранён и выпущен в портал пациента.";
    setBusy(true);
    setError("");
    await runWithFinally(
      async () => {
        if (dirty) {
          try {
            await updateDocument(activeDocumentId, updatePayload);
          } catch (nextError) {
            setError(
              nextError instanceof Error ? nextError.message : copy.saveFailed,
            );
            return;
          }
        }
        if (shouldReleaseNow) {
          try {
            await releaseDocumentToPortal(activeDocumentId);
            clearApiCache("/documents");
            clearApiCache("/patients");
            toast.success(releasedToastMessage);
          } catch (releaseError) {
            toast.warning(formatPortalReleaseWarning(releaseError, lang), 6500);
          }
        } else {
          toast.success(copy.saved);
        }
        onOpenChange(false);
        onSaved();
      },
      () => {
        setBusy(false);
      },
    );
  }

  function update<K extends keyof EditForm>(key: K, value: EditForm[K]) {
    setForm((current) => {
      if (!current) return current;
      const next = { ...current, [key]: value };
      // The medical mark and the access category go together (data check G04).
      if (key === "isMedical") {
        if (value) next.accessCategory = "medical";
        else if (current.accessCategory === "medical") next.accessCategory = "";
      }
      if (key === "accessCategory" && value === "medical") next.isMedical = true;
      return next;
    });
    if (key === "visibility" && value !== "patient_visible") {
      setReleaseToPortalNow(false);
    }
    if (key === "status" && value !== "active") {
      setReleaseToPortalNow(false);
    }
  }

  function handleSpecialtyChange(value: string) {
    setForm((current) =>
      current
        ? {
            ...current,
            medicalSpecialty: value,
            ...(value ? { isMedical: true, accessCategory: "medical" as const } : {}),
          }
        : current,
    );
  }

  function handleCategoryChange(value: string) {
    const selected = categoryOptions.find((option) => option.key === value);
    const impliedSpecialty = specialtyOfCategory(value, mergedCategories);
    setForm((current) =>
      current
        ? {
            ...current,
            category: value,
            ...(impliedSpecialty && !current.medicalSpecialty
              ? { medicalSpecialty: impliedSpecialty }
              : {}),
            ...(selected
              ? {
                  isMedical: selected.is_medical ?? current.isMedical,
                  accessCategory:
                    selected.access_category ?? current.accessCategory,
                }
              : {}),
          }
        : current,
    );
  }

  const editPortalHint = form
    ? portalVisibilityHint(
        {
          visibility: form.visibility,
          status: form.status,
          has_active_portal_release: portalMeta?.hasActivePortalRelease,
          has_active_patient_portal_user: portalMeta?.hasActivePortalUser,
        },
        lang,
        { canRelease: canReleaseToPortal && Boolean(portalMeta?.patientId) },
      )
    : null;

  return (
    <PatientSheetScaffold icon={FilePenLine} requireChanges dirty={canSave}
      open={open}
      onOpenChange={onOpenChange}
      width="detail-wide"
      onSubmit={handleSubmit}
      title={copy.title}
      description={copy.description}
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => onOpenChange(false)}
          >
            {copy.cancel}
          </Button>
          <Button type="submit" size="sm" disabled={busy || loading || !form}>
            {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {busy ? copy.saving : copy.save}
          </Button>
        </>
      }
    >
      {loading ? (
        <div className="flex min-h-52 items-center justify-center rounded-xl border border-border bg-muted/25 text-sm text-muted-foreground">
          <LoaderCircle className="mr-2 size-4 animate-spin" />
          {copy.loading}
        </div>
      ) : form ? (
        <>
          {activeDocumentId ? (
            <DocumentSignatureAction
              key={activeDocumentId}
              documentId={activeDocumentId}
              title={initialForm?.autoName || activeDocumentId}
              onDone={() => void handleSignatureDone()}
            />
          ) : null}
          <FormSection icon={FileText} title={copy.identity}>
            <div className="grid gap-3 md:grid-cols-2">
              <Field
                label={copy.name}
                htmlFor="patient-document-edit-name"
                className="md:col-span-2"
              >
                <Input
                  id="patient-document-edit-name"
                  value={form.autoName}
                  onChange={(event) => update("autoName", event.target.value)}
                  className={inputClass}
                  required
                />
              </Field>
              <CodedTextField
                key={`art-${activeDocumentId}-${lang}`}
                id="patient-document-edit-art"
                label={copy.type}
                value={form.art}
                displayValue={artLabel}
                options={artOptions}
                placeholder={copy.typePlaceholder}
                required
                onChange={(value) => update("art", value)}
              />
              <Field
                label={copy.category}
                htmlFor="patient-document-edit-category"
              >
                <NativeComboboxSelect
                  id="patient-document-edit-category"
                  value={form.category}
                  onChange={(event) => handleCategoryChange(event.target.value)}
                  className={selectClass}
                >
                  <option value="">{copy.noCategory}</option>
                  {categoryOptions.map((category) => (
                    <option key={category.key} value={category.key}>
                      {categoryLabel(category, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field
                label={copy.specialty}
                htmlFor="patient-document-edit-specialty"
              >
                <NativeComboboxSelect
                  id="patient-document-edit-specialty"
                  value={form.medicalSpecialty}
                  onChange={(event) => handleSpecialtyChange(event.target.value)}
                  className={selectClass}
                >
                  <option value="">{copy.noSpecialty}</option>
                  {specialtyOptions.map((specialty) => (
                    <option key={specialty.key} value={specialty.key}>
                      {categoryLabel({ ...specialty, depth: 0 }, lang)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
            </div>
            <label className="flex min-h-10 items-center gap-3 rounded-lg border border-input bg-card px-3 py-2 text-sm">
              <input
                type="checkbox"
                className={checkboxClass}
                checked={form.isMedical}
                onChange={(event) => update("isMedical", event.target.checked)}
              />
              {copy.medical}
            </label>
          </FormSection>

          <FormSection icon={Tags} title={copy.classification}>
            <div className="grid gap-3 md:grid-cols-3">
              <SelectField
                id="patient-document-edit-status"
                label={copy.status}
                value={form.status}
                onChange={(value) => update("status", value as DocumentStatus)}
                options={statusOptions(lang)}
              />
              <SelectField
                id="patient-document-edit-visibility"
                label={copy.visibility}
                value={form.visibility}
                onChange={(value) =>
                  update("visibility", value as DocumentVisibility)
                }
                options={visibilityOptions(lang)}
              />
              <SelectField
                id="patient-document-edit-access"
                label={copy.access}
                value={form.accessCategory}
                onChange={(value) =>
                  update("accessCategory", value as DocumentAccessCategory | "")
                }
                options={accessOptions(lang, copy.notSet)}
              />
            </div>
            {editPortalHint ? (
              <div
                data-testid="edit-portal-visibility-hint"
                className={cn(
                  "space-y-2 rounded-lg border px-3 py-2 text-xs",
                  editPortalHint.tone === "success"
                    ? "border-emerald-200 bg-emerald-50/70 text-emerald-900 dark:border-emerald-900 dark:bg-emerald-950/40 dark:text-emerald-200"
                    : editPortalHint.tone === "warning"
                      ? "border-amber-200 bg-amber-50/70 text-amber-900 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
                      : "border-sky-200 bg-sky-50/70 text-sky-900 dark:border-sky-900 dark:bg-sky-950/40 dark:text-sky-200",
                )}
              >
                <p>{editPortalHint.text}</p>
                {canImmediateRelease ? (
                  <label className="flex items-center gap-2 font-medium text-foreground">
                    <input
                      type="checkbox"
                      data-testid="edit-release-to-portal-checkbox"
                      className={checkboxClass}
                      checked={releaseToPortalNow}
                      onChange={(event) => setReleaseToPortalNow(event.target.checked)}
                    />
                    {immediatePortalReleaseLabel(lang)}
                  </label>
                ) : null}
              </div>
            ) : null}
            <div className="grid gap-3 md:grid-cols-3">
              <SelectField
                id="patient-document-edit-direction"
                label={copy.direction}
                value={form.documentDirection}
                onChange={(value) =>
                  update("documentDirection", value as DocumentDirection | "")
                }
                options={directionOptions(lang, copy.notSet)}
              />
              <SelectField
                id="patient-document-edit-variant"
                label={copy.variant}
                value={form.documentVariant}
                onChange={(value) =>
                  update("documentVariant", value as DocumentVariant | "")
                }
                options={variantOptions(lang, copy.notSet)}
              />
              <Field
                label={copy.language}
                htmlFor="patient-document-edit-language"
              >
                <NativeComboboxSelect
                  id="patient-document-edit-language"
                  value={form.documentLanguage}
                  onChange={(event) =>
                    update("documentLanguage", event.target.value)
                  }
                  className={selectClass}
                >
                  <option value="">{copy.notSet}</option>
                  {languageOptions(form.documentLanguage, lang).map(
                    ([value, label]) => (
                      <option key={value} value={value}>
                        {label}
                      </option>
                    ),
                  )}
                </NativeComboboxSelect>
              </Field>
              <Field
                label={copy.documentDate}
                htmlFor="patient-document-edit-date"
              >
                <Input
                  id="patient-document-edit-date"
                  type="date"
                  value={form.documentDate}
                  onChange={(event) =>
                    update("documentDate", event.target.value)
                  }
                  className={inputClass}
                />
              </Field>
              <Field
                label={copy.validUntil}
                htmlFor="patient-document-edit-valid-until"
              >
                <Input
                  id="patient-document-edit-valid-until"
                  type="date"
                  value={form.validUntil}
                  onChange={(event) =>
                    update("validUntil", event.target.value)
                  }
                  className={inputClass}
                />
              </Field>
            </div>
          </FormSection>

          <FormSection icon={FileInput} title={copy.source}>
            <div className="grid gap-3 md:grid-cols-2">
              <CodedTextField
                key={`source-person-${activeDocumentId}-${lang}`}
                id="patient-document-source-person"
                label={copy.sourcePerson}
                value={form.sourcePerson}
                displayValue={sourceLabel}
                onChange={(value) => update("sourcePerson", value)}
              />
              <DocumentSourceInstitutionField
                id="patient-document-source-institution"
                label={copy.sourceInstitution}
                lang={lang}
                providers={providers}
                loadingProviders={loading}
                sourceProviderId={form.sourceProviderId}
                sourceInstitution={form.sourceInstitution}
                resetKey={activeDocumentId ?? "none"}
                onChange={({ sourceProviderId, sourceInstitution }) =>
                  setForm((current) =>
                    current
                      ? { ...current, sourceProviderId, sourceInstitution }
                      : current,
                  )
                }
              />
              <TextField
                id="patient-document-addressee-person"
                label={copy.addresseePerson}
                value={form.addresseePerson}
                onChange={(value) => update("addresseePerson", value)}
              />
              <TextField
                id="patient-document-addressee-institution"
                label={copy.addresseeInstitution}
                value={form.addresseeInstitution}
                onChange={(value) => update("addresseeInstitution", value)}
              />
            </div>
          </FormSection>

          <FormSection icon={Wallet} title={copy.finance}>
            {invoicePayer ? (
              <div className="mb-3 flex items-center gap-2 text-xs text-muted-foreground">
                <span>{invoicePayerColumnLabel(lang)}</span>
                <DocumentInvoicePayerBadge payer={invoicePayer} />
              </div>
            ) : null}
            <div className="grid gap-3 md:grid-cols-2">
              <SelectField
                id="patient-document-financial-status"
                label={copy.financialStatus}
                value={form.financialStatus}
                onChange={(value) =>
                  update(
                    "financialStatus",
                    value as DocumentFinancialStatus | "",
                  )
                }
                options={financialStatusOptions(lang, copy.notSet)}
              />
              <SelectField
                id="patient-document-payment-method"
                label={copy.paymentMethod}
                value={form.paymentMethod}
                onChange={(value) =>
                  update("paymentMethod", value as DocumentPaymentMethod | "")
                }
                options={paymentMethodOptions(lang, copy.notSet)}
              />
              <Field label={copy.dueDate} htmlFor="patient-document-due-date">
                <Input
                  id="patient-document-due-date"
                  type="date"
                  value={form.paymentDueDate}
                  onChange={(event) =>
                    update("paymentDueDate", event.target.value)
                  }
                  className={inputClass}
                />
              </Field>
              <Field
                label={copy.paymentDate}
                htmlFor="patient-document-payment-date"
              >
                <Input
                  id="patient-document-payment-date"
                  type="date"
                  value={form.paymentDate}
                  onChange={(event) =>
                    update("paymentDate", event.target.value)
                  }
                  className={inputClass}
                />
              </Field>
            </div>
          </FormSection>

          <FormSection icon={Workflow} title={copy.processing}>
            <div className="grid gap-3 md:grid-cols-2">
              <TextField
                id="patient-document-clinic"
                label={copy.clinic}
                value={form.klinik}
                onChange={(value) => update("klinik", value)}
              />
              <CodedTextField
                key={`origin-${activeDocumentId}-${lang}`}
                id="patient-document-origin"
                label={copy.origin}
                value={form.ursprung}
                displayValue={sourceLabel}
                onChange={(value) => update("ursprung", value)}
              />
              <Field
                label={copy.notes}
                htmlFor="patient-document-notes"
                className="md:col-span-2"
              >
                <textarea
                  id="patient-document-notes"
                  value={form.notes}
                  onChange={(event) => update("notes", event.target.value)}
                  className={textareaClass}
                  rows={4}
                />
              </Field>
            </div>
          </FormSection>
        </>
      ) : null}
      {error ? (
        <div
          role="alert"
          className="rounded-xl border border-destructive/25 bg-destructive/5 px-3.5 py-3 text-sm text-destructive"
        >
          {error}
        </div>
      ) : null}
    </PatientSheetScaffold>
  );
}

function TextField({
  id,
  label,
  value,
  onChange,
}: {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <Field label={label} htmlFor={id}>
      <Input
        id={id}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className={inputClass}
      />
    </Field>
  );
}

function SelectField({
  id,
  label,
  value,
  options,
  onChange,
}: {
  id: string;
  label: string;
  value: string;
  options: Array<[string, string]>;
  onChange: (value: string) => void;
}) {
  return (
    <Field label={label} htmlFor={id}>
      <NativeComboboxSelect
        id={id}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        className={selectClass}
      >
        {options.map(([optionValue, optionLabel]) => (
          <option key={optionValue || "empty"} value={optionValue}>
            {optionLabel}
          </option>
        ))}
      </NativeComboboxSelect>
    </Field>
  );
}

function statusOptions(lang: "de" | "ru"): Array<[string, string]> {
  return lang === "de"
    ? [
        ["draft", "Entwurf"],
        ["active", "Aktiv"],
        ["archived", "Archiviert"],
      ]
    : [
        ["draft", "Черновик"],
        ["active", "Активный"],
        ["archived", "Архивный"],
      ];
}

function visibilityOptions(lang: "de" | "ru"): Array<[string, string]> {
  return lang === "de"
    ? [
        ["internal", "Intern"],
        ["released_internal", "Intern freigegeben"],
        ["released_external", "Extern freigegeben"],
        ["patient_visible", "Zur Patientenfreigabe bereit"],
      ]
    : [
        ["internal", "Внутренний"],
        ["released_internal", "Открыт внутри компании"],
        ["released_external", "Открыт внешним получателям"],
        ["patient_visible", "Можно выпустить пациенту"],
      ];
}

function directionOptions(
  lang: "de" | "ru",
  empty: string,
): Array<[string, string]> {
  return [
    ["", empty],
    ["incoming", lang === "de" ? "Eingehend" : "Входящий"],
    ["outgoing", lang === "de" ? "Ausgehend" : "Исходящий"],
  ];
}

function variantOptions(
  lang: "de" | "ru",
  empty: string,
): Array<[string, string]> {
  return [
    ["", empty],
    ["original", lang === "de" ? "Original" : "Оригинал"],
    ["translation", lang === "de" ? "Übersetzung" : "Перевод"],
  ];
}

function accessOptions(
  lang: "de" | "ru",
  empty: string,
): Array<[string, string]> {
  const labels: Record<DocumentAccessCategory, [string, string]> = {
    internal: ["Intern", "Внутренний"],
    patient: ["Patient", "Пациент"],
    provider: ["Provider", "Провайдер"],
    authority: ["Behörde", "Ведомство"],
    financial: ["Finanziell", "Финансовый"],
    medical: ["Medizinisch", "Медицинский"],
    other: ["Sonstiges", "Другое"],
  };
  return [
    ["", empty] as [string, string],
    ...Object.entries(labels).map(
      ([value, label]) =>
        [value, label[lang === "de" ? 0 : 1]] as [string, string],
    ),
  ];
}

function financialStatusOptions(
  lang: "de" | "ru",
  empty: string,
): Array<[string, string]> {
  return [
    ["", empty],
    ["open", lang === "de" ? "Offen" : "Открыт"],
    ["in_progress", lang === "de" ? "In Bearbeitung" : "В работе"],
    ["paid", lang === "de" ? "Bezahlt" : "Оплачен"],
    ["overdue", lang === "de" ? "Überfällig" : "Просрочен"],
    [
      "billed_to_patient",
      lang === "de" ? "An Patient berechnet" : "Выставлен пациенту",
    ],
    ["reimbursed", lang === "de" ? "Erstattet" : "Возмещён"],
  ];
}

function paymentMethodOptions(
  lang: "de" | "ru",
  empty: string,
): Array<[string, string]> {
  return [
    ["", empty],
    ["cash", lang === "de" ? "Bar" : "Наличные"],
    ["bank_transfer", lang === "de" ? "Überweisung" : "Банковский перевод"],
    ["card", lang === "de" ? "Karte" : "Карта"],
    ["other", lang === "de" ? "Sonstiges" : "Другое"],
  ];
}

function languageOptions(current: string, lang: string): Array<[string, string]> {
  const pinned = ["de", "en", "ru"];
  const label = (item: (typeof LANGUAGE_OPTIONS)[number]) => (lang === "de" ? item.labelDe : item.labelRu);
  const options: Array<[string, string]> = [
    ...pinned.flatMap((code) => {
      const item = LANGUAGE_OPTIONS.find((option) => option.value === code);
      return item ? [[code, label(item)] as [string, string]] : [];
    }),
    ...LANGUAGE_OPTIONS.filter((item) => !pinned.includes(item.value))
      .map((item) => [item.value, label(item)] as [string, string])
      .sort((a, b) => a[1].localeCompare(b[1], lang)),
  ];
  return current && !options.some(([value]) => value === current)
    ? [[current, current], ...options]
    : options;
}
