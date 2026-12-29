import type { ChangeEvent, Dispatch, FormEvent, SetStateAction } from "react";
import { ContactRound, FileText, FileUp, NotebookPen } from "lucide-react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import {
  checkboxClass,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
} from "@/components/ui-shell";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { FilePicker } from "@/components/ui/file-picker";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import type { Lang } from "@/lib/i18n";
import { documentTypeOptions } from "@/pages/documents/model/document-type-options";
import { cn } from "@/lib/utils";
import {
  documentSelectClassName,
  documentTextareaClassName,
} from "../../appearance/document-tones";
import {
  STATUS_OPTIONS,
  VISIBILITY_OPTIONS,
  formatDocumentStatusLabel,
  formatVisibilityLabel,
  patientOptionLabel,
  withDocumentCategory,
  withMedicalSpecialty,
} from "../../model/document-model";
import {
  DOCUMENT_ACCESS_CATEGORY_OPTIONS,
  DOCUMENT_DIRECTION_OPTIONS,
  DOCUMENT_FINANCIAL_STATUS_OPTIONS,
  DOCUMENT_PAYMENT_METHOD_OPTIONS,
  DOCUMENT_VARIANT_OPTIONS,
  documentCategoryOptionLabel,
  formatLanguageLabel,
  optionLabel,
  pickerCategories,
  uploadedDocumentLanguages,
  useDocumentPageLanguageHelpers,
  type DocumentsPageMetaText,
  type DocumentsPageText,
  type DocumentsPageTranslations,
  type UploadDuplicates,
} from "../../model/document-page-helpers";
import type {
  AppointmentOption,
  CategoryOption,
  DocumentAccessCategory,
  DocumentDirection,
  DocumentFinancialStatus,
  DocumentPaymentMethod,
  DocumentStatus,
  DocumentVariant,
  DocumentVisibility,
  OrderOption,
  PatientOption,
  ProviderOption,
  UploadFormState,
} from "../../model/types";
import { DocumentSourceInstitutionField } from "../document-source-institution-field";
import {
  Banner,
  DocumentProviderCombobox,
  DocumentSheetSection,
  Field,
  SpecialtySelect,
} from "../shared/document-page-primitives";

export type UploadDocumentSheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  uploadForm: UploadFormState;
  setUploadForm: Dispatch<SetStateAction<UploadFormState>>;
  uploadBusy: boolean;
  uploadError: string;
  uploadDuplicates: UploadDuplicates;
  uploadMedicalLocked: boolean;
  onFileChange: (event: ChangeEvent<HTMLInputElement>) => void;
  canManage: boolean;
  userRole: string | undefined;
  patients: PatientOption[];
  providers: ProviderOption[];
  categories: CategoryOption[];
  arts: string[];
  uploadOrders: OrderOption[];
  uploadAppointments: AppointmentOption[];
  lang: Lang;
  t: DocumentsPageTranslations;
  text: DocumentsPageText;
  metaText: DocumentsPageMetaText;
};

export function UploadDocumentSheet({
  open,
  onOpenChange,
  onSubmit,
  uploadForm,
  setUploadForm,
  uploadBusy,
  uploadError,
  uploadDuplicates,
  uploadMedicalLocked,
  onFileChange,
  canManage,
  userRole,
  patients,
  providers,
  categories,
  arts,
  uploadOrders,
  uploadAppointments,
  lang,
  t,
  text,
  metaText,
}: UploadDocumentSheetProps) {
  const { formatDate } = useDocumentPageLanguageHelpers();

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[760px]">
        <form onSubmit={onSubmit} className="flex flex-1 min-h-0 flex-col">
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
                onCancel={() => onOpenChange(false)}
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
                      onChange={onFileChange}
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
                      (userRole === "interpreter" ||
                        userRole === "teamlead_interpreter")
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
                      className={documentSelectClassName}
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
                      className={documentSelectClassName}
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
                      className={documentSelectClassName}
                      disabled={!uploadForm.patientId}
                    >
                      <option value="">{t.documents_optional_appointment_link}</option>
                      {uploadAppointments.map((appointment) => (
                        <option key={appointment.id} value={appointment.id}>
                          {appointment.title} · {formatDate(appointment.date)}
                          {appointment.time_start ? ` · ${appointment.time_start}` : ""}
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
                      className={documentSelectClassName}
                    >
                      <option value="">{t.documents_auto_classification_optional}</option>
                      {documentTypeOptions(arts, lang, { current: uploadForm.art }).map((type) => (
                        <option key={type.value} value={type.value}>
                          {type.label}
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
                      className={documentSelectClassName}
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
                        className={documentSelectClassName}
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
                        className={documentSelectClassName}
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
                      className={documentSelectClassName}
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
                      className={documentSelectClassName}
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
                      className={documentSelectClassName}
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
                        className={documentSelectClassName}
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
                    resetKey={open ? uploadForm.replacesDocumentId || "new" : "closed"}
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
                          className={documentSelectClassName}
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
                          className={documentSelectClassName}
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
                    className={cn(documentTextareaClassName, "min-h-[120px]")}
                  />
                </Field>
              </DocumentSheetSection>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}

export default UploadDocumentSheet;
