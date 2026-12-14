import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";

import { appDateKey } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import type { ConsentEditorHandle } from "@/pages/patients/ui/sections/patient-consent-embedded-editor";
import {
  createDocumentPreviewObjectUrl,
  fetchPatientDocumentContext,
  generateDocument,
  runDocumentTextExtraction,
} from "../data/document-api";
import { runWithErrorHandling } from "./async-runner";
import {
  DOCUMENT_BINDING_FIELDS,
  enhancedDueDiligenceBindingDefaults,
  hydrateDocumentBindings,
  isDesignedAgencyDocumentTemplate,
  isFixedLegalDocumentTemplate,
  keepPatientPartyBindings,
  patientPartyBindingDefaults,
  validateEnhancedDueDiligenceBindings,
} from "./document-bindings";
import {
  buildGenerateDocumentPayload,
  buildGeneratedDocumentManualTextDraft,
  documentTemplateRequiresOrder,
  documentTemplateSupportsAppointmentContext,
  documentTemplateSupportsOrderContext,
  emptyGenerateForm,
  isFreeTextDocumentTemplate,
  offeredDocumentLanguage,
  patientDocumentAddresseeLabel,
  patientOptionLabel,
  resolveGeneratedDocumentAccessCategory,
  resolveTemplateLanguage,
  templateForDocument,
} from "./document-model";
import {
  DEFAULT_GENERATE_TEMPLATE_ID,
  formatGenerateDocumentError,
  isConsentChoiceTemplate,
  type DocumentPreviewData,
  type DocumentsLocalizer,
  type DocumentsPageMetaText,
  type DocumentsPageTranslations,
} from "./document-page-helpers";
import type {
  AppointmentOption,
  DocumentItem,
  DocumentStatus,
  DocumentTemplate,
  DocumentTextExtraction,
  DocumentVisibility,
  FrameworkContractOption,
  GenerateFormState,
  OrderOption,
  PatientOption,
  TemplateTextBlock,
} from "./types";

const EMPTY_ORDERS: OrderOption[] = [];
const EMPTY_APPOINTMENTS: AppointmentOption[] = [];

function resolveGenerateTemplate(
  templateId: string,
  templates: DocumentTemplate[],
): DocumentTemplate | null {
  if (templates.length === 0) return null;
  return (
    templates.find((template) => template.id === templateId) ??
    templates.find((template) => template.id === DEFAULT_GENERATE_TEMPLATE_ID) ??
    templates[0] ??
    null
  );
}

function resolveGenerateFormDefaults(
  current: GenerateFormState,
  templates: DocumentTemplate[],
  patients: PatientOption[],
  detail: DocumentItem | null,
  currentDetailTemplate: DocumentTemplate | null,
): GenerateFormState {
  const nextTemplate = resolveGenerateTemplate(current.templateId, templates);
  if (!nextTemplate) return current;
  const hasExplicitTemplate = Boolean(current.templateId);
  const allowedBlocks = new Set(nextTemplate.text_block_keys);
  const resolvedLanguage = hasExplicitTemplate
    ? current.language
    : resolveTemplateLanguage(current.patientId, nextTemplate, patients);
  const resolvedDocumentLanguage = hasExplicitTemplate
    ? current.documentLanguage
    : resolveTemplateLanguage(current.patientId, nextTemplate, patients);
  const validReplaceDocumentId =
    current.replaceDocumentId &&
    detail?.id === current.replaceDocumentId &&
    detail.patient_id === current.patientId &&
    currentDetailTemplate?.id === nextTemplate.id
      ? current.replaceDocumentId
      : "";
  return {
    ...current,
    templateId: nextTemplate.id,
    status: hasExplicitTemplate ? current.status : nextTemplate.default_status,
    visibility: hasExplicitTemplate
      ? current.visibility
      : nextTemplate.default_visibility,
    language: resolvedLanguage,
    documentLanguage: resolvedDocumentLanguage,
    accessCategory: hasExplicitTemplate
      ? current.accessCategory
      : resolveGeneratedDocumentAccessCategory(
          nextTemplate,
          current.accessCategory,
        ),
    autoName: hasExplicitTemplate
      ? current.autoName
      : current.autoName || nextTemplate.default_auto_name,
    replaceDocumentId: validReplaceDocumentId,
    textBlockKeys: current.textBlockKeys.filter((key) =>
      allowedBlocks.has(key),
    ),
  };
}

