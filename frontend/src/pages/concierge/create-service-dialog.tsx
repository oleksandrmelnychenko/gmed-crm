import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import {
  CalendarClock,
  CalendarPlus,
  ClipboardList,
  ContactRound,
  NotebookPen,
  UserRoundCheck,
  WalletCards,
} from "lucide-react";

import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { SheetFormFooter } from "@/components/admin-page-patterns";
import { conciergeSaleGross } from "@/components/order-budget/order-budget";
import { OrderBudgetIndicator } from "@/components/order-budget/order-budget-indicator";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { apiFetch, clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang, useLanguageBound } from "@/lib/i18n";
import { moneyInputMessage, roundCents } from "@/lib/money";
import { numberValidityProps } from "@/lib/number-validity";
import { cn } from "@/lib/utils";
import { providerOptionLabel } from "@/pages/appointments/model/provider-taxonomy";
import { toRfc3339 } from "@/pages/appointments/model/workflow-helpers";
import {
  serviceDetailsError,
  serviceDetailsKind,
  serviceDetailsPayload,
  serviceDetailsTitle,
  taxonomyCodeOf,
  type ServiceDetailsKey,
} from "@/pages/concierge/service-details";
import { ServiceDetailsFields } from "@/pages/concierge/service-details-fields";
import { SERVICE_TEXT_MAX_LENGTH } from "@/pages/concierge/model";
import {
  PatientVisibilityMark,
  SERVICE_KIND_OPTIONS,
  SERVICE_LOOKUPS_CACHE_TTL_MS,
  blankCreateServiceForm,
  calculatedServiceTotal,
  formInputClassName,
  formatMoneyInput,
  formSelectClassName,
  formTextareaClassName,
  integerInputValue,
  openServiceOrders,
  optionalMoney,
  patientOptionLabel,
  providerPickerContainerClassName,
  providerServiceOptionLabel,
  providerServiceUnitPrice,
  serviceKindLabel,
  type CreateServiceFormState,
  type PatientOption,
  type ProviderOption,
  type ServiceOrderOption,
  type StaffConciergeService,
  type StaffOption,
} from "@/pages/concierge/service-form";
import { fetchProviderDetail, fetchProviderTaxonomy } from "@/pages/providers/data/provider-api";
import type { ProviderTaxonomyNode, ServiceItem } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import { autoFilledCostEstimate } from "@/pages/services.model";

/** The patient and order the form opens with (an order's planning, a deep link). */
export type CreateConciergeServiceInitial = {
  patientId?: string;
  orderId?: string;
};

type CreateConciergeServiceDialogProps = {
  open: boolean;
  initial?: CreateConciergeServiceInitial | null;
  onClose: () => void;
  /** The server's new service; the caller closes the dialog. */
  onCreated: (created: StaffConciergeService) => void;
};

type ServiceLookups = {
  patients: PatientOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  conciergeStaff: StaffOption[];
};

const EMPTY_LOOKUPS: ServiceLookups = {
  patients: [],
  providers: [],
  taxonomyNodes: [],
  conciergeStaff: [],
};

const DIALOG_LANGUAGE_HELPERS = { providerServiceOptionLabel };

/**
 * «Добавить консьерж-сервис»: the services page's create form, also opened
 * right on an order's planning (owner 2026-11-30: «чому РЕДІРЕКТ?»).
 */
