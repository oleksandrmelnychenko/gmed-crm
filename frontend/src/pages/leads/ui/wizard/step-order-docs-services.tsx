import type { ReactNode } from "react";
import {
  BanknoteArrowUp,
  CalendarDays,
  Check,
  ChevronDown,
  CircleAlert,
  Clock3,
  Eye,
  FileText,
  Info,
  ListPlus,
  LoaderCircle,
  MessageSquareText,
  Plus,
  ReceiptText,
  RefreshCw,
  Rows3,
  Stethoscope,
  Trash2,
  X,
} from "lucide-react";

import {
  CountBadge,
  checkboxClass,
  inputClass,
  selectClass,
  tokens,
} from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { agencyCatalogItemName } from "@/lib/agency-service-labels";
import { parseBerlinLocalInput } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyLabel, formatMoneyRange, moneyInputText, toCents } from "@/lib/money";
import { paymentStatusLabel } from "@/lib/payment-status";
import { specializationIcons } from "@/lib/specialization-icons";
import { cn } from "@/lib/utils";
import { listAgencyServicePriceChoices } from "@/pages/contracts/model/contracts-model";
import type { AgencyServiceItem, QuoteItem } from "@/pages/contracts/model/types";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { usePositionTaxProfiles } from "@/pages/orders/data/use-position-tax-profiles";
import type { CostEstimateWorkTypeStatus } from "@/pages/orders/model/cost-estimate-work-types";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import {
  money,
  serviceBillingUnitLabel,
  servicePriceOptionValue,
} from "@/pages/orders/model/order-service-presentation";
import type { OrderSummary } from "@/pages/orders/model/types";
import { OrderCatalogServicesTable } from "@/pages/orders/ui/order-catalog-services-table";
import { SelectedWorkTypesSummary, workTypeDurationLabel } from "@/pages/orders/ui/order-work-types-summary";
import { servicesText } from "@/pages/patient-lead/lead-request-services-text";
import type { SpecializationItem } from "@/pages/providers/model/types";
import type { SpecializationWorkType } from "@/pages/specializations/data/specialization-work-types-api";

import type { EstimateConfirmationStep } from "../../model/estimate-confirmation";
import {
  localDeadline,
  specializationValue,
  validLine,
} from "../../model/lead-wizard-commercial-helpers";
import { serviceNeedLabel } from "../../model/lead-wizard-helpers";
import {
  COST_ESTIMATE_WORK_TYPES_ID,
  ESTIMATED_OUTLAYS_DESCRIPTION,
  ORDER_COST_ESTIMATE_DOCUMENT_ID,
  ORDER_DATE_FROM_ID,
  ORDER_DATE_TO_ID,
  ORDER_SERVICE_SELECT_ID,
  PREPAYMENT_AMOUNT_ID,
  QUOTE_SECTION_ID,
  SERVICE_SPECIALTIES_ID,
  WIZARD_DOCUMENT_SECTION_CLASS,
  type CommercialDocumentKind,
  type CommercialFlagsPatch,
  type CostEstimateAdditionalLanguage,
  type Draft,
  type Tx,
  type ValidationIssue,
} from "../../model/lead-wizard-types";
import { validMoneyInput, wizardMoneyForApi } from "../../model/lead-wizard.model";
import { useLeadLabels } from "../../model/leads-model";
import { LeadQuestionnaireFacts } from "../lead-questionnaire-facts";
import { Field, Section, ToggleRow } from "./wizard-form-controls";

export type StepOrderDocsServicesProps = {
  leadId: string | null;
  draft: Draft;
  leadConverted: boolean;
  commercialLookupsLoading: boolean;
  busy: string | null;
  isBusy: boolean;
  tx: Tx;
  periodWarningBanner: ReactNode;
  programEndError: string | undefined;
  orderFieldError: (key: string) => string | undefined;
  selectedSpecializationItems: SpecializationItem[];
  selectedSpecializationLabelById: Map<string, string>;
  selectedCostEstimateWorkTypes: SpecializationWorkType[];
  selectedWorkTypeIdSet: ReadonlySet<string>;
  workTypesBySpecialization: Record<string, SpecializationWorkType[]>;
  workTypesLoading: boolean;
  workTypesError: string;
  costEstimateStatus: CostEstimateWorkTypeStatus;
  costEstimateHint: string | null;
  collapsedWorkTypeSpecializationIds: ReadonlySet<string>;
  onToggleCollapseWorkTypeSpecialization: (id: string) => void;
  workTypesExpanded: boolean;
  onToggleWorkTypesExpanded: () => void;
  lines: ServiceLine[];
  orderServiceLines: ServiceLine[];
  orderPositionCount: number;
  estimatedOutlaysLine: ServiceLine | null | undefined;
  agencyServices: AgencyServiceItem[];
  agencyServiceById: Map<string, AgencyServiceItem>;
  positionTaxProfiles: ReturnType<typeof usePositionTaxProfiles>;
  orderServicesEstimate: { net: number; vat: number; gross: number };
  estimate: { net: number; vat: number; gross: number };
  order: OrderSummary | null;
  quote: QuoteItem | null;
  acceptedQuote: QuoteItem | null;
  quoteTotal: number;
  quoteIsCurrent: boolean;
  quoteAndPrepaymentReady: boolean;
  quoteStateLabel: string;
  commercialQuoteError: string;
  persistedPrepayment: number;
  prepayment: boolean;
  prepaymentAmount: string;
  prepaymentDeadline: string;
  prepaymentRemaining: number;
  signedPatient: boolean;
  estimateStep: EstimateConfirmationStep;
  estimateDocument: DocumentItem | null;
  estimateDocumentOutdated: boolean;
  specialtyLabel: (value: string) => string;
  servicePriceChoiceLabel: (price: ReturnType<typeof listAgencyServicePriceChoices>[number]) => string;
  selectedAgencyServicePriceId: (line: ServiceLine, service: AgencyServiceItem) => string;
  resolvedServiceCatalogDescription: (line: ServiceLine) => string;
  renderEstimatePaperSignature: (document: DocumentItem, label: string, size?: "xs" | "sm") => ReactNode;
  onPatch: <K extends keyof Draft>(key: K, value: Draft[K]) => void;
  onOpenValidationIssue: (issue: ValidationIssue) => void;
  onRemoveSpecialization: (value: string) => void;
  onToggleWorkType: (workTypeId: string, selected: boolean) => void;
  onOpenServiceReport: () => void;
  onAddAgencyService: (value: string) => void;
  onAddEstimatedOutlays: () => void;
  onUpdateLine: (lineId: string, patch: Partial<ServiceLine>) => void;
  onApplyAgencyServicePrice: (lineId: string, service: AgencyServiceItem, priceId: string) => void;
  onRequestDeleteServiceLine: (line: ServiceLine) => void;
  onClearCommercialSaveFeedback: () => void;
  onCreateOrAcceptQuote: (accept: boolean) => void;
  onPrepaymentChange: (checked: boolean) => void;
  onPrepaymentAmountChange: (value: string) => void;
  onPrepaymentDeadlineChange: (value: string) => void;
  onSaveFlags: (
    patch: CommercialFlagsPatch,
    rollback: CommercialFlagsPatch,
    options?: { background?: boolean },
  ) => void;
  onGenerateCommercialDocument: (templateId: CommercialDocumentKind) => void;
};