export type UseDocumentsTemplateGenerationParams = {
  searchParams: URLSearchParams;
  canManage: boolean;
  detail: DocumentItem | null;
  templates: DocumentTemplate[];
  templateTextBlocks: TemplateTextBlock[];
  patients: PatientOption[];
  templateOpen: boolean;
  setTemplateOpen: Dispatch<SetStateAction<boolean>>;
  textExtraction: DocumentTextExtraction | null;
  setTextExtraction: Dispatch<SetStateAction<DocumentTextExtraction | null>>;
  setTextExtractionBusy: Dispatch<SetStateAction<boolean>>;
  setTextExtractionError: Dispatch<SetStateAction<string>>;
  replaceDocumentPreview: (nextPreview: DocumentPreviewData | null) => void;
  setNotice: Dispatch<SetStateAction<string>>;
  refresh: () => void;
  openDocument: (id: string) => void;
  formatDate: (value?: string | null) => string;
  lang: Lang;
  t: DocumentsPageTranslations;
  l: DocumentsLocalizer;
  metaText: DocumentsPageMetaText;
};

export function useDocumentsTemplateGeneration({
  searchParams,
  canManage,
  detail,
  templates,
  templateTextBlocks,
  patients,
  templateOpen,
  setTemplateOpen,
  textExtraction,
  setTextExtraction,
  setTextExtractionBusy,
  setTextExtractionError,
  replaceDocumentPreview,
  setNotice,
  refresh,
  openDocument,
  formatDate,
  lang,
  t,
  l,
  metaText,
}: UseDocumentsTemplateGenerationParams) {
  const [templateImportOpen, setTemplateImportOpen] = useState(false);
  const [generateForm, setGenerateForm] = useState<GenerateFormState>(() => ({
    ...emptyGenerateForm(searchParams.get("patient") ?? ""),
    orderId: searchParams.get("patient")
      ? (searchParams.get("order") ?? searchParams.get("order_id") ?? "")
      : "",
  }));
  const [generateContext, setGenerateContext] = useState<{
    patientId: string;
    orders: OrderOption[];
    appointments: AppointmentOption[];
    frameworkContracts: FrameworkContractOption[] | null;
    birthDate: string | null;
  } | null>(null);
  const [generateBusy, setGenerateBusy] = useState(false);
  const consentEditor = useRef<ConsentEditorHandle>(null);
  const [generateError, setGenerateError] = useState("");

  const currentDetailTemplate = useMemo(
    () => templateForDocument(templates, detail),
    [detail, templates],
  );
  const effectiveGenerateForm = useMemo(
    () =>
      resolveGenerateFormDefaults(
        generateForm,
        templates,
        patients,
        detail,
        currentDetailTemplate,
      ),
    [currentDetailTemplate, detail, generateForm, patients, templates],
  );
  const setNormalizedGenerateForm = useCallback<
    Dispatch<SetStateAction<GenerateFormState>>
  >(
    (next) => {
      setGenerateForm((current) => {
        const base = resolveGenerateFormDefaults(
          current,
          templates,
          patients,
          detail,
          currentDetailTemplate,
        );
        return typeof next === "function" ? next(base) : next;
      });
    },
    [currentDetailTemplate, detail, patients, templates],
  );

  const selectedTemplate = useMemo(
    () =>
      resolveGenerateTemplate(effectiveGenerateForm.templateId, templates),
    [effectiveGenerateForm.templateId, templates],
  );
  const activeGeneratePatientId =
    templateOpen && effectiveGenerateForm.patientId
      ? effectiveGenerateForm.patientId
      : null;
  const generateOrders =
    activeGeneratePatientId &&
    generateContext?.patientId === activeGeneratePatientId
      ? generateContext.orders
      : EMPTY_ORDERS;
  const generateAppointments =
    activeGeneratePatientId &&
    generateContext?.patientId === activeGeneratePatientId
      ? generateContext.appointments
      : EMPTY_APPOINTMENTS;
  const generateFrameworkContracts =
    activeGeneratePatientId &&
    generateContext?.patientId === activeGeneratePatientId
      ? generateContext.frameworkContracts
      : null;
  const generatePatientBirthDate =
    activeGeneratePatientId &&
    generateContext?.patientId === activeGeneratePatientId
      ? generateContext.birthDate
      : null;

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
      effectiveGenerateForm.patientId &&
      generateFrameworkContracts !== null &&
      generateFrameworkContracts.length === 0,
  );
  const availableTemplateBlocks = useMemo(() => {
    const allowed = new Set(selectedTemplate?.text_block_keys ?? []);
    return templateTextBlocks.filter((block) => allowed.has(block.key));
  }, [selectedTemplate, templateTextBlocks]);
  const generatedManualTextDraft = useMemo(() => {
    if (!selectedTemplate) return "";
    const patient = patients.find(
      (item) => item.id === effectiveGenerateForm.patientId,
    );
    const order = generateOrders.find(
      (item) => item.id === effectiveGenerateForm.orderId,
    );
    const appointment = generateAppointments.find(
      (item) => item.id === effectiveGenerateForm.appointmentId,
    );
    const patientLabel = patient ? patientOptionLabel(patient) : "";
    const patientAddressee = patient
      ? patientDocumentAddresseeLabel(patient.id, patients)
      : "";
    return buildGeneratedDocumentManualTextDraft({
      template: selectedTemplate,
      form: effectiveGenerateForm,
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
    effectiveGenerateForm,
    formatDate,
    generateAppointments,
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
  const displayedGeneratedManualText = effectiveGenerateForm.manualTextDirty
    ? effectiveGenerateForm.manualText
    : generatedManualTextDraft;

  useEffect(() => {
    if (!activeGeneratePatientId) return;
    const patientId = activeGeneratePatientId;
    const controller = new AbortController();
    let active = true;
    async function loadGenerateContext() {
      await runWithErrorHandling(
        async () => {
          const {
            orders: orderRows,
            appointments: appointmentRows,
            frameworkContracts,
            profile,
          } = await fetchPatientDocumentContext(patientId, controller.signal);
          if (!active) return;
          setGenerateContext({
            patientId,
            orders: orderRows,
            appointments: appointmentRows,
            frameworkContracts,
            birthDate: profile?.birth_date ?? null,
          });
          setGenerateForm((current) =>
            current.patientId === patientId
              ? {
                  ...current,
                  bindings: {
                    ...patientPartyBindingDefaults(profile),
                    ...current.bindings,
                  },
                }
              : current,
          );
        },
        () => undefined,
      );
    }
    void loadGenerateContext();
    return () => {
      active = false;
      controller.abort();
    };
  }, [activeGeneratePatientId]);

  function updateBindingField(key: string, value: string) {
    setGenerateError("");
    setNormalizedGenerateForm((current) => ({
      ...current,
      bindings: { ...current.bindings, [key]: value },
    }));
  }

  function applyGenerateTemplate(templateId: string) {
    const template = templates.find((item) => item.id === templateId);
    setGenerateError("");
    setNormalizedGenerateForm((current) => {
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

  async function openReplacementTemplate(
    document: DocumentItem,
    options?: { isCancelled?: () => boolean; onCompleted?: () => void },
  ) {
    const isCancelled = options?.isCancelled;
    const template = templateForDocument(templates, document);
    if (!template || !document.patient_id) {
      if (!isCancelled?.()) {
        setNotice(t.documents_not_linked_template);
        options?.onCompleted?.();
      }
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
      await runWithErrorHandling(
        async () => {
          const response = await runDocumentTextExtraction(document.id);
          if (isCancelled?.()) return;
          setTextExtraction(response);
          extractedText = response.extracted_text;
        },
        (nextError) => {
          if (isCancelled?.()) return;
          setTextExtractionError(
            nextError instanceof Error
              ? nextError.message
              : t.documents_failed_extract,
          );
        },
        () => {
          setTextExtractionBusy(false);
        },
      );
    }
    if (isCancelled?.()) return;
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
    options?.onCompleted?.();
  }

  const openReplacementTemplateRef = useRef(openReplacementTemplate);
  useEffect(() => {
    openReplacementTemplateRef.current = openReplacementTemplate;
  });

  const requestedNewVersion = searchParams.get("new_version") === "1";
  const newVersionOpened = useRef("");
  useEffect(() => {
    if (!requestedNewVersion || !canManage || !detail || !currentDetailTemplate) return;
    if (newVersionOpened.current === detail.id) return;
    if (!detail.is_latest_version || detail.status === "archived") return;
    let cancelled = false;
    let completed = false;
    const documentToOpen = detail;
    newVersionOpened.current = documentToOpen.id;
    queueMicrotask(() => {
      if (cancelled) return;
      void openReplacementTemplateRef.current(documentToOpen, {
        isCancelled: () => cancelled,
        onCompleted: () => {
          completed = true;
        },
      });
    });
    return () => {
      cancelled = true;
      if (!completed && newVersionOpened.current === documentToOpen.id) {
        newVersionOpened.current = "";
      }
    };
  }, [requestedNewVersion, canManage, detail, currentDetailTemplate]);

  async function handleGenerateDocument(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selectedTemplate) {
      setGenerateError(t.documents_choose_template);
      return;
    }
    if (!effectiveGenerateForm.patientId) {
      setGenerateError(t.documents_patient_context_required);
      return;
    }
    if (selectedTemplateRequiresOrder && !effectiveGenerateForm.orderId) {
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
        effectiveGenerateForm.bindings,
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
    await runWithErrorHandling(
      async () => {
        if (
          isConsentChoiceTemplate(selectedTemplate.id) &&
          consentEditor.current &&
          !(await consentEditor.current.commit())
        ) {
          return;
        }
        const response = await generateDocument(
          buildGenerateDocumentPayload({
            template: selectedTemplate,
            form: effectiveGenerateForm,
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
          await runWithErrorHandling(
            async () => {
              const preview = await createDocumentPreviewObjectUrl(response.id);
              replaceDocumentPreview({
                ...preview,
                id: response.id,
                title:
                  response.original_filename ||
                  response.auto_name ||
                  selectedTemplate.label,
              });
            },
            () => undefined,
          );
        }
      },
      (nextError) => {
        setGenerateError(
          formatGenerateDocumentError(nextError, l, lang) ||
            t.documents_failed_generate,
        );
      },
      () => {
        setGenerateBusy(false);
      },
    );
  }

  return {
    templateImportOpen,
    setTemplateImportOpen,
    generateForm: effectiveGenerateForm,
    setGenerateForm: setNormalizedGenerateForm,
    generateOrders,
    generateAppointments,
    generateFrameworkContracts,
    generatePatientBirthDate,
    generateBusy,
    generateError,
    setGenerateError,
    consentEditor,
    selectedTemplate,
    selectedTemplateUsesDesignedRenderer,
    selectedTemplateIsFreeText,
    selectedTemplateBindingFields,
    selectedTemplateNeedsFrameworkContract,
    selectedTemplateRequiresOrder,
    selectedTemplateSupportsOrder,
    selectedTemplateSupportsAppointment,
    orderContextRequiredMessage,
    selectedFrameworkContract,
    generateBlockedByMissingFrameworkContract,
    currentDetailTemplate,
    availableTemplateBlocks,
    displayedGeneratedManualText,
    updateBindingField,
    applyGenerateTemplate,
    openReplacementTemplate,
    handleGenerateDocument,
  };
}
