import { useEffect, useMemo, useState } from "react";
import {
  CalendarClock,
  ClipboardList,
  ConciergeBell,
  ContactRound,
  ListChecks,
  NotebookPen,
  Pencil,
  UserRoundCheck,
  WalletCards,
} from "lucide-react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { StaffLink } from "@/components/staff-link";
import { Section } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { OverlayDirtyBaseline } from "@/components/ui/overlay-dirty-baseline";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { ApiRequestError } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { uiText, useLang, useLanguageBound } from "@/lib/i18n";
import { moneyInputMessage, roundCents } from "@/lib/money";
import { numberValidityProps } from "@/lib/number-validity";
import { localizeTaskNote } from "@/lib/task-labels";
import { providerOptionLabel } from "@/pages/appointments/model/provider-taxonomy";
import { toRfc3339 } from "@/pages/appointments/model/workflow-helpers";
import { readsServiceReceipts } from "@/pages/concierge/expense-receipt-model";
import {
  conciergeBillingStatusOptions,
  conciergeServiceStatusOptions,
  isConciergeServiceFinancialLocked,
  SERVICE_TEXT_MAX_LENGTH,
} from "@/pages/concierge/model";
import { PostedReceiptsHint } from "@/pages/concierge/posted-receipts-hint";
import {
  ConciergeKeepBookingAction,
  ConciergeProviderBookingAction,
} from "@/pages/concierge/provider-booking-dialog";
import {
  serviceDetailsError,
  serviceDetailsKind,
  serviceDetailsPayload,
  serviceDetailsRows,
  serviceDetailsTitle,
  taxonomyCodeOf,
  type ServiceDetailsKey,
  type ServiceDetailsKind,
} from "@/pages/concierge/service-details";
import { ServiceDetailsFields } from "@/pages/concierge/service-details-fields";
import {
  PatientVisibilityMark,
  SERVICE_KIND_ICONS,
  SERVICE_KIND_OPTIONS,
  calculatedServiceTotal,
  formInputClassName,
  formSelectClassName,
  formTextareaClassName,
  formatMoneyInput,
  integerInputValue,
  optionalMoney,
  providerPickerContainerClassName,
  providerServiceOptionLabel,
  providerServiceUnitPrice,
  serviceKindLabel,
  type ProviderOption,
  type ServiceOrderOption,
  type StaffConciergeService,
  type StaffOption,
} from "@/pages/concierge/service-form";
import { usePortalLabels } from "@/pages/patients/model/portal-shared";
import { fetchProviderDetail } from "@/pages/providers/data/provider-api";
import type { ProviderTaxonomyNode, ServiceItem } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";

import {
  clearStaffServicesCache,
  fetchOpenOrdersForServicePatient,
  updateStaffService,
  updateStaffServiceOrderLink,
} from "../../data/services-api";
import {
  billingStatusLabel,
  buildEditServiceForm,
  serviceSourceLabel,
  serviceStatusLabel,
  serviceTaxonomyLabel,
} from "../../model/services-page-model";
import type {
  ConciergeServiceUpdatePayload,
  EditServiceFormState,
} from "../../model/types";
import {
  ServiceDetailField,
  ServiceMiniMetric,
  ServiceSummaryLine,
  ServiceTaxonomyBadge,
} from "../shared/service-ui-primitives";

const DETAIL_SHEET_LANGUAGE_HELPERS = {
  providerServiceOptionLabel,
};

function useDetailSheetLanguageHelpers() {
  return useLanguageBound(DETAIL_SHEET_LANGUAGE_HELPERS);
}

export type ServiceDetailSheetProps = {
  service: StaffConciergeService;
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  conciergeStaff: StaffOption[];
  canEditService: boolean;
  canEditProtectedServiceFields: boolean;
  editsCostEstimateOnly: boolean;
  onClose: () => void;
  onUpdated: (updated: StaffConciergeService) => void;
};

