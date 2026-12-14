import type { Dispatch, FormEvent, RefObject, SetStateAction } from "react";
import {
  Blocks,
  ContactRound,
  FileClock,
  FileOutput,
  FilePenLine,
  FileText,
  LayoutTemplate,
  LoaderCircle,
  NotebookPen,
  SlidersHorizontal,
  TextQuote,
  X,
} from "lucide-react";

import {
  checkboxClass,
  inputClass as shellInputClassName,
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
import { appDateKey } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { cn } from "@/lib/utils";
import {
  PatientConsentEmbeddedEditor,
  printsConsentChoice,
  type ConsentEditorHandle,
} from "@/pages/patients/ui/sections/patient-consent-embedded-editor";
import {
  documentSelectClassName,
  documentTextareaClassName,
} from "../../appearance/document-tones";
import {
  documentTemplateUsesOrderServices,
  enhancedDueDiligenceBindingDefaults,
  isLeadOnlyDocumentTemplate,
  isTemplateForPatientAge,
  type BindingFieldDef,
} from "../../model/document-bindings";
import {
  DOCUMENT_LANGUAGE_OPTIONS,
  STATUS_OPTIONS,
  VISIBILITY_OPTIONS,
  formatDocumentStatusLabel,
  formatVisibilityLabel,
  patientOptionLabel,
  resolveTemplateLanguage,
} from "../../model/document-model";
import {
  DOCUMENT_ACCESS_CATEGORY_OPTIONS,
  DOCUMENT_DIRECTION_OPTIONS,
  DOCUMENT_FINANCIAL_STATUS_OPTIONS,
  DOCUMENT_PAYMENT_METHOD_OPTIONS,
  DOCUMENT_VARIANT_OPTIONS,
  formatLanguageLabel,
  groupTemplatesForSelect,
  optionLabel,
  templateGroupLabel,
  useDocumentPageLanguageHelpers,
  type DocumentsLocalizer,
  type DocumentsPageMetaText,
  type DocumentsPageText,
  type DocumentsPageTranslations,
} from "../../model/document-page-helpers";
import { localizeTextBlock } from "../../model/text-block-labels";
import type {
  AppointmentOption,
  DocumentAccessCategory,
  DocumentDirection,
  DocumentFinancialStatus,
  DocumentItem,
  DocumentPaymentMethod,
  DocumentStatus,
  DocumentTemplate,
  DocumentVariant,
  DocumentVisibility,
  FrameworkContractOption,
  GenerateFormState,
  OrderOption,
  PatientOption,
  ProviderOption,
  TemplateTextBlock,
} from "../../model/types";
import { DocumentTemplateBindingFields } from "../document-template-binding-fields";
import {
  Banner,
  DocumentProviderCombobox,
  DocumentSheetSection,
  Field,
} from "../shared/document-page-primitives";

export type GenerateDocumentDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  generateForm: GenerateFormState;
  setGenerateForm: Dispatch<SetStateAction<GenerateFormState>>;
  generateBusy: boolean;
  generateError: string;
  setGenerateError: (value: string) => void;
  detail: DocumentItem | null;
  templates: DocumentTemplate[];
  selectedTemplate: DocumentTemplate | null;
  selectedTemplateUsesDesignedRenderer: boolean;
  selectedTemplateIsFreeText: boolean;
  selectedTemplateBindingFields: BindingFieldDef[];
  selectedTemplateNeedsFrameworkContract: boolean;
  selectedTemplateRequiresOrder: boolean;
  selectedTemplateSupportsOrder: boolean;
  selectedTemplateSupportsAppointment: boolean;
  orderContextRequiredMessage: string;
  generateFrameworkContracts: FrameworkContractOption[] | null;
  selectedFrameworkContract: FrameworkContractOption | null;
  generateBlockedByMissingFrameworkContract: boolean;
  generatePatientBirthDate: string | null;
  patients: PatientOption[];
  providers: ProviderOption[];
  generateOrders: OrderOption[];
  generateAppointments: AppointmentOption[];
  availableTemplateBlocks: TemplateTextBlock[];
  displayedGeneratedManualText: string;
  consentEditor: RefObject<ConsentEditorHandle | null>;
  applyGenerateTemplate: (templateId: string) => void;
  updateBindingField: (key: string, value: string) => void;
  onOpenContractsForPatient: (patientId: string) => void;
  lang: Lang;
  t: DocumentsPageTranslations;
  l: DocumentsLocalizer;
  text: DocumentsPageText;
  metaText: DocumentsPageMetaText;
};

