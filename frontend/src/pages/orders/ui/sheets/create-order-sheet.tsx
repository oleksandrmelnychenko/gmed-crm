import { useEffect, useMemo, useState, type FormEvent } from "react";
import {
  CalendarRange,
  ClipboardList,
  ClipboardPlus,
  FolderOpen,
  HandCoins,
  ListOrdered,
  LoaderCircle,
  NotebookText,
  UserRoundCheck,
} from "lucide-react";
import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Banner,
  Field,
  selectClass as selectClassName,
  textareaClass as textareaClassName,
} from "@/components/ui-shell";
import { agencyCatalogItemDescription, agencyCatalogItemName } from "@/lib/agency-service-labels";
import { appDateKey } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { recheckBadgeClass } from "../../appearance/status-appearance";
import { createOrder, fetchPatientOrderRecheck } from "../../data/order-api";
import { runWithFinally } from "../../model/async-task";
import {
  isCreateOrderPatientChange,
  resolveCreateOrderSubmitBlock,
} from "../../model/create-order-gate";
import { debtRecheckCopy } from "../../model/debt-recheck";
import { orderPeriodPastWarning } from "../../model/order-date-warnings";
import {
  blankCreateOrderForm,
  optString,
  patientLabel,
  useOrderLabels,
} from "../../model/order-model";
import {
  orderPrepaymentError,
  orderPrepaymentErrorMessage,
  orderPrepaymentPayload,
} from "../../model/order-prepayment";
import { createOrderPageLabels } from "../../model/orders-page-helpers";
import type {
  CreateOrderFormState,
  PatientOption,
  PatientOrderRecheck,
} from "../../model/types";
import { OrderExistingPatientDocuments } from "../order-existing-patient-documents";
import { orderPeriodError } from "../order-period-card";
import { OrderPrepaymentFields } from "../order-prepayment-fields";
import { OrderSheetSection } from "../shared/orders-primitives";

export type CreateOrderSheetProps = {
  open: boolean;
  initialPatientId: string;
  requestedAgencyServiceId: string;
  patients: PatientOption[];
  agencyServices: AgencyServiceItem[];
  agencyServicesLoaded: boolean;
  onClose: (clearRequestedService: boolean) => void;
  onCreated: (orderId: string, patientId: string, agencyServiceId: string) => void;
};

function recheckCheckLabel(
  check: PatientOrderRecheck["checks"][number],
  lang: string,
  l: ReturnType<typeof createOrderPageLabels>["l"],
  debtLabel: string,
): string {
  switch (check.key) {
    case "base_data":
      return l("orders_stammdaten_vollstandig");
    case "compliance":
      return l("orders_compliance_dokumente_gultig");
    case "confidentiality_release":
      return lang === "de"
        ? "Schweigepflichtsentbindung unterschrieben"
        : "Освобождение от врачебной тайны подписано";
    case "identity":
      return l("orders_identitat_verifiziert");
    case "document_pack":
      return l("orders_erforderliche_patientendokumente_vollstandig");
    case "contract":
      return l("orders_vertragsunterlagen_gultig");
    case "debt_clear":
      return debtLabel;
    case "passport_valid":
      return l("orders_recheck_passport_valid");
    default:
      return check.label;
  }
}

