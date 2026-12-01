import { FileText, Link2, NotebookPen, Upload } from "lucide-react";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  memo,
  useCallback,
  useEffect,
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

import { uploadPatientDocument } from "../../data/patient-detail-mutations";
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
  /** «Загрузить новый»: the form starts with the old document's type and chain. */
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

function PatientDocumentUploadDialog({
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
  const [form, setForm] = useState<DocumentUploadFormState>(() => initialForm ?? blankDocumentUploadForm());
  const [busy, setBusy] = useState(false);
  const submitInFlightRef = useRef(false);
  const recognitionCopy = documentRecognitionCopy(lang);
  const replacing = Boolean(form.replacesDocumentId);

  useEffect(() => {
    if (!open) {
      setForm(blankDocumentUploadForm());
      setBusy(false);
    } else if (initialForm) {
      setForm(initialForm);
    }
  }, [open, initialForm]);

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

      submitInFlightRef.current = true;
      setBusy(true);
      onError("");
      try {
        await uploadPatientDocument(buildPatientDocumentUploadFormData(form, patientId, form.file));
        toast.success(dictionary.common_active);
        onOpenChange(false);
        onSaved();
        window.setTimeout(onSaved, 3_500);
        window.setTimeout(onSaved, 10_000);
      } catch (error) {
        onError(
          error instanceof Error ? error.message : dictionary.common_failed_create
        );
      } finally {
        submitInFlightRef.current = false;
        setBusy(false);
      }
    },
    [
      busy,
      dictionary.common_active,
      dictionary.common_failed_create,
      form,
      onError,
      onOpenChange,
      onSaved,
      patientId,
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
        form={form}
        l={l}
        lang={lang}
        setForm={setForm}
        statusLabel={statusLabel}
      />
      <DocumentContextSection
        appointments={appointments}
        form={form}
        formatDate={formatDate}
        l={l}
        orders={orders}
        setForm={setForm}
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
  form: DocumentUploadFormState;
  l: Localize;
  lang: string;
  setForm: DocumentUploadFormSetter;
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
  form,
  l,
  lang,
  setForm,
  statusLabel,
}: DocumentDetailsSectionProps) {
  return (
    <FormSection icon={FileText} title={l("patients_document")}>
      <div className="grid gap-3 md:grid-cols-2">
        <FormField label={l("patients_type")} htmlFor="document-art">
          <Input
            id="document-art"
            value={form.art}
            // A new version keeps the type of the document it replaces.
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
          <Input
            id="document-category"
            value={form.category}
            onChange={(event) =>
              setForm((current) => ({ ...current, category: event.target.value }))
            }
            className={inputClass}
            placeholder={l("patients_document_category_placeholder")}
          />
        </FormField>
        <FormField label={l("patients_status")} htmlFor="document-status">
          <NativeComboboxSelect
            id="document-status"
            className={selectClass}
            value={form.status}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                status: event.target.value as DocumentStatus,
              }))
            }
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
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                visibility: event.target.value as DocumentVisibility,
              }))
            }
          >
            {DOCUMENT_VISIBILITY_OPTIONS.map((visibility) => (
              <option key={visibility} value={visibility}>
                {documentVisibilityLabel(visibility, l)}
              </option>
            ))}
          </NativeComboboxSelect>
        </FormField>
      </div>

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
  orders: OrderItem[];
  setForm: DocumentUploadFormSetter;
};

function DocumentContextSection({
  appointments,
  form,
  formatDate,
  l,
  orders,
  setForm,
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
            {appointments.map((appointment) => (
              <option key={appointment.id} value={appointment.id}>
                {appointment.title} · {formatDate(appointment.date)}
              </option>
            ))}
          </NativeComboboxSelect>
        </FormField>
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
