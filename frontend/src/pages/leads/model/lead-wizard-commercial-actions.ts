import type { Dispatch, MutableRefObject, SetStateAction } from "react";

import { germanDocumentUnitLabel } from "@/lib/agency-service-labels";
import { ApiRequestError, clearApiCache } from "@/lib/api";
import type { LeadDetail } from "@/lib/api/types";
import { appDateKeyOf, parseDateKey } from "@/lib/app-time-zone";
import type { Lang, useLang } from "@/lib/i18n";
import {
  formatMoneyLabel,
  moneyLineAmounts,
  parseDiscountPercent,
  toCents,
} from "@/lib/money";
import { serviceDescriptionItems, serviceDescriptionText } from "@/lib/service-description";
import {
  createContract,
  createQuote,
  fetchQuotes,
  updateContractStatus,
  updateQuoteStatus,
} from "@/pages/contracts/data/contracts-api";
import { listAgencyServicePriceChoices } from "@/pages/contracts/model/contracts-model";
import type { AgencyServiceItem, ContractItem, QuoteItem } from "@/pages/contracts/model/types";
import { generateDocument, markDocumentSigned } from "@/pages/documents/data/document-api";
import { signatureGateErrorText } from "@/pages/documents/data/document-signature-api";
import type { DocumentItem } from "@/pages/documents/model/types";
import {
  createOrder,
  createOrderLeistung,
  fetchOrder,
  syncLeadWizardOrderLeistungen,
  updateOrderCommercialBasis,
} from "@/pages/orders/data/order-api";
import {
  SignedTermsChangeCancelled,
  signedTermsChangeConfirmText,
  withSignedTermsConfirmation,
} from "@/pages/orders/model/client-signature";
import { isContractUsable } from "@/pages/orders/model/order-intake";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import {
  formatMoneyValue,
  germanDateLabel,
  money,
  parseServicePriceOptionValue,
  priceVersionDisplayName,
  resolveServiceDescriptionItems,
} from "@/pages/orders/model/order-service-presentation";
import type { Leistung, OrderSummary } from "@/pages/orders/model/types";
import { serviceLineDiscount } from "@/pages/orders/ui/order-catalog-services-table";
import { specializationLabelForValue } from "@/pages/providers/model/specialization-labels";
import type { SpecializationItem } from "@/pages/providers/model/types";
import type { SpecializationWorkType } from "@/pages/specializations/data/specialization-work-types-api";

import { sortWizardDocumentsNewestFirst } from "../ui/lead-wizard-document-metadata";
import {
  calculateServiceLineEstimate,
  commercialReadinessFeedback,
  costEstimateDocumentLanguage,
  costEstimateServiceLines,
  costEstimateTotalRange,
  isEstimatedOutlaysLine,
  lineFromOrderLeistung,
  localDeadline,
  newLine,
  quoteMatchesCurrentServices,
  specializationValue,
  unreadableAmountText,
  validLine,
  withEstimatedOutlaysLast,
} from "./lead-wizard-commercial-helpers";
import {
  commercialDocumentErrorId,
  errorText,
  frameworkContractSignErrorText,
  outdatedDocumentSignErrorText,
  serviceNeedLabel,
  yesNoValue,
} from "./lead-wizard-helpers";
import {
  CONTRACT_START_DOCUMENTS,
  COST_THRESHOLD_ID,
  ESTIMATED_OUTLAYS_DESCRIPTION,
  ESTIMATED_OUTLAYS_REFERENCE_SUFFIX,
  ORDER_SERVICE_SELECT_ID,
  inputString,
  type CommercialDocumentKind,
  type CommercialFlagKey,
  type CommercialFlagsPatch,
  type CommercialSaveFeedback,
  type Draft,
  type StepId,
  type Tx,
  type ValidationContext,
} from "./lead-wizard-types";
import {
  isMinor,
  prepaymentDueAtPatch,
  validCostThresholdInput,
  validMoneyInput,
  wizardMoneyForApi,
} from "./lead-wizard.model";
import type { useLeadLabels } from "./leads-model";
import type { useLeadStep1Portal } from "./use-lead-step1-portal";

type LeadLabels = ReturnType<typeof useLeadLabels>;