function CreateOrderRecheckSection({
  patientId,
  lang,
  t,
  labels,
  recheckMissingFieldLabel,
  createRecheck,
  createRecheckLoading,
  createRecheckError,
  onOpenPatient,
}: {
  patientId: string;
  lang: string;
  t: ReturnType<typeof useLang>["t"];
  labels: ReturnType<typeof createOrderPageLabels>;
  recheckMissingFieldLabel: ReturnType<typeof useOrderLabels>["recheckMissingFieldLabel"];
  createRecheck: PatientOrderRecheck | null;
  createRecheckLoading: boolean;
  createRecheckError: string | null;
  onOpenPatient: (patientId: string) => void;
}) {
  const {
    l,
    formatMoney,
    debtStatusLabel,
    frameworkContractStatusLabel,
    localizedBlockingReason,
  } = labels;
  const createDebtCopy = debtRecheckCopy(
    createRecheck?.overdue_invoice_count ?? 0,
    createRecheck?.debt_management?.overdue_invoices,
    lang,
  );

  return (
    <OrderSheetSection
      icon={UserRoundCheck}
      title={l("orders_re_check_fur_bestandskunden")}
    >
      <div className="space-y-4">
        {createRecheck ? (
          <div className="flex flex-wrap items-start justify-between gap-3">
            <Badge
              variant="outline"
              className={cn(
                "rounded-full",
                !createRecheck.requires_recheck || createRecheck.can_create_order
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : "border-amber-200 bg-amber-50 text-amber-700",
              )}
            >
              {!createRecheck.requires_recheck
                ? l("orders_nicht_erforderlich")
                : createRecheck.can_create_order
                  ? l("orders_bereit_fur_auftrag")
                  : l("orders_blockiert_2")}
            </Badge>
          </div>
        ) : null}

        {createRecheckLoading ? (
          <div className="mt-3 flex items-center gap-2 text-sm text-muted-foreground">
            <LoaderCircle className="size-4 animate-spin" />
            {l("orders_patienten_re_check_wird_geladen")}
          </div>
        ) : null}

        {createRecheckError ? (
          <div className="mt-3 rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
            {createRecheckError}
          </div>
        ) : null}

        {createRecheck ? (
          <div className="mt-4 space-y-4">
            {createRecheck.requires_recheck ? (
              <div className="grid gap-2 sm:grid-cols-2">
                {createRecheck.checks.map((check) => (
                  <div
                    key={check.key}
                    className="rounded-lg border border-border/70 bg-card px-3 py-2"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-sm text-foreground">
                        {recheckCheckLabel(check, lang, l, createDebtCopy.label)}
                      </span>
                      {check.key === "passport_valid" && check.status === "unknown" ? (
                        <Badge
                          variant="outline"
                          className="rounded-full border-slate-200 bg-slate-50 text-slate-600"
                        >
                          {t.common_not_set}
                        </Badge>
                      ) : check.key === "passport_valid" &&
                        (check.status === "expired" || check.status === "expiring") ? (
                        <Badge
                          variant="outline"
                          className={cn(
                            "rounded-full",
                            check.status === "expired"
                              ? "border-rose-200 bg-rose-50 text-rose-700"
                              : "border-amber-200 bg-amber-50 text-amber-700",
                          )}
                        >
                          {check.status === "expired"
                            ? l("orders_recheck_passport_expired")
                            : l("orders_recheck_passport_expiring")}
                        </Badge>
                      ) : check.key === "debt_clear" && createDebtCopy.overdue ? (
                        <Badge
                          variant="outline"
                          className="rounded-full border-amber-200 bg-amber-50 text-amber-700"
                        >
                          {createDebtCopy.badge}
                        </Badge>
                      ) : (
                        <Badge
                          variant="outline"
                          className={cn("rounded-full", recheckBadgeClass(check.passed))}
                        >
                          {check.passed
                            ? t.common_yes
                            : l("orders_aktualisierung_notig")}
                        </Badge>
                      )}
                    </div>
                    {check.key === "debt_clear" && createDebtCopy.invoices.length ? (
                      <ul className="mt-1 space-y-0.5 text-xs text-muted-foreground">
                        {createDebtCopy.invoices.map((line) => (
                          <li key={line}>{line}</li>
                        ))}
                      </ul>
                    ) : null}
                    {check.key === "passport_valid" &&
                    check.expiry &&
                    (check.status === "expired" || check.status === "expiring") ? (
                      <p className="mt-1 text-xs text-muted-foreground">
                        {l("orders_recheck_passport_expires_on")} {check.expiry}
                        {check.status === "expiring" &&
                        typeof check.days_until_expiry === "number"
                          ? ` · ${check.days_until_expiry} ${l("orders_recheck_days")}`
                          : ""}
                      </p>
                    ) : null}
                  </div>
                ))}
              </div>
            ) : (
              <div className="rounded-xl border border-emerald-200 bg-emerald-50 p-3 text-sm text-emerald-800">
                {createRecheck.reason
                  ? localizedBlockingReason(createRecheck.reason)
                  : l("orders_vor_dem_ersten_operativen_auftrag_ist_kein_bestandskunde")}
              </div>
            )}

            {createRecheck.requires_recheck &&
            createRecheck.base_data_missing_fields.length ? (
              <div className="rounded-xl border border-amber-200 bg-amber-50 p-3 text-sm text-amber-800">
                {l("orders_fehlende_stammdaten")}:{" "}
                {createRecheck.base_data_missing_fields
                  .map((field) =>
                    recheckMissingFieldLabel(
                      field,
                      {
                        primary_contact: l("orders_hauptkontakt"),
                        country: l("orders_land"),
                        language: l("orders_bevorzugte_sprache"),
                      },
                      t,
                    ),
                  )
                  .join(", ")}
              </div>
            ) : null}

            {createRecheck.requires_recheck && createRecheck.blocking_reasons.length ? (
              <div className="rounded-xl border border-amber-200 bg-amber-50 p-3 text-sm text-amber-800">
                <div className="font-medium">{l("orders_blockierende_grunde")}</div>
                <ul className="mt-2 list-disc space-y-1 pl-5">
                  {createRecheck.blocking_reasons.map((reason) => (
                    <li key={reason}>{localizedBlockingReason(reason)}</li>
                  ))}
                </ul>
              </div>
            ) : createRecheck.requires_recheck ? (
              <div className="rounded-xl border border-emerald-200 bg-emerald-50 p-3 text-sm text-emerald-800">
                {l("orders_der_bestandskunden_re_check_ist_vollstandig_der_patient")}
              </div>
            ) : null}

            <div className="flex flex-wrap items-center justify-between gap-3 text-xs text-muted-foreground">
              <div className="space-y-1">
                <div>
                  {createRecheck.requires_recheck &&
                  !createRecheck.document_pack_ready &&
                  createRecheck.document_alerts.missing_count > 0
                    ? l("orders_recheck_missing_required_documents_count", {
                        count: createRecheck.document_alerts.missing_count,
                      })
                    : createRecheck.requires_recheck
                      ? l("orders_erforderliches_dokumentenpaket_ist_vollstandig")
                      : l("orders_fur_bestandskundendokumente_ist_noch_kein_check_erforder")}
                </div>
                <div>
                  {createRecheck.requires_recheck && createRecheck.debt_hold
                    ? l("orders_recheck_overdue_invoice_debt_hold_count", {
                        count: createRecheck.overdue_invoice_count,
                      })
                    : createRecheck.requires_recheck
                      ? createDebtCopy.summary
                      : l("orders_debt_hold_wird_gepruft_sobald_eine_fruhere_kundenhistori")}
                </div>
                {createRecheck.requires_recheck && createRecheck.outstanding_balance ? (
                  <div>
                    {l("orders_offener_saldo")}:{" "}
                    <span className="money">
                      {formatMoney(createRecheck.outstanding_balance)}
                    </span>
                  </div>
                ) : null}
                {createRecheck.requires_recheck &&
                createRecheck.debt_management?.latest_workflow ? (
                  <div>
                    {l("orders_letzter_debt_workflow")}:{" "}
                    {createRecheck.debt_management.latest_workflow.order_number} /{" "}
                    {debtStatusLabel(
                      createRecheck.debt_management.latest_workflow.effective_status,
                    )}
                    {createRecheck.debt_management.latest_workflow.owner_name
                      ? ` / ${createRecheck.debt_management.latest_workflow.owner_name}`
                      : ""}
                  </div>
                ) : null}
                {createRecheck.latest_framework_contract ? (
                  <div>
                    {l("orders_letzter_rahmenvertrag")}:{" "}
                    {createRecheck.latest_framework_contract.contract_number} (
                    {frameworkContractStatusLabel(
                      createRecheck.latest_framework_contract.status,
                    )}
                    )
                  </div>
                ) : (
                  <div>{l("orders_noch_kein_rahmenvertrag_hinterlegt")}</div>
                )}
              </div>
              <Button
                type="button"
                variant="outline"
                className="h-9 rounded-lg px-3.5"
                onClick={() => onOpenPatient(patientId)}
              >
                {l("orders_patientenprofil_offnen")}
              </Button>
            </div>
          </div>
        ) : null}
      </div>
    </OrderSheetSection>
  );
}

