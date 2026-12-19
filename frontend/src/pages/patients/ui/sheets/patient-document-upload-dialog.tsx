import { FileText, Link2, NotebookPen, Upload } from "lucide-react";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";

import { Button } from "@/components/ui/button";
import { FilePicker } from "@/components/ui/file-picker";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import {
  Field as FormField,
  checkboxClass,
  inputClass,
  selectClass,
} from "@/components/ui-shell";

import { apiFetch, clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import {
  fetchDocumentCategories,
  releaseDocumentToPortal,
} from "@/pages/documents/data/document-api";
import {
  categoryChoiceLabel,
  documentCategoryChoices,
} from "@/pages/patients/model/document-category-options";
import type { CategoryOption, ProviderOption } from "@/pages/documents/model/types";
import { DocumentSourceInstitutionField } from "@/pages/documents/ui/document-source-institution-field";
import { useCanRenewOutdatedDocuments } from "@/pages/documents/ui/outdated-document-renewal";
import { cn } from "@/lib/utils";
import { uploadPatientDocument } from "../../data/patient-detail-mutations";
import { runWithFinally } from "../../model/async-task";
import {
  canOfferImmediatePortalRelease,
  formatPortalReleaseWarning,
  immediatePortalReleaseLabel,
  portalVisibilityHint,
} from "../../model/patient-document-portal-status";
import type {
  AppointmentItem,
  DocumentStatus,
  DocumentVisibility,
  OrderItem,
} from "../../model/detail-tab-types";
import {
  blankDocumentUploadForm,
  buildPatientDocumentUploadFormData,
  type DocumentUploadFormState,
} from "../../model/sheet-forms";
import { FormSection } from "../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

const DOCUMENT_STATUS_OPTIONS: DocumentStatus[] = ["draft", "active", "archived"];
const DOCUMENT_VISIBILITY_OPTIONS: DocumentVisibility[] = [
  "internal",
  "released_internal",
  "released_external",
  "patient_visible",
];

type PatientDocumentUploadDialogProps = {
  open: boolean;
  patientId: string | undefined;
  orders: OrderItem[];
  appointments: AppointmentItem[];
  dictionary: Record<string, string>;
  l: Localize;
  lang: string;
  textareaClassName: string;
  statusLabel: (status: string) => string;
  formatDate: (value?: string | null, fallback?: string) => string;
  onOpenChange: (open: boolean) => void;
  onSaved: () => void;
  onError: (message: string) => void;
  initialForm?: DocumentUploadFormState | null;
};

type Localize = (key: string) => string;
type DocumentUploadFormSetter = Dispatch<SetStateAction<DocumentUploadFormState>>;

type RecognitionCopy = {
  title: string;
  description: string;
  fileLabel: string;
  nameLabel: string;
  namePlaceholder: string;
  submit: string;
};

function documentRecognitionCopy(lang: string): RecognitionCopy {
  if (lang === "de") {
    return {
      title: "Patientendokument erfassen",
      description: "Die Datei wird sofort gespeichert und im Hintergrund erkannt. Der Dokumentname wird danach automatisch vereinheitlicht.",
      fileLabel: "Datei zum Erkennen",
      nameLabel: "Dokumentname (optional)",
      namePlaceholder: "Leer lassen für automatische Benennung",
      submit: "Hochladen und erkennen",
    };
  }
  if (lang === "uk") {
    return {
      title: "Додати й розпізнати документ пацієнта",
      description: "Файл збережеться одразу, а розпізнавання пройде у фоні. Після цього назва документа уніфікується автоматично.",
      fileLabel: "Файл для розпізнавання",
      nameLabel: "Назва документа (необов’язково)",
      namePlaceholder: "Залиште порожнім для автоматичної назви",
      submit: "Завантажити й розпізнати",
    };
  }
  return {
    title: "Добавить и распознать документ пациента",
    description: "Файл сохранится сразу, а распознавание пройдет в фоне. После этого название документа унифицируется автоматически.",
    fileLabel: "Файл для распознавания",
    nameLabel: "Название документа (необязательно)",
    namePlaceholder: "Оставьте пустым для автоматического названия",
    submit: "Загрузить и распознать",
  };
}

const EMPTY_UPLOAD_PROVIDERS: ProviderOption[] = [];

function documentUploadDialogResetKey(props: PatientDocumentUploadDialogProps): string {
  const init = props.initialForm;
  return [
    props.patientId,
    props.open ? "open" : "closed",
    init?.replacesDocumentId ?? "",
    init?.art ?? "",
    init?.orderId ?? "",
    init?.appointmentId ?? "",
    init?.category ?? "",
    init?.visibility ?? "",
  ].join("|");
}

function PatientDocumentUploadDialog(props: PatientDocumentUploadDialogProps) {
  return (
    <PatientDocumentUploadDialogContent
      key={documentUploadDialogResetKey(props)}
      {...props}
    />
  );
}

function PatientDocumentUploadDialogContent({
  open,
  patientId,
  orders,
  appointments,
  dictionary,
  l,
  lang,
  textareaClassName,
  statusLabel,
  formatDate,
  onOpenChange,
  onSaved,
  onError,
  initialForm,
}: PatientDocumentUploadDialogProps) {
  const { user } = useAuth();
  const canViewProviders = hasCapability(user, "providers.view");
  const [form, setForm] = useState<DocumentUploadFormState>(() =>
    open && initialForm ? initialForm : blankDocumentUploadForm(),
  );
  const [sourceProviderId, setSourceProviderId] = useState("");
  const [sourceInstitution, setSourceInstitution] = useState("");
  const providersRequestKey = open && canViewProviders ? "providers" : "";
  const [providersState, setProvidersState] = useState<{
    key: string;
    rows: ProviderOption[];
  }>({ key: "", rows: EMPTY_UPLOAD_PROVIDERS });
  const providers =
    providersRequestKey && providersState.key === providersRequestKey
      ? providersState.rows
      : EMPTY_UPLOAD_PROVIDERS;
  const loadingProviders =
    Boolean(providersRequestKey) && providersState.key !== providersRequestKey;
  const [releaseToPortalNow, setReleaseToPortalNow] = useState(false);
  const [busy, setBusy] = useState(false);
  const submitInFlightRef = useRef(false);
  const canReleaseToPortal = useCanRenewOutdatedDocuments();
  const recognitionCopy = documentRecognitionCopy(lang);
  const replacing = Boolean(form.replacesDocumentId);

  useEffect(() => {
    if (!providersRequestKey) return;
    let cancelled = false;
    void apiFetch<ProviderOption[]>("/providers?active_only=true", {
      cacheTtlMs: 60_000,
    })
      .then((rows) => {
        if (!cancelled) setProvidersState({ key: providersRequestKey, rows });
      })
      .catch(() => {
        if (!cancelled) {
          setProvidersState({
            key: providersRequestKey,
            rows: EMPTY_UPLOAD_PROVIDERS,
          });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [providersRequestKey]);

  function handleFileChange(event: ChangeEvent<HTMLInputElement>) {
    setForm((current) => ({
      ...current,
      file: event.target.files?.[0] ?? null,
    }));
  }

  const handleSubmit = useCallback(
    async (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (busy || submitInFlightRef.current) return;
      if (!patientId || !form.file) {
        onError(dictionary.common_failed_create);
        return;
      }

      const formData = buildPatientDocumentUploadFormData(form, patientId, form.file!);
      if (sourceProviderId.trim()) {
        formData.append("source_provider_id", sourceProviderId.trim());
      }
      if (sourceInstitution.trim()) {
        formData.append("source_institution", sourceInstitution.trim());
      }
      const releaseEligible =
        releaseToPortalNow &&
        canReleaseToPortal &&
        canOfferImmediatePortalRelease({
          visibility: form.visibility,
          status: form.status,
        });
      const releasedToastMessage =
        lang === "de"
          ? "Dokument hochgeladen und im Patientenportal freigegeben."
          : "Документ загружен и выпущен в портал пациента.";
      submitInFlightRef.current = true;
      setBusy(true);
      onError("");
      await runWithFinally(
        async () => {
          let created: Awaited<ReturnType<typeof uploadPatientDocument>>;
          try {
            created = await uploadPatientDocument(formData);
          } catch (error) {
            onError(
              error instanceof Error ? error.message : dictionary.common_failed_create,
            );
            return;
          }
          const createdId = created?.id;
          if (releaseEligible && createdId) {
            try {
              await releaseDocumentToPortal(createdId);
              clearApiCache("/documents");
              clearApiCache("/patients");
              toast.success(releasedToastMessage);
            } catch (releaseError) {
              toast.warning(formatPortalReleaseWarning(releaseError, lang), 6500);
            }
          } else {
            toast.success(dictionary.common_active);
          }
          onOpenChange(false);
          onSaved();
          window.setTimeout(onSaved, 3_500);
          window.setTimeout(onSaved, 10_000);
        },
        () => {
          submitInFlightRef.current = false;
          setBusy(false);
        },
      );
    },
    [
      busy,
      canReleaseToPortal,
      dictionary.common_active,
      dictionary.common_failed_create,
      form,
      lang,
      onError,
      onOpenChange,
      onSaved,
      patientId,
      releaseToPortalNow,
      sourceInstitution,
      sourceProviderId,
    ]
  );

  return (
    <PatientSheetScaffold
      icon={Upload}
      open={open}
      onOpenChange={onOpenChange}
      width="form-heavy"
      onSubmit={handleSubmit}
      title={replacing ? (lang === "de" ? "Neue Version" : lang === "uk" ? "Нова версія" : "Новая версия") : recognitionCopy.title}
      description={replacing ? form.replacesDocumentName : recognitionCopy.description}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <DocumentUploadFooter
          busy={busy}
          l={l}
          submitLabel={recognitionCopy.submit}
          onCancel={() => onOpenChange(false)}
        />
      }
    >
      <DocumentFileSection
        copy={recognitionCopy}
        form={form}
        l={l}
        onFileChange={handleFileChange}
        setForm={setForm}
      />
      <DocumentDetailsSection
        canReleaseToPortal={canReleaseToPortal}
        form={form}
        l={l}
        lang={lang}
        releaseToPortalNow={releaseToPortalNow}
        setForm={setForm}
        setReleaseToPortalNow={setReleaseToPortalNow}
        statusLabel={statusLabel}
      />
      <DocumentContextSection
        appointments={appointments}
        form={form}
        formatDate={formatDate}
        l={l}
        lang={lang}
        loadingProviders={loadingProviders}
        orders={orders}
        providers={providers}
        resetKey={open ? form.replacesDocumentId || "new" : "closed"}
        setForm={setForm}
        sourceInstitution={sourceInstitution}
        sourceProviderId={sourceProviderId}
        onSourceChange={({ sourceProviderId: nextProviderId, sourceInstitution: nextInstitution }) => {
          setSourceProviderId(nextProviderId);
          setSourceInstitution(nextInstitution);
        }}
      />
      <DocumentAdditionalSection
        form={form}
        l={l}
        setForm={setForm}
        textareaClassName={textareaClassName}
      />
    </PatientSheetScaffold>
  );
}

type DocumentUploadFooterProps = {
  busy: boolean;
  l: Localize;
  submitLabel: string;
  onCancel: () => void;
};

function DocumentUploadFooter({ busy, l, submitLabel, onCancel }: DocumentUploadFooterProps) {
  return (
    <>
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="h-8 rounded-lg"
        onClick={onCancel}
      >
        {l("patients_cancel")}
      </Button>
      <Button
        type="submit"
        size="sm"
        className="h-8 rounded-lg gap-1.5"
        disabled={busy}
      >
        {busy ? <span className="size-3.5 animate-spin rounded-full border-2 border-current border-t-transparent" /> : null}
        {submitLabel}
      </Button>
    </>
  );
}

type DocumentFileSectionProps = {
  copy: RecognitionCopy;
  form: DocumentUploadFormState;
  l: Localize;
  onFileChange: (event: ChangeEvent<HTMLInputElement>) => void;
  setForm: DocumentUploadFormSetter;
};

function DocumentFileSection({
  copy,
  form,
  l,
  onFileChange,
  setForm,
}: DocumentFileSectionProps) {
  return (
    <FormSection icon={Upload} title={l("patients_file")}>
      <div className="grid gap-3 md:grid-cols-2">
        <FormField label={copy.fileLabel} htmlFor="document-file">
          <FilePicker
            id="document-file"
            selected={form.file}
            onChange={onFileChange}
          />
        </FormField>
        <FormField
          label={copy.nameLabel}
          htmlFor="document-name"
        >
          <Input
            id="document-name"
            value={form.autoName}
            onChange={(event) =>
              setForm((current) => ({ ...current, autoName: event.target.value }))
            }
            className={inputClass}
            placeholder={copy.namePlaceholder}
          />
        </FormField>
      </div>
    </FormSection>
  );
}

type DocumentDetailsSectionProps = {
  canReleaseToPortal: boolean;
  form: DocumentUploadFormState;
  l: Localize;
  lang: string;
  releaseToPortalNow: boolean;
  setForm: DocumentUploadFormSetter;
  setReleaseToPortalNow: Dispatch<SetStateAction<boolean>>;
  statusLabel: (status: string) => string;
};

function documentVisibilityLabel(
  visibility: DocumentVisibility,
  l: Localize,
): string {
  switch (visibility) {
    case "internal":
      return l("patients_internal_2");
    case "released_internal":
      return l("patients_released_internal");
    case "released_external":
      return l("patients_released_external");
    case "patient_visible":
      return l("patients_patient_visible");
  }
}

function DocumentDetailsSection({
  canReleaseToPortal,
  form,
  l,
  lang,
  releaseToPortalNow,
  setForm,
  setReleaseToPortalNow,
  statusLabel,
}: DocumentDetailsSectionProps) {
  const language = lang === "de" ? "de" : "ru";
  const [categories, setCategories] = useState<CategoryOption[]>([]);
  useEffect(() => {
    let cancelled = false;
    void fetchDocumentCategories()
      .then((response) => {
        if (!cancelled) setCategories(response.categories);
      })
      .catch((error: unknown) => {
        if (!cancelled) toast.error(error instanceof Error ? error.message : String(error));
      });
    return () => {
      cancelled = true;
    };
  }, []);
  const categoryChoices = useMemo(
    () => documentCategoryChoices(categories, form.category),
    [categories, form.category],
  );
  const hint = portalVisibilityHint(
    { visibility: form.visibility, status: form.status },
    lang,
    { canRelease: canReleaseToPortal },
  );
  const canImmediateRelease =
    canReleaseToPortal &&
    canOfferImmediatePortalRelease({ visibility: form.visibility, status: form.status });
  return (
    <FormSection icon={FileText} title={l("patients_document")}>
      <div className="grid gap-3 md:grid-cols-2">
        <FormField label={l("patients_type")} htmlFor="document-art">
          <Input
            id="document-art"
            value={form.art}
            readOnly={Boolean(form.replacesDocumentId)}
            onChange={(event) =>
              setForm((current) => ({ ...current, art: event.target.value }))
            }
            className={inputClass}
            placeholder={l("patients_document_art_placeholder")}
          />
        </FormField>
        <FormField label={lang === "de" ? "Gültig bis" : lang === "uk" ? "Діє до" : "Действует до"} htmlFor="document-valid-until">
          <Input
            id="document-valid-until"
            type="date"
            value={form.validUntil}
            data-testid="patient-document-upload-valid-until"
            onChange={(event) =>
              setForm((current) => ({ ...current, validUntil: event.target.value }))
            }
            className={inputClass}
          />
        </FormField>
        <FormField label={l("patients_category")} htmlFor="document-category">
          <NativeComboboxSelect
            id="document-category"
            className={selectClass}
            value={form.category}
            onChange={(event) => {
              const category = event.target.value;
              const selected = categoryChoices.find((option) => option.key === category);
              setForm((current) => ({
                ...current,
                category,
                isMedical: selected?.is_medical ?? current.isMedical,
              }));
            }}
          >
            <option value="">{language === "de" ? "Nicht zugeordnet" : "Не назначена"}</option>
            {categoryChoices.map((category) => (
              <option key={category.key} value={category.key}>
                {categoryChoiceLabel(category, language, l)}
              </option>
            ))}
          </NativeComboboxSelect>
        </FormField>
        <FormField label={l("patients_status")} htmlFor="document-status">
          <NativeComboboxSelect
            id="document-status"
            className={selectClass}
            value={form.status}
            onChange={(event) => {
              const nextStatus = event.target.value as DocumentStatus;
              setForm((current) => ({
                ...current,
                status: nextStatus,
              }));
              if (nextStatus !== "active") setReleaseToPortalNow(false);
            }}
          >
            {DOCUMENT_STATUS_OPTIONS.map((status) => (
              <option key={status} value={status}>
                {statusLabel(status)}
              </option>
            ))}
          </NativeComboboxSelect>
        </FormField>
        <FormField
          label={l("patients_visibility")}
          htmlFor="document-visibility"
        >
          <NativeComboboxSelect
            id="document-visibility"
            className={selectClass}
            value={form.visibility}
            onChange={(event) => {
              const nextVisibility = event.target.value as DocumentVisibility;
              setForm((current) => ({
                ...current,
                visibility: nextVisibility,
              }));
              if (nextVisibility !== "patient_visible") setReleaseToPortalNow(false);
            }}
          >
            {DOCUMENT_VISIBILITY_OPTIONS.map((visibility) => (
              <option key={visibility} value={visibility}>
                {documentVisibilityLabel(visibility, l)}
              </option>
            ))}
          </NativeComboboxSelect>
        </FormField>
      </div>

      {hint ? (
        <div
          data-testid="upload-portal-visibility-hint"
          className={cn(
            "space-y-2 rounded-lg border px-3 py-2 text-xs",
            hint.tone === "warning"
              ? "border-amber-200 bg-amber-50/70 text-amber-900 dark:border-amber-900 dark:bg-amber-950/40 dark:text-amber-200"
              : "border-sky-200 bg-sky-50/70 text-sky-900 dark:border-sky-900 dark:bg-sky-950/40 dark:text-sky-200",
          )}
        >
          <p>{hint.text}</p>
          {canImmediateRelease ? (
            <label className="flex items-center gap-2 font-medium text-foreground">
              <input
                type="checkbox"
                data-testid="upload-release-to-portal-checkbox"
                className={checkboxClass}
                checked={releaseToPortalNow}
                onChange={(event) => setReleaseToPortalNow(event.target.checked)}
              />
              {immediatePortalReleaseLabel(lang)}
            </label>
          ) : null}
        </div>
      ) : null}

      <label className="flex min-h-9 items-center gap-3 rounded-lg border border-input bg-card px-3 py-2 text-sm text-foreground">
        <input
          type="checkbox"
          className={checkboxClass}
          checked={form.isMedical}
          onChange={(event) =>
            setForm((current) => ({
              ...current,
              isMedical: event.target.checked,
            }))
          }
        />
        {l("patients_medical_document")}
      </label>
    </FormSection>
  );
}

type DocumentContextSectionProps = {
  appointments: AppointmentItem[];
  form: DocumentUploadFormState;
  formatDate: PatientDocumentUploadDialogProps["formatDate"];
  l: Localize;
  lang: string;
  loadingProviders: boolean;
  orders: OrderItem[];
  providers: ProviderOption[];
  resetKey: string;
  setForm: DocumentUploadFormSetter;
  sourceInstitution: string;
  sourceProviderId: string;
  onSourceChange: (next: { sourceProviderId: string; sourceInstitution: string }) => void;
};

function DocumentContextSection({
  appointments,
  form,
  formatDate,
  l,
  lang,
  loadingProviders,
  orders,
  providers,
  resetKey,
  setForm,
  sourceInstitution,
  sourceProviderId,
  onSourceChange,
}: DocumentContextSectionProps) {
  return (
    <FormSection icon={Link2} title={l("patients_context")}>
      <div className="grid gap-3 md:grid-cols-2">
        <FormField label={l("patients_order")} htmlFor="document-order">
          <NativeComboboxSelect
            id="document-order"
            className={selectClass}
            value={form.orderId}
            onChange={(event) =>
              setForm((current) => ({ ...current, orderId: event.target.value }))
            }
          >
            <option value="">
              {l("patients_no_order_link")}
            </option>
            {orders.map((order) => (
              <option key={order.id} value={order.id}>
                {order.order_number}
              </option>
            ))}
          </NativeComboboxSelect>
        </FormField>
        <FormField label={l("patients_appointment")} htmlFor="document-appointment">
          <NativeComboboxSelect
            id="document-appointment"
            className={selectClass}
            value={form.appointmentId}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                appointmentId: event.target.value,
              }))
            }
          >
            <option value="">
              {l("patients_no_appointment_link")}
            </option>
            {appointments
              // The server refuses a document on a restricted medical appointment.
              .filter(
                (appointment) =>
                  !(appointment.apt_type === "medical" && appointment.is_blocked),
              )
              .map((appointment) => (
                <option key={appointment.id} value={appointment.id}>
                  {appointment.title} · {formatDate(appointment.date)}
                </option>
              ))}
          </NativeComboboxSelect>
        </FormField>
        <DocumentSourceInstitutionField
          id="patient-document-upload-source-institution"
          lang={lang}
          providers={providers}
          loadingProviders={loadingProviders}
          sourceProviderId={sourceProviderId}
          sourceInstitution={sourceInstitution}
          resetKey={resetKey}
          className="md:col-span-2"
          onChange={onSourceChange}
        />
      </div>
    </FormSection>
  );
}

type DocumentAdditionalSectionProps = {
  form: DocumentUploadFormState;
  l: Localize;
  setForm: DocumentUploadFormSetter;
  textareaClassName: string;
};

function DocumentAdditionalSection({
  form,
  l,
  setForm,
  textareaClassName,
}: DocumentAdditionalSectionProps) {
  return (
    <FormSection icon={NotebookPen} title={l("patients_additional")}>
      <FormField label={l("appointments_notes")} htmlFor="document-notes">
        <textarea
          id="document-notes"
          className={textareaClassName}
          value={form.notes}
          onChange={(event) =>
            setForm((current) => ({ ...current, notes: event.target.value }))
          }
          placeholder={l("patients_optional_processing_or_visibility_notes")}
        />
      </FormField>
    </FormSection>
  );
}

export const MemoizedPatientDocumentUploadDialog = memo(
  PatientDocumentUploadDialog
);