export interface LeadWizardCommercialActionsContext {
  leadId: string | null;
  lead: LeadDetail | null;
  draft: Draft | null;
  lang: Lang;
  t: ReturnType<typeof useLang>["t"];
  tx: Tx;
  knownLeadProgramServiceLabel: LeadLabels["knownLeadProgramServiceLabel"];
  leadLocationDetailedLabel: LeadLabels["leadLocationDetailedLabel"];
  leadLocationLabel: LeadLabels["leadLocationLabel"];
  leadPreferredLocationLabel: LeadLabels["leadPreferredLocationLabel"];
  leadVisitTimingLabel: LeadLabels["leadVisitTimingLabel"];
  contract: ContractItem | null;
  inheritedContract: boolean;
  order: OrderSummary | null;
  quote: QuoteItem | null;
  quotes: QuoteItem[];
  quoteIsCurrent: boolean;
  lines: ServiceLine[];
  persistedOrderLeistungen: Leistung[] | undefined;
  prepayment: boolean;
  prepaymentAmount: string;
  prepaymentDeadline: string;
  requiredPrepayment: number;
  requiredPrepaymentValid: boolean;
  costEstimateHint: string | null;
  costThresholdError: string | undefined;
  selectedCostEstimateWorkTypes: SpecializationWorkType[];
  specialties: SpecializationItem[];
  agencyServiceById: Map<string, AgencyServiceItem>;
  commercialDocuments: Record<CommercialDocumentKind, DocumentItem[]>;
  step1Portal: ReturnType<typeof useLeadStep1Portal>;
  hydratedRef: MutableRefObject<string | null>;
  commercialFlagRequestVersionRef: MutableRefObject<Record<CommercialFlagKey, number>>;
  commercialGenerationInFlightRef: MutableRefObject<boolean>;
  save: (target?: StepId, trackBusy?: boolean, draftOverride?: Draft) => Promise<boolean>;
  reload: (
    hydrateDraft: boolean,
    hydrateCommercial?: boolean,
    readOnly?: boolean,
    keepStep?: boolean,
  ) => Promise<LeadDetail | undefined>;
  refreshCommercialState: () => Promise<DocumentItem[]>;
  refreshDocumentsState: () => Promise<void>;
  openOrDownloadDocument: (
    document: DocumentItem,
    generatedNow?: boolean,
    list?: readonly DocumentItem[] | null,
  ) => Promise<void>;
  showWizardError: (nextError: unknown) => void;
  setBusy: Dispatch<SetStateAction<string | null>>;
  setError: Dispatch<SetStateAction<string>>;
  setDraft: Dispatch<SetStateAction<Draft | null>>;
  setLines: Dispatch<SetStateAction<ServiceLine[]>>;
  setPersistedOrderLeistungen: Dispatch<SetStateAction<Leistung[] | undefined>>;
  setContracts: Dispatch<SetStateAction<ContractItem[]>>;
  setOrders: Dispatch<SetStateAction<OrderSummary[]>>;
  setQuotes: Dispatch<SetStateAction<QuoteItem[]>>;
  setPaidAmount: Dispatch<SetStateAction<string>>;
  setPrepayment: Dispatch<SetStateAction<boolean>>;
  setPrepaymentAmount: Dispatch<SetStateAction<string>>;
  setPrepaymentDeadline: Dispatch<SetStateAction<string>>;
  setSignedPatient: Dispatch<SetStateAction<boolean>>;
  setSignedAgency: Dispatch<SetStateAction<boolean>>;
  setCommercialFlagsBusyCount: Dispatch<SetStateAction<number>>;
  setCommercialFlagsBackgroundCount: Dispatch<SetStateAction<number>>;
  setCommercialSaveFeedback: Dispatch<SetStateAction<CommercialSaveFeedback | null>>;
  setCommercialDocumentErrors: Dispatch<
    SetStateAction<Partial<Record<CommercialDocumentKind, string>>>
  >;
  setCommercialQuoteError: Dispatch<SetStateAction<string>>;
  setDocumentPreviewError: Dispatch<SetStateAction<string>>;
  setSignedTermsAsk: Dispatch<
    SetStateAction<{ text: string; resolve: (yes: boolean) => void } | null>
  >;
  setValidationContext: Dispatch<SetStateAction<ValidationContext | null>>;
}