export function CreateOrderSheet(props: CreateOrderSheetProps) {
  if (!props.open) return null;
  return (
    <CreateOrderSheetContent
      key={props.initialPatientId}
      initialPatientId={props.initialPatientId}
      requestedAgencyServiceId={props.requestedAgencyServiceId}
      patients={props.patients}
      agencyServices={props.agencyServices}
      agencyServicesLoaded={props.agencyServicesLoaded}
      onClose={props.onClose}
      onCreated={props.onCreated}
    />
  );
}

function CreateOrderSheetContent({
  initialPatientId,
  requestedAgencyServiceId,
  patients,
  agencyServices,
  agencyServicesLoaded,
  onClose,
  onCreated,
}: Omit<CreateOrderSheetProps, "open">) {
  const { recheckMissingFieldLabel } = useOrderLabels();
  const { t, lang } = useLang();
  const tx = t as unknown as Record<string, string>;
  const { staffGo } = useStaffNavigate();
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const { l, formatMoney, localizedBlockingReason } = labels;

  const [createForm, setCreateForm] = useState<CreateOrderFormState>(() => ({
    ...blankCreateOrderForm(),
    patientId: initialPatientId,
  }));
  const [createContractId, setCreateContractId] = useState<string | null>(null);
  const [createSaving, setCreateSaving] = useState(false);
  const [createError, setCreateError] = useState<string | null>(null);
  const [recheckState, setRecheckState] = useState<{
    patientId: string;
    data: PatientOrderRecheck | null;
    error: string | null;
  } | null>(null);

  const selectedPatientId = createForm.patientId;
  useEffect(() => {
    if (!selectedPatientId) return;
    let cancelled = false;

    void fetchPatientOrderRecheck(selectedPatientId)
      .then((response) => {
        if (!cancelled) {
          setRecheckState({ patientId: selectedPatientId, data: response, error: null });
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setRecheckState({
            patientId: selectedPatientId,
            data: null,
            error:
              err instanceof Error ? err.message : l("orders_error_load_patient_recheck"),
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [selectedPatientId, l]);

  const currentRecheck =
    selectedPatientId && recheckState?.patientId === selectedPatientId
      ? recheckState
      : null;
  const createRecheck = currentRecheck?.data ?? null;
  const createRecheckError = currentRecheck?.error ?? null;
  const createRecheckLoading = Boolean(selectedPatientId) && currentRecheck === null;

  const pendingCreateAgencyService = useMemo(
    () =>
      requestedAgencyServiceId
        ? (agencyServices.find((item) => item.id === requestedAgencyServiceId) ?? null)
        : null,
    [agencyServices, requestedAgencyServiceId],
  );

  const createSubmitBlock = resolveCreateOrderSubmitBlock({
    patientId: createForm.patientId,
    requestedAgencyServiceId,
    agencyServicesLoaded,
    hasPendingAgencyService: pendingCreateAgencyService !== null,
    recheck: createRecheck,
    recheckLoading: createRecheckLoading,
    recheckError: createRecheckError,
  });

  const createSubmitBlockMessage = (() => {
    switch (createSubmitBlock?.kind) {
      case undefined:
        return null;
      case "agency_service_loading":
        return lang === "de"
          ? "Der Leistungskatalog wird noch geladen."
          : "Каталог услуг ещё загружается.";
      case "agency_service_unavailable":
        return lang === "de"
          ? "Die ausgewählte Katalogleistung ist nicht mehr aktiv oder nicht verfügbar."
          : "Выбранная позиция каталога больше не активна или недоступна.";
      case "recheck_loading":
        return l("orders_error_recheck_still_loading");
      case "recheck_unavailable":
        return createSubmitBlock.error ?? l("orders_error_load_patient_recheck");
      case "recheck_blocked":
        return createSubmitBlock.reason
          ? localizedBlockingReason(createSubmitBlock.reason)
          : l("orders_error_recheck_incomplete");
    }
  })();

  const [today] = useState(() => appDateKey());
  const createPeriodWarning = orderPeriodPastWarning(createForm, today, lang);

  async function handleCreateOrder(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!createForm.patientId) {
      setCreateError(l("orders_error_patient_required"));
      return;
    }
    if (createSubmitBlock) {
      setCreateError(createSubmitBlockMessage);
      return;
    }
    const prepaymentError = orderPrepaymentError(createForm.prepayment, null);
    if (prepaymentError) {
      setCreateError(orderPrepaymentErrorMessage(prepaymentError, lang));
      return;
    }
    const periodGiven = Boolean(createForm.date_from || createForm.date_to);
    const periodError = periodGiven ? orderPeriodError(createForm, lang) : null;
    if (periodError) {
      setCreateError(periodError);
      return;
    }

    setCreateSaving(true);
    setCreateError(null);
    await runWithFinally(
      async () => {
        try {
          const created = await createOrder({
            patient_id: createForm.patientId,
            contract_id: createContractId,
            needs_description: optString(createForm.needsDescription),
            ...(periodGiven
              ? { date_from: createForm.date_from, date_to: createForm.date_to }
              : {}),
            ...orderPrepaymentPayload(createForm.prepayment),
          });

          onClose(false);
          onCreated(created.id, createForm.patientId, requestedAgencyServiceId);
        } catch (err) {
          setCreateError(
            err instanceof Error ? err.message : l("orders_error_create_order"),
          );
        }
      },
      () => {
        setCreateSaving(false);
      },
    );
  }

  return (
    <Sheet
      open
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose(true);
      }}
    >
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 sm:max-w-2xl"
      >
        <form className="flex h-full flex-col" onSubmit={handleCreateOrder}>
          <AdminSheetScaffold
            icon={ClipboardPlus}
            title={t.orders_create_title}
            description={t.orders_create_description}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.common_save}
                submitting={createSaving}
                submitDisabled={createSubmitBlock !== null}
                hint={createSubmitBlockMessage}
                onCancel={() => onClose(true)}
              />
            }
          >
            <div className="space-y-4 rounded-xl">
              {createError ? (
                <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
                  {createError}
                </div>
              ) : null}

              {requestedAgencyServiceId ? (
                <OrderSheetSection
                  icon={ListOrdered}
                  title={t.revenue_agency_service_catalog_items}
                >
                  {!agencyServicesLoaded ? (
                    <div className="flex items-center gap-2 text-sm text-muted-foreground">
                      <LoaderCircle className="size-4 animate-spin" />
                      {lang === "de"
                        ? "Leistungskatalog wird geladen …"
                        : "Загружается каталог услуг…"}
                    </div>
                  ) : pendingCreateAgencyService ? (
                    <div className="rounded-lg border border-border bg-muted/20 px-4 py-3">
                      <div className="font-medium text-foreground">
                        {agencyCatalogItemName(pendingCreateAgencyService, t, lang)}
                      </div>
                      <div className="mt-1 text-sm text-muted-foreground">
                        {pendingCreateAgencyService.description
                          ? agencyCatalogItemDescription(
                              pendingCreateAgencyService,
                              t,
                              lang,
                            )
                          : t.common_not_set}
                      </div>
                      <div className="mt-2 text-xs font-medium text-foreground">
                        <span className="money">
                          {formatMoney(
                            pendingCreateAgencyService.unit_price,
                            pendingCreateAgencyService.currency,
                          )}
                        </span>
                        {` · ${pendingCreateAgencyService.vat_rate}% ${t.finance_catalog_vat_label}`}
                      </div>
                    </div>
                  ) : (
                    <Banner tone="error" withIcon>
                      {lang === "de"
                        ? "Die ausgewählte Katalogleistung ist nicht mehr aktiv oder nicht verfügbar."
                        : "Выбранная позиция каталога больше не активна или недоступна."}
                    </Banner>
                  )}
                </OrderSheetSection>
              ) : null}

              <OrderSheetSection icon={ClipboardList} title={l("orders_grunddaten")}>
                <Field label={t.orders_patient}>
                  <NativeComboboxSelect
                    value={createForm.patientId || "__empty__"}
                    onChange={(event) => {
                      const patientId =
                        event.target.value && event.target.value !== "__empty__"
                          ? event.target.value
                          : "";
                      if (
                        !isCreateOrderPatientChange(createForm.patientId, patientId)
                      ) {
                        return;
                      }
                      setCreateError(null);
                      setRecheckState(null);
                      setCreateForm((current) => ({
                        ...current,
                        patientId,
                      }));
                    }}
                    className={selectClassName}
                  >
                    <option value="__empty__">{t.orders_patient}</option>
                    {patients.map((patient) => (
                      <option key={patient.id} value={patient.id}>
                        {patientLabel(patient, t.orders_patient_fallback)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
              </OrderSheetSection>

              {createForm.patientId ? (
                <CreateOrderRecheckSection
                  patientId={createForm.patientId}
                  lang={lang}
                  t={t}
                  labels={labels}
                  recheckMissingFieldLabel={recheckMissingFieldLabel}
                  createRecheck={createRecheck}
                  createRecheckLoading={createRecheckLoading}
                  createRecheckError={createRecheckError}
                  onOpenPatient={(id) => staffGo(`/patients?patient=${id}`)}
                />
              ) : null}

              {createForm.patientId ? (
                <OrderSheetSection
                  icon={FolderOpen}
                  title={
                    lang === "de"
                      ? "Vorhandene Dokumente des Patienten"
                      : "Имеющиеся документы пациента"
                  }
                >
                  <OrderExistingPatientDocuments
                    key={createForm.patientId}
                    patientId={createForm.patientId}
                    lang={lang}
                    selectedContractId={createContractId}
                    onSelectContract={setCreateContractId}
                    onOpenPatient={() =>
                      staffGo(`/patients?patient=${createForm.patientId}`)
                    }
                  />
                </OrderSheetSection>
              ) : null}

              <OrderSheetSection
                icon={CalendarRange}
                title={lang === "de" ? "Programmzeitraum" : "Период программы"}
              >
                <div className="grid gap-3 sm:grid-cols-2">
                  <Field label={lang === "de" ? "Beginn" : "Начало"}>
                    <Input
                      type="date"
                      data-testid="order-create-date-from"
                      value={createForm.date_from}
                      onChange={(event) =>
                        setCreateForm((current) => ({
                          ...current,
                          date_from: event.target.value,
                        }))
                      }
                    />
                  </Field>
                  <Field label={lang === "de" ? "Ende" : "Окончание"}>
                    <Input
                      type="date"
                      data-testid="order-create-date-to"
                      value={createForm.date_to}
                      onChange={(event) =>
                        setCreateForm((current) => ({
                          ...current,
                          date_to: event.target.value,
                        }))
                      }
                    />
                  </Field>
                </div>
                {createPeriodWarning ? (
                  <p
                    data-testid="order-create-period-warning"
                    className="mt-2 text-xs text-amber-700 dark:text-amber-400"
                  >
                    {createPeriodWarning}
                  </p>
                ) : null}
              </OrderSheetSection>

              <OrderSheetSection
                icon={NotebookText}
                title={l("orders_zusatzlich")}
              >
                <Field label={t.orders_intake_note}>
                  <textarea
                    value={createForm.needsDescription}
                    onChange={(event) =>
                      setCreateForm((current) => ({
                        ...current,
                        needsDescription: event.target.value,
                      }))
                    }
                    className={cn(textareaClassName, "min-h-[140px]")}
                    placeholder={tx.patients_notes}
                  />
                </Field>
              </OrderSheetSection>

              <OrderSheetSection
                icon={HandCoins}
                title={lang === "de" ? "Zahlungsbedingungen" : "Условия оплаты"}
              >
                <div className="space-y-3">
                  <OrderPrepaymentFields
                    value={createForm.prepayment}
                    lang={lang}
                    onChange={(patch) =>
                      setCreateForm((current) => ({
                        ...current,
                        prepayment: { ...current.prepayment, ...patch },
                      }))
                    }
                  />
                </div>
              </OrderSheetSection>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