export function CreateConciergeServiceDialog({
  open,
  initial,
  onClose,
  onCreated,
}: CreateConciergeServiceDialogProps) {
  const { providerServiceOptionLabel } = useLanguageBound(DIALOG_LANGUAGE_HELPERS);
  const { lang, t } = useLang();
  const { user } = useAuth();
  // A concierge creates services for itself; others pick the concierge
  // explicitly instead of getting the first one of the list.
  const defaultConciergeId = user?.role === "concierge" ? user.id : "";
  const [form, setForm] = useState<CreateServiceFormState>(() =>
    blankCreateServiceForm(defaultConciergeId),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [{ patients, providers, taxonomyNodes, conciergeStaff }, setLookups] =
    useState<ServiceLookups>(EMPTY_LOOKUPS);
  const [lookupsLoading, setLookupsLoading] = useState(false);
  const [providerServices, setProviderServices] = useState<ServiceItem[]>([]);
  const [providerServicesLoading, setProviderServicesLoading] = useState(false);
  const [providerServicesError, setProviderServicesError] = useState("");
  // The open orders of the patient: a service linked to one counts for its
  // «non-medical services» gate (QA 2026-11-11 L1).
  const [patientOrders, setPatientOrders] = useState<ServiceOrderOption[]>([]);
  const lastAutoTitleRef = useRef<string>("");
  // The estimate the catalogue item filled in last: a catalogue change
  // replaces only that value or an empty field, never a typed one (QA D-4).
  const lastAutoCostEstimateRef = useRef<string>("");
  const orderFieldLabel = lang === "de" ? "Auftrag" : "Заказ";
  const noOrderLabel = lang === "de" ? "Ohne Auftrag" : "Без заказа";

  const initialPatientId = initial?.patientId?.trim() ?? "";
  const initialOrderId = initial?.orderId?.trim() ?? "";
  // Every opening starts a clean form with the given patient and order.
  useEffect(() => {
    if (!open) return;
    setError("");
    setBusy(false);
    setForm({
      ...blankCreateServiceForm(defaultConciergeId),
      patientId: initialPatientId,
      orderId: initialPatientId ? initialOrderId : "",
    });
    lastAutoTitleRef.current = "";
    lastAutoCostEstimateRef.current = "";
  }, [open, initialPatientId, initialOrderId, defaultConciergeId]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setLookupsLoading(true);
    Promise.all([
      apiFetch<PatientOption[]>("/patients?active_only=true", {
        cacheTtlMs: SERVICE_LOOKUPS_CACHE_TTL_MS,
      }),
      apiFetch<ProviderOption[]>("/providers?provider_type=non_medical&active_only=true", {
        cacheTtlMs: SERVICE_LOOKUPS_CACHE_TTL_MS,
      }),
      apiFetch<StaffOption[]>("/appointments/meta/staff", {
        cacheTtlMs: SERVICE_LOOKUPS_CACHE_TTL_MS,
      }),
      fetchProviderTaxonomy("non_medical"),
    ])
      .then(([patientRows, providerRows, staffRows, taxonomy]) => {
        if (cancelled) return;
        setLookups({
          patients: patientRows,
          providers: providerRows.filter((provider) => provider.provider_type === "non_medical"),
          taxonomyNodes: taxonomy.nodes.filter((node) => node.is_active),
          conciergeStaff: staffRows.filter((member) => member.role === "concierge"),
        });
      })
      .catch((err: unknown) => {
        if (!cancelled) setError(err instanceof Error ? err.message : t.staff_services_lookup_failed);
      })
      .finally(() => {
        if (!cancelled) setLookupsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, t]);

  useEffect(() => {
    let cancelled = false;
    if (!open || !form.patientId) {
      setPatientOrders([]);
      return () => {
        cancelled = true;
      };
    }
    apiFetch<ServiceOrderOption[]>(`/orders?patient_id=${encodeURIComponent(form.patientId)}`)
      .then((rows) => {
        if (!cancelled) setPatientOrders(openServiceOrders(rows));
      })
      .catch(() => {
        if (!cancelled) setPatientOrders([]);
      });
    return () => {
      cancelled = true;
    };
  }, [open, form.patientId]);

  useEffect(() => {
    let cancelled = false;
    if (!open || !form.providerId) {
      setProviderServices([]);
      setProviderServicesError("");
      setProviderServicesLoading(false);
      setForm((current) =>
        current.providerServiceId ? { ...current, providerServiceId: "" } : current,
      );
      return () => {
        cancelled = true;
      };
    }
    setProviderServicesLoading(true);
    setProviderServicesError("");
    fetchProviderDetail(form.providerId)
      .then((provider) => {
        if (cancelled) return;
        setProviderServices(provider.services);
        setForm((current) =>
          !current.providerServiceId ||
          provider.services.some((service) => service.id === current.providerServiceId)
            ? current
            : { ...current, providerServiceId: "" },
        );
      })
      .catch((err: unknown) => {
        if (cancelled) return;
        setProviderServices([]);
        setProviderServicesError(err instanceof Error ? err.message : t.staff_services_lookup_failed);
      })
      .finally(() => {
        if (!cancelled) setProviderServicesLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [form.providerId, open, t.staff_services_lookup_failed]);

  const selectedPatient = useMemo(
    () => patients.find((patient) => patient.id === form.patientId) ?? null,
    [form.patientId, patients],
  );
  // The own fields follow the service kind (rides) or the chosen category.
  const detailsKind = serviceDetailsKind(
    form.serviceKind,
    taxonomyCodeOf(form.taxonomyNodeId, taxonomyNodes),
  );
  const setDetailsField = (key: ServiceDetailsKey, value: string) =>
    setForm((current) => ({ ...current, details: { ...current.details, [key]: value } }));
  const selectedProviderService = useMemo(
    () => providerServices.find((service) => service.id === form.providerServiceId) ?? null,
    [form.providerServiceId, providerServices],
  );
  const selectedProviderServiceUnitPrice = useMemo(
    () => providerServiceUnitPrice(selectedProviderService),
    [selectedProviderService],
  );
  const selectedProviderServiceTotal = useMemo(
    () => calculatedServiceTotal(selectedProviderService, form.quantity),
    [form.quantity, selectedProviderService],
  );

  const handleServiceKindChange = (nextKind: string) => {
    const nextAutoTitle = serviceKindLabel(nextKind, t);
    const previousAutoTitle = lastAutoTitleRef.current;
    setForm((current) => {
      const userEditedTitle =
        current.title.trim().length > 0 && current.title !== previousAutoTitle;
      const nextTitle = userEditedTitle ? current.title : nextAutoTitle;
      return { ...current, serviceKind: nextKind, title: nextTitle };
    });
    lastAutoTitleRef.current = nextAutoTitle;
  };

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    setError("");

    const title = form.title.trim();
    if (!form.patientId) {
      setError(t.staff_services_patient_required);
      return;
    }
    if (!title) {
      setError(t.staff_services_title_required);
      return;
    }

    const quantity = integerInputValue(form.quantity);
    if (!Number.isFinite(quantity) || quantity <= 0) {
      setError(t.staff_services_quantity_integer_required);
      return;
    }

    const calculatedCostEstimate =
      selectedProviderServiceTotal === null ? null : roundCents(selectedProviderServiceTotal);
    // A typed estimate wins; the catalogue total only fills an empty field (D-4).
    const costEstimate = optionalMoney(form.costEstimate) ?? calculatedCostEstimate;
    const actualCost = optionalMoney(form.actualCost);
    if (Number.isNaN(costEstimate) || Number.isNaN(actualCost)) {
      setError(t.staff_services_cost_invalid);
      return;
    }
    // Never negative, like the server (D-1).
    if ((costEstimate ?? 0) < 0 || (actualCost ?? 0) < 0) {
      setError(moneyInputMessage("negative", lang));
      return;
    }

    const currency = form.currency.trim().toUpperCase() || "EUR";
    if (currency.length !== 3) {
      setError(t.staff_services_currency_invalid);
      return;
    }
    const detailsError = serviceDetailsError(detailsKind, form.details, lang);
    if (detailsError) {
      setError(detailsError);
      return;
    }

    setBusy(true);
    try {
      const created = await apiFetch<StaffConciergeService>("/concierge-services", {
        method: "POST",
        body: JSON.stringify({
          patient_id: form.patientId,
          order_id: form.orderId || null,
          provider_id: form.providerId || null,
          provider_service_id: form.providerServiceId || null,
          taxonomy_node_id: form.taxonomyNodeId || null,
          assigned_concierge_id: form.assignedConciergeId || null,
          service_kind: form.serviceKind,
          title,
          booking_reference: form.bookingReference.trim() || null,
          vendor_name: form.vendorName.trim() || null,
          vendor_contact: form.vendorContact.trim() || null,
          starts_at: form.startsAt ? toRfc3339(form.startsAt) : null,
          ends_at: form.endsAt ? toRfc3339(form.endsAt) : null,
          cost_estimate: costEstimate,
          actual_cost: actualCost,
          quantity,
          unit_price: selectedProviderServiceUnitPrice,
          currency,
          service_notes: form.serviceNotes.trim() || null,
          patient_visible_note: form.patientVisibleNote.trim() || null,
          billing_notes: form.billingNotes.trim() || null,
          details: serviceDetailsPayload(detailsKind, form.details),
        }),
      });
      clearApiCache("/concierge-services");
      onCreated(created);
    } catch (err) {
      setError(err instanceof Error ? err.message : t.staff_services_create_failed);
    } finally {
      setBusy(false);
    }
  }

  return (
        <Dialog open={open} onOpenChange={(next) => (next ? undefined : onClose())}>
              <AdminDialogScaffold
                onSubmit={handleSubmit}
                maxWidthClassName="sm:max-w-[760px]"
                icon={CalendarPlus}
                title={t.staff_services_create_title}
                description={
                  selectedPatient
                    ? patientOptionLabel(selectedPatient)
                    : t.staff_services_create_description
                }
                footer={
                  <SheetFormFooter
                    cancelLabel={t.common_cancel}
                    submitLabel={t.common_save}
                    submittingLabel={t.common_save}
                    submitting={busy}
                    submitDisabled={busy || lookupsLoading}
                    onCancel={onClose}
                  />
                }
              >
                <div className="space-y-3 rounded-xl">
                  {error ? (
                    <div className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
                      {error}
                    </div>
                  ) : null}

                  <AdminFormSection icon={ContactRound} title={t.staff_services_create_section_service}>
                    {/* One column never wider than the form: a long patient name no longer scrolls the form sideways on a phone (QA 2026-11-11, B-19). */}
                    <div className="grid grid-cols-[minmax(0,1fr)] gap-3 sm:grid-cols-2">
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_patient}
                        </span>
                        <NativeComboboxSelect
                          required
                          value={form.patientId}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, patientId: event.target.value, orderId: "" }))
                          }
                          className={formSelectClassName}
                        >
                          <option value="">{t.staff_services_select}</option>
                          {patients.map((patient) => (
                            <option key={patient.id} value={patient.id}>
                              {patientOptionLabel(patient)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </label>

                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">{orderFieldLabel}</span>
                        <NativeComboboxSelect
                          value={form.orderId}
                          disabled={!form.patientId}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, orderId: event.target.value }))
                          }
                          className={formSelectClassName}
                          aria-label={orderFieldLabel}
                        >
                          <option value="">{noOrderLabel}</option>
                          {patientOrders.map((order) => (
                            <option key={order.id} value={order.id}>
                              {order.order_number}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                        <OrderBudgetIndicator
                          orderId={form.orderId || null}
                          lang={lang}
                          deltaGross={(budget) =>
                            conciergeSaleGross(
                              budget,
                              (selectedProviderServiceUnitPrice ?? 0) * integerInputValue(form.quantity),
                            )
                          }
                          testId="concierge-service-budget"
                        />
                      </label>

                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_kind}
                        </span>
                        <NativeComboboxSelect
                          value={form.serviceKind}
                          onChange={(event) => handleServiceKindChange(event.target.value)}
                          className={formSelectClassName}
                        >
                          {SERVICE_KIND_OPTIONS.map((kind) => (
                            <option key={kind} value={kind}>
                              {serviceKindLabel(kind, t)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </label>
                    </div>

                    <label className="block space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_title}
                      </span>
                      <Input
                        required
                        {...numberValidityProps(lang)}
                        value={form.title}
                        onChange={(event) =>
                          setForm((current) => ({ ...current, title: event.target.value }))
                        }
                        className={formInputClassName}
                      />
                    </label>
                  </AdminFormSection>

                  <AdminFormSection icon={UserRoundCheck} title={t.staff_services_create_section_assignment}>
                    {/* minmax(0, 1fr) columns and min-w-0: a long name stays inside the 390 px dialog (QA D-10). */}
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                      <label className="min-w-0 space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_concierge}
                        </span>
                        <NativeComboboxSelect
                          value={form.assignedConciergeId}
                          onChange={(event) =>
                            setForm((current) => ({
                              ...current,
                              assignedConciergeId: event.target.value,
                            }))
                          }
                          className={cn(formSelectClassName, "w-full min-w-0 max-w-full")}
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
                  </AdminFormSection>

                  <AdminFormSection icon={CalendarClock} title={t.staff_services_create_section_schedule}>
                    <div className="grid gap-3 sm:grid-cols-2">
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_start}
                        </span>
                        <Input
                          type="datetime-local"
                          value={form.startsAt}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, startsAt: event.target.value }))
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
                          value={form.endsAt}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, endsAt: event.target.value }))
                          }
                          className={formInputClassName}
                        />
                      </label>
                    </div>
                  </AdminFormSection>

                  <AdminFormSection icon={WalletCards} title={t.staff_services_create_section_finance}>
                    <div className="grid gap-3 sm:grid-cols-3">
                      <label className="space-y-1.5 text-sm sm:col-span-3">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_provider}
                        </span>
                        <ProviderSelectWithTaxonomyFilter
                          value={form.providerId}
                          providers={providers}
                          taxonomyNodes={taxonomyNodes}
                          providerType="non_medical"
                          taxonomyValue={form.taxonomyNodeId}
                          taxonomyMode="leaf"
                          providerPlaceholder={t.staff_services_optional}
                          taxonomyPlaceholder={t.services_category}
                          taxonomyAllLabel={t.services_category}
                          containerClassName={providerPickerContainerClassName}
                          taxonomySelectClassName={formSelectClassName}
                          providerSelectClassName={formSelectClassName}
                          providerLabel={(provider) => providerOptionLabel(provider, lang)}
                          onTaxonomyChange={(taxonomyNodeId) =>
                            setForm((current) => ({
                              ...current,
                              taxonomyNodeId,
                            }))
                          }
                          onChange={(providerId) =>
                            setForm((current) => ({
                              ...current,
                              providerId,
                              providerServiceId: "",
                            }))
                          }
                        />
                      </label>

                      <label className="space-y-1.5 text-sm sm:col-span-2">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.providers_services}
                        </span>
                        <NativeComboboxSelect
                          value={form.providerServiceId}
                          onChange={(event) => {
                            const providerServiceId = event.target.value;
                            const service =
                              providerServices.find((item) => item.id === providerServiceId) ??
                              null;
                            const nextTotal = calculatedServiceTotal(
                              service,
                              form.quantity,
                            );
                            const previousAuto = lastAutoCostEstimateRef.current;
                            const nextAuto = nextTotal === null ? "" : formatMoneyInput(nextTotal);
                            setForm((current) => ({
                              ...current,
                              providerServiceId,
                              title:
                                !current.title.trim() && service
                                  ? service.service_name
                                  : current.title,
                              costEstimate: autoFilledCostEstimate(current.costEstimate, previousAuto, nextAuto),
                              currency: service?.currency ?? current.currency,
                            }));
                            lastAutoCostEstimateRef.current = nextAuto;
                          }}
                          className={formSelectClassName}
                          disabled={!form.providerId || providerServicesLoading}
                        >
                          <option value="">
                            {providerServicesLoading
                              ? t.common_loading
                              : t.staff_services_optional}
                          </option>
                          {providerServices.map((service) => (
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
                          value={form.quantity}
                          onChange={(event) => {
                            const quantity = event.target.value;
                            if (!/^\d*$/.test(quantity)) return;
                            const nextTotal = calculatedServiceTotal(
                              selectedProviderService,
                              quantity,
                            );
                            const previousAuto = lastAutoCostEstimateRef.current;
                            const nextAuto = nextTotal === null ? "" : formatMoneyInput(nextTotal);
                            setForm((current) => ({
                              ...current,
                              quantity,
                              costEstimate: autoFilledCostEstimate(current.costEstimate, previousAuto, nextAuto),
                            }));
                            lastAutoCostEstimateRef.current = nextAuto;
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
                            selectedProviderServiceUnitPrice === null
                              ? ""
                              : formatMoneyInput(selectedProviderServiceUnitPrice)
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
                          value={form.costEstimate}
                          onChange={(event) =>
                            setForm((current) => ({
                              ...current,
                              costEstimate: event.target.value,
                            }))
                          }
                          className={formInputClassName}
                        />
                        {selectedProviderServiceTotal !== null
                          && form.costEstimate.trim()
                          && form.costEstimate !== formatMoneyInput(selectedProviderServiceTotal) ? (
                          <span className="block text-xs text-muted-foreground">
                            {lang === "de"
                              ? `Weicht vom Katalogpreis ab (${formatMoneyInput(selectedProviderServiceTotal)}); Ihre Schätzung wird gespeichert.`
                              : `Отличается от цены каталога (${formatMoneyInput(selectedProviderServiceTotal)}); сохранится ваша оценка.`}
                          </span>
                        ) : null}
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_actual_cost}
                        </span>
                        <Input
                          inputMode="decimal"
                          value={form.actualCost}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, actualCost: event.target.value }))
                          }
                          className={formInputClassName}
                        />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_currency}
                        </span>
                        <Input
                          value={form.currency}
                          maxLength={3}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, currency: event.target.value }))
                          }
                          className={cn(formInputClassName, "uppercase")}
                        />
                      </label>
                      {providerServicesError ? (
                        <div className="sm:col-span-3 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-800">
                          {providerServicesError}
                        </div>
                      ) : null}
                    </div>
                  </AdminFormSection>

                  {detailsKind ? (
                    <AdminFormSection icon={ClipboardList} title={serviceDetailsTitle(detailsKind, lang)}>
                      <ServiceDetailsFields
                        kind={detailsKind}
                        value={form.details}
                        lang={lang}
                        onChange={setDetailsField}
                        inputClassName={formInputClassName}
                        textareaClassName={formTextareaClassName}
                        idPrefix="create-service-details"
                      />
                      <p className="mt-2 text-xs text-muted-foreground">{t.staff_services_visible_to_patient}</p>
                    </AdminFormSection>
                  ) : null}

                  <AdminFormSection icon={NotebookPen} title={t.staff_services_create_section_vendor_notes}>
                    <div className="grid gap-3 sm:grid-cols-2">
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_booking_reference}
                          <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                        </span>
                        <Input
                          value={form.bookingReference}
                          maxLength={SERVICE_TEXT_MAX_LENGTH.bookingReference}
                          onChange={(event) =>
                            setForm((current) => ({
                              ...current,
                              bookingReference: event.target.value,
                            }))
                          }
                          className={formInputClassName}
                        />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_vendor}
                          <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                        </span>
                        <Input
                          value={form.vendorName}
                          maxLength={SERVICE_TEXT_MAX_LENGTH.vendor}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, vendorName: event.target.value }))
                          }
                          className={formInputClassName}
                        />
                      </label>
                    </div>

                    <label className="block space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_vendor_contact}
                        <PatientVisibilityMark visible={false} label={t.staff_services_hidden_from_patient} />
                      </span>
                      <Input
                        value={form.vendorContact}
                        maxLength={SERVICE_TEXT_MAX_LENGTH.vendor}
                        onChange={(event) =>
                          setForm((current) => ({ ...current, vendorContact: event.target.value }))
                        }
                        className={formInputClassName}
                      />
                    </label>

                    <div className="grid gap-3 sm:grid-cols-2">
                      <label className="block space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_service_notes}
                          <PatientVisibilityMark visible={false} label={t.staff_services_hidden_from_patient} />
                        </span>
                        <textarea
                          value={form.serviceNotes}
                          maxLength={SERVICE_TEXT_MAX_LENGTH.serviceNotes}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, serviceNotes: event.target.value }))
                          }
                          className={formTextareaClassName}
                          rows={4}
                        />
                      </label>

                      <label className="block space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_patient_visible_note}
                          <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                        </span>
                        <textarea
                          value={form.patientVisibleNote}
                          maxLength={SERVICE_TEXT_MAX_LENGTH.patientVisibleNote}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, patientVisibleNote: event.target.value }))
                          }
                          className={formTextareaClassName}
                          rows={4}
                        />
                      </label>

                      <label className="block space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_billing_notes}
                        </span>
                        <textarea
                          value={form.billingNotes}
                          maxLength={SERVICE_TEXT_MAX_LENGTH.billingNotes}
                          onChange={(event) =>
                            setForm((current) => ({ ...current, billingNotes: event.target.value }))
                          }
                          className={formTextareaClassName}
                          rows={4}
                        />
                      </label>
                    </div>
                  </AdminFormSection>
                </div>
              </AdminDialogScaffold>
        </Dialog>
  );
}
