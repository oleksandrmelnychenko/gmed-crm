import { FilePlus2 } from "lucide-react";
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
} from "react";
import { runWithFinally } from "../../model/async-task";
import { PatientConsentEmbeddedEditor, printsConsentChoice, type ConsentEditorHandle } from "../sections/patient-consent-embedded-editor";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  fetchPatientDocumentContext,
  generateDocument,
  type PatientDocumentProfile,
} from "@/pages/documents/data/document-api";
import {
  childConsentBindingDefaults,
  defaultPayerBindings,
  DOCUMENT_BINDING_FIELDS,
  documentTemplateUsesOrderServices,
  type DocumentRelationSource,
  enhancedDueDiligenceBindingDefaults,
  formatDocumentGenerationError,
  isDesignedAgencyDocumentTemplate,
  isLeadOnlyDocumentTemplate,
  isTemplateForPatientAge,
  patientPartyBindingDefaults,
  payerBindingsForOrder,
  validateEnhancedDueDiligenceBindings,
} from "@/pages/documents/model/document-bindings";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import {
  buildGeneratedDocumentManualTextDraft,
  buildGenerateDocumentAutoName,
  buildGenerateDocumentPayload,
  documentTemplateRequiresOrder,
  documentTemplateSupportsAppointmentContext,
  documentTemplateSupportsOrderContext,
  emptyGenerateForm,
  isFreeTextDocumentTemplate,
  patientDocumentAddresseeLabel,
  patientOptionLabel,
  resolveGeneratedDocumentAccessCategory,
  resolveTemplateLanguage,
} from "@/pages/documents/model/document-model";
import type {
  DocumentTemplate,
  FrameworkContractOption,
  GenerateFormState,
  OrderOption,
  AppointmentOption,
  PatientOption,
  TemplateCatalogResponse,
} from "@/pages/documents/model/types";
import { DocumentTemplateBindingFields } from "@/pages/documents/ui/document-template-binding-fields";

import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

const fieldInputClass =
  "h-9 w-full rounded-lg border border-border bg-field px-3 text-sm text-foreground focus:outline-none focus:ring-2 focus:ring-ring/40";

type PatientDocumentGenerateDialogProps = {
  open: boolean;
  patientId: string | undefined;
  patient?: PatientOption;
  initialTemplateId?: string | null;
  onOpenChange: (open: boolean) => void;
  onGenerated?: (created: { id: string; title: string }) => void;
};

export function PatientDocumentGenerateDialog(props: PatientDocumentGenerateDialogProps) {
  return (
    <PatientDocumentGenerateDialogContent
      key={`${props.open ? "open" : "closed"}:${props.patientId ?? ""}:${props.initialTemplateId ?? ""}`}
      {...props}
    />
  );
}