export function GenerateDocumentDialog({
  open,
  onOpenChange,
  onSubmit,
  generateForm,
  setGenerateForm,
  generateBusy,
  generateError,
  setGenerateError,
  detail,
  templates,
  selectedTemplate,
  selectedTemplateUsesDesignedRenderer,
  selectedTemplateIsFreeText,
  selectedTemplateBindingFields,
  selectedTemplateNeedsFrameworkContract,
  selectedTemplateRequiresOrder,
  selectedTemplateSupportsOrder,
  selectedTemplateSupportsAppointment,
  orderContextRequiredMessage,
  generateFrameworkContracts,
  selectedFrameworkContract,
  generateBlockedByMissingFrameworkContract,
  generatePatientBirthDate,
  patients,
  providers,
  generateOrders,
  generateAppointments,
  availableTemplateBlocks,
  displayedGeneratedManualText,
  consentEditor,
  applyGenerateTemplate,
  updateBindingField,
  onOpenContractsForPatient,
  lang,
  t,
  l,
  text,
  metaText,
}: GenerateDocumentDialogProps) {
  const { formatDate } = useDocumentPageLanguageHelpers();
  const selectedTextBlockKeys = new Set(generateForm.textBlockKeys);

  return (
    <Dialog
      open={open}
      dirty={false}
      disablePointerDismissal
      onOpenChange={(nextOpen, eventDetails) => {
        if (nextOpen || eventDetails.reason === "escape-key") {
          onOpenChange(nextOpen);
        }
      }}
    >
      <DialogContent
        className="flex h-[90dvh] w-[calc(100vw-1rem)] max-w-none flex-col gap-0 overflow-hidden rounded-lg p-0 sm:pb-0 sm:h-[min(88dvh,52rem)] sm:w-[min(96vw,84rem)] sm:max-w-[84rem]"
        showCloseButton={false}
      >
        <form
          onSubmit={onSubmit}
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
              <DialogDescription className="wrap-anywhere text-xs">
                {localizeDocumentCode(detail.auto_name, l)}
              </DialogDescription>
            ) : null}
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="absolute right-3 top-3"
              disabled={generateBusy}
              title={t.common_close}
              aria-label={t.common_close}
              onClick={() => onOpenChange(false)}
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
                    <PatientConsentEmbeddedEditor
                      key={generateForm.patientId}
                      patientId={generateForm.patientId}
                      handle={consentEditor}
                    />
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
                            onClick={() => onOpenContractsForPatient(generateForm.patientId)}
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
                        onChange={(event) => applyGenerateTemplate(event.target.value)}
                        className={documentSelectClassName}
                      >
                        <option value="">{t.documents_select_template}</option>
                        {groupTemplatesForSelect(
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
                        className={documentSelectClassName}
                        disabled={!selectedTemplate}
                      >
                        {(selectedTemplate?.supported_languages ?? ["de"]).map((language) => (
                          <option key={language} value={language}>
                            {formatLanguageLabel(language, lang)}
                          </option>
                        ))}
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
                      className={documentSelectClassName}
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
                          className={documentSelectClassName}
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
                        className={documentSelectClassName}
                        disabled={!generateForm.patientId}
                      >
                        <option value="">{t.documents_all_appointments_scope}</option>
                        {generateAppointments.map((appointment) => (
                          <option key={appointment.id} value={appointment.id}>
                            {appointment.title} · {formatDate(appointment.date)}
                            {appointment.time_start ? ` · ${appointment.time_start}` : ""}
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
                          value={generateForm.visibility}
                          onChange={(event) =>
                            setGenerateForm((current) => ({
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
                          value={generateForm.documentVariant}
                          onChange={(event) =>
                            setGenerateForm((current) => ({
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
                          value={generateForm.documentLanguage}
                          onChange={(event) =>
                            setGenerateForm((current) => ({
                              ...current,
                              documentLanguage: event.target.value,
                            }))
                          }
                          className={documentSelectClassName}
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
                        const checked = selectedTextBlockKeys.has(block.key);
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
                                    : current.textBlockKeys.filter((item) => item !== block.key),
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
                      className={cn(documentTextareaClassName, "min-h-[96px]")}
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
                        className={documentTextareaClassName}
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
                        className={documentTextareaClassName}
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
                          documentTextareaClassName,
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
                      className={cn(documentTextareaClassName, "min-h-[120px]")}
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
              onClick={() => onOpenChange(false)}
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
  );
}

export default GenerateDocumentDialog;
