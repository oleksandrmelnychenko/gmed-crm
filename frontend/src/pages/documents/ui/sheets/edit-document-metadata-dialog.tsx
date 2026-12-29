import { useState, type Dispatch, type FormEvent, type SetStateAction } from "react";
import {
  Download,
  Eye,
  FilePenLine,
  FileSearch,
  FileText,
  Languages,
  ListTree,
  LoaderCircle,
  NotebookPen,
  Trash2,
} from "lucide-react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import {
  checkboxClass,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
} from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { formatDocumentSourceLabel } from "@/lib/document-source-labels";
import type { Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { DocumentDateInput } from "@/pages/documents/ui/document-date-input";
import { documentTypeOptions } from "@/pages/documents/model/document-type-options";
import { cn } from "@/lib/utils";
import {
  documentSelectClassName,
  documentTextareaClassName,
} from "../../appearance/document-tones";
import { downloadDocumentFile } from "../../data/document-api";
import {
  STATUS_OPTIONS,
  VISIBILITY_OPTIONS,
  formatDocumentStatusLabel,
  formatVisibilityLabel,
  intakeReviewNeedsClassification,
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
  documentTranslationActionLabel,
  formatLanguageLabel,
  optionLabel,
  pickerCategories,
  uploadedDocumentLanguages,
  useDocumentPageLanguageHelpers,
  type DocumentPreviewData,
  type DocumentsLocalizer,
  type DocumentsPageMetaText,
  type DocumentsPageText,
  type DocumentsPageTranslations,
  type TranslationDialogTarget,
} from "../../model/document-page-helpers";
import type {
  AppointmentOption,
  CategoryOption,
  DocumentAccessCategory,
  DocumentDirection,
  DocumentFinancialStatus,
  DocumentItem,
  DocumentPaymentMethod,
  DocumentStatus,
  DocumentTextExtraction,
  DocumentVariant,
  DocumentVisibility,
  EditFormState,
  OrderOption,
  PatientOption,
  ProviderOption,
} from "../../model/types";
import { DocumentPreviewSurface } from "../document-preview-surface";
import { DocumentSignatureAction } from "../document-signature-action";
import { DocumentSourceInstitutionField } from "../document-source-institution-field";
import { DetachDocumentButton } from "../floating-viewer/detach-document-button";
import { MarkComplianceSignedControl } from "../mark-compliance-signed-control";
import {
  Banner,
  DocumentProviderCombobox,
  DocumentSheetSection,
  Field,
  SpecialtySelect,
} from "../shared/document-page-primitives";

export type EditDocumentMetadataDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  editForm: EditFormState;
  setEditForm: Dispatch<SetStateAction<EditFormState | null>>;
  detail: DocumentItem | null;
  textExtraction: DocumentTextExtraction | null;
  editMedicalLocked: boolean;
  saveBusy: boolean;
  saveError: string;
  deleteBusy: boolean;
  canManage: boolean;
  canUpdateTranslation: boolean;
  patients: PatientOption[];
  providers: ProviderOption[];
  categories: CategoryOption[];
  arts: string[];
  detailOrders: OrderOption[];
  detailAppointments: AppointmentOption[];
  editPreview: DocumentPreviewData | null;
  editPreviewBusy: boolean;
  editPreviewError: string;
  onRequestDeletion: (document: DocumentItem, fromIntake: boolean) => void;
  onOpenTranslationDialog: (target: TranslationDialogTarget) => void;
  onRefresh: () => void;
  onRefreshWithDetail: () => void;
  lang: Lang;
  t: DocumentsPageTranslations;
  l: DocumentsLocalizer;
  text: DocumentsPageText;
  metaText: DocumentsPageMetaText;
};

export function EditDocumentMetadataDialog({
  open,
  onOpenChange,
  onSubmit,
  editForm,
  setEditForm,
  detail,
  textExtraction,
  editMedicalLocked,
  saveBusy,
  saveError,
  deleteBusy,
  canManage,
  canUpdateTranslation,
  patients,
  providers,
  categories,
  arts,
  detailOrders,
  detailAppointments,
  editPreview,
  editPreviewBusy,
  editPreviewError,
  onRequestDeletion,
  onOpenTranslationDialog,
  onRefresh,
  onRefreshWithDetail,
  lang,
  t,
  l,
  text,
  metaText,
}: EditDocumentMetadataDialogProps) {
  const { formatDate } = useDocumentPageLanguageHelpers();
  const [metadataEditMobilePane, setMetadataEditMobilePane] = useState<
    "details" | "preview"
  >("details");

  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (saveBusy) return;
        onOpenChange(nextOpen);
        if (!nextOpen) setMetadataEditMobilePane("details");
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
          onSubmit={onSubmit}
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
                  onCancel={() => onOpenChange(false)}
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
                    onClick={() => detail && onRequestDeletion(detail, true)}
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
                        className={documentSelectClassName}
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
                        className={documentSelectClassName}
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
                        className={documentSelectClassName}
                        disabled={!editForm.patientId}
                      >
                        <option value="">{t.documents_no_appointment}</option>
                        {detailAppointments.map((appointment) => (
                          <option key={appointment.id} value={appointment.id}>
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
                    onDone={onRefresh}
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
                        className={documentSelectClassName}
                      >
                        {documentTypeOptions(arts, lang, { current: editForm.art }).map((type) => (
                          <option key={type.value} value={type.value}>
                            {type.label}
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
                        className={documentSelectClassName}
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
                        className={documentSelectClassName}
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
                        className={documentSelectClassName}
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
                        value={editForm.documentLanguage}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current
                              ? { ...current, documentLanguage: event.target.value }
                              : current,
                          )
                        }
                        className={documentSelectClassName}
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
                        className={documentSelectClassName}
                      >
                        {DOCUMENT_ACCESS_CATEGORY_OPTIONS.map((option) => (
                          <option key={option.value} value={option.value}>
                            {optionLabel(option, lang)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={metaText.documentDate}>
                      <DocumentDateInput
                        value={editForm.documentDate}
                        document={detail}
                        lang={lang}
                        className={shellInputClassName}
                        onChange={(documentDate) =>
                          setEditForm((current) => (current ? { ...current, documentDate } : current))
                        }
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
                      className={cn(documentTextareaClassName, "min-h-[140px]")}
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
                <h3 className="wrap-anywhere">
                  <SectionHeading icon={FileSearch}>
                    {detail?.original_filename ?? detail?.auto_name ?? t.documents_preview}
                  </SectionHeading>
                </h3>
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
                        onOpenTranslationDialog({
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
                        onOpenTranslationDialog({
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
                    <DocumentSignatureAction
                      documentId={detail.id}
                      title={detail.original_filename || detail.auto_name}
                      onDone={onRefreshWithDetail}
                    />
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
  );
}

export default EditDocumentMetadataDialog;