function PatientDocumentGenerateDialogContent(props: PatientDocumentGenerateDialogProps) {
  const { open, patientId, patient, onOpenChange, onGenerated } = props;
  const initialTemplateId = props.initialTemplateId ?? null;
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);

  const [templatesState, setTemplatesState] = useState<{
    loaded: boolean;
    error: boolean;
    items: DocumentTemplate[];
  }>({ loaded: false, error: false, items: [] });
  const templates = templatesState.items;
  const templatesLoaded = templatesState.loaded;
  const templatesError = templatesState.error;
  const [reloadKey, setReloadKey] = useState(0);
  const [form, setForm] = useState<GenerateFormState>(() =>
    emptyGenerateForm(patientId ?? ""),
  );
  const [contextState, setContextState] = useState<{
    patientId: string;
    orders: OrderOption[];
    appointments: AppointmentOption[];
    frameworkContracts: FrameworkContractOption[] | null;
    patientProfile: PatientDocumentProfile | null;
    relations: DocumentRelationSource[];
  }>({
    patientId: "",
    orders: [],
    appointments: [],
    frameworkContracts: null,
    patientProfile: null,
    relations: [],
  });
  const activeContext = open && patientId && contextState.patientId === patientId ? contextState : null;
  const orders = activeContext?.orders ?? [];
  const appointments = activeContext?.appointments ?? [];
  const frameworkContracts = activeContext?.frameworkContracts ?? null;
  const patientProfile = activeContext?.patientProfile ?? null;
  const relations = activeContext?.relations ?? [];
  const [busy, setBusy] = useState(false);
  const consentEditor = useRef<ConsentEditorHandle>(null);
  const [validationError, setValidationError] = useState("");
  const patientOptions = useMemo(
    () => (patient && patient.id === patientId ? [patient] : []),
    [patient, patientId],
  );

  const templateBindingDefaults = useCallback(
    (
      templateId: string,
      orderId: string,
      profile: PatientDocumentProfile | null,
      patientRelations: DocumentRelationSource[],
    ) => {
      const option = patientOptions[0];
      const childName = option
        ? [option.first_name, option.last_name].filter(Boolean).join(" ")
        : "";
      return {
        ...(templateId === "cost_coverage_declaration" && !orderId
          ? defaultPayerBindings(patientRelations)
          : {}),
        ...childConsentBindingDefaults(
          templateId,
          profile ? { ...profile, name: childName } : { name: childName },
          patientRelations,
        ),
      };
    },
    [patientOptions],
  );

  function buildFormForTemplate(
    template: DocumentTemplate,
    profileOverride?: PatientDocumentProfile | null,
    relationsOverride?: DocumentRelationSource[],
  ) {
    const effectiveProfile =
      profileOverride === undefined ? patientProfile : profileOverride;
    const effectiveRelations =
      relationsOverride === undefined ? relations : relationsOverride;
    const nextForm = emptyGenerateForm(patientId ?? "");
    const nextLanguage = resolveTemplateLanguage(
      patientId ?? "",
      template,
      patientOptions,
    );
    const patientAddressee = patientDocumentAddresseeLabel(
      patientId ?? "",
      patientOptions,
    );
    const formWithTemplate: GenerateFormState = {
      ...nextForm,
      templateId: template.id,
      autoName: template.default_auto_name,
      status: template.default_status,
      visibility: template.default_visibility,
      language: nextLanguage,
      documentLanguage: nextLanguage,
      accessCategory: resolveGeneratedDocumentAccessCategory(
        template,
        nextForm.accessCategory,
      ),
      addresseePerson: patientAddressee,
      bindings: {
        ...patientPartyBindingDefaults(effectiveProfile),
        ...(template.id === "enhanced_due_diligence"
          ? enhancedDueDiligenceBindingDefaults()
          : {}),
        ...templateBindingDefaults(
          template.id,
          "",
          effectiveProfile,
          effectiveRelations,
        ),
      },
    };
    return {
      ...formWithTemplate,
      autoName:
        buildGenerateDocumentAutoName({
          template,
          form: formWithTemplate,
          patients: patientOptions,
        }) || template.default_auto_name,
    };
  }

  const buildFormForTemplateRef = useRef(buildFormForTemplate);
  const templateBindingDefaultsRef = useRef(templateBindingDefaults);
  const langRef = useRef(lang);
  useEffect(() => {
    buildFormForTemplateRef.current = buildFormForTemplate;
    templateBindingDefaultsRef.current = templateBindingDefaults;
    langRef.current = lang;
  });

  useEffect(() => {
    if (!open || templatesLoaded) return;
    let active = true;
    const controller = new AbortController();
    void apiFetch<TemplateCatalogResponse>("/documents/templates", {
      cacheTtlMs: 300_000,
      ...(reloadKey > 0 ? { forceFresh: true } : {}),
      signal: controller.signal,
    })
      .then((res) => {
        if (!active || controller.signal.aborted) return;
        const filteredTemplates = (res.templates ?? []).filter(
          (template) => !isLeadOnlyDocumentTemplate(template),
        );
        setTemplatesState({ loaded: true, error: false, items: filteredTemplates });
        if (initialTemplateId) {
          const initialTemplate = filteredTemplates.find((item) => item.id === initialTemplateId);
          if (initialTemplate) {
            setForm((current) =>
              current.templateId ? current : buildFormForTemplateRef.current(initialTemplate),
            );
          }
        }
      })
      .catch(() => {
        if (!active || controller.signal.aborted) return;
        setTemplatesState((current) => ({ ...current, error: true }));
        toast.error(
          langRef.current === "de"
            ? "Vorlagen konnten nicht geladen werden"
            : "Не удалось загрузить шаблоны",
        );
      });
    return () => {
      active = false;
      controller.abort();
    };
  }, [initialTemplateId, open, reloadKey, templatesLoaded]);

  useEffect(() => {
    if (!open || !patientId) return;
    let active = true;
    void fetchPatientDocumentContext(patientId).then((context) => {
      if (!active) return;
      setContextState({
        patientId,
        orders: context.orders,
        appointments: context.appointments,
        frameworkContracts: context.frameworkContracts,
        patientProfile: context.profile,
        relations: context.relations,
      });
      setForm((current) => ({
        ...current,
        bindings: {
          ...patientPartyBindingDefaults(context.profile),
          ...templateBindingDefaultsRef.current(
            current.templateId,
            current.orderId,
            context.profile,
            context.relations,
          ),
          ...current.bindings,
        },
      }));
    });
    return () => {
      active = false;
    };
  }, [open, patientId]);

  const selectedTemplate = templates.find((t) => t.id === form.templateId) ?? null;
  const isFreeTextDocument = isFreeTextDocumentTemplate(selectedTemplate?.id);
  const bindingFields = selectedTemplate ? DOCUMENT_BINDING_FIELDS[selectedTemplate.id] ?? [] : [];
  const designedAgencyTemplate = Boolean(
    selectedTemplate &&
      isDesignedAgencyDocumentTemplate(selectedTemplate.id),
  );
  const frameworkContractMissing = Boolean(
    selectedTemplate?.id === "framework_contract" &&
      frameworkContracts !== null &&
      frameworkContracts.length === 0,
  );
  const selectedTemplateRequiresOrder = documentTemplateRequiresOrder(
    selectedTemplate?.id,
  );
  const selectedTemplateSupportsOrder = documentTemplateSupportsOrderContext(
    selectedTemplate?.id,
  );
  const selectedTemplateSupportsAppointment =
    documentTemplateSupportsAppointmentContext(selectedTemplate?.id);
  const orderContextRequiredMessage = tx(
    "Выберите заказ для создания этого документа.",
    "Wählen Sie einen Auftrag aus, um dieses Dokument zu erstellen.",
  );
  const patientLabel = patientOptions[0] ? patientOptionLabel(patientOptions[0]) : "";
  const patientAddressee = patientDocumentAddresseeLabel(
    patientId ?? "",
    patientOptions,
  );
  const generatedManualTextDraft = selectedTemplate
    ? buildGeneratedDocumentManualTextDraft({
        template: selectedTemplate,
        form,
        patientLabel,
        patientAddressee,
        patientGender: patientProfile?.gender,
        availableTemplateBlocks: [],
        lang,
        labels: {
          documentDate: tx("Дата документа", "Dokumentdatum"),
          sourceInstitution: tx("Источник: учреждение", "Quelle: Institution"),
          addresseePerson: tx("Адресат: персона", "Adressat: Person"),
          ordersPatient: tx("Пациент", "Patient"),
          ordersTitle: tx("Заказ", "Auftrag"),
          appointmentsTitle: tx("Приём", "Termin"),
          sectionBindings: tx("Поля шаблона", "Vorlagenfelder"),
          textBlocks: tx("Текстовые блоки", "Textbausteine"),
        },
      })
    : "";
  const displayedGeneratedManualText = form.manualTextDirty
    ? form.manualText
    : generatedManualTextDraft;

  function selectTemplate(id: string) {
    setValidationError("");
    const template = templates.find((t) => t.id === id);
    const nextForm = emptyGenerateForm(patientId ?? "");
    if (!template) {
      setForm({ ...nextForm, templateId: id });
      return;
    }
    setForm(buildFormForTemplate(template));
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selectedTemplate || !patientId || busy) return;
    if (selectedTemplateRequiresOrder && !form.orderId) {
      setValidationError(orderContextRequiredMessage);
      return;
    }
    if (isFreeTextDocument && !displayedGeneratedManualText.trim()) {
      setValidationError(
        tx(
          "Введите текст документа.",
          "Geben Sie den Dokumenttext ein.",
        ),
      );
      return;
    }
    if (selectedTemplate.id === "enhanced_due_diligence") {
      const amlError = validateEnhancedDueDiligenceBindings(form.bindings, lang);
      if (amlError) {
        setValidationError(amlError);
        return;
      }
    }
    const editorToCommit = printsConsentChoice(selectedTemplate.id)
      ? consentEditor.current
      : null;
    const generatePayload = buildGenerateDocumentPayload({
      template: selectedTemplate,
      form,
      patients: patientOptions,
      displayedManualText: displayedGeneratedManualText,
    });
    setValidationError("");
    setBusy(true);
    await runWithFinally(
      async () => {
        if (editorToCommit) {
          let committed: boolean;
          try {
            committed = await editorToCommit.commit();
          } catch (error) {
            toast.error(formatDocumentGenerationError(error, lang));
            return;
          }
          if (!committed) return;
        }
        let response: Awaited<ReturnType<typeof generateDocument>>;
        try {
          response = await generateDocument(generatePayload);
        } catch (error) {
          toast.error(formatDocumentGenerationError(error, lang));
          return;
        }
        toast.success(
          tx(
            `Документ создан: ${response.auto_name}`,
            `Dokument erstellt: ${response.auto_name}`,
          ),
        );
        onGenerated?.({
          id: response.id,
          title: response.original_filename || response.auto_name || selectedTemplate.label,
        });
        onOpenChange(false);
      },
      () => {
        setBusy(false);
      },
    );
  }

  const availableTemplates = useMemo(() => {
    const today = appDateKey();
    return templates.filter(
      (template) =>
        template.id === form.templateId ||
        isTemplateForPatientAge(template.id, patientProfile?.birth_date, today),
    );
  }, [form.templateId, patientProfile?.birth_date, templates]);

  return (
    <PatientSheetScaffold
      icon={FilePlus2}
      open={open}
      onOpenChange={onOpenChange}
      width="form-heavy"
      onSubmit={handleSubmit}
      title={
        initialTemplateId && isFreeTextDocumentTemplate(initialTemplateId)
          ? tx("Создать документ", "Dokument erstellen")
          : tx("Сгенерировать из шаблона", "Aus Vorlage generieren")
      }
      description={tx(
        "Документ создаётся для этого пациента и появится в списке.",
        "Das Dokument wird für diesen Patienten erstellt und erscheint in der Liste.",
      )}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" className="h-9 rounded-lg" onClick={() => onOpenChange(false)}>
            {tx("Отмена", "Abbrechen")}
          </Button>
          <Button
            type="submit"
            className="h-9 rounded-lg"
            disabled={
              busy ||
              !selectedTemplate ||
              !patientId ||
              frameworkContractMissing ||
              (isFreeTextDocument && !displayedGeneratedManualText.trim())
            }
          >
            {busy
              ? tx("Создаётся…", "Wird erstellt…")
              : isFreeTextDocument
                ? tx("Создать", "Erstellen")
                : tx("Сгенерировать", "Erstellen")}
          </Button>
        </div>
      }
    >
      <label className="block">
        <span className="mb-1 block text-[11px] font-medium text-muted-foreground">
          {tx("Шаблон", "Vorlage")}
        </span>
        <NativeComboboxSelect
          value={form.templateId}
          className={fieldInputClass}
          onChange={(e) => selectTemplate(e.target.value)}
        >
          <option value="">
            {templatesError
              ? tx("Ошибка загрузки", "Ladefehler")
              : templatesLoaded
                ? tx("Выберите шаблон", "Vorlage wählen")
                : tx("Загрузка…", "Laden…")}
          </option>
          {availableTemplates.map((template) => (
            <option key={template.id} value={template.id}>
              {template.provider_name ? `${template.label} · ${template.provider_name}` : template.label}
            </option>
          ))}
        </NativeComboboxSelect>
        {templatesError ? (
          <p className="mt-1 text-[11px] text-destructive">
            {tx("Не удалось загрузить шаблоны.", "Vorlagen konnten nicht geladen werden.")}{" "}
            <button
              type="button"
              className="font-medium underline underline-offset-2"
              onClick={() => setReloadKey((key) => key + 1)}
            >
              {tx("Повторить", "Erneut versuchen")}
            </button>
          </p>
        ) : null}
      </label>

      {selectedTemplate ? (
        <>
          {selectedTemplate.description ? (
            <p className="text-xs text-muted-foreground">{selectedTemplate.description}</p>
          ) : null}

          {isFreeTextDocument ? (
            <label className="block">
              <span className="mb-1 block text-[11px] font-medium text-muted-foreground">
                {tx("Заголовок документа", "Dokumenttitel")}
              </span>
              <Input
                value={form.titleOverride}
                onChange={(event) => {
                  setValidationError("");
                  setForm((current) => ({
                    ...current,
                    titleOverride: event.target.value,
                  }));
                }}
                className={fieldInputClass}
                placeholder={tx("Введите заголовок", "Titel eingeben")}
              />
            </label>
          ) : null}

          <div className="grid gap-3 md:grid-cols-2">
            <label className="block">
              <span className="mb-1 block text-[11px] font-medium text-muted-foreground">
                {tx("Язык", "Sprache")}
              </span>
              <NativeComboboxSelect
                value={form.language}
                className={fieldInputClass}
                onChange={(e) =>
                  setForm((current) => ({
                    ...current,
                    language: e.target.value,
                    documentLanguage: e.target.value,
                    manualText: "",
                    manualTextDirty: false,
                  }))
                }
              >
                {(selectedTemplate.supported_languages.length > 0
                  ? selectedTemplate.supported_languages
                  : ["de"]
                ).map((code) => (
                  <option key={code} value={code}>
                    {code.toUpperCase()}
                  </option>
                ))}
              </NativeComboboxSelect>
            </label>

            <label className="block">
              <span className="mb-1 block text-[11px] font-medium text-muted-foreground">
                {tx("Название файла", "Dateiname")}
              </span>
              <Input
                value={form.autoName}
                onChange={(e) =>
                  setForm((current) => ({ ...current, autoName: e.target.value }))
                }
                className={fieldInputClass}
                placeholder={selectedTemplate.default_auto_name}
              />
            </label>
          </div>

          {selectedTemplateSupportsOrder ||
          selectedTemplateSupportsAppointment ||
          frameworkContractMissing ? (
            <div className="grid gap-3 border-y border-border py-4 md:grid-cols-2">
              {selectedTemplateSupportsOrder ? (
              <label className="block">
                <span className="mb-1 block text-[11px] font-medium text-muted-foreground">
                  {tx("Заказ", "Auftrag")}
                  {selectedTemplateRequiresOrder ? (
                    <span className="ml-1 text-rose-600">*</span>
                  ) : null}
                </span>
                <NativeComboboxSelect
                  value={form.orderId}
                  className={fieldInputClass}
                  aria-invalid={
                    selectedTemplateRequiresOrder && !form.orderId && Boolean(validationError)
                  }
                  onChange={(event) => {
                    const orderId = event.target.value;
                    setValidationError("");
                    setForm((current) => {
                      const bindings = orderId
                        ? {
                            ...current.bindings,
                            service_lines_text: "",
                            estimate_total: "",
                          }
                        : current.bindings;
                      return {
                        ...current,
                        orderId,
                        bindings:
                          current.templateId === "cost_coverage_declaration"
                            ? payerBindingsForOrder(bindings, orderId, relations)
                            : bindings,
                      };
                    });
                  }}
                >
                  <option value="" disabled={selectedTemplateRequiresOrder}>
                    {selectedTemplateRequiresOrder
                      ? tx("Выберите заказ", "Auftrag auswählen")
                      : tx("Без привязки к заказу", "Ohne Auftragsbezug")}
                  </option>
                  {orders.map((order) => (
                    <option key={order.id} value={order.id}>
                      {order.order_number}
                    </option>
                  ))}
                </NativeComboboxSelect>
                {selectedTemplateRequiresOrder && !form.orderId && validationError ? (
                  <p className="mt-1 text-xs text-destructive">{validationError}</p>
                ) : null}
              </label>
              ) : null}
              {selectedTemplateSupportsAppointment ? (
              <label className="block">
                <span className="mb-1 block text-[11px] font-medium text-muted-foreground">
                  {tx("Приём", "Termin")}
                </span>
                <NativeComboboxSelect
                  value={form.appointmentId}
                  className={fieldInputClass}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      appointmentId: event.target.value,
                    }))
                  }
                >
                  <option value="">
                    {tx("Без привязки к приёму", "Ohne Terminbezug")}
                  </option>
                  {appointments.map((appointment) => (
                    <option key={appointment.id} value={appointment.id}>
                      {appointment.title} · {formatAppDate(appointment.date) || appointment.date}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </label>
              ) : null}
              {frameworkContractMissing ? (
                <p className="text-xs text-destructive md:col-span-2">
                  {tx(
                    "Сначала создайте рамочный договор для пациента.",
                    "Erstellen Sie zuerst einen Rahmenvertrag für den Patienten.",
                  )}
                </p>
              ) : null}
            </div>
          ) : null}

          {selectedTemplate && printsConsentChoice(selectedTemplate.id) && patientId ? (
            <PatientConsentEmbeddedEditor key={patientId} patientId={patientId} handle={consentEditor} />
          ) : null}

          {bindingFields.length > 0 ? (
            <div className="rounded-lg border border-border/60 p-4">
              <DocumentTemplateBindingFields
                fields={bindingFields}
                bindings={form.bindings}
                lang={lang}
                templateId={selectedTemplate.id}
                patientId={patientId}
                useOrderServices={documentTemplateUsesOrderServices(selectedTemplate.id, form.orderId)}
                onChange={(key, value) => {
                  setValidationError("");
                  setForm((current) => ({
                    ...current,
                    manualText: "",
                    manualTextDirty: false,
                    bindings: {
                      ...current.bindings,
                      [key]: value,
                    },
                  }));
                }}
              />
              {selectedTemplate.id === "enhanced_due_diligence" && validationError ? (
                <p className="mt-3 text-xs text-destructive">{validationError}</p>
              ) : null}
            </div>
          ) : null}

          {!designedAgencyTemplate ? (
            <div className="space-y-2">
              <div className="flex items-center justify-between gap-3">
                <span className="text-[11px] font-medium text-muted-foreground">
                  {isFreeTextDocument
                    ? tx("Текст документа", "Dokumenttext")
                    : tx("Финальный текст PDF", "Finaler PDF-Text")}
                </span>
                {!isFreeTextDocument ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-8 rounded-lg"
                    disabled={!form.manualTextDirty}
                    onClick={() =>
                      setForm((current) => ({
                        ...current,
                        manualText: "",
                        manualTextDirty: false,
                      }))
                    }
                  >
                    {tx("Вернуть текст шаблона", "Vorlagentext wiederherstellen")}
                  </Button>
                ) : null}
              </div>
              <textarea
                value={displayedGeneratedManualText}
                aria-invalid={isFreeTextDocument && Boolean(validationError)}
                placeholder={
                  isFreeTextDocument
                    ? tx(
                        "Введите индивидуальный текст документа…",
                        "Individuellen Dokumenttext eingeben…",
                      )
                    : undefined
                }
                onChange={(e) => {
                  setValidationError("");
                  setForm((current) => ({
                    ...current,
                    manualText: e.target.value,
                    manualTextDirty: true,
                  }));
                }}
                className={cn(
                  fieldInputClass,
                  "min-h-[220px] py-2 leading-relaxed",
                )}
              />
              {isFreeTextDocument && validationError ? (
                <p className="text-xs text-destructive">{validationError}</p>
              ) : null}
            </div>
          ) : null}
        </>
      ) : null}
    </PatientSheetScaffold>
  );
}