export function useLeadWizardCommercialActions(ctx: LeadWizardCommercialActionsContext) {
  const {
    leadId,
    lead,
    draft,
    lang,
    t,
    tx,
    knownLeadProgramServiceLabel,
    leadLocationDetailedLabel,
    leadLocationLabel,
    leadPreferredLocationLabel,
    leadVisitTimingLabel,
    contract,
    inheritedContract,
    order,
    quote,
    quotes,
    quoteIsCurrent,
    lines,
    persistedOrderLeistungen,
    prepayment,
    prepaymentAmount,
    prepaymentDeadline,
    requiredPrepayment,
    requiredPrepaymentValid,
    costEstimateHint,
    costThresholdError,
    selectedCostEstimateWorkTypes,
    specialties,
    agencyServiceById,
    commercialDocuments,
    step1Portal,
    hydratedRef,
    commercialFlagRequestVersionRef,
    commercialGenerationInFlightRef,
    save,
    reload,
    refreshCommercialState,
    refreshDocumentsState,
    openOrDownloadDocument,
    showWizardError,
    setBusy,
    setError,
    setDraft,
    setLines,
    setPersistedOrderLeistungen,
    setContracts,
    setOrders,
    setQuotes,
    setPaidAmount,
    setPrepayment,
    setPrepaymentAmount,
    setPrepaymentDeadline,
    setSignedPatient,
    setSignedAgency,
    setCommercialFlagsBusyCount,
    setCommercialFlagsBackgroundCount,
    setCommercialSaveFeedback,
    setCommercialDocumentErrors,
    setCommercialQuoteError,
    setDocumentPreviewError,
    setSignedTermsAsk,
    setValidationContext,
  } = ctx;

  function updateLine(id: string, patchValue: Partial<ServiceLine>) {
    setLines((current) => current.map((line) => line.id === id ? { ...line, ...patchValue } : line));
  }

  function addEstimatedOutlays() {
    if (!leadId) return;
    setCommercialSaveFeedback(null);
    setLines((current) => {
      if (current.some(isEstimatedOutlaysLine)) return current;
      return withEstimatedOutlaysLast([
        ...current,
        {
          ...newLine(current.length + 1),
          clientReference: `lead-wizard:${leadId}${ESTIMATED_OUTLAYS_REFERENCE_SUFFIX}`,
          isCostPassthrough: true,
          description: ESTIMATED_OUTLAYS_DESCRIPTION,
          quantity: "1",
          price: "",
          vat: "0",
        },
      ]);
    });
  }

  function servicePriceChoiceLabel(
    price: ReturnType<typeof listAgencyServicePriceChoices>[number],
  ) {
    const period = `${germanDateLabel(price.valid_from)} — ${
      price.valid_to
        ? germanDateLabel(price.valid_to)
        : tx("бессрочно", "unbefristet")
    }`;
    return [
      formatMoneyLabel(money(inputString(price.unit_price)), price.currency),
      priceVersionDisplayName(price),
      period,
      price.is_effective ? tx("рекомендуемая", "empfohlen") : "",
    ].filter(Boolean).join(" · ");
  }

  function applyAgencyServicePrice(
    lineId: string,
    service: AgencyServiceItem,
    priceVersionId: string,
  ) {
    const price = listAgencyServicePriceChoices(
      service,
      draft?.programDateFrom || undefined,
    ).find((candidate) => candidate.id === priceVersionId);
    if (!price || price.currency.toUpperCase() !== "EUR") {
      return;
    }
    setCommercialSaveFeedback(null);
    updateLine(lineId, {
      agencyServicePriceVersionId: price.id || null,
      currency: price.currency || "EUR",
      price: inputString(price.unit_price),
      vat: inputString(price.vat_rate, "19"),
    });
  }

  function selectedAgencyServicePriceId(line: ServiceLine, service: AgencyServiceItem) {
    if (line.agencyServicePriceVersionId) return line.agencyServicePriceVersionId;
    const choices = listAgencyServicePriceChoices(
      service,
      draft?.programDateFrom || undefined,
    );
    const matchingSnapshot = choices.find((candidate) => (
      candidate.currency === line.currency
      && Math.abs(money(candidate.unit_price) - money(line.price)) < 0.005
      && Math.abs(money(candidate.vat_rate) - money(line.vat)) < 0.005
    ));
    return matchingSnapshot?.id
      ?? choices.find((candidate) => candidate.is_effective)?.id
      ?? "";
  }

  function requestedAgencyServicePriceId(line: ServiceLine) {
    if (!line.agencyServiceId) return null;
    const service = agencyServiceById.get(line.agencyServiceId);
    return service
      ? selectedAgencyServicePriceId(line, service) || null
      : line.agencyServicePriceVersionId;
  }

  function addAgencyService(selection: string) {
    const parsedSelection = parseServicePriceOptionValue(selection);
    if (!parsedSelection) return;
    const service = agencyServiceById.get(parsedSelection.serviceId);
    if (!service) return;
    const selectedPrice = listAgencyServicePriceChoices(
      service,
      draft?.programDateFrom || undefined,
    ).find((candidate) => candidate.id === parsedSelection.priceVersionId);
    if (
      !selectedPrice
      || selectedPrice.currency.toUpperCase() !== "EUR"
    ) return;
    setCommercialSaveFeedback(null);
    setLines((current) => {
      if (current.some((line) => line.agencyServiceId === service.id)) return current;
      return withEstimatedOutlaysLast([
        ...current,
        {
          ...newLine(current.length + 1),
          agencyServiceId: service.id,
          agencyServicePriceVersionId: selectedPrice.id || null,
          description: service.service_name,
          catalogDescription: service.description?.trim() ?? "",
          catalogDescriptionItems: serviceDescriptionItems(service.description_items, service.description),
          catalogUnitLabel: service.unit_label?.trim() ?? "",
          currency: selectedPrice.currency || "EUR",
          price: inputString(selectedPrice.unit_price),
          vat: inputString(selectedPrice.vat_rate, "19"),
        },
      ]);
    });
  }

  function specialtyLabel(value: string) {
    const specialty = specialties.find(
      (item) => specializationValue(item) === value,
    );
    if (!specialty) return specializationLabelForValue(value, [], lang === "de" ? "de" : "ru");
    return lang === "de"
      ? specialty.name_de || specialty.name_en
      : specialty.name_ru || specialty.name_de || specialty.name_en;
  }

  function specialtyDocumentLabel(value: string) {
    const specialty = specialties.find(
      (item) => specializationValue(item) === value,
    );
    return specialty?.name_de || specialty?.name_en || specialty?.name_ru || value;
  }

  function serviceDocumentDescription(line: ServiceLine) {
    const catalogService = line.agencyServiceId
      ? agencyServiceById.get(line.agencyServiceId)
      : undefined;
    return line.description.trim() || catalogService?.service_name.trim() || "";
  }

  function resolvedServiceCatalogItems(line: ServiceLine) {
    const items = serviceDescriptionItems(line.catalogDescriptionItems, line.catalogDescription);
    return resolveServiceDescriptionItems(items, {
      dateFrom: draft?.programDateFrom ?? "",
      dateTo: draft?.programDateTo ?? "",
      specialties: (draft?.specialties ?? []).map((value) => specialtyDocumentLabel(value)),
    });
  }

  function resolvedServiceCatalogDescription(line: ServiceLine) {
    return serviceDescriptionText(resolvedServiceCatalogItems(line));
  }

  function serviceDocumentNote(line: ServiceLine) {
    return resolvedServiceCatalogDescription(line) || undefined;
  }

  function serviceDocumentUnit(line: ServiceLine) {
    const catalogService = line.agencyServiceId
      ? agencyServiceById.get(line.agencyServiceId)
      : undefined;
    return germanDocumentUnitLabel(line.catalogUnitLabel.trim() || catalogService?.unit_label?.trim());
  }

  function serviceDocumentFee(line: ServiceLine) {
    const unit = serviceDocumentUnit(line);
    const currency = (line.currency || "EUR").toUpperCase();
    const amount = `${formatMoneyValue(money(line.price), "de")} ${currency === "EUR" ? "€" : currency}`;
    return unit ? `${amount} / ${unit}` : amount;
  }

  function commercialNeedsDescription() {
    if (!draft) return "";
    const serviceCommentLines = draft.serviceNeeds.flatMap((value) => {
      const comment = draft.serviceComments[value]?.trim();
      if (!comment) return [];
      const label = knownLeadProgramServiceLabel(value, t) ?? serviceNeedLabel(value, tx);
      return [`- ${label}: ${comment}`];
    });

    return [
      draft.concern.trim(),
      lead?.message ? `${tx("Комментарий клиента", "Kundennachricht")}: ${lead.message.trim()}` : "",
      draft.serviceNeeds.length > 0
        ? `${tx("Запрошенные услуги", "Gewünschte Leistungen")}: ${draft.serviceNeeds.map((value) => knownLeadProgramServiceLabel(value, t) ?? serviceNeedLabel(value, tx)).join(", ")}`
        : "",
      serviceCommentLines.length > 0
        ? `${tx("Комментарии к услугам", "Kommentare zu Leistungen")}:\n${serviceCommentLines.join("\n")}`
        : "",
      lead?.location_detailed
        ? `${tx("Текущее местонахождение", "Aktueller Aufenthaltsort")}: ${leadLocationDetailedLabel(lead.location_detailed, t)}`
        : lead?.location
          ? `${tx("Текущее местонахождение", "Aktueller Aufenthaltsort")}: ${leadLocationLabel(lead.location, t)}`
          : "",
      lead?.preferred_location
        ? `${tx("Предпочитаемое место лечения", "Bevorzugter Behandlungsort")}: ${leadPreferredLocationLabel(lead.preferred_location, t)}`
        : "",
      lead?.visit_timing
        ? `${tx("Желаемый срок", "Gewünschter Zeitraum")}: ${leadVisitTimingLabel(lead.visit_timing, t)}`
        : "",
      lead?.needs_interpreter
        ? tx("Нужен переводчик", "Dolmetscher benötigt")
        : "",
      lead?.can_travel != null
        ? `${tx("Может приехать", "Kann anreisen")}: ${yesNoValue(lead.can_travel, tx)}`
        : "",
      lead?.has_travel_documents != null
        ? `${tx("Проездные документы", "Reisedokumente")}: ${yesNoValue(lead.has_travel_documents, tx)}`
        : "",
    ].filter(Boolean).join("\n");
  }

  function restoreSignedOrderLines() {
    if (!persistedOrderLeistungen || persistedOrderLeistungen.length === 0) return;
    setLines(withEstimatedOutlaysLast(persistedOrderLeistungen.map(lineFromOrderLeistung)));
  }

  async function ensureCommercial(
    flags: CommercialFlagsPatch = {},
    syncOrderServiceLines = true,
    draftOverride?: Draft,
  ) {
    if (!leadId || !draft) throw new Error(tx("Обращение не выбрано", "Kein Lead ausgewählt"));
    if (syncOrderServiceLines && !lines.some(validLine)) {
      throw new Error(
        tx(
          "Добавьте корректную услугу",
          "Mindestens eine gültige Leistung ist erforderlich",
        ),
      );
    }
    const unreadablePrice = lines.find((line) => validLine(line) && !validMoneyInput(String(line.price ?? "")));
    if (unreadablePrice) {
      throw new Error(unreadableAmountText(unreadablePrice.price, tx));
    }
    if (!(await save("order_docs", false, draftOverride))) throw new Error(tx("Не удалось сохранить обращение", "Lead konnte nicht gespeichert werden"));
    if (draft.frameworkContractId && !contract) throw new Error(tx("Выбранный договор недоступен. Обновите проверку документов.", "Der gewählte Vertrag ist nicht verfügbar. Aktualisieren Sie die Dokumentenprüfung."));
    if (inheritedContract && contract && !isContractUsable(contract)) {
      throw new Error(tx("Сохранённый договор не подписан или расторгнут. Выберите подписанный договор или оформите новый.", "Der gespeicherte Vertrag ist nicht unterzeichnet oder wurde gekündigt. Wählen Sie einen unterzeichneten Vertrag oder erstellen Sie einen neuen."));
    }
    let contractId = contract?.id;
    if (!contractId) {
      if (!parseDateKey(draft.contractValidFrom)) {
        throw new Error(tx("Укажите корректную дату начала действия договора", "Geben Sie ein gültiges Datum für den Vertragsbeginn an"));
      }
      contractId = (await createContract({
        lead_id: leadId,
        status: "sent",
        valid_from: draft.contractValidFrom,
        client_reference: "lead-onboarding:" + leadId + ":framework",
      })).id;
    }
    let orderId = order?.id;
    const needsDescription = commercialNeedsDescription();
    if (!orderId) {
      orderId = (await createOrder({
        source_lead_id: leadId,
        contract_id: contractId,
        needs_description: needsDescription,
        date_from: draft.programDateFrom,
        date_to: draft.programDateTo,
      })).id;
    }
    const requestedPrepaymentAmount = flags.prepayment_amount
      ?? (prepayment ? prepaymentAmount : undefined);
    const normalizedPrepaymentAmount = requestedPrepaymentAmount?.trim();
    const prepaymentAmountForApi = wizardMoneyForApi(normalizedPrepaymentAmount ?? "");
    const prepaymentDueAt = flags.prepayment_due_at ?? prepaymentDueAtPatch(
      flags.prepayment_required ?? prepayment,
      prepaymentDeadline,
      order?.prepayment_due_at,
    );
    const targetOrderId = orderId;
    const persistCommercialTerms = async (confirmSignatureReset: boolean) => {
      await updateOrderCommercialBasis(targetOrderId, {
        ...(confirmSignatureReset ? { confirm_signature_reset: true } : {}),
        contract_id: contractId,
        prepayment_required: flags.prepayment_required ?? prepayment,
        ...(prepaymentDueAt !== undefined ? { prepayment_due_at: prepaymentDueAt } : {}),
        ...(!syncOrderServiceLines && prepaymentAmountForApi
          ? { prepayment_amount: prepaymentAmountForApi }
          : {}),
        signed_patient: flags.signed_patient,
        signed_agency: flags.signed_agency,
        ...(lead?.repeat_patient_id && order?.signed_patient ? {} : { needs_description: needsDescription }),
        date_from: draft.programDateFrom,
        date_to: draft.programDateTo,
      });

      let persistedServiceLines = withEstimatedOutlaysLast(lines.filter(validLine));
      if (syncOrderServiceLines) {
        const currentServiceLines = withEstimatedOutlaysLast(
          lines.filter((line) => validLine(line) && line.managedByWizard !== false),
        ).map((line) => ({
          line,
          clientReference:
            line.clientReference ?? `lead-wizard:${leadId}:${line.id}`,
        }));
        const badDiscount = currentServiceLines.find(({ line }) => !line.isCostPassthrough && parseDiscountPercent(line.discount ?? "") === null);
        if (badDiscount) {
          throw new Error(tx(
            `Скидка «${badDiscount.line.discount}» указана неверно: от 0 до 100 % с не более чем двумя знаками после запятой`,
            `Rabatt „${badDiscount.line.discount}“ ist ungültig: 0 bis 100 % mit höchstens zwei Nachkommastellen`,
          ));
        }
        await Promise.all(
          currentServiceLines.map(({ line, clientReference }) =>
            createOrderLeistung(targetOrderId, {
              agency_service_id: line.agencyServiceId,
              agency_service_price_version_id: requestedAgencyServicePriceId(line),
              description: line.description.trim(),
              quantity: money(line.quantity),
              unit_price: money(line.price),
              vat_rate: money(line.vat),
              discount_percent: serviceLineDiscount(line),
              is_cost_passthrough: line.isCostPassthrough === true,
              ...(line.taxProfileId ? { tax_profile_id: line.taxProfileId } : {}),
              client_reference: clientReference,
              confirm_signature_reset: confirmSignatureReset,
            }),
          ),
        );
        await syncLeadWizardOrderLeistungen(
          targetOrderId,
          leadId,
          currentServiceLines.map((item) => item.clientReference),
          confirmSignatureReset,
        );
        const persistedOrder = await fetchOrder(targetOrderId);
        setPersistedOrderLeistungen(persistedOrder.leistungen);
        persistedServiceLines = withEstimatedOutlaysLast(
          persistedOrder.leistungen.map(lineFromOrderLeistung).filter(validLine),
        );
        if (persistedServiceLines.length === 0) {
          throw new Error(tx(
            "Заказ не сохранил ни одной корректной услуги",
            "Der Auftrag enthält nach dem Speichern keine gültige Leistung",
          ));
        }
        const persistedEstimate = calculateServiceLineEstimate(persistedServiceLines);
        if (
          normalizedPrepaymentAmount
          && validMoneyInput(normalizedPrepaymentAmount)
          && toCents(money(normalizedPrepaymentAmount)) > toCents(persistedEstimate.gross)
        ) {
          throw new Error(tx(
            "Необходимая предоплата превышает пересчитанную сумму заказа. Обновите сумму предоплаты.",
            "Die erforderliche Vorauszahlung übersteigt den neu berechneten Auftragsbetrag. Passen Sie die Vorauszahlung an.",
          ));
        }
        await updateOrderCommercialBasis(targetOrderId, {
          ...(confirmSignatureReset ? { confirm_signature_reset: true } : {}),
          total_estimated: persistedEstimate.gross.toFixed(2),
          ...(prepaymentAmountForApi ? { prepayment_amount: prepaymentAmountForApi } : {}),
        });
        setLines(persistedServiceLines);
      }
      return persistedServiceLines;
    };
    const persistedServiceLines = await withSignedTermsConfirmation(
      persistCommercialTerms,
      (refusal) => new Promise<boolean>((resolve) => setSignedTermsAsk({
        text: signedTermsChangeConfirmText(
          refusal,
          syncOrderServiceLines
            ? calculateServiceLineEstimate(withEstimatedOutlaysLast(lines.filter(validLine))).gross
            : null,
        ),
        resolve,
      })).then((confirmed) => {
        if (!confirmed && order) {
          setDraft((current) => current && {
            ...current,
            programDateFrom: appDateKeyOf(order.date_from),
            programDateTo: appDateKeyOf(order.date_to),
          });
        }
        if (!confirmed) restoreSignedOrderLines();
        return confirmed;
      }),
    );
    return { contractId, orderId, serviceLines: persistedServiceLines };
  }

  async function prepareCommercial() {
    setCommercialSaveFeedback(null);
    if (!lines.some(validLine)) {
      const message = tx(
        "Выберите услугу и укажите количество больше нуля",
        "Wählen Sie eine Leistung und geben Sie eine Menge größer als null ein",
      );
      setCommercialSaveFeedback({ tone: "error", message });
      window.requestAnimationFrame(() => {
        document.getElementById(ORDER_SERVICE_SELECT_ID)?.focus();
      });
      return;
    }
    setBusy("commercial");
    try {
      await ensureCommercial();
      const nextLead = await reload(false, true);
      const feedback = commercialReadinessFeedback(nextLead?.readiness, tx);
      setCommercialSaveFeedback(
        feedback.tone === "warning" ? { ...feedback, followsReadiness: true } : feedback,
      );
    } catch (nextError) {
      setCommercialSaveFeedback(nextError instanceof SignedTermsChangeCancelled
        ? { tone: "warning", message: nextError.message, signatureKept: true }
        : { tone: "error", message: errorText(nextError, tx) });
      setValidationContext(null);
      setError("");
    } finally {
      setBusy(null);
    }
  }

  async function generateCommercialDocument(templateId: CommercialDocumentKind) {
    if (!leadId || !draft || commercialGenerationInFlightRef.current) return;
    const validServiceLines = lines.filter(validLine);
    if (templateId === "cost_estimate" && costEstimateHint) {
      setError("");
      setCommercialDocumentErrors((current) => ({ ...current, cost_estimate: costEstimateHint }));
      return;
    }
    if (templateId === "framework_contract" && costThresholdError) {
      setError("");
      setCommercialDocumentErrors((current) => ({ ...current, framework_contract: costThresholdError }));
      document.getElementById(COST_THRESHOLD_ID)?.focus();
      return;
    }
    const normalizedPrepaymentAmount = prepaymentAmount.trim();
    const invalidRequiredPrepayment = prepayment && (
      !normalizedPrepaymentAmount
      || !validMoneyInput(normalizedPrepaymentAmount)
      || money(normalizedPrepaymentAmount) <= 0
    );
    if (invalidRequiredPrepayment) {
      setValidationContext(null);
      setError("");
      setCommercialDocumentErrors((current) => ({
        ...current,
        [templateId]: normalizedPrepaymentAmount && !validMoneyInput(normalizedPrepaymentAmount)
          ? unreadableAmountText(normalizedPrepaymentAmount, tx)
          : tx(
              "Укажите необходимую предоплату больше нуля и не больше суммы сметы",
              "Geben Sie eine erforderliche Vorauszahlung größer als null und nicht höher als den Kostenvoranschlag an",
            ),
      }));
      return;
    }
    commercialGenerationInFlightRef.current = true;
    setBusy(`generate-${templateId}`);
    setError("");
    setCommercialDocumentErrors((current) => ({ ...current, [templateId]: "" }));
    try {
      const documentLanguage = templateId === "cost_estimate"
        ? costEstimateDocumentLanguage(draft.costEstimateAdditionalLanguage)
        : "de";
      const commercial = await ensureCommercial(
        {},
        templateId !== "cost_estimate" || validServiceLines.length > 0,
      );
      const commercialServiceLines = withEstimatedOutlaysLast(
        commercial.serviceLines.filter(validLine),
      );
      const commercialEstimate = calculateServiceLineEstimate(commercialServiceLines);
      const documentServiceLines = commercialServiceLines.filter((line) => (
        templateId === "order_cost_estimate" || !isEstimatedOutlaysLine(line)
      ));
      const documentEstimate = calculateServiceLineEstimate(documentServiceLines);
      if (
        prepayment
        && commercialServiceLines.length > 0
        && toCents(requiredPrepayment) > toCents(commercialEstimate.gross)
      ) {
        await reload(false, true);
        setCommercialDocumentErrors((current) => ({
          ...current,
          [templateId]: tx(
            "Необходимая предоплата превышает пересчитанную сумму заказа. Обновите сумму предоплаты.",
            "Die erforderliche Vorauszahlung übersteigt den neu berechneten Auftragsbetrag. Passen Sie die Vorauszahlung an.",
          ),
        }));
        return;
      }
      const needsQuote = templateId !== "framework_contract" && templateId !== "cost_estimate";
      const currentQuotes = needsQuote
        ? await fetchQuotes(`/quotes?lead_id=${encodeURIComponent(leadId)}`)
        : quotes;
      const latestOrderQuote = currentQuotes.find(
        (item) => item.order_id === commercial.orderId && item.status !== "superseded",
      );
      const latestQuoteIsCurrent = Boolean(
        latestOrderQuote
        && quoteMatchesCurrentServices(
          latestOrderQuote,
          commercialServiceLines,
          commercialEstimate.gross,
        ),
      );
      if (needsQuote && !latestQuoteIsCurrent) {
        await createQuote(commercial.orderId, {});
      }
      const patientSignsSelf = !isMinor(draft.birthDate, new Date())
        && !step1Portal.intake?.representation?.under_guardianship
        && !(step1Portal.intake?.representation?.representatives ?? []).some(
          (person) => person.role === "legal_guardian",
        );
      const generated = await generateDocument({
        template_id: templateId,
        lead_id: leadId,
        order_id: commercial.orderId,
        replace_document_id: sortWizardDocumentsNewestFirst(
          commercialDocuments[templateId],
        ).find((document) => document.is_latest_version)?.id,
        language: documentLanguage,
        document_language: documentLanguage,
        document_direction: "outgoing",
        document_variant: "original",
        access_category: ["order_cost_estimate", "cost_estimate"].includes(templateId)
          ? "financial"
          : "patient",
        status: "active",
        bindings: {
          cost_threshold: (validCostThresholdInput(draft.costThreshold) && draft.costThreshold.trim()) || undefined,
          party_city: draft.city.trim() || undefined,
          party_sign_place: patientSignsSelf ? (draft.city.trim() || undefined) : undefined,
          specialties: draft.specialties.map((value) => specialtyDocumentLabel(value)).join(", "),
          period_from: draft.programDateFrom || undefined,
          period_to: draft.programDateTo || undefined,
          estimate_total: templateId === "cost_estimate"
            ? costEstimateTotalRange(selectedCostEstimateWorkTypes)
            : `${formatMoneyValue(documentEstimate.gross, "de")} €`,
          service_lines: templateId === "cost_estimate"
            ? costEstimateServiceLines(
                selectedCostEstimateWorkTypes,
                draft.costEstimateAdditionalLanguage,
              )
            : documentServiceLines.map((line) => ({
                description: serviceDocumentDescription(line),
                quantity: line.quantity,
                fee: serviceDocumentFee(line),
                line_total: `${formatMoneyValue(moneyLineAmounts(money(line.quantity), money(line.price), 0, serviceLineDiscount(line)).net, "de")} €`,
                unit_price: money(line.price),
                unit: serviceDocumentUnit(line),
                discount_percent: serviceLineDiscount(line),
                vat_rate: line.vat,
                is_cost_passthrough: line.isCostPassthrough === true,
                ...(line.taxProfileId ? { tax_profile_id: line.taxProfileId } : {}),
                note: serviceDocumentNote(line),
                description_items: resolvedServiceCatalogItems(line),
              })),
        },
      });
      let nextDocuments: DocumentItem[];
      try {
        nextDocuments = await refreshCommercialState();
      } catch {
        setValidationContext(null);
        const message = tx(
          "Документ создан, но список документов не обновился. Закройте и снова откройте обращение.",
          "Das Dokument wurde erstellt, die Dokumentenliste konnte jedoch nicht aktualisiert werden. Schließen und öffnen Sie den Lead erneut.",
        );
        setCommercialDocumentErrors((current) => ({
          ...current,
          [templateId]: message,
        }));
        return;
      }
      const generatedDocument = nextDocuments.find((document) => document.id === generated.id);
      if (generatedDocument) {
        await openOrDownloadDocument(generatedDocument, true);
      } else {
        setValidationContext(null);
        const message = tx(
          "Документ создан, но пока не появился в списке. Обновите обращение и откройте его из документов.",
          "Das Dokument wurde erstellt, ist aber noch nicht in der Liste verfügbar. Aktualisieren Sie den Lead und öffnen Sie es über die Dokumente.",
        );
        setCommercialDocumentErrors((current) => ({
          ...current,
          [templateId]: message,
        }));
      }
    } catch (nextError) {
      setValidationContext(null);
      setCommercialDocumentErrors((current) => ({
        ...current,
        [templateId]: errorText(nextError, tx),
      }));
    } finally {
      commercialGenerationInFlightRef.current = false;
      setBusy(null);
    }
  }

  async function saveContractStart(target: ContractItem, value: string) {
    if (!value || value === target.valid_from) return;
    setBusy("contract-valid-from");
    setError("");
    let saved = false;
    try {
      const updated = await updateContractStatus(target.id, { status: target.status, valid_from: value });
      setContracts((current) => current.map((item) => (item.id === target.id ? { ...item, ...updated } : item)));
      saved = true;
    } catch (nextError) {
      setError(errorText(nextError, tx));
    } finally {
      setBusy(null);
    }
    if (!saved) return;
    for (const kind of CONTRACT_START_DOCUMENTS) {
      if (commercialDocuments[kind].length > 0) await generateCommercialDocument(kind);
    }
  }

  async function signContract(documentId: string, fromPreview = false) {
    setBusy("sign-" + documentId);
    setError("");
    if (fromPreview) setDocumentPreviewError("");
    setCommercialDocumentErrors((current) => ({ ...current, framework_contract: "" }));
    try {
      const result = await ensureCommercial();
      await markDocumentSigned(documentId, "framework_contract");
      await updateContractStatus(result.contractId, { status: "signed" });
      if (fromPreview) await refreshCommercialState();
      else await reload(false, true);
    } catch (nextError) {
      setValidationContext(null);
      const message = frameworkContractSignErrorText(nextError, tx)
        ?? signatureGateErrorText(nextError, tx)
        ?? errorText(nextError, tx);
      if (fromPreview) setDocumentPreviewError(message);
      else {
        setCommercialDocumentErrors((current) => ({
          ...current,
          framework_contract: message,
        }));
        window.requestAnimationFrame(() => {
          document.getElementById(commercialDocumentErrorId("framework_contract"))
            ?.scrollIntoView({ block: "nearest", behavior: "smooth" });
        });
      }
    } finally {
      setBusy(null);
    }
  }

  async function saveFlags(
    patchValue: CommercialFlagsPatch,
    rollbackValue: CommercialFlagsPatch,
    { background = false }: { background?: boolean } = {},
  ) {
    const existingOrderId = order?.id;
    const blocking = !background || !existingOrderId;
    const setFlagsCount = blocking
      ? setCommercialFlagsBusyCount
      : setCommercialFlagsBackgroundCount;
    setFlagsCount((current) => current + 1);
    const flagKeys = Object.keys(patchValue) as CommercialFlagKey[];
    const requestVersions = new Map(
      flagKeys.map((key) => {
        const version = commercialFlagRequestVersionRef.current[key] + 1;
        commercialFlagRequestVersionRef.current[key] = version;
        return [key, version] as const;
      }),
    );
    const targetLeadId = leadId;
    if (!existingOrderId) setBusy("flags");
    if (blocking) setError("");
    try {
      if (existingOrderId) {
        const saved = await withSignedTermsConfirmation(
          (confirmSignatureReset) => updateOrderCommercialBasis(existingOrderId, {
            ...patchValue,
            ...(confirmSignatureReset ? { confirm_signature_reset: true } : {}),
          }),
          (refusal) => new Promise<boolean>((resolve) => setSignedTermsAsk({
            text: signedTermsChangeConfirmText(refusal, null),
            resolve,
          })),
        );
        if (!blocking && hydratedRef.current === targetLeadId) setError("");
        flagKeys.forEach((key) => {
          if (commercialFlagRequestVersionRef.current[key] === requestVersions.get(key)) {
            commercialFlagRequestVersionRef.current[key] += 1;
          }
        });
        setOrders((current) => current.map((item) => (
          item.id === existingOrderId ? { ...item, ...patchValue, prepayment_due_at: saved.prepayment_due_at } : item
        )));
        if (hydratedRef.current === targetLeadId && patchValue.prepayment_required === false) {
          setPrepaymentDeadline("");
        }

        if (targetLeadId) {
          void refreshCommercialState().catch(() => undefined);
        }
      } else {
        await ensureCommercial(patchValue);
        await reload(false, true);
      }
    } catch (nextError) {
      if (hydratedRef.current === targetLeadId) {
        showWizardError(nextError);
        flagKeys.forEach((key) => {
          if (commercialFlagRequestVersionRef.current[key] !== requestVersions.get(key)) return;
          const rollback = rollbackValue[key];
          if (rollback === undefined) return;
          if (key === "signed_patient" && typeof rollback === "boolean") {
            setSignedPatient(rollback);
          }
          if (key === "signed_agency" && typeof rollback === "boolean") {
            setSignedAgency(rollback);
          }
          if (key === "prepayment_required" && typeof rollback === "boolean") {
            setPrepayment(rollback);
          }
          const refusedInput = nextError instanceof ApiRequestError && nextError.status === 422;
          if (key === "prepayment_amount" && typeof rollback === "string" && !refusedInput) {
            setPrepaymentAmount(rollback);
          }
          if (key === "prepayment_due_at" && typeof rollback === "string") {
            setPrepaymentDeadline(localDeadline(rollback));
          }
        });
      }
    } finally {
      if (!existingOrderId) setBusy(null);
      setFlagsCount((current) => Math.max(0, current - 1));
    }
  }

  async function createOrAcceptQuote(accept: boolean) {
    if (accept && (!quote || !quoteIsCurrent)) {
      setError("");
      setCommercialQuoteError(tx(
        "Сначала пересчитайте смету по текущим услугам",
        "Berechnen Sie zuerst den Kostenvoranschlag für die aktuellen Leistungen neu",
      ));
      return;
    }
    if (
      prepayment
      && (
        !validMoneyInput(prepaymentAmount)
        || requiredPrepayment <= 0
        || (accept && !requiredPrepaymentValid)
      )
    ) {
      setError("");
      setCommercialQuoteError(!validMoneyInput(prepaymentAmount) ? unreadableAmountText(prepaymentAmount.trim(), tx) : tx(
        "Укажите необходимую предоплату больше нуля и не больше суммы сметы",
        "Geben Sie eine erforderliche Vorauszahlung größer als null und nicht höher als den Kostenvoranschlag an",
      ));
      return;
    }

    setBusy(accept ? "accept" : "quote");
    setError("");
    setCommercialQuoteError("");
    try {
      const result = await ensureCommercial();
      const persistedEstimate = calculateServiceLineEstimate(result.serviceLines);
      if (prepayment && toCents(requiredPrepayment) > toCents(persistedEstimate.gross)) {
        await reload(false, true);
        setCommercialQuoteError(tx(
          "Необходимая предоплата превышает пересчитанную сумму заказа. Обновите сумму предоплаты.",
          "Die erforderliche Vorauszahlung übersteigt den neu berechneten Auftragsbetrag. Passen Sie die Vorauszahlung an.",
        ));
        return;
      }
      if (
        accept
        && (!quote || !quoteMatchesCurrentServices(quote, result.serviceLines, persistedEstimate.gross))
      ) {
        await reload(false, true);
        setCommercialQuoteError(tx(
          "Цены заказа изменились по периоду программы. Пересчитайте смету перед подтверждением.",
          "Die Auftragspreise haben sich für den Programmzeitraum geändert. Berechnen Sie den Kostenvoranschlag vor der Annahme neu.",
        ));
        return;
      }
      if (!accept) {
        const created = await createQuote(result.orderId, {});
        const createdQuote: QuoteItem = {
          id: created.id,
          order_id: created.order_id,
          order_number: order?.order_number ?? "",
          contract_id: created.contract_id ?? result.contractId,
          patient_id: created.patient_id ?? null,
          lead_id: created.lead_id ?? leadId,
          patient_name: lead ? [lead.first_name, lead.last_name].filter(Boolean).join(" ") : "",
          patient_pid: "",
          quote_number: created.quote_number,
          status: created.status,
          total_net: created.total_net,
          total_vat: created.total_vat,
          total_gross: created.total_gross,
          valid_until: created.valid_until ?? null,
          paid_amount: created.paid_amount ?? "0",
          paid_at: created.paid_at ?? null,
          notes: created.notes ?? null,
          version_count: created.version_count,
          current_version_number: created.current_version_number,
          created_at: created.created_at,
          updated_at: created.updated_at,
          line_items: created.line_items,
        };
        setPaidAmount(String(createdQuote.paid_amount ?? ""));
        setQuotes((current) => [createdQuote, ...current.filter((item) => item.id !== createdQuote.id)]);
      } else if (quote) {
        const accepted = await updateQuoteStatus(quote.id, {
          status: "accepted",
        });
        setPaidAmount(String(accepted.paid_amount ?? ""));
        setQuotes((current) => [accepted, ...current.filter((item) => item.id !== accepted.id)]);
        if (leadId) {
          clearApiCache(`/leads/${leadId}`);
          clearApiCache("/quotes");
          clearApiCache("/orders");
        }
      }
      await reload(false, true);
    } catch (nextError) {
      setValidationContext(null);
      if (nextError instanceof SignedTermsChangeCancelled) {
        setCommercialQuoteError("");
        setCommercialSaveFeedback({ tone: "warning", message: nextError.message, signatureKept: true });
        return;
      }
      setCommercialQuoteError(outdatedDocumentSignErrorText(nextError, tx) ?? errorText(nextError, tx));
      if (outdatedDocumentSignErrorText(nextError, tx)) void refreshDocumentsState();
    } finally {
      setBusy(null);
    }
  }

  return {
    commercialNeedsDescription,
    ensureCommercial,
    restoreSignedOrderLines,
    prepareCommercial,
    saveContractStart,
    signContract,
    saveFlags,
    createOrAcceptQuote,
    generateCommercialDocument,
    updateLine,
    addEstimatedOutlays,
    servicePriceChoiceLabel,
    applyAgencyServicePrice,
    selectedAgencyServicePriceId,
    requestedAgencyServicePriceId,
    addAgencyService,
    specialtyLabel,
    specialtyDocumentLabel,
    serviceDocumentDescription,
    resolvedServiceCatalogItems,
    resolvedServiceCatalogDescription,
    serviceDocumentNote,
    serviceDocumentUnit,
    serviceDocumentFee,
  };
}

export { useLeadWizardCommercialActions as createLeadWizardCommercialActions };
