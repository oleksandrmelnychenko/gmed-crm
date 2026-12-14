import { useMemo, useState, type FormEvent } from "react";
import {
  BadgeEuro,
  BriefcaseBusiness,
  CalendarRange,
  FilePenLine,
  FileText,
  Pencil,
  Trash2,
} from "lucide-react";

import {
  AdminSheetScaffold,
  SheetActionsFooter,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { ServiceDescriptionEditor } from "@/components/service-description-editor";
import {
  Banner,
  Field,
  Section,
  inputClass,
  selectClass,
} from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { useLang } from "@/lib/i18n";
import { numberValidityProps } from "@/lib/number-validity";
import {
  serviceDescriptionItems,
  serviceDescriptionText,
} from "@/lib/service-description";
import { cn } from "@/lib/utils";
import {
  agencyServiceToForm,
  hasAgencyServiceFormChanges,
  toOptional,
} from "@/pages/contracts/model/contracts-model";
import type {
  AgencyServiceFormState,
  AgencyServiceItem,
  AgencyServicePriceVersion,
} from "@/pages/contracts/model/types";

import { runAsyncAction } from "../../model/async-action";
import {
  removeAgencyService,
  saveAgencyService,
} from "../../data/finance-catalog-api";
import {
  agencyServiceKeyPayload,
  agencyServiceSystemAssignmentValue,
  applyAgencyServiceSystemAssignment,
  createBlankAgencyServiceForm,
  dateLabel,
  decimalPayload,
  formatMoney,
  localizeAgencyServiceSaveError,
  moneyPayload,
  pricePeriodLabel,
  pricePeriodState,
  priceVersionNameLabel,
  sortPriceVersionsForDisplay,
  todayInputDate,
  validateAgencyServiceForm,
} from "../../model/finance-catalog-model";
import type { SystemAgencyServiceAssignment } from "../../model/types";

export type AgencyServiceSheetProps = {
  service: AgencyServiceItem | null;
  onClose: () => void;
  onSaved: () => Promise<void> | void;
  onOpenPriceVersion: (
    service: AgencyServiceItem,
    version?: AgencyServicePriceVersion,
  ) => void;
};

export function AgencyServiceSheet({
  service: selectedAgencyService,
  onClose,
  onSaved,
  onOpenPriceVersion,
}: AgencyServiceSheetProps) {
  const { t, lang } = useLang();

  const [initialAgencyForm] = useState<AgencyServiceFormState | null>(() =>
    selectedAgencyService ? agencyServiceToForm(selectedAgencyService) : null,
  );
  const [agencyServiceForm, setAgencyServiceForm] =
    useState<AgencyServiceFormState>(() =>
      selectedAgencyService
        ? agencyServiceToForm(selectedAgencyService)
        : createBlankAgencyServiceForm(t.finance_catalog_unit_default),
    );
  const [agencyServiceBusy, setAgencyServiceBusy] = useState(false);
  const [agencyServiceError, setAgencyServiceError] = useState("");
  const [agencyServiceDeleteConfirmOpen, setAgencyServiceDeleteConfirmOpen] =
    useState(false);

  const agencyFormDirty =
    initialAgencyForm !== null &&
    hasAgencyServiceFormChanges(agencyServiceForm, initialAgencyForm);

  const selectedAgencyServicePrices = useMemo<AgencyServicePriceVersion[]>(() => {
    if (!selectedAgencyService) return [];
    const versions = selectedAgencyService.price_versions ?? [];
    if (versions.length > 0) {
      return sortPriceVersionsForDisplay(versions);
    }
    return [
      {
        id: "",
        name: selectedAgencyService.service_name,
        unit_price: selectedAgencyService.unit_price,
        currency: selectedAgencyService.currency,
        vat_rate: selectedAgencyService.vat_rate,
        valid_from: selectedAgencyService.valid_from ?? todayInputDate(),
        valid_to: selectedAgencyService.valid_to,
        created_at: selectedAgencyService.created_at,
      },
    ];
  }, [selectedAgencyService]);

  const selectedAgencyServicePriceColumns = useMemo<
    ColumnDef<AgencyServicePriceVersion>[]
  >(
    () => [
      {
        id: "name",
        label: t.finance_catalog_price_name,
        accessor: (version) => version.name ?? "",
        width: 180,
        render: (version) => (
          <span className="truncate font-medium text-foreground">
            {priceVersionNameLabel(version.name, version.currency) ||
              `${t.finance_catalog_price_current} · ${dateLabel(version.valid_from)}`}
          </span>
        ),
      },
      {
        id: "unit_price",
        label: t.revenue_agency_service_unit_price,
        accessor: (version) => Number(version.unit_price) || 0,
        align: "right",
        width: 130,
        render: (version) => (
          <span className="font-medium money text-foreground">
            {formatMoney(version.unit_price as string | number, version.currency)}
          </span>
        ),
      },
      {
        id: "vat_rate",
        label: t.revenue_agency_service_vat_percent,
        accessor: (version) => Number(version.vat_rate) || 0,
        align: "right",
        width: 90,
        render: (version) => (
          <span className="tabular-nums text-foreground">
            {String(version.vat_rate).replace(".", ",")} %
          </span>
        ),
      },
      {
        id: "period",
        label: t.revenue_common_validity_period,
        accessor: (version) => version.valid_from,
        width: 230,
        render: (version) => (
          <span className="font-mono text-xs text-foreground">
            {pricePeriodLabel(
              version.valid_from,
              version.valid_to,
              t.finance_catalog_open_ended,
            )}
          </span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (version) =>
          pricePeriodState(version.valid_from, version.valid_to),
        width: 110,
        render: (version) => {
          const periodState = pricePeriodState(
            version.valid_from,
            version.valid_to,
          );
          return (
            <Badge
              variant="outline"
              className={cn(
                "w-fit rounded-full",
                periodState === "current"
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : periodState === "future"
                    ? "border-sky-200 bg-sky-50 text-sky-700"
                    : "border-violet-200 bg-violet-50 text-violet-700",
              )}
            >
              {periodState === "current"
                ? t.finance_catalog_price_current
                : periodState === "future"
                  ? t.finance_catalog_price_future
                  : t.finance_catalog_price_past}
            </Badge>
          );
        },
      },
    ],
    [t],
  );

  function closeSheet() {
    if (agencyServiceBusy) return;
    setAgencyServiceDeleteConfirmOpen(false);
    onClose();
  }

  async function handleSaveAgencyService(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (agencyServiceBusy || (agencyServiceForm.id && !agencyFormDirty)) return;
    setAgencyServiceError("");
    const validationError = validateAgencyServiceForm(agencyServiceForm, {
      required: t.finance_catalog_error_agency_service_required,
      unitPrice: t.finance_catalog_error_agency_service_unit_price,
      vatRate: t.finance_catalog_error_agency_service_vat_rate,
    });
    if (validationError) {
      setAgencyServiceError(validationError);
      return;
    }
    setAgencyServiceBusy(true);
    await runAsyncAction(
      async () => {
        const nextServiceKey = agencyServiceKeyPayload(
          agencyServiceForm.serviceKey,
          agencyServiceForm.id ? initialAgencyForm?.serviceKey ?? "" : null,
        );
        await saveAgencyService(agencyServiceForm.id || null, {
          ...(nextServiceKey !== undefined ? { service_key: nextServiceKey } : {}),
          service_name: agencyServiceForm.serviceName.trim(),
          description_items: serviceDescriptionItems(
            agencyServiceForm.descriptionItems,
            agencyServiceForm.description,
          )
            .map((item) => ({ ...item, text: item.text.trim() }))
            .filter((item) => item.text),
          unit_label: toOptional(agencyServiceForm.unitLabel),
          unit_price: moneyPayload(agencyServiceForm.unitPrice),
          currency: toOptional(agencyServiceForm.currency),
          vat_rate: agencyServiceForm.vatRate.trim()
            ? decimalPayload(agencyServiceForm.vatRate)
            : null,
          is_active: agencyServiceForm.isActive,
          valid_from: agencyServiceForm.validFrom || todayInputDate(),
          valid_to: toOptional(agencyServiceForm.validTo),
        });
        await onSaved();
      },
      (err) => {
        setAgencyServiceError(
          localizeAgencyServiceSaveError(
            err,
            lang,
            t.finance_catalog_error_save_agency_service,
          ),
        );
      },
      () => setAgencyServiceBusy(false),
    );
  }

  async function handleRemoveAgencyService() {
    if (!agencyServiceForm.id || agencyServiceBusy) return;
    setAgencyServiceDeleteConfirmOpen(false);
    setAgencyServiceBusy(true);
    setAgencyServiceError("");
    await runAsyncAction(
      async () => {
        await removeAgencyService(agencyServiceForm.id);
        await onSaved();
      },
      (err) => {
        setAgencyServiceError(
          err instanceof Error
            ? err.message
            : t.finance_catalog_error_save_agency_service,
        );
      },
      () => setAgencyServiceBusy(false),
    );
  }

  return (
    <>
      <Sheet
        dirty={agencyServiceForm.id ? agencyFormDirty : undefined}
        requireChanges={Boolean(agencyServiceForm.id)}
        open
        onOpenChange={(open) => {
          if (!open) closeSheet();
        }}
      >
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 sm:max-w-[840px]"
        >
          <form
            className="flex h-full min-h-0 flex-col"
            onSubmit={handleSaveAgencyService}
          >
            <AdminSheetScaffold
              icon={BriefcaseBusiness}
              title={
                agencyServiceForm.id
                  ? t.revenue_agency_service_edit_title
                  : t.revenue_agency_service_new_title
              }
              footer={
                agencyServiceForm.id ? (
                  <SheetActionsFooter noChangesHint={!agencyServiceBusy}>
                    <div className="flex w-full flex-wrap items-center justify-between gap-2 pb-[max(0.25rem,var(--safe-area-bottom))]">
                      <Button
                        type="button"
                        variant="ghost"
                        className="min-h-9 rounded-lg text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:min-h-11"
                        disabled={agencyServiceBusy}
                        onClick={() => setAgencyServiceDeleteConfirmOpen(true)}
                      >
                        <Trash2 className="size-4" />
                        {(selectedAgencyService?.usage_count ?? 0) > 0
                          ? t.common_archive
                          : t.common_delete}
                      </Button>
                      <div className="flex flex-wrap items-center gap-2">
                        <Button
                          type="button"
                          variant="outline"
                          className="min-h-9 rounded-lg pointer-coarse:min-h-11"
                          disabled={agencyServiceBusy}
                          onClick={closeSheet}
                        >
                          {t.common_cancel}
                        </Button>
                        <Button
                          type="submit"
                          className="min-h-9 rounded-lg pointer-coarse:min-h-11"
                          disabled={agencyServiceBusy}
                        >
                          {t.revenue_agency_service_save}
                        </Button>
                      </div>
                    </div>
                  </SheetActionsFooter>
                ) : (
                  <SheetFormFooter
                    cancelLabel={t.common_cancel}
                    submitLabel={t.revenue_agency_service_create}
                    submitting={agencyServiceBusy}
                    onCancel={closeSheet}
                  />
                )
              }
            >
              <div className="space-y-3 rounded-xl p-4">
                {agencyServiceError ? (
                  <Banner tone="error" withIcon>
                    {agencyServiceError}
                  </Banner>
                ) : null}

                <Section icon={FileText} title={t.revenue_common_basic_data}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <div className="sm:col-span-2">
                      <Field label={t.revenue_agency_service_service_name}>
                        <Input
                          required
                          value={agencyServiceForm.serviceName}
                          onChange={(event) =>
                            setAgencyServiceForm((current) => ({
                              ...current,
                              serviceName: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={agencyServiceBusy}
                        />
                      </Field>
                    </div>
                    <Field label={t.revenue_agency_service_unit_label}>
                      <Input
                        value={agencyServiceForm.unitLabel}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            unitLabel: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={agencyServiceBusy}
                      />
                    </Field>
                    <Field label={t.revenue_agency_service_currency}>
                      <Input
                        value={agencyServiceForm.currency}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            currency: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={agencyServiceBusy}
                      />
                    </Field>
                    <div className="sm:col-span-2">
                      <Field
                        label={
                          lang === "de"
                            ? "Systemzuordnung"
                            : "Системное назначение"
                        }
                      >
                        <NativeComboboxSelect
                          aria-label={
                            lang === "de"
                              ? "Systemzuordnung"
                              : "Системное назначение"
                          }
                          data-testid="agency-service-system-assignment"
                          value={agencyServiceSystemAssignmentValue(
                            agencyServiceForm.serviceKey,
                          )}
                          onChange={(event) => {
                            const next = (event.target.value ??
                              "") as SystemAgencyServiceAssignment;
                            setAgencyServiceForm((current) => ({
                              ...current,
                              serviceKey: applyAgencyServiceSystemAssignment(
                                agencyServiceForm.id
                                  ? initialAgencyForm?.serviceKey
                                  : "",
                                next,
                              ),
                            }));
                          }}
                          className={selectClass}
                          disabled={agencyServiceBusy}
                        >
                          <option value="">
                            {lang === "de"
                              ? "Standardleistung (keine Systemzuordnung)"
                              : "Обычная услуга (без системного назначения)"}
                          </option>
                          <option value="interpreter_hours">
                            {lang === "de"
                              ? "Dolmetscherbetreuung – automatische Stundenabrechnung"
                              : "Услуги переводчика — автосписание часов из отчётов"}
                          </option>
                          <option value="treatment_organization">
                            {lang === "de"
                              ? "Behandlungsorganisation"
                              : "Организация лечения / приёма"}
                          </option>
                        </NativeComboboxSelect>
                        <p className="text-xs text-muted-foreground">
                          {lang === "de"
                            ? "Verbindet diese Leistung mit automatischen Abrechnungsabläufen (z. B. Dolmetscherstunden aus Einsatzberichten)."
                            : "Связывает услугу с автоматическим учётом (например, списанием часов переводчика из отчётов)."}
                        </p>
                      </Field>
                    </div>
                  </div>
                </Section>

                <Section
                  icon={BadgeEuro}
                  title={t.finance_catalog_package_pricing}
                  accessory={
                    selectedAgencyService ? (
                      <Button
                        type="button"
                        className="h-9 rounded-lg"
                        onClick={() => onOpenPriceVersion(selectedAgencyService)}
                        disabled={agencyServiceBusy}
                      >
                        <BadgeEuro className="size-4" />
                        {t.finance_catalog_add_price_version}
                      </Button>
                    ) : null
                  }
                >
                  {selectedAgencyService ? (
                    <div>
                      <DataTable
                        rows={selectedAgencyServicePrices}
                        columns={selectedAgencyServicePriceColumns}
                        rowId={(version) => version.id || "catalog-current-price"}
                        density="compact"
                        storageKey="finance-catalog-agency-price-list"
                        mobilePrimaryColumnId="name"
                        mobileDetailColumnIds={[
                          "unit_price",
                          "vat_rate",
                          "period",
                          "status",
                        ]}
                        rowActionsAlwaysVisible
                        rowActionsLabel={
                          <span className="sr-only">{t.table_actions}</span>
                        }
                        rowActionsWidth={44}
                        rowActions={(version) => (
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            className="size-9 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                            onClick={() =>
                              onOpenPriceVersion(selectedAgencyService, version)
                            }
                            aria-label={t.finance_catalog_edit_price_version}
                            title={t.finance_catalog_edit_price_version}
                          >
                            <Pencil className="size-3.5" />
                          </Button>
                        )}
                        footer={
                          <span className="tabular-nums">
                            {selectedAgencyServicePrices.length}
                          </span>
                        }
                      />
                    </div>
                  ) : (
                    <div className="grid gap-3 sm:grid-cols-2">
                      <Field label={t.revenue_agency_service_unit_price}>
                        <MoneyInput
                          required
                          allowZero
                          value={agencyServiceForm.unitPrice}
                          onChange={(event) =>
                            setAgencyServiceForm((current) => ({
                              ...current,
                              unitPrice: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={agencyServiceBusy}
                        />
                      </Field>
                      <Field label={t.revenue_agency_service_vat_percent}>
                        <Input
                          type="number"
                          {...numberValidityProps(lang)}
                          min="0"
                          max="100"
                          step="0.01"
                          value={agencyServiceForm.vatRate}
                          onChange={(event) =>
                            setAgencyServiceForm((current) => ({
                              ...current,
                              vatRate: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={agencyServiceBusy}
                        />
                      </Field>
                    </div>
                  )}
                </Section>

                <Section
                  icon={CalendarRange}
                  title={t.revenue_common_validity_period}
                >
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field label={t.finance_catalog_valid_from}>
                      <Input
                        required
                        type="date"
                        value={agencyServiceForm.validFrom}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            validFrom: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={agencyServiceBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_valid_to}>
                      <Input
                        type="date"
                        value={agencyServiceForm.validTo}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            validTo: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={agencyServiceBusy}
                      />
                    </Field>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={agencyServiceForm.isActive}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            isActive: event.target.checked,
                          }))
                        }
                        disabled={agencyServiceBusy}
                      />
                      {t.revenue_agency_service_active_hint}
                    </label>
                  </div>
                </Section>

                <Section
                  icon={FilePenLine}
                  title={t.revenue_agency_service_description_status}
                >
                  <div className="space-y-2 rounded-lg border border-border bg-muted/20 p-3 text-xs">
                    <dl className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
                      {[
                        [
                          "[Fachrichtung 1]",
                          lang === "de"
                            ? "Ausgewählte Fachrichtungen (auch 2, 3, n, n+1)"
                            : "Выбранные специализации (также 2, 3, n, n+1)",
                        ],
                        [
                          "[Datum Beginn]",
                          lang === "de" ? "Programmbeginn" : "Начало программы",
                        ],
                        [
                          "[Datum Ende]",
                          lang === "de"
                            ? "Programmende"
                            : "Окончание программы",
                        ],
                      ].map(([token, meaning]) => (
                        <div key={token} className="space-y-1">
                          <dt className="font-mono text-[var(--brand)]">
                            {token}
                          </dt>
                          <dd className="text-muted-foreground">{meaning}</dd>
                        </div>
                      ))}
                    </dl>
                  </div>
                  <ServiceDescriptionEditor
                    items={serviceDescriptionItems(
                      agencyServiceForm.descriptionItems,
                      agencyServiceForm.description,
                    )}
                    onChange={(descriptionItems) =>
                      setAgencyServiceForm((current) => ({
                        ...current,
                        descriptionItems,
                        description: serviceDescriptionText(descriptionItems),
                      }))
                    }
                    lang={lang}
                    disabled={agencyServiceBusy}
                  />
                </Section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <DirtyDismissConfirmDialog
        open={agencyServiceDeleteConfirmOpen}
        destructive
        title={t.finance_catalog_remove_agency_service_title}
        message={
          (selectedAgencyService?.usage_count ?? 0) > 0
            ? t.finance_catalog_archive_agency_service_message
            : t.finance_catalog_delete_agency_service_message
        }
        cancelLabel={t.common_cancel}
        confirmLabel={
          (selectedAgencyService?.usage_count ?? 0) > 0
            ? t.common_archive
            : t.common_delete
        }
        confirmDisabled={agencyServiceBusy}
        onCancel={() => setAgencyServiceDeleteConfirmOpen(false)}
        onConfirm={() => void handleRemoveAgencyService()}
      />
    </>
  );
}

export default AgencyServiceSheet;