export function ServiceDetailSheet({
  service: selectedService,
  providers,
  taxonomyNodes,
  conciergeStaff,
  canEditService,
  canEditProtectedServiceFields,
  editsCostEstimateOnly,
  onClose,
  onUpdated,
}: ServiceDetailSheetProps) {
  const { providerServiceOptionLabel } = useDetailSheetLanguageHelpers();
  const { formatPortalCurrency } = usePortalLabels();
  const { lang, t } = useLang();
  const { user } = useAuth();

  const [editMode, setEditMode] = useState(false);
  const [editBusy, setEditBusy] = useState(false);
  const [editError, setEditError] = useState("");
  const [editForm, setEditForm] = useState<EditServiceFormState | null>(null);
  const [editProviderServices, setEditProviderServices] = useState<ServiceItem[]>([]);
  const [editProviderServicesLoading, setEditProviderServicesLoading] = useState(false);
  const [editProviderServicesError, setEditProviderServicesError] = useState("");

  const orderPatientId = editMode ? editForm?.patientId ?? "" : "";
  const [patientOrders, setPatientOrders] = useState<ServiceOrderOption[]>([]);

  useEffect(() => {
    let cancelled = false;
    if (!orderPatientId) {
      setPatientOrders([]);
      return () => {
        cancelled = true;
      };
    }
    fetchOpenOrdersForServicePatient(orderPatientId)
      .then((rows) => {
        if (!cancelled) setPatientOrders(rows);
      })
      .catch(() => {
        if (!cancelled) setPatientOrders([]);
      });
    return () => {
      cancelled = true;
    };
  }, [orderPatientId]);

  useEffect(() => {
    let cancelled = false;

    if (!canEditProtectedServiceFields || !editMode || !editForm?.providerId) {
      setEditProviderServices([]);
      setEditProviderServicesError("");
      setEditProviderServicesLoading(false);
      return () => {
        cancelled = true;
      };
    }

    setEditProviderServicesLoading(true);
    setEditProviderServicesError("");
    fetchProviderDetail(editForm.providerId)
      .then((provider) => {
        if (cancelled) return;
        setEditProviderServices(provider.services);
        setEditForm((current) => {
          if (
            !current?.providerServiceId ||
            provider.services.some((service) => service.id === current.providerServiceId)
          ) {
            return current;
          }
          return {
            ...current,
            providerServiceId: "",
          };
        });
      })
      .catch((err) => {
        if (cancelled) return;
        setEditProviderServices([]);
        setEditProviderServicesError(
          err instanceof Error ? err.message : t.staff_services_lookup_failed,
        );
      })
      .finally(() => {
        if (!cancelled) setEditProviderServicesLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [canEditProtectedServiceFields, editForm?.providerId, editMode, t.staff_services_lookup_failed]);

  const orderFieldLabel = lang === "de" ? "Auftrag" : "Заказ";
  const noOrderLabel = lang === "de" ? "Ohne Auftrag" : "Без заказа";

  const editDetailsKind = editForm
    ? serviceDetailsKind(
        editForm.serviceKind,
        taxonomyCodeOf(editForm.taxonomyNodeId, taxonomyNodes, {
          id: selectedService.taxonomy_node_id,
          code: selectedService.taxonomy_node_code,
        }),
      )
    : null;
  const selectedServiceDetailsRows = serviceDetailsRows(
    selectedService.details_kind,
    selectedService.details,
    lang,
  );
  const setEditDetailsField = (key: ServiceDetailsKey, value: string) =>
    setEditForm((current) =>
      current ? { ...current, details: { ...current.details, [key]: value } } : current,
    );

  const selectedEditProviderService = useMemo(
    () =>
      editProviderServices.find((service) => service.id === editForm?.providerServiceId) ??
      null,
    [editForm?.providerServiceId, editProviderServices],
  );
  const selectedEditProviderServiceUnitPrice = useMemo(
    () => providerServiceUnitPrice(selectedEditProviderService),
    [selectedEditProviderService],
  );
  const amountsLocked = isConciergeServiceFinancialLocked(selectedService);
  const selectedEditProviderServiceTotal = useMemo(
    () =>
      editForm
        ? calculatedServiceTotal(selectedEditProviderService, editForm.quantity)
        : null,
    [editForm, selectedEditProviderService],
  );

  function openEditService() {
    setEditError("");
    setEditForm(buildEditServiceForm(selectedService, lang));
    setEditMode(true);
  }

  function closeEditService() {
    setEditMode(false);
    setEditError("");
    setEditBusy(false);
    setEditForm(null);
  }

  async function handleEditServiceSave() {
    if (!editForm) return;
    setEditError("");

    const title = editForm.title.trim();
    if (canEditProtectedServiceFields && !title) {
      setEditError(t.staff_services_title_required);
      return;
    }

    const actualCost = optionalMoney(editForm.actualCost);
    if (Number.isNaN(actualCost)) {
      setEditError(t.staff_services_cost_invalid);
      return;
    }

    let quantity = 1;
    let costEstimate: number | null = null;
    let currency = "EUR";

    if (canEditProtectedServiceFields) {
      quantity = integerInputValue(editForm.quantity);
      if (!Number.isFinite(quantity) || quantity <= 0) {
        setEditError(t.staff_services_quantity_integer_required);
        return;
      }

      const providerServiceChanged =
        (editForm.providerServiceId || "") !== (selectedService.provider_service_id ?? "");
      const quantityChanged =
        Math.abs(quantity - (Number(selectedService.quantity) || 1)) >= 0.005;
      const calculatedCostEstimate =
        selectedEditProviderServiceTotal === null
          ? null
          : roundCents(selectedEditProviderServiceTotal);
      const parsedFormCostEstimate = optionalMoney(editForm.costEstimate);
      if (Number.isNaN(parsedFormCostEstimate)) {
        setEditError(t.staff_services_cost_invalid);
        return;
      }
      costEstimate = amountsLocked
        ? selectedService.cost_estimate === null || selectedService.cost_estimate === undefined
          ? null
          : Number(selectedService.cost_estimate)
        : providerServiceChanged || quantityChanged
          ? (calculatedCostEstimate ?? parsedFormCostEstimate)
          : (parsedFormCostEstimate ?? calculatedCostEstimate);

      currency = amountsLocked
        ? (selectedService.currency || "EUR").trim().toUpperCase()
        : editForm.currency.trim().toUpperCase() || "EUR";
      if (currency.length !== 3) {
        setEditError(t.staff_services_currency_invalid);
        return;
      }
    } else if (editsCostEstimateOnly) {
      costEstimate = optionalMoney(editForm.costEstimate);
      if (Number.isNaN(costEstimate)) {
        setEditError(t.staff_services_cost_invalid);
        return;
      }
    }

    if ((costEstimate ?? 0) < 0 || (actualCost ?? 0) < 0) {
      setEditError(moneyInputMessage("negative", lang));
      return;
    }
    const detailsError = serviceDetailsError(editDetailsKind, editForm.details, lang);
    if (detailsError) {
      setEditError(detailsError);
      return;
    }

    const operationalPayload: ConciergeServiceUpdatePayload = {
      status: editForm.status,
      booking_reference: editForm.bookingReference.trim() || null,
      vendor_name: editForm.vendorName.trim() || null,
      vendor_contact: editForm.vendorContact.trim() || null,
      starts_at: editForm.startsAt ? toRfc3339(editForm.startsAt) : null,
      ends_at: editForm.endsAt ? toRfc3339(editForm.endsAt) : null,
      actual_cost: amountsLocked
        ? selectedService.actual_cost === null || selectedService.actual_cost === undefined
          ? null
          : Number(selectedService.actual_cost)
        : actualCost,
      service_notes: editForm.serviceNotes.trim() || null,
      patient_visible_note: editForm.patientVisibleNote.trim() || null,
      details: serviceDetailsPayload(editDetailsKind, editForm.details),
    };
    const editUnitPricePayload = amountsLocked
      ? selectedService.unit_price === null || selectedService.unit_price === undefined
        ? null
        : Number(selectedService.unit_price)
      : (editForm.providerServiceId || "") !== (selectedService.provider_service_id ?? "")
        ? selectedEditProviderServiceUnitPrice
        : selectedService.unit_price !== null && selectedService.unit_price !== undefined
          ? Number(selectedService.unit_price)
          : selectedEditProviderServiceUnitPrice;
    const updatePayload: ConciergeServiceUpdatePayload =
      canEditProtectedServiceFields
        ? {
            provider_id: amountsLocked
              ? (selectedService.provider_id ?? null)
              : (editForm.providerId || null),
            provider_service_id: amountsLocked
              ? (selectedService.provider_service_id ?? null)
              : (editForm.providerServiceId || null),
            taxonomy_node_id: editForm.taxonomyNodeId || null,
            assigned_concierge_id: editForm.assignedConciergeId || null,
            service_kind: editForm.serviceKind,
            title,
            billing_status: editForm.billingStatus,
            cost_estimate: costEstimate,
            quantity: amountsLocked ? (Number(selectedService.quantity) || 1) : quantity,
            unit_price: editUnitPricePayload,
            currency,
            billing_notes: editForm.billingNotes.trim() || null,
            ...operationalPayload,
          }
        : editsCostEstimateOnly && !amountsLocked
          ? { ...operationalPayload, cost_estimate: costEstimate }
          : operationalPayload;

    setEditBusy(true);
    try {
      let updated = await updateStaffService(selectedService.id, updatePayload);
      const currentOrderId = selectedService.order_linked_directly
        ? selectedService.order_id ?? ""
        : "";
      if (!selectedService.appointment_id && editForm.orderId !== currentOrderId) {
        updated = await updateStaffServiceOrderLink(
          selectedService.id,
          editForm.orderId || null,
        );
      }
      clearStaffServicesCache();
      setEditMode(false);
      setEditError("");
      setEditForm(null);
      onUpdated(updated);
    } catch (err) {
      if (
        err instanceof ApiRequestError &&
        err.code === "concierge_service_completion_before_start"
      ) {
        setEditError(
          lang === "de"
            ? "Der Service kann erst ab seinem Starttag abgeschlossen werden."
            : "Сервис можно завершить не раньше дня его начала.",
        );
        return;
      }
      setEditError(err instanceof Error ? err.message : t.common_failed_update);
    } finally {
      setEditBusy(false);
    }
  }

  return (
    <Sheet requireChanges open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[720px]">
        <OverlayDirtyBaseline version={editMode} />
        <AdminSheetScaffold
          icon={SERVICE_KIND_ICONS[selectedService.service_kind] ?? ConciergeBell}
          title={selectedService.title}
          description={`${selectedService.patient_name} · ${serviceKindLabel(selectedService.service_kind, t)}`}
          bodyClassName="space-y-3 px-4 py-3"
          footer={
            editMode && editForm ? (
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.common_save}
                submittingLabel={t.common_save}
                submitting={editBusy}
                submitDisabled={
                  editBusy ||
                  (canEditProtectedServiceFields && editProviderServicesLoading)
                }
                onCancel={closeEditService}
                onSubmit={handleEditServiceSave}
              />
            ) : undefined
          }
        >
          {editError ? (
            <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
              {editError}
            </div>
          ) : null}
          {editMode && editForm ? (
            <>
              <Section icon={ContactRound} title={t.staff_services_create_section_service}>
                <div className="grid gap-3 md:grid-cols-2">
                  {canEditProtectedServiceFields ? (
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.services_form_service_type}
                      </span>
                      <NativeComboboxSelect
                        value={editForm.serviceKind}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current
                              ? { ...current, serviceKind: event.target.value }
                              : current,
                          )
                        }
                        className={formSelectClassName}
                      >
                        {SERVICE_KIND_OPTIONS.map((kind) => (
                          <option key={kind} value={kind}>
                            {serviceKindLabel(kind, t)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </label>
                  ) : null}
                  <label className="space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_column_status}
                    </span>
                    <NativeComboboxSelect
                      value={editForm.status}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current ? { ...current, status: event.target.value } : current,
                        )
                      }
                      className={formSelectClassName}
                    >
                      {conciergeServiceStatusOptions(
                        selectedService.status ?? editForm.status,
                        user?.role === "ceo" || user?.role === "patient_manager",
                        selectedService.allowed_statuses,
                      ).map((status) => (
                        <option key={status} value={status}>
                          {serviceStatusLabel(status, t)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </label>
                  {canEditProtectedServiceFields ? (
                    <label className="space-y-1.5 text-sm md:col-span-2">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_title}
                      </span>
                      <Input
                        value={editForm.title}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current ? { ...current, title: event.target.value } : current,
                          )
                        }
                        className={formInputClassName}
                        required
                      />
                    </label>
                  ) : null}
                  <label className="space-y-1.5 text-sm md:col-span-2">
                    <span className="text-xs font-medium text-muted-foreground">
                      {orderFieldLabel}
                    </span>
                    {selectedService.appointment_id ? (
                      <span className="block text-sm text-foreground">
                        {selectedService.order_number ?? noOrderLabel}
                      </span>
                    ) : (
                      <NativeComboboxSelect
                        value={editForm.orderId}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current ? { ...current, orderId: event.target.value } : current,
                          )
                        }
                        className={formSelectClassName}
                        aria-label={orderFieldLabel}
                        missingValueLabel={selectedService.order_number ?? undefined}
                      >
                        <option value="">{noOrderLabel}</option>
                        {patientOrders.map((order) => (
                          <option key={order.id} value={order.id}>
                            {order.order_number}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    )}
                  </label>
                </div>
              </Section>

              {canEditProtectedServiceFields ? (
                <Section
                  icon={UserRoundCheck}
                  title={t.staff_services_create_section_assignment}
                >
                  <div className="grid gap-3 md:grid-cols-2">
                    <label className="space-y-1.5 text-sm md:col-span-2">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_provider}
                      </span>
                      <ProviderSelectWithTaxonomyFilter
                        value={editForm.providerId}
                        providers={providers}
                        taxonomyNodes={taxonomyNodes}
                        providerType="non_medical"
                        taxonomyValue={editForm.taxonomyNodeId}
                        taxonomyMode="leaf"
                        providerDisabled={amountsLocked}
                        providerPlaceholder={t.staff_services_optional}
                        taxonomyPlaceholder={t.services_category}
                        taxonomyAllLabel={t.services_category}
                        containerClassName={providerPickerContainerClassName}
                        taxonomySelectClassName={formSelectClassName}
                        providerSelectClassName={formSelectClassName}
                        providerLabel={(provider) => providerOptionLabel(provider, lang)}
                        onTaxonomyChange={(taxonomyNodeId) =>
                          setEditForm((current) =>
                            current ? { ...current, taxonomyNodeId } : current,
                          )
                        }
                        onChange={(providerId) =>
                          setEditForm((current) =>
                            current
                              ? { ...current, providerId, providerServiceId: "" }
                              : current,
                          )
                        }
                      />
                    </label>
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_concierge}
                      </span>
                      <NativeComboboxSelect
                        value={editForm.assignedConciergeId}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current
                              ? { ...current, assignedConciergeId: event.target.value }
                              : current,
                          )
                        }
                        className={formSelectClassName}
                      >
                        <option value="">{t.staff_services_unassigned}</option>
                        {conciergeStaff.map((member) => (
                          <option key={member.id} value={member.id}>
                            {member.name}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </label>
                  </div>
                </Section>
              ) : null}

              <Section icon={CalendarClock} title={t.staff_services_create_section_schedule}>
                <div className="grid gap-3 md:grid-cols-2">
                  <label className="space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_start}
                    </span>
                    <Input
                      type="datetime-local"
                      value={editForm.startsAt}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current ? { ...current, startsAt: event.target.value } : current,
                        )
                      }
                      className={formInputClassName}
                    />
                  </label>
                  <label className="space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_end}
                    </span>
                    <Input
                      type="datetime-local"
                      value={editForm.endsAt}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current ? { ...current, endsAt: event.target.value } : current,
                        )
                      }
                      className={formInputClassName}
                    />
                  </label>
                </div>
              </Section>

              <Section icon={WalletCards} title={t.staff_services_create_section_finance}>
                <div className="grid gap-3 md:grid-cols-2">
                  {canEditProtectedServiceFields ? (
                    <>
                      <label className="space-y-1.5 text-sm md:col-span-2">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.providers_services}
                        </span>
                        <NativeComboboxSelect
                          value={editForm.providerServiceId}
                          onChange={(event) => {
                            const providerServiceId = event.target.value;
                            const service =
                              editProviderServices.find(
                                (item) => item.id === providerServiceId,
                              ) ?? null;
                            const nextTotal = calculatedServiceTotal(
                              service,
                              editForm.quantity,
                            );
                            setEditForm((current) =>
                              current
                                ? {
                                    ...current,
                                    providerServiceId,
                                    title:
                                      !current.title.trim() && service
                                        ? service.service_name
                                        : current.title,
                                    costEstimate:
                                      nextTotal === null
                                        ? current.costEstimate
                                        : formatMoneyInput(nextTotal),
                                    currency: service?.currency ?? current.currency,
                                  }
                                : current,
                            );
                          }}
                          className={formSelectClassName}
                          disabled={
                            amountsLocked ||
                            !editForm.providerId ||
                            editProviderServicesLoading
                          }
                        >
                          <option value="">
                            {editProviderServicesLoading
                              ? t.common_loading
                              : t.staff_services_optional}
                          </option>
                          {editProviderServices.map((service) => (
                            <option key={service.id} value={service.id}>
                              {providerServiceOptionLabel(service)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.invoices_workspace_quantity}
                        </span>
                        <Input
                          type="number"
                          min="1"
                          step="1"
                          inputMode="numeric"
                          {...numberValidityProps(lang)}
                          value={editForm.quantity}
                          disabled={amountsLocked}
                          onChange={(event) => {
                            const quantity = event.target.value;
                            if (!/^\d*$/.test(quantity)) return;
                            const nextTotal = calculatedServiceTotal(
                              selectedEditProviderService,
                              quantity,
                            );
                            setEditForm((current) =>
                              current
                                ? {
                                    ...current,
                                    quantity,
                                    costEstimate:
                                      nextTotal === null
                                        ? current.costEstimate
                                        : formatMoneyInput(nextTotal),
                                  }
                                : current,
                            );
                          }}
                          className={formInputClassName}
                        />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.providers_service_price}
                        </span>
                        <Input
                          readOnly
                          value={
                            selectedEditProviderServiceUnitPrice === null
                              ? selectedService.unit_price
                                ? formatMoneyInput(Number(selectedService.unit_price))
                                : ""
                              : formatMoneyInput(selectedEditProviderServiceUnitPrice)
                          }
                          className={formInputClassName}
                        />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_cost_estimate}
                        </span>
                        <Input
                          inputMode="decimal"
                          readOnly={selectedEditProviderServiceTotal !== null || amountsLocked}
                          value={editForm.costEstimate}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current
                                ? { ...current, costEstimate: event.target.value }
                                : current,
                            )
                          }
                          className={formInputClassName}
                        />
                      </label>
                    </>
                  ) : null}
                  {editsCostEstimateOnly ? (
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_cost_estimate}
                        <PatientVisibilityMark
                          visible={false}
                          label={t.staff_services_hidden_from_patient}
                        />
                      </span>
                      <Input
                        inputMode="decimal"
                        readOnly={amountsLocked}
                        value={editForm.costEstimate}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current
                              ? { ...current, costEstimate: event.target.value }
                              : current,
                          )
                        }
                        className={formInputClassName}
                      />
                    </label>
                  ) : null}
                  <label className="space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_actual_cost}
                    </span>
                    <Input
                      inputMode="decimal"
                      value={editForm.actualCost}
                      readOnly={amountsLocked}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, actualCost: event.target.value }
                            : current,
                        )
                      }
                      className={formInputClassName}
                    />
                    <PostedReceiptsHint
                      serviceId={selectedService.id}
                      actualCost={editForm.actualCost}
                      currency={editForm.currency}
                      lang={lang}
                      enabled={readsServiceReceipts(
                        user?.role,
                        user?.id,
                        selectedService.assigned_concierge_id,
                      )}
                    />
                  </label>
                  {canEditProtectedServiceFields ? (
                    <>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_currency}
                        </span>
                        <Input
                          value={editForm.currency}
                          readOnly={amountsLocked}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current ? { ...current, currency: event.target.value } : current,
                            )
                          }
                          className={formInputClassName}
                          maxLength={3}
                        />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_column_billing}
                        </span>
                        <NativeComboboxSelect
                          value={editForm.billingStatus}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current
                                ? { ...current, billingStatus: event.target.value }
                                : current,
                            )
                          }
                          className={formSelectClassName}
                        >
                          {conciergeBillingStatusOptions(
                            selectedService.billing_status ?? editForm.billingStatus,
                            selectedService.allowed_billing_statuses,
                          ).map((status) => (
                            <option key={status} value={status}>
                              {billingStatusLabel(status, t)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </label>
                    </>
                  ) : null}
                </div>
                {canEditProtectedServiceFields && editProviderServicesError ? (
                  <p className="mt-2 text-xs text-rose-600">{editProviderServicesError}</p>
                ) : null}
              </Section>

              {editDetailsKind ? (
                <Section
                  icon={ClipboardList}
                  title={serviceDetailsTitle(editDetailsKind, lang)}
                >
                  <ServiceDetailsFields
                    kind={editDetailsKind}
                    value={editForm.details}
                    lang={lang}
                    onChange={setEditDetailsField}
                    inputClassName={formInputClassName}
                    textareaClassName={formTextareaClassName}
                    idPrefix="edit-service-details"
                  />
                  <p className="mt-2 text-xs text-muted-foreground">
                    {t.staff_services_visible_to_patient}
                  </p>
                </Section>
              ) : null}

              <Section
                icon={NotebookPen}
                title={t.staff_services_create_section_vendor_notes}
              >
                <div className="grid gap-3 md:grid-cols-2">
                  <label className="space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_booking_reference}
                      <PatientVisibilityMark
                        visible
                        label={t.staff_services_visible_to_patient}
                      />
                    </span>
                    <Input
                      value={editForm.bookingReference}
                      maxLength={SERVICE_TEXT_MAX_LENGTH.bookingReference}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, bookingReference: event.target.value }
                            : current,
                        )
                      }
                      className={formInputClassName}
                    />
                  </label>
                  <label className="space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_vendor}
                      <PatientVisibilityMark
                        visible
                        label={t.staff_services_visible_to_patient}
                      />
                    </span>
                    <Input
                      value={editForm.vendorName}
                      maxLength={SERVICE_TEXT_MAX_LENGTH.vendor}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current ? { ...current, vendorName: event.target.value } : current,
                        )
                      }
                      className={formInputClassName}
                    />
                  </label>
                  <label className="space-y-1.5 text-sm md:col-span-2">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_vendor_contact}
                      <PatientVisibilityMark
                        visible={false}
                        label={t.staff_services_hidden_from_patient}
                      />
                    </span>
                    <Input
                      value={editForm.vendorContact}
                      maxLength={SERVICE_TEXT_MAX_LENGTH.vendor}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, vendorContact: event.target.value }
                            : current,
                        )
                      }
                      className={formInputClassName}
                    />
                  </label>
                  {selectedService.patient_note ? (
                    <div className="space-y-1.5 text-sm md:col-span-2">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_patient_request_note}
                      </span>
                      <p className="whitespace-pre-wrap rounded-md border bg-muted/40 px-3 py-2">
                        {selectedService.patient_note}
                      </p>
                    </div>
                  ) : null}
                  {selectedService.patient_budget ? (
                    <div className="space-y-1.5 text-sm md:col-span-2">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_patient_budget}
                        <PatientVisibilityMark
                          visible
                          label={t.staff_services_visible_to_patient}
                        />
                      </span>
                      <p className="money rounded-md border bg-muted/40 px-3 py-2">
                        {formatPortalCurrency(
                          selectedService.patient_budget,
                          selectedService.currency,
                        )}
                      </p>
                    </div>
                  ) : null}
                  <label className="space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_service_notes}
                      <PatientVisibilityMark
                        visible={false}
                        label={t.staff_services_hidden_from_patient}
                      />
                    </span>
                    <textarea
                      value={editForm.serviceNotes}
                      maxLength={SERVICE_TEXT_MAX_LENGTH.serviceNotes}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, serviceNotes: event.target.value }
                            : current,
                        )
                      }
                      className={formTextareaClassName}
                      rows={4}
                    />
                  </label>
                  <label className="space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_patient_visible_note}
                      <PatientVisibilityMark
                        visible
                        label={t.staff_services_visible_to_patient}
                      />
                    </span>
                    <textarea
                      value={editForm.patientVisibleNote}
                      maxLength={SERVICE_TEXT_MAX_LENGTH.patientVisibleNote}
                      onChange={(event) =>
                        setEditForm((current) =>
                          current
                            ? { ...current, patientVisibleNote: event.target.value }
                            : current,
                        )
                      }
                      className={formTextareaClassName}
                      rows={4}
                    />
                  </label>
                  {canEditProtectedServiceFields ? (
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_billing_notes}
                      </span>
                      <textarea
                        value={editForm.billingNotes}
                        maxLength={SERVICE_TEXT_MAX_LENGTH.billingNotes}
                        onChange={(event) =>
                          setEditForm((current) =>
                            current
                              ? { ...current, billingNotes: event.target.value }
                              : current,
                          )
                        }
                        className={formTextareaClassName}
                        rows={4}
                      />
                    </label>
                  ) : null}
                </div>
              </Section>
            </>
          ) : (
            <>
              <div className="flex flex-wrap justify-end gap-2">
                <ConciergeKeepBookingAction
                  service={selectedService}
                  lang={lang}
                  onKept={onUpdated}
                />
                {selectedService.linked_task_id ? (
                  <Button
                    size="sm"
                    variant="outline"
                    nativeButton={false}
                    render={
                      <StaffLink
                        to={`/task-manager?task=${encodeURIComponent(selectedService.linked_task_id)}`}
                      />
                    }
                  >
                    <ListChecks className="size-3.5" />
                    {uiText("services_open_task", lang)}
                  </Button>
                ) : null}
                <ConciergeProviderBookingAction
                  service={selectedService}
                  lang={lang}
                  onBooked={(updated) => {
                    clearStaffServicesCache();
                    onUpdated(updated);
                  }}
                />
                {canEditService ? (
                  <Button type="button" size="sm" variant="outline" onClick={openEditService}>
                    <Pencil className="size-3.5" />
                    {t.common_edit}
                  </Button>
                ) : null}
              </div>
              <Section icon={ContactRound} title={t.staff_services_create_section_service}>
                <div className="grid gap-1.5 md:grid-cols-2">
                  <ServiceMiniMetric
                    label={t.staff_services_column_status}
                    value={serviceStatusLabel(selectedService.status, t)}
                  />
                  <ServiceMiniMetric
                    label={t.staff_services_column_billing}
                    value={billingStatusLabel(selectedService.billing_status, t)}
                  />
                  <ServiceMiniMetric
                    label={t.staff_services_column_patient}
                    value={`${selectedService.patient_name} (${selectedService.patient_pid})`}
                  />
                  <ServiceMiniMetric
                    label={t.staff_services_column_source}
                    value={serviceSourceLabel(selectedService.request_source, t)}
                  />
                  <ServiceMiniMetric
                    label={t.services_category}
                    value={
                      <ServiceTaxonomyBadge
                        label={serviceTaxonomyLabel(selectedService, lang)}
                        toneKey={selectedService.taxonomy_node_code}
                        fallback={t.common_not_set}
                      />
                    }
                  />
                </div>
              </Section>

              <Section icon={CalendarClock} title={t.staff_services_create_section_schedule}>
                <div className="grid gap-1">
                  <ServiceSummaryLine
                    label={t.staff_services_form_start}
                    value={
                      selectedService.starts_at && (
                        <PortalDateChip timestamp={selectedService.starts_at} />
                      )
                    }
                  />
                  <ServiceSummaryLine
                    label={t.staff_services_form_end}
                    value={
                      selectedService.ends_at && (
                        <PortalDateChip timestamp={selectedService.ends_at} />
                      )
                    }
                  />
                </div>
              </Section>

              {selectedServiceDetailsRows.length > 0 && selectedService.details_kind ? (
                <Section
                  icon={ClipboardList}
                  title={serviceDetailsTitle(
                    selectedService.details_kind as ServiceDetailsKind,
                    lang,
                  )}
                >
                  <div className="grid gap-1" data-testid="service-details-view">
                    {selectedServiceDetailsRows.map((row) => (
                      <ServiceDetailField
                        key={row.key}
                        label={`${row.label} · ${t.staff_services_visible_to_patient}`}
                        value={row.value}
                        multiline={row.key === "dietary_notes" || row.key === "luggage_note"}
                      />
                    ))}
                  </div>
                </Section>
              ) : null}

              <Section
                icon={UserRoundCheck}
                title={t.staff_services_create_section_assignment}
              >
                <div className="grid gap-1">
                  <ServiceDetailField
                    label={t.staff_services_form_provider}
                    value={selectedService.provider_name}
                  />
                  <ServiceDetailField
                    label={t.staff_services_form_concierge}
                    value={selectedService.assigned_concierge_name}
                  />
                  <ServiceDetailField
                    label={orderFieldLabel}
                    value={selectedService.order_number}
                  />
                </div>
              </Section>

              <Section icon={WalletCards} title={t.staff_services_create_section_finance}>
                <div className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,13rem),1fr))] gap-1.5">
                  <ServiceMiniMetric
                    label={t.providers_services}
                    value={selectedService.provider_service_name}
                  />
                  <ServiceMiniMetric
                    label={t.invoices_workspace_quantity}
                    value={selectedService.quantity}
                  />
                  <ServiceMiniMetric
                    label={t.providers_service_price}
                    value={
                      selectedService.unit_price ? (
                        <span className="money">
                          {formatPortalCurrency(selectedService.unit_price)}
                        </span>
                      ) : null
                    }
                  />
                  <ServiceMiniMetric
                    label={t.staff_services_form_cost_estimate}
                    value={
                      selectedService.cost_estimate ? (
                        <span className="money">
                          {formatPortalCurrency(selectedService.cost_estimate)}
                        </span>
                      ) : null
                    }
                  />
                  <ServiceMiniMetric
                    label={t.staff_services_form_actual_cost}
                    value={
                      selectedService.actual_cost ? (
                        <span className="money">
                          {formatPortalCurrency(selectedService.actual_cost)}
                        </span>
                      ) : null
                    }
                  />
                  <ServiceMiniMetric
                    label={t.staff_services_form_currency}
                    value={selectedService.currency}
                  />
                </div>
              </Section>

              <Section
                icon={NotebookPen}
                title={t.staff_services_create_section_vendor_notes}
              >
                <div className="grid gap-1">
                  <ServiceDetailField
                    label={`${t.staff_services_form_booking_reference} · ${t.staff_services_visible_to_patient}`}
                    value={selectedService.booking_reference}
                  />
                  <ServiceDetailField
                    label={`${t.staff_services_form_vendor} · ${t.staff_services_visible_to_patient}`}
                    value={selectedService.vendor_name}
                  />
                  <ServiceDetailField
                    label={t.staff_services_form_vendor_contact}
                    value={selectedService.vendor_contact}
                  />
                  <ServiceDetailField
                    label={t.staff_services_form_patient_request_note}
                    value={selectedService.patient_note ?? null}
                    multiline
                  />
                  <ServiceSummaryLine
                    label={`${t.staff_services_form_patient_budget} · ${t.staff_services_visible_to_patient}`}
                    value={
                      selectedService.patient_budget ? (
                        <span className="money">
                          {formatPortalCurrency(
                            selectedService.patient_budget,
                            selectedService.currency,
                          )}
                        </span>
                      ) : null
                    }
                  />
                  <ServiceDetailField
                    label={`${t.staff_services_form_service_notes} · ${t.staff_services_hidden_from_patient}`}
                    value={localizeTaskNote(selectedService.service_notes, lang) || null}
                    multiline
                  />
                  <ServiceDetailField
                    label={`${t.staff_services_form_patient_visible_note} · ${t.staff_services_visible_to_patient}`}
                    value={selectedService.patient_visible_note ?? null}
                    multiline
                  />
                  <ServiceDetailField
                    label={t.staff_services_form_billing_notes}
                    value={selectedService.billing_notes}
                    multiline
                  />
                </div>
              </Section>
            </>
          )}
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}

export default ServiceDetailSheet;