export function StepOrderDocsServices({
  leadId,
  draft,
  leadConverted,
  commercialLookupsLoading,
  busy,
  isBusy,
  tx,
  periodWarningBanner,
  programEndError,
  orderFieldError,
  selectedSpecializationItems,
  selectedSpecializationLabelById,
  selectedCostEstimateWorkTypes,
  selectedWorkTypeIdSet,
  workTypesBySpecialization,
  workTypesLoading,
  workTypesError,
  costEstimateStatus,
  costEstimateHint,
  collapsedWorkTypeSpecializationIds,
  onToggleCollapseWorkTypeSpecialization,
  workTypesExpanded,
  onToggleWorkTypesExpanded,
  lines,
  orderServiceLines,
  orderPositionCount,
  estimatedOutlaysLine,
  agencyServices,
  agencyServiceById,
  positionTaxProfiles,
  orderServicesEstimate,
  estimate,
  order,
  quote,
  acceptedQuote,
  quoteTotal,
  quoteIsCurrent,
  quoteAndPrepaymentReady,
  quoteStateLabel,
  commercialQuoteError,
  persistedPrepayment,
  prepayment,
  prepaymentAmount,
  prepaymentDeadline,
  prepaymentRemaining,
  signedPatient,
  estimateStep,
  estimateDocument,
  estimateDocumentOutdated,
  specialtyLabel,
  servicePriceChoiceLabel,
  selectedAgencyServicePriceId,
  resolvedServiceCatalogDescription,
  renderEstimatePaperSignature,
  onPatch,
  onOpenValidationIssue,
  onRemoveSpecialization,
  onToggleWorkType,
  onOpenServiceReport,
  onAddAgencyService,
  onAddEstimatedOutlays,
  onUpdateLine,
  onApplyAgencyServicePrice,
  onRequestDeleteServiceLine,
  onClearCommercialSaveFeedback,
  onCreateOrAcceptQuote,
  onPrepaymentChange,
  onPrepaymentAmountChange,
  onPrepaymentDeadlineChange,
  onSaveFlags,
  onGenerateCommercialDocument,
}: StepOrderDocsServicesProps) {
  const { lang, t } = useLang();
  const { knownLeadProgramServiceLabel } = useLeadLabels();
  const serviceWording = servicesText(lang === "de" ? "de" : "ru");

  return (
    <fieldset disabled={leadConverted} className="m-0 min-w-0 space-y-2.5 border-0 p-0">
      {commercialLookupsLoading ? (
        <div
          role="status"
          className={cn("flex items-center gap-2 rounded-lg px-3 py-2 text-xs text-muted-foreground", tokens.surface.mutedCard)}
        >
          <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
          {tx("Загружаются каталоги специализаций и услуг…", "Fachrichtungs- und Leistungskataloge werden geladen…")}
        </div>
      ) : null}
      <Section
        icon={CalendarDays}
        className={WIZARD_DOCUMENT_SECTION_CLASS}
        title={tx("Период программы", "Programmzeitraum")}
      >
        <div className="wizard-short-grid wizard-program-period grid gap-x-3 gap-y-2 sm:grid-cols-2">
          <Field
            label={serviceWording.period}
            required={Boolean(draft.programDateTo)}
            error={orderFieldError("program-date-from")}
            errorId={`${ORDER_DATE_FROM_ID}-error`}
          >
            <Input
              id={ORDER_DATE_FROM_ID}
              name="program_date_from"
              type="date"
              required={Boolean(draft.programDateTo)}
              aria-invalid={Boolean(orderFieldError("program-date-from"))}
              aria-describedby={orderFieldError("program-date-from") ? `${ORDER_DATE_FROM_ID}-error` : undefined}
              className={inputClass}
              value={draft.programDateFrom}
              onChange={(event) => onPatch("programDateFrom", event.target.value)}
            />
          </Field>
          <Field
            label={tx("Окончание программы", "Programmende")}
            required={Boolean(draft.programDateFrom)}
            error={programEndError}
            errorId={`${ORDER_DATE_TO_ID}-error`}
          >
            <Input
              id={ORDER_DATE_TO_ID}
              name="program_date_to"
              type="date"
              required={Boolean(draft.programDateFrom)}
              aria-invalid={Boolean(programEndError)}
              aria-describedby={programEndError ? `${ORDER_DATE_TO_ID}-error` : undefined}
              className={inputClass}
              value={draft.programDateTo}
              onChange={(event) => onPatch("programDateTo", event.target.value)}
            />
          </Field>
        </div>
        {periodWarningBanner ? <div className="mt-2">{periodWarningBanner}</div> : null}
      </Section>

      <div id={COST_ESTIMATE_WORK_TYPES_ID} tabIndex={-1} className="wizard-work-types focus:outline-none">
        <Section
          icon={Stethoscope}
          className={WIZARD_DOCUMENT_SECTION_CLASS}
          title={tx("Медицинские виды работ и языки расчёта", "Medizinische Leistungsarten & Kalkulationssprachen")}
          accessory={(
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-7 text-xs text-muted-foreground hover:text-foreground"
              onClick={() => onOpenValidationIssue({
                key: "specialties",
                step: "request",
                message: "",
                fieldId: SERVICE_SPECIALTIES_ID,
              })}
            >
              {draft.specialties.length > 0
                ? tx("Изменить специализации", "Fachrichtungen ändern")
                : tx("Выбрать специализацию", "Fachrichtung wählen")}
            </Button>
          )}
        >
          {draft.specialties.length === 0 ? (
            <StatusChip tone="warning" className="wizard-notice w-fit max-w-full items-start rounded-lg px-2.5 py-1.5" data-testid="lead-order-work-types-needs-specialty">
              <CircleAlert aria-hidden="true" className="mt-[3px]" />
              <span className="min-w-0 leading-5">
                {tx(
                  "Сначала выберите специализацию на шаге «Обращение» — от неё зависят виды работ для предварительного расчёта.",
                  "Bitte zuerst im Schritt „Anliegen“ eine Fachrichtung wählen – davon hängen die Leistungsarten ab.",
                )}
                <button
                  type="button"
                  className="ml-2 rounded-sm font-medium underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                  onClick={() => onOpenValidationIssue({
                    key: "specialties",
                    step: "request",
                    message: tx("Выберите хотя бы одну специализацию", "Mindestens eine Fachrichtung auswählen"),
                    fieldId: SERVICE_SPECIALTIES_ID,
                  })}
                >
                  {tx("К специализации", "Zur Fachrichtung")}
                </button>
              </span>
            </StatusChip>
          ) : (
            <>
              <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-y border-border/60 py-2">
                <p className="font-mono text-xs font-medium text-muted-foreground">
                  {tx("Языки документа", "Dokumentsprachen")}
                </p>
                <div className="flex flex-wrap gap-x-4 gap-y-2">
                  <label className="flex items-center gap-2 text-sm font-medium text-foreground">
                    <input type="checkbox" checked disabled className={checkboxClass} />
                    Deutsch
                  </label>
                  {([
                    { code: "ru", label: "Русский" },
                    { code: "en", label: "English" },
                    { code: "es", label: "Español" },
                  ] satisfies Array<{
                    code: Exclude<CostEstimateAdditionalLanguage, "">;
                    label: string;
                  }>).map((languageOption) => (
                    <label
                      key={languageOption.code}
                      className="flex cursor-pointer items-center gap-2 text-sm text-foreground"
                    >
                      <input
                        type="checkbox"
                        name="cost_estimate_additional_language"
                        checked={draft.costEstimateAdditionalLanguage === languageOption.code}
                        onChange={(event) =>
                          onPatch(
                            "costEstimateAdditionalLanguage",
                            event.target.checked ? languageOption.code : "",
                          )
                        }
                        className={checkboxClass}
                      />
                      {languageOption.label}
                    </label>
                  ))}
                </div>
              </div>
              {selectedSpecializationItems.length > 0 ? (
                <div className="pt-1">
                  <div className="mb-2 flex items-center justify-between gap-3">
                    <div className="flex flex-wrap items-center gap-2">
                      <p className="font-mono text-xs font-semibold text-foreground">
                        {tx("Виды работ", "Leistungsarten")}
                      </p>
                      {selectedCostEstimateWorkTypes.length > 0 ? (
                        <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
                          <span>{tx("Выбрано:", "Ausgewählt:")}</span>
                          <span className="inline-flex min-w-5 items-center justify-center rounded-full border border-border bg-muted/40 px-1.5 font-mono tabular-nums text-foreground">
                            {selectedCostEstimateWorkTypes.length}
                          </span>
                        </p>
                      ) : null}
                    </div>
                    {workTypesLoading ? (
                      <LoaderCircle
                        aria-label={tx("Загрузка видов работ", "Leistungsarten werden geladen")}
                        className="size-3.5 animate-spin text-muted-foreground motion-reduce:animate-none"
                      />
                    ) : null}
                  </div>
                  {workTypesError ? <p className="mb-2 text-xs text-destructive">{workTypesError}</p> : null}
                  {costEstimateStatus === "no_catalog_work_types" && costEstimateHint ? (
                    <StatusChip tone="warning" role="status" className="mb-2 wizard-notice w-fit max-w-full items-start rounded-lg px-2.5 py-1.5">
                      <CircleAlert aria-hidden="true" className="mt-[3px]" />
                      <span className="min-w-0 leading-5">{costEstimateHint}</span>
                    </StatusChip>
                  ) : null}
                  {!workTypesLoading && !workTypesError ? (
                    <div
                      data-testid="lead-wizard-specialization-list"
                      role="region"
                      aria-label={tx("Выбранные специализации и виды работ", "Ausgewählte Fachrichtungen und Leistungsarten")}
                      tabIndex={0}
                      className="max-h-[clamp(16rem,42dvh,26rem)] space-y-2 overflow-y-scroll overscroll-contain pr-1 outline-none [scrollbar-gutter:stable] focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      {selectedSpecializationItems.map((specialization) => {
                        const specialtyIcon = specializationIcons.get(specialization.code);
                        const label = specialtyLabel(specializationValue(specialization));
                        const specializationWorkTypes = workTypesBySpecialization[specialization.id] ?? [];
                        const selectedInSpecialization = specializationWorkTypes.filter((workType) =>
                          selectedWorkTypeIdSet.has(workType.id),
                        ).length;
                        const isExpanded = !collapsedWorkTypeSpecializationIds.has(specialization.id);
                        return (
                          <div
                            key={specialization.id}
                            className="t-acc min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card"
                            data-open={String(isExpanded)}
                          >
                            <div className="flex items-center gap-1 bg-muted/35 px-1.5">
                              <button
                                type="button"
                                className="t-acc-head flex min-w-0 flex-1 items-center gap-2 rounded-lg px-2 py-2 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                                aria-expanded={isExpanded}
                                onClick={() => onToggleCollapseWorkTypeSpecialization(specialization.id)}
                              >
                                <span className="t-acc-chevron flex size-5 shrink-0 items-center justify-center text-muted-foreground">
                                  <ChevronDown aria-hidden="true" className="size-4" />
                                </span>
                                <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1">
                                  {specialtyIcon ? (
                                    <SectionHeading icon={specialtyIcon}>{label}</SectionHeading>
                                  ) : (
                                    <span className="min-w-0 break-words text-[13px] font-semibold leading-5 tracking-tight">{label}</span>
                                  )}
                                  <span className="text-xs text-muted-foreground">
                                    {selectedInSpecialization > 0
                                      ? tx(
                                          `${selectedInSpecialization} из ${specializationWorkTypes.length} выбрано`,
                                          `${selectedInSpecialization} von ${specializationWorkTypes.length} ausgewählt`,
                                        )
                                      : tx(
                                          `${specializationWorkTypes.length} доступно`,
                                          `${specializationWorkTypes.length} verfügbar`,
                                        )}
                                  </span>
                                </span>
                              </button>
                              <div className="shrink-0 border-l border-border/60 pl-1">
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="icon-sm"
                                  className="size-7"
                                  title={tx("Удалить специализацию", "Fachrichtung entfernen")}
                                  aria-label={tx("Удалить специализацию", "Fachrichtung entfernen")}
                                  onClick={() => onRemoveSpecialization(specializationValue(specialization))}
                                >
                                  <X aria-hidden="true" className="size-3.5" />
                                </Button>
                              </div>
                            </div>
                            <div className="t-acc-panel" aria-hidden={!isExpanded}>
                              <div className="t-acc-panel-inner">
                                {specializationWorkTypes.length > 0 ? (
                                  <div className="divide-y divide-border/50 border-t border-border/60">
                                    {specializationWorkTypes.map((workType) => {
                                      const selected = selectedWorkTypeIdSet.has(workType.id);
                                      const durationHours = Math.max(1, workType.duration_hours);
                                      return (
                                        <label
                                          key={workType.id}
                                          className="flex cursor-pointer items-start gap-2 px-3 py-2 transition-colors hover:bg-muted/45 motion-reduce:transition-none"
                                        >
                                          <input
                                            type="checkbox"
                                            name="selected_specialization_work_type_ids"
                                            checked={selected}
                                            onChange={(event) => onToggleWorkType(workType.id, event.target.checked)}
                                            className={cn(checkboxClass, "mt-0.5")}
                                          />
                                          <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1">
                                            <span className={cn(
                                              "min-w-0 flex-1 basis-48 break-words text-sm leading-5",
                                              selected ? "font-medium text-foreground" : "text-foreground/85",
                                            )}>
                                              {lang === "de"
                                                ? workType.name_de || workType.name_en || workType.name_ru || workType.name_es || workType.code
                                                : workType.name_ru || workType.name_de || workType.name_en || workType.name_es || workType.code}
                                            </span>
                                            <span className="flex flex-wrap items-center gap-1.5 text-xs">
                                              <span className="inline-flex items-center rounded-full border border-border bg-muted/40 px-2 py-0.5 font-mono text-muted-foreground">
                                                {workTypeDurationLabel(durationHours, tx)}
                                              </span>
                                              <span className="inline-flex items-center rounded-full border border-border bg-card px-2 py-0.5 font-mono font-medium tabular-nums text-foreground">
                                                {formatMoneyRange(workType.min_price_eur, workType.max_price_eur)}
                                              </span>
                                            </span>
                                          </span>
                                        </label>
                                      );
                                    })}
                                  </div>
                                ) : (
                                  <p className="border-t border-border/60 px-3 py-3 text-xs text-muted-foreground">
                                    {tx("Нет активных видов работ", "Keine aktiven Leistungsarten")}
                                  </p>
                                )}
                              </div>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : null}
                </div>
              ) : null}
            </>
          )}
        </Section>
      </div>

      <Section
        icon={Rows3}
        className={WIZARD_DOCUMENT_SECTION_CLASS}
        title={tx("Позиции заказа", "Auftragspositionen")}
        accessory={(
          <div className="flex items-center gap-2">
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="size-7 rounded-lg"
              disabled={orderPositionCount === 0}
              title={tx("Открыть полный отчёт", "Vollständige Übersicht öffnen")}
              aria-label={tx("Открыть полный отчёт по позициям заказа", "Vollständige Übersicht der Auftragspositionen öffnen")}
              onClick={onOpenServiceReport}
            >
              <Eye aria-hidden="true" className="size-3.5" />
            </Button>
            <CountBadge>{orderPositionCount}</CountBadge>
          </div>
        )}
      >
        {draft.serviceNeeds.length > 0 ? (
          <LeadQuestionnaireFacts
            items={[
              {
                label: tx("Запрос клиента", "Kundenbedarf"),
                value: (
                  <span className="flex items-start gap-2 font-normal text-foreground">
                    <MessageSquareText
                      aria-hidden="true"
                      className="mt-0.5 size-4 shrink-0 text-muted-foreground"
                    />
                    <span className="min-w-0 whitespace-pre-wrap break-words">
                      {draft.serviceNeeds
                        .map((value) =>
                          knownLeadProgramServiceLabel(value, t)
                          ?? serviceNeedLabel(value, tx),
                        )
                        .join(", ")}
                    </span>
                  </span>
                ),
                wide: true,
              },
            ]}
          />
        ) : null}
        {selectedCostEstimateWorkTypes.length > 0 ? (
          <div className="t-acc" data-open={String(workTypesExpanded)}>
            <button
              type="button"
              className="t-acc-head flex w-full items-center justify-between gap-3 rounded-lg px-1 py-1.5 text-left outline-none hover:bg-muted/45 focus-visible:ring-2 focus-visible:ring-ring"
              aria-expanded={workTypesExpanded}
              onClick={onToggleWorkTypesExpanded}
            >
              <SectionHeading icon={Clock3}>{tx("Виды работ и часы", "Leistungsarten und Stunden")}</SectionHeading>
              <span className="flex shrink-0 items-center gap-2">
                <CountBadge>{selectedCostEstimateWorkTypes.length}</CountBadge>
                <span className="t-acc-chevron text-muted-foreground">
                  <ChevronDown aria-hidden="true" className="size-4" />
                </span>
              </span>
            </button>
            <div className="t-acc-panel" aria-hidden={!workTypesExpanded}>
              <div className="t-acc-panel-inner">
                <div className="space-y-2 pt-1">
                  <SelectedWorkTypesSummary
                    workTypes={selectedCostEstimateWorkTypes}
                    specializationLabels={selectedSpecializationLabelById}
                    lang={lang}
                    tx={tx}
                  />
                </div>
              </div>
            </div>
          </div>
        ) : null}
        <div className="space-y-1.5">
          <label
            htmlFor={ORDER_SERVICE_SELECT_ID}
            className="flex items-center gap-2 font-mono text-xs font-semibold text-foreground"
          >
            <SectionHeading icon={ListPlus}>{tx("Добавить услугу из каталога", "Leistung aus dem Katalog hinzufügen")}</SectionHeading>
          </label>
          {draft.specialties.length === 0 ? (
            <StatusChip tone="warning" className="wizard-notice w-fit max-w-full items-start rounded-lg px-2.5 py-1.5" data-testid="lead-order-service-needs-specialty">
              <CircleAlert aria-hidden="true" className="mt-[3px]" />
              <span className="min-w-0 leading-5">
                {tx(
                  "Сначала выберите специализацию: от неё зависят услуги и смета.",
                  "Bitte zuerst eine Fachrichtung auswählen: Leistungen und Kostenvoranschlag hängen davon ab.",
                )}
                <button
                  type="button"
                  className="ml-2 rounded-sm font-medium underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                  onClick={() => onOpenValidationIssue({
                    key: "specialties",
                    step: "request",
                    message: tx("Выберите хотя бы одну специализацию", "Mindestens eine Fachrichtung auswählen"),
                    fieldId: SERVICE_SPECIALTIES_ID,
                  })}
                >
                  {tx("К специализации", "Zur Fachrichtung")}
                </button>
              </span>
            </StatusChip>
          ) : null}
          <NativeComboboxSelect
            id={ORDER_SERVICE_SELECT_ID}
            aria-label={tx("Выбрать услугу из каталога", "Leistung aus dem Katalog auswählen")}
            name="agency_service"
            value=""
            hidePlaceholderOption
            onChange={(event) => onAddAgencyService(event.target.value)}
            className={cn(selectClass, "w-full md:max-w-2xl")}
          >
            <option value="">{tx("Выберите услугу и цену", "Leistung und Preis auswählen")}</option>
            {agencyServices.map((service) => {
              const priceChoices = listAgencyServicePriceChoices(
                service,
                draft.programDateFrom || undefined,
              );
              const alreadySelected = lines.some((line) => line.agencyServiceId === service.id);
              return (
                <optgroup key={service.id} label={agencyCatalogItemName(service, t, lang)} data-variant="pill">
                  {priceChoices.map((price) => (
                    <option
                      key={price.id || `${service.id}-catalog-price`}
                      value={servicePriceOptionValue(service.id, price.id)}
                      data-variant="catalog-price"
                      data-picked={alreadySelected}
                      disabled={
                        alreadySelected
                        || (!price.id && !price.is_effective)
                        || price.currency.toUpperCase() !== "EUR"
                      }
                    >
                      {servicePriceChoiceLabel(price)} / {serviceBillingUnitLabel(service.unit_label, tx)}
                    </option>
                  ))}
                </optgroup>
              );
            })}
          </NativeComboboxSelect>
        </div>
        {orderServiceLines.length > 0 ? (
          <OrderCatalogServicesTable
            lines={orderServiceLines}
            catalogById={agencyServiceById}
            effectiveOn={draft.programDateFrom || undefined}
            lang={lang}
            tx={tx}
            disabled={isBusy}
            describe={resolvedServiceCatalogDescription}
            selectedPriceId={selectedAgencyServicePriceId}
            onQuantityChange={(line, quantity) => { onClearCommercialSaveFeedback(); onUpdateLine(line.id, { quantity }); }}
            onDiscountChange={(line, discount) => { onClearCommercialSaveFeedback(); onUpdateLine(line.id, { discount }); }}
            taxProfiles={positionTaxProfiles}
            onTaxProfileChange={(line, profile) => {
              onClearCommercialSaveFeedback();
              onUpdateLine(line.id, profile
                ? { taxProfileId: profile.id, taxProfileName: profile.name, vat: String(Number(profile.vat_rate)) }
                : { taxProfileId: null, taxProfileName: null });
            }}
            onPriceChange={(line, service, priceId) => onApplyAgencyServicePrice(line.id, service, priceId)}
            onDelete={onRequestDeleteServiceLine}
            totals={orderServicesEstimate}
            lineLocked={(line) => line.managedByWizard === false}
          />
        ) : null}
      </Section>

      <div id={QUOTE_SECTION_ID} tabIndex={-1} className="focus:outline-none">
        <Section
          icon={BanknoteArrowUp}
          className={WIZARD_DOCUMENT_SECTION_CLASS}
          title={tx("Смета и предоплата", "Kostenvoranschlag und Vorauszahlung")}
          accessory={(
            <Button
              type="button"
              variant={quote ? "outline" : "default"}
              size="sm"
              className="h-8 rounded-lg"
              disabled={isBusy || !lines.some(validLine)}
              title={quote
                ? tx("Обновить смету по текущим услугам и ценам", "Kostenvoranschlag mit aktuellen Leistungen und Preisen aktualisieren")
                : tx("Сформировать смету по текущим услугам и ценам", "Kostenvoranschlag aus aktuellen Leistungen und Preisen erstellen")}
              onClick={() => onCreateOrAcceptQuote(false)}
            >
              {busy === "quote" ? <LoaderCircle className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
              {quote ? tx("Пересчитать", "Neu berechnen") : tx("Сформировать смету", "Kostenvoranschlag erstellen")}
            </Button>
          )}
        >
          <div className="max-w-5xl border-b border-border/60 pb-2">
            {estimatedOutlaysLine ? (
              <div className="flex flex-wrap items-end gap-x-3 gap-y-2">
                <Field
                  className="w-full min-w-0 sm:w-56"
                  label={tx("Предполагаемые расходы", ESTIMATED_OUTLAYS_DESCRIPTION)}
                >
                  <div className="relative">
                    <Input
                      id="lead-wizard-estimated-outlays"
                      aria-label={tx("Предполагаемые расходы", ESTIMATED_OUTLAYS_DESCRIPTION)}
                      className={cn(inputClass, "h-9 bg-card pr-10 font-mono tabular-nums text-foreground")}
                      inputMode="decimal"
                      min="0"
                      step="0.01"
                      value={estimatedOutlaysLine.price}
                      onChange={(event) => {
                        onClearCommercialSaveFeedback();
                        onUpdateLine(estimatedOutlaysLine.id, { price: event.target.value });
                      }}
                      disabled={isBusy}
                      placeholder="0.00"
                      aria-invalid={!validMoneyInput(String(estimatedOutlaysLine.price ?? "")) || undefined}
                    />
                    <span className="pointer-events-none absolute inset-y-0 right-3 flex items-center font-mono text-xs text-muted-foreground">
                      €
                    </span>
                  </div>
                  {!validMoneyInput(String(estimatedOutlaysLine.price ?? "")) ? (
                    <p className="mt-1 text-xs text-destructive" data-testid="lead-wizard-estimated-outlays-invalid">
                      {tx("Введите сумму без разделителя тысяч, например 1234,56", "Betrag ohne Tausendertrennzeichen eingeben, z. B. 1234,56")}
                    </p>
                  ) : null}
                </Field>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-9 text-destructive hover:bg-destructive/10 hover:text-destructive"
                  disabled={isBusy}
                  title={tx("Удалить предполагаемые расходы", "Voraussichtliche Auslagen entfernen")}
                  aria-label={tx("Удалить предполагаемые расходы", "Voraussichtliche Auslagen entfernen")}
                  onClick={() => onRequestDeleteServiceLine(estimatedOutlaysLine)}
                >
                  <Trash2 aria-hidden="true" className="size-4" />
                </Button>
                {signedPatient ? (
                  <StatusChip tone="neutral" className="mb-0.5 max-w-full whitespace-normal">
                    <Info aria-hidden="true" />
                    <span>
                      {tx(
                        "Заказ уже подписан клиентом: изменение суммы сбросит подпись клиента и подтверждение GMED.",
                        "Der Kunde hat den Auftrag bereits unterschrieben: Eine Änderung des Betrags setzt die Unterschrift des Kunden und die Bestätigung durch GMED zurück.",
                      )}
                    </span>
                  </StatusChip>
                ) : null}
              </div>
            ) : (
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={isBusy || !leadId}
                onClick={onAddEstimatedOutlays}
              >
                <Plus aria-hidden="true" className="size-3.5" />
                {tx("Добавить предполагаемые расходы", "Voraussichtliche Auslagen hinzufügen")}
              </Button>
            )}
          </div>
          {quote ? (
            <dl className="grid max-w-5xl grid-cols-2 gap-x-4 gap-y-2 border-b border-border/60 pb-2 lg:grid-cols-4">
              <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                <dt className="font-mono text-xs font-medium text-muted-foreground">{tx("Статус", "Status")}</dt>
                <dd className="text-xs font-medium text-foreground">
                  <StatusChip tone={quote.status === "accepted" ? "success" : quote.status === "sent" ? "info" : quote.status === "rejected" ? "error" : quote.status === "draft" || quote.status === "expired" ? "warning" : "neutral"}>
                    {(
                      {
                        draft: t.revenue_quote_status_draft,
                        sent: t.revenue_quote_status_sent,
                        accepted: t.revenue_quote_status_accepted,
                        rejected: t.revenue_quote_status_rejected,
                        expired: t.revenue_quote_status_expired,
                        superseded: t.revenue_quote_status_superseded,
                      } as Record<string, string>
                    )[quote.status] ?? quote.status}
                  </StatusChip>
                </dd>
              </div>
              <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                <dt className="font-mono text-xs font-medium text-muted-foreground">{tx("Сумма", "Betrag")}</dt>
                <dd className="whitespace-nowrap font-mono text-sm font-semibold tabular-nums text-foreground">
                  {formatMoneyLabel(quoteTotal)}
                </dd>
              </div>
              <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                <dt className="font-mono text-xs font-medium text-muted-foreground">{tx("Предоплата", "Vorauszahlung")}</dt>
                <dd className="whitespace-nowrap font-mono text-sm font-semibold tabular-nums text-foreground">
                  {formatMoneyLabel(persistedPrepayment)}
                </dd>
              </div>
              <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                <dt className="font-mono text-xs font-medium text-muted-foreground">{tx("Остаток", "Restbetrag")}</dt>
                <dd className={cn("whitespace-nowrap font-mono text-sm font-semibold tabular-nums", quoteTotal > persistedPrepayment ? "text-amber-900 dark:text-amber-200" : "text-emerald-800 dark:text-emerald-300")}>
                  {formatMoneyLabel(Math.max(quoteTotal - persistedPrepayment, 0))}
                </dd>
              </div>
            </dl>
          ) : null}

          <div className="max-w-5xl space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <ToggleRow
                checked={prepayment}
                disabled={isBusy}
                onChange={(checked) => {
                  onPrepaymentChange(checked);
                  const nextAmount = checked
                    ? prepaymentAmount || (quote ? moneyInputText(quoteTotal) : "")
                    : prepaymentAmount;
                  if (checked && nextAmount !== prepaymentAmount) {
                    onPrepaymentAmountChange(nextAmount);
                  }
                  const nextAmountForApi = wizardMoneyForApi(nextAmount);
                  onSaveFlags(
                    {
                      prepayment_required: checked,
                      ...(checked && nextAmountForApi ? { prepayment_amount: nextAmountForApi } : {}),
                    },
                    {
                      prepayment_required: prepayment,
                      prepayment_amount: prepaymentAmount,
                    },
                  );
                }}
                label={tx("Требуется предоплата", "Vorauszahlung erforderlich")}
              />
              {prepayment && quote ? (
                <StatusChip tone="warning">
                  <ReceiptText aria-hidden="true" />
                  <span>{tx("Осталось получить", "Noch zu erhalten")}:</span>
                  <span className="font-mono font-semibold tabular-nums">{formatMoneyLabel(prepaymentRemaining, quote.currency)}</span>
                </StatusChip>
              ) : null}
            </div>

            <div className="flex flex-wrap items-end gap-2">
              {prepayment ? (
                <Field className="w-full sm:w-56" label={tx("Необходимая предоплата", "Erforderliche Vorauszahlung")}>
                  <Input
                    id={PREPAYMENT_AMOUNT_ID}
                    className={cn(inputClass, "h-9 bg-card font-mono tabular-nums text-foreground")}
                    inputMode="decimal"
                    min="0.01"
                    max={quote ? quoteTotal : undefined}
                    step="0.01"
                    value={prepaymentAmount}
                    onChange={(event) => onPrepaymentAmountChange(event.target.value)}
                    onBlur={() => {
                      const normalizedAmount = wizardMoneyForApi(prepaymentAmount);
                      if (order?.id && normalizedAmount) {
                        onSaveFlags(
                          { prepayment_amount: normalizedAmount },
                          { prepayment_amount: String(order.prepayment_amount ?? "") },
                          { background: true },
                        );
                      }
                    }}
                    disabled={isBusy}
                    placeholder="0,00"
                  />
                </Field>
              ) : null}
              {prepayment ? (
                <Field className="w-full sm:w-56" label={tx("Внести предоплату до", "Vorauszahlung fällig bis")}>
                  <Input
                    type="datetime-local"
                    id="lead-wizard-prepayment-deadline"
                    aria-label={tx("Внести предоплату до", "Vorauszahlung fällig bis")}
                    value={prepaymentDeadline}
                    className={cn(inputClass, "h-9 bg-card text-foreground")}
                    onChange={(event) => onPrepaymentDeadlineChange(event.target.value)}
                    onBlur={() => {
                      const deadline = prepaymentDeadline ? parseBerlinLocalInput(prepaymentDeadline) : null;
                      if (prepaymentDeadline && !deadline) return;
                      const nextDueAt = deadline?.toISOString() ?? "";
                      if (localDeadline(order?.prepayment_due_at) === prepaymentDeadline) return;
                      onSaveFlags(
                        { prepayment_due_at: nextDueAt },
                        { prepayment_due_at: order?.prepayment_due_at ?? "" },
                        { background: true },
                      );
                    }}
                    disabled={isBusy}
                  />
                </Field>
              ) : null}
              {estimateStep === "confirm_signed" ? (
                <div className="flex w-full items-center sm:w-auto">
                  <Button
                    type="button"
                    size="sm"
                    className="h-8 w-fit"
                    disabled={isBusy || !quote || !quoteIsCurrent || estimateDocumentOutdated}
                    aria-describedby={estimateDocumentOutdated ? "lead-wizard-estimate-outdated" : undefined}
                    onClick={() => onCreateOrAcceptQuote(true)}
                  >
                    {busy === "accept" ? <LoaderCircle className="size-3.5 animate-spin" /> : <Check className="size-3.5" />}
                    {tx("Подтвердить смету", "Kostenvoranschlag annehmen")}
                  </Button>
                </div>
              ) : null}
              {estimateStep === "sign" && estimateDocument ? (
                <div className="flex w-full flex-wrap items-center gap-2 sm:w-auto" data-testid="lead-wizard-estimate-paper-signature">
                  {renderEstimatePaperSignature(estimateDocument, tx("Смета подписана на бумаге", "Kostenvoranschlag auf Papier unterschrieben"))}
                </div>
              ) : null}
            </div>
            {estimateStep === "needs_document" ? (
              <StatusChip data-testid="lead-wizard-estimate-signature-hint" role="status" tone="warning" className="flex w-fit max-w-full items-start whitespace-normal">
                <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" />
                <span>
                  {tx("Сначала создайте документ сметы к заказу.", "Erstellen Sie zuerst den Kostenvoranschlag zum Einzelauftrag.")}
                  <button
                    type="button"
                    className="ml-2 font-medium text-[var(--brand)] underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                    onClick={() => onOpenValidationIssue({
                      key: "order-cost-estimate",
                      step: "order_docs",
                      subtab: "docs",
                      message: "",
                      fieldId: ORDER_COST_ESTIMATE_DOCUMENT_ID,
                    })}
                  >
                    {tx("К комплекту документов", "Zum Dokumentenpaket")}
                  </button>
                </span>
              </StatusChip>
            ) : null}

            {!acceptedQuote && estimateDocumentOutdated ? (
              <div id="lead-wizard-estimate-outdated" className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-amber-200 bg-amber-50 px-3 py-2.5 text-sm leading-6 text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/40 dark:text-amber-200">
                <span className="flex min-w-0 flex-1 basis-80 items-start gap-2"><Info aria-hidden="true" className="mt-1 size-4 shrink-0" /><span>{tx("Документ сметы создан до последнего изменения сумм или предоплаты — создайте новую версию документа.", "Das Dokument des Kostenvoranschlags stammt von vor der letzten Änderung der Beträge oder der Vorauszahlung – erstellen Sie eine neue Version.")}</span></span>
                <Button type="button" variant="default" size="sm" className="h-8 shrink-0" disabled={isBusy || !lines.some(validLine)} data-testid="lead-wizard-estimate-new-version"
                  onClick={() => onGenerateCommercialDocument("order_cost_estimate")}>
                  {busy === "generate-order_cost_estimate" ? <LoaderCircle className="size-3 animate-spin" /> : <FileText className="size-3" />}
                  {tx("Создать новую версию", "Neue Version erstellen")}
                </Button>
              </div>
            ) : null}
            <div className="flex flex-wrap items-center gap-2" role="status">
              {prepayment && order?.payment_tracking ? (
                <StatusChip tone="info"><CalendarDays aria-hidden="true" />
                  {paymentStatusLabel(order.payment_tracking.status, lang)}
                </StatusChip>
              ) : null}
              <StatusChip tone={quoteAndPrepaymentReady && !estimateDocumentOutdated ? "success" : "warning"}>
                {quoteAndPrepaymentReady && !estimateDocumentOutdated ? <Check aria-hidden="true" /> : <Info aria-hidden="true" />}
                {quoteStateLabel}
              </StatusChip>
            </div>
          </div>
          {commercialQuoteError ? (
            <div role="alert" aria-live="polite" className="space-y-3 rounded-xl border border-destructive/25 bg-card p-3">
              <div className="flex items-start gap-2">
                <CircleAlert aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-destructive" />
                <div className="min-w-0 space-y-1 text-sm leading-6">
                  <p className="font-semibold text-destructive">
                    {tx("Не удалось обновить смету", "Kostenvoranschlag konnte nicht aktualisiert werden")}
                  </p>
                  <p className="text-foreground">{commercialQuoteError}</p>
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <StatusChip className="border-violet-200 bg-violet-50 text-violet-700 dark:border-violet-900/50 dark:bg-violet-950/40 dark:text-violet-200">
                  <FileText aria-hidden="true" />{tx("Смета", "Kostenvoranschlag")}: {quote?.quote_number || tx("ещё не создана", "noch nicht erstellt")}
                </StatusChip>
                <StatusChip tone="info">
                  <ReceiptText aria-hidden="true" />{tx("Итого", "Gesamt")}: <span className="font-mono font-semibold tabular-nums">{formatMoneyLabel(quote ? quoteTotal : estimate.gross)}</span>
                </StatusChip>
                <StatusChip tone={prepayment && validMoneyInput(prepaymentAmount.trim()) && toCents(money(prepaymentAmount)) > toCents(estimate.gross) ? "error" : "warning"}>
                  <ReceiptText aria-hidden="true" />{tx("Предоплата", "Vorauszahlung")}: <span className="font-mono font-semibold tabular-nums">{prepayment
                    ? prepaymentAmount.trim()
                      ? validMoneyInput(prepaymentAmount) ? formatMoneyLabel(money(prepaymentAmount)) : tx("сумма указана неверно", "Betrag ungültig")
                      : tx("сумма не указана", "Betrag fehlt")
                    : tx("не требуется", "nicht erforderlich")}</span>
                </StatusChip>
              </div>
            </div>
          ) : null}
        </Section>
      </div>
    </fieldset>
  );
}
