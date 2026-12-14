import { useCallback, useMemo, useState, type FormEvent } from "react";
import {
  BadgeEuro,
  Boxes,
  CalendarDays,
  ListTree,
  Package,
  Pencil,
  Plus,
  StickyNote,
  Trash2,
} from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import {
  Banner,
  Field,
  Section,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import { hasFormChanges } from "@/lib/form-changes";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { valueToInput } from "@/pages/contracts/model/contracts-model";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { priceVersionDisplayName } from "@/pages/orders/model/order-service-presentation";

import { runAsyncAction } from "../../model/async-action";
import {
  removeServicePackage,
  saveServicePackage,
} from "../../data/finance-catalog-api";
import {
  catalogDate,
  createBlankPackageForm,
  createBlankPackageItem,
  createButtonClassName,
  createPackageItemFromAgencyService,
  dateLabel,
  decimalInputIsValid,
  decimalPayload,
  formatMoney,
  moneyInputIsValid,
  moneyPayload,
  packageItemPatchFromAgencyService,
  packageItemSelectablePriceVersions,
  packageToForm,
  pricePeriodLabel,
  pricePeriodState,
  priceVersionNameLabel,
  recommendedPackageItemPriceVersion,
  selectableTaxProfiles,
  sortPriceVersionsForDisplay,
  taxProfileLabel,
  todayInputDate,
} from "../../model/finance-catalog-model";
import type {
  PackageItemPricingMode,
  ServicePackage,
  ServicePackageForm,
  ServicePackageItemForm,
  ServicePackagePriceVersion,
  TaxProfile,
} from "../../model/types";

export type ServicePackageSheetProps = {
  servicePackage: ServicePackage | null;
  taxProfiles: TaxProfile[];
  agencyServices: AgencyServiceItem[];
  onClose: () => void;
  onSaved: () => Promise<void> | void;
  onOpenPriceVersion: (
    servicePackage: ServicePackage,
    version?: ServicePackagePriceVersion,
  ) => void;
};

export function ServicePackageSheet({
  servicePackage: selectedServicePackage,
  taxProfiles,
  agencyServices,
  onClose,
  onSaved,
  onOpenPriceVersion,
}: ServicePackageSheetProps) {
  const { t, lang } = useLang();

  const blankPackageItem = useCallback(
    () => createBlankPackageItem(t.finance_catalog_unit_default),
    [t.finance_catalog_unit_default],
  );

  const [initialPackageForm] = useState<ServicePackageForm | null>(() =>
    selectedServicePackage
      ? packageToForm(selectedServicePackage, t.finance_catalog_unit_default)
      : null,
  );
  const [packageForm, setPackageForm] = useState<ServicePackageForm>(() =>
    selectedServicePackage
      ? packageToForm(selectedServicePackage, t.finance_catalog_unit_default)
      : createBlankPackageForm(t.finance_catalog_unit_default),
  );
  const [packageBusy, setPackageBusy] = useState(false);
  const [packageError, setPackageError] = useState("");
  const [packageRemoveConfirmOpen, setPackageRemoveConfirmOpen] =
    useState(false);

  const agencyServicesById = useMemo(
    () => new Map(agencyServices.map((service) => [service.id, service] as const)),
    [agencyServices],
  );

  const packageFormDirty =
    initialPackageForm !== null &&
    hasFormChanges(packageForm, initialPackageForm);
  const packageUsed = (selectedServicePackage?.usage_count ?? 0) > 0;

  const selectedServicePackagePrices = useMemo<
    ServicePackagePriceVersion[]
  >(() => {
    if (!selectedServicePackage) return [];
    const versions = selectedServicePackage.price_versions ?? [];
    if (versions.length > 0) {
      return sortPriceVersionsForDisplay(versions);
    }
    return [
      {
        id: "",
        name: selectedServicePackage.name,
        base_price_net: selectedServicePackage.base_price_net,
        base_price_vat: selectedServicePackage.base_price_vat,
        base_price_gross: selectedServicePackage.base_price_gross,
        currency: selectedServicePackage.currency,
        tax_profile_id: selectedServicePackage.tax_profile_id,
        tax_profile_key: selectedServicePackage.tax_profile_key,
        tax_profile_name: selectedServicePackage.tax_profile_name,
        tax_profile_vat_rate: selectedServicePackage.tax_profile_vat_rate,
        valid_from: selectedServicePackage.valid_from ?? todayInputDate(),
        valid_to: selectedServicePackage.valid_to,
      },
    ];
  }, [selectedServicePackage]);

  const selectedServicePackagePriceColumns = useMemo<
    ColumnDef<ServicePackagePriceVersion>[]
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
        id: "net",
        label: t.finance_catalog_base_net_price,
        accessor: (version) => Number(version.base_price_net) || 0,
        align: "right",
        width: 120,
        render: (version) => (
          <span className="font-medium money text-foreground">
            {formatMoney(version.base_price_net, version.currency)}
          </span>
        ),
      },
      {
        id: "vat",
        label: t.finance_catalog_vat_label,
        accessor: (version) => Number(version.base_price_vat) || 0,
        align: "right",
        width: 110,
        render: (version) => (
          <span className="money text-foreground">
            {formatMoney(version.base_price_vat, version.currency)}
          </span>
        ),
      },
      {
        id: "gross",
        label: t.finance_catalog_package_total,
        accessor: (version) => Number(version.base_price_gross) || 0,
        align: "right",
        width: 120,
        render: (version) => (
          <span className="font-medium money text-foreground">
            {formatMoney(version.base_price_gross, version.currency)}
          </span>
        ),
      },
      {
        id: "period",
        label: t.revenue_common_validity_period,
        accessor: (version) => version.valid_from,
        width: 220,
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
        width: 105,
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
    if (packageBusy) return;
    setPackageRemoveConfirmOpen(false);
    onClose();
  }

  function updatePackageItem(
    index: number,
    patch: Partial<ServicePackageItemForm>,
  ) {
    setPackageForm((current) => ({
      ...current,
      items: current.items.map((item, itemIndex) =>
        itemIndex === index ? { ...item, ...patch } : item,
      ),
    }));
  }

  function applyAgencyServiceToPackageItem(index: number, serviceId: string) {
    const service = agencyServicesById.get(serviceId);
    if (!service) {
      updatePackageItem(index, {
        agencyServiceId: "",
        agencyServicePriceVersionId: "",
        pricingMode: "automatic",
        overageUnitPriceNet: "",
      });
      return;
    }

    updatePackageItem(index, {
      ...packageItemPatchFromAgencyService(
        service,
        t.finance_catalog_unit_default,
      ),
    });
  }

  function setPackageItemPricingMode(
    index: number,
    pricingMode: PackageItemPricingMode,
  ) {
    const item = packageForm.items[index];
    const service = item?.agencyServiceId
      ? agencyServicesById.get(item.agencyServiceId)
      : undefined;
    const effectiveDate = packageForm.validFrom || todayInputDate();
    const versions = packageItemSelectablePriceVersions(
      service,
      packageForm.currency,
      effectiveDate,
    );
    const recommended = recommendedPackageItemPriceVersion(
      service,
      effectiveDate,
      packageForm.currency,
    );

    updatePackageItem(index, {
      pricingMode,
      agencyServicePriceVersionId:
        pricingMode === "specific"
          ? recommended?.id || versions[0]?.id || ""
          : "",
      overageUnitPriceNet:
        pricingMode === "manual" ? item?.overageUnitPriceNet ?? "" : "",
    });
  }

  function addAgencyServiceToPackage(serviceId: string) {
    const service = agencyServicesById.get(serviceId);
    if (!service) return;
    const nextItem = createPackageItemFromAgencyService(
      service,
      t.finance_catalog_unit_default,
    );
    const isEmptyDefaultItem = (item: ServicePackageItemForm) =>
      !item.agencyServiceId &&
      !item.agencyServicePriceVersionId &&
      item.pricingMode === "automatic" &&
      !item.description.trim() &&
      !item.serviceKey.trim() &&
      (!item.includedQuantity.trim() || item.includedQuantity.trim() === "1") &&
      (!item.unitLabel.trim() ||
        item.unitLabel.trim() === t.finance_catalog_unit_default) &&
      !item.overageUnitPriceNet.trim() &&
      !item.taxProfileId &&
      !item.requiresPatientApproval;
    setPackageForm((current) => ({
      ...current,
      items:
        current.items.length === 1 && isEmptyDefaultItem(current.items[0])
          ? [nextItem]
          : [...current.items, nextItem],
    }));
  }

  function removePackageItem(index: number) {
    setPackageForm((current) => ({
      ...current,
      items:
        current.items.length <= 1
          ? [blankPackageItem()]
          : current.items.filter((_, itemIndex) => itemIndex !== index),
    }));
  }

  async function handleSaveServicePackage(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (packageBusy || (packageForm.id && !packageFormDirty)) return;
    setPackageError("");

    if (!packageForm.packageKey.trim() || !packageForm.name.trim()) {
      setPackageError(t.finance_catalog_error_package_required);
      return;
    }
    if (packageForm.items.some((item) => !item.description.trim())) {
      setPackageError(t.finance_catalog_error_package_item_description);
      return;
    }
    if (!moneyInputIsValid(packageForm.basePriceNet)) {
      setPackageError(t.finance_catalog_error_base_price_numeric);
      return;
    }
    if (
      packageForm.items.some(
        (item) =>
          !decimalInputIsValid(item.includedQuantity) ||
          (item.pricingMode === "manual" &&
            (!item.overageUnitPriceNet.trim() ||
              !moneyInputIsValid(item.overageUnitPriceNet) ||
              moneyPayload(item.overageUnitPriceNet) < 0)),
      )
    ) {
      setPackageError(t.finance_catalog_error_item_numbers);
      return;
    }
    if (
      packageForm.items.some(
        (item) =>
          item.pricingMode === "specific" &&
          (!item.agencyServiceId ||
            !item.agencyServicePriceVersionId ||
            !packageItemSelectablePriceVersions(
              agencyServicesById.get(item.agencyServiceId),
              packageForm.currency,
              packageForm.validFrom || todayInputDate(),
            ).some((version) => version.id === item.agencyServicePriceVersionId)),
      )
    ) {
      setPackageError(t.finance_catalog_error_specific_price_required);
      return;
    }

    setPackageBusy(true);
    await runAsyncAction(
      async () => {
        const payload = {
          package_key: packageForm.packageKey.trim(),
          name: packageForm.name.trim(),
          description: packageForm.description.trim() || null,
          currency: packageForm.currency.trim() || "EUR",
          base_price_net: moneyPayload(packageForm.basePriceNet),
          tax_profile_id: packageForm.taxProfileId || null,
          is_active: packageForm.isActive,
          valid_from: packageForm.validFrom || null,
          valid_to: packageForm.validTo || null,
          items: packageForm.items.map((item) => ({
            id: item.formKey.startsWith("package-item-form-")
              ? null
              : item.formKey,
            agency_service_id: item.agencyServiceId || null,
            agency_service_price_version_id:
              item.pricingMode === "specific"
                ? item.agencyServicePriceVersionId || null
                : null,
            description: item.description.trim(),
            service_key: item.serviceKey.trim() || null,
            included_quantity: decimalPayload(item.includedQuantity, 1),
            unit_label: item.unitLabel.trim() || t.finance_catalog_unit_default,
            overage_unit_price_net:
              item.pricingMode === "manual" && item.overageUnitPriceNet.trim()
                ? moneyPayload(item.overageUnitPriceNet)
                : null,
            tax_profile_id: item.taxProfileId || null,
            requires_patient_approval: item.requiresPatientApproval,
          })),
        };

        await saveServicePackage(packageForm.id || null, payload);
        await onSaved();
      },
      (err) => {
        setPackageError(
          err instanceof Error
            ? err.message
            : t.finance_catalog_error_save_package,
        );
      },
      () => setPackageBusy(false),
    );
  }

  async function handleRemoveServicePackage() {
    if (!packageForm.id || packageBusy) return;
    setPackageRemoveConfirmOpen(false);
    setPackageBusy(true);
    setPackageError("");
    await runAsyncAction(
      async () => {
        await removeServicePackage(packageForm.id);
        await onSaved();
      },
      (err) => {
        setPackageError(
          err instanceof Error ? err.message : t.finance_catalog_error_remove,
        );
      },
      () => setPackageBusy(false),
    );
  }

  return (
    <>
      <Sheet
        dirty={packageForm.id ? packageFormDirty : undefined}
        requireChanges={Boolean(packageForm.id)}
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
            onSubmit={handleSaveServicePackage}
          >
            <AdminSheetScaffold
              icon={Boxes}
              title={
                packageForm.id
                  ? t.finance_catalog_edit_package
                  : t.finance_catalog_create_package
              }
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={
                    packageForm.id
                      ? t.finance_catalog_save_package
                      : t.finance_catalog_create_package
                  }
                  submitting={packageBusy}
                  onCancel={closeSheet}
                  secondaryAction={
                    packageForm.id ? (
                      <Button
                        type="button"
                        variant="ghost"
                        className="h-9 rounded-lg text-destructive hover:bg-destructive/10 hover:text-destructive"
                        disabled={packageBusy}
                        data-testid="package-remove"
                        onClick={() => setPackageRemoveConfirmOpen(true)}
                      >
                        <Trash2 className="size-4" />
                        {packageUsed ? t.common_archive : t.common_delete}
                      </Button>
                    ) : null
                  }
                />
              }
            >
              <div className="space-y-3 rounded-xl p-4">
                {packageError ? (
                  <Banner tone="error" withIcon>
                    {packageError}
                  </Banner>
                ) : null}

                <Section icon={Package} title={t.finance_catalog_package_basics}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field
                      label={t.finance_catalog_package_key}
                      htmlFor="package-key"
                    >
                      <Input
                        id="package-key"
                        value={packageForm.packageKey}
                        onChange={(event) =>
                          setPackageForm((current) => ({
                            ...current,
                            packageKey: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={packageBusy}
                        placeholder={
                          t.uiText.finance_catalog_package_key_placeholder
                        }
                      />
                    </Field>
                    <Field label={t.finance_catalog_name} htmlFor="package-name">
                      <Input
                        id="package-name"
                        value={packageForm.name}
                        onChange={(event) =>
                          setPackageForm((current) => ({
                            ...current,
                            name: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={packageBusy}
                      />
                    </Field>
                  </div>
                </Section>

                <Section
                  icon={BadgeEuro}
                  title={t.finance_catalog_package_pricing}
                  accessory={
                    selectedServicePackage ? (
                      <Button
                        type="button"
                        className="h-9 rounded-lg"
                        onClick={() =>
                          onOpenPriceVersion(selectedServicePackage)
                        }
                        disabled={packageBusy}
                      >
                        <BadgeEuro className="size-4" />
                        {t.finance_catalog_add_price_version}
                      </Button>
                    ) : null
                  }
                >
                  {selectedServicePackage ? (
                    <div>
                      <DataTable
                        rows={selectedServicePackagePrices}
                        columns={selectedServicePackagePriceColumns}
                        rowId={(version) => version.id || "package-current-price"}
                        density="compact"
                        storageKey="finance-catalog-package-price-list"
                        mobilePrimaryColumnId="name"
                        mobileDetailColumnIds={[
                          "net",
                          "vat",
                          "gross",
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
                              onOpenPriceVersion(selectedServicePackage, version)
                            }
                            aria-label={t.finance_catalog_edit_price_version}
                            title={t.finance_catalog_edit_price_version}
                          >
                            <Pencil className="size-3.5" />
                          </Button>
                        )}
                        footer={
                          <span className="tabular-nums">
                            {selectedServicePackagePrices.length}
                          </span>
                        }
                      />
                    </div>
                  ) : (
                    <div className="grid gap-3 sm:grid-cols-2">
                      <Field
                        label={t.finance_catalog_base_net_price}
                        htmlFor="package-base-price"
                      >
                        <MoneyInput
                          id="package-base-price"
                          allowZero
                          value={packageForm.basePriceNet}
                          onChange={(event) =>
                            setPackageForm((current) => ({
                              ...current,
                              basePriceNet: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={packageBusy}
                        />
                      </Field>
                      <Field
                        label={t.finance_catalog_package_vat_profile}
                        htmlFor="package-tax-profile"
                      >
                        <NativeComboboxSelect
                          id="package-tax-profile"
                          value={packageForm.taxProfileId || "__none__"}
                          onChange={(event) =>
                            setPackageForm((current) => ({
                              ...current,
                              taxProfileId:
                                event.target.value === "__none__"
                                  ? ""
                                  : event.target.value,
                            }))
                          }
                          className={selectClass}
                          disabled={packageBusy}
                        >
                          <option value="__none__">
                            {t.finance_catalog_no_vat_profile}
                          </option>
                          {selectableTaxProfiles(
                            taxProfiles,
                            packageForm.taxProfileId,
                          ).map((profile) => (
                            <option key={profile.id} value={profile.id}>
                              {taxProfileLabel(
                                profile.name,
                                profile.profile_key,
                                t,
                                lang,
                              )}{" "}
                              ({String(profile.vat_rate).replace(".", ",")} %)
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                      <Field
                        label={t.finance_catalog_currency}
                        htmlFor="package-currency"
                      >
                        <Input
                          id="package-currency"
                          value={packageForm.currency}
                          onChange={(event) =>
                            setPackageForm((current) => ({
                              ...current,
                              currency: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={packageBusy}
                        />
                      </Field>
                    </div>
                  )}
                </Section>

                <Section
                  icon={CalendarDays}
                  title={t.finance_catalog_package_validity}
                >
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field
                      label={t.finance_catalog_valid_from}
                      htmlFor="package-valid-from"
                    >
                      <Input
                        id="package-valid-from"
                        type="date"
                        value={packageForm.validFrom}
                        onChange={(event) =>
                          setPackageForm((current) => ({
                            ...current,
                            validFrom: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={packageBusy}
                      />
                    </Field>
                    <Field
                      label={t.finance_catalog_valid_to}
                      htmlFor="package-valid-to"
                    >
                      <Input
                        id="package-valid-to"
                        type="date"
                        value={packageForm.validTo}
                        onChange={(event) =>
                          setPackageForm((current) => ({
                            ...current,
                            validTo: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={packageBusy}
                      />
                    </Field>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={packageForm.isActive}
                        onChange={(event) =>
                          setPackageForm((current) => ({
                            ...current,
                            isActive: event.target.checked,
                          }))
                        }
                        disabled={packageBusy}
                      />
                      {t.finance_catalog_active}
                    </label>
                  </div>
                </Section>

                <Section
                  icon={StickyNote}
                  title={t.finance_catalog_package_notes}
                >
                  <Field
                    label={t.finance_catalog_description_label}
                    htmlFor="package-description"
                  >
                    <textarea
                      id="package-description"
                      value={packageForm.description}
                      onChange={(event) =>
                        setPackageForm((current) => ({
                          ...current,
                          description: event.target.value,
                        }))
                      }
                      className={textareaClass}
                      rows={3}
                      disabled={packageBusy}
                    />
                  </Field>
                </Section>

                <Section
                  icon={ListTree}
                  title={t.finance_catalog_included_items}
                >
                  <div className="space-y-3">
                    <div className="flex flex-wrap items-center justify-end gap-3">
                      <div className="flex w-full flex-wrap items-center justify-end gap-2">
                        <NativeComboboxSelect
                          value="__select_existing__"
                          onChange={(event) => {
                            if (event.target.value !== "__select_existing__") {
                              addAgencyServiceToPackage(event.target.value);
                            }
                          }}
                          className={cn(
                            selectClass,
                            "min-h-9 w-full min-w-0 pointer-coarse:min-h-11 sm:w-auto sm:min-w-64 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                          )}
                          disabled={packageBusy || agencyServices.length === 0}
                        >
                          <option value="__select_existing__">
                            {t.finance_catalog_add_existing_item}
                          </option>
                          {agencyServices.map((service) => (
                            <option key={service.id} value={service.id}>
                              {agencyServiceNameLabel(
                                service.service_key,
                                service.service_name,
                                t,
                              )}{" "}
                              / {valueToInput(service.vat_rate) || "0"}%
                            </option>
                          ))}
                        </NativeComboboxSelect>
                        <Button
                          type="button"
                          className={createButtonClassName}
                          onClick={() =>
                            setPackageForm((current) => ({
                              ...current,
                              items: [...current.items, blankPackageItem()],
                            }))
                          }
                          disabled={packageBusy}
                        >
                          <Plus className="size-4" />
                          {t.finance_catalog_add_item}
                        </Button>
                      </div>
                    </div>
                    {packageForm.items.map((item, index) => (
                      <div
                        key={item.formKey}
                        className="rounded-xl border border-border bg-card p-4 shadow-xs"
                      >
                        <div className="grid gap-3 sm:grid-cols-2">
                          <Field label={t.revenue_agency_service_catalog_items}>
                            <NativeComboboxSelect
                              value={item.agencyServiceId || "__manual__"}
                              onChange={(event) =>
                                applyAgencyServiceToPackageItem(
                                  index,
                                  event.target.value === "__manual__"
                                    ? ""
                                    : event.target.value,
                                )
                              }
                              className={selectClass}
                              disabled={packageBusy}
                            >
                              <option value="__manual__">
                                {t.common_not_set}
                              </option>
                              {agencyServices.map((service) => (
                                <option key={service.id} value={service.id}>
                                  {agencyServiceNameLabel(
                                    service.service_key,
                                    service.service_name,
                                    t,
                                  )}{" "}
                                  / {valueToInput(service.vat_rate) || "0"}%
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </Field>
                          <Field label={t.finance_catalog_description_label}>
                            <Input
                              value={item.description}
                              onChange={(event) =>
                                updatePackageItem(index, {
                                  description: event.target.value,
                                })
                              }
                              className={inputClass}
                              disabled={packageBusy}
                            />
                          </Field>
                          <Field label={t.finance_catalog_included_quantity}>
                            <Input
                              value={item.includedQuantity}
                              onChange={(event) =>
                                updatePackageItem(index, {
                                  includedQuantity: event.target.value,
                                })
                              }
                              className={inputClass}
                              disabled={packageBusy}
                            />
                          </Field>
                          <Field label={t.finance_catalog_unit_label}>
                            <Input
                              value={item.unitLabel}
                              onChange={(event) =>
                                updatePackageItem(index, {
                                  unitLabel: event.target.value,
                                })
                              }
                              className={inputClass}
                              disabled={packageBusy}
                            />
                          </Field>
                          <Field
                            label={t.finance_catalog_package_item_pricing_mode}
                          >
                            <NativeComboboxSelect
                              value={item.pricingMode}
                              onChange={(event) =>
                                setPackageItemPricingMode(
                                  index,
                                  event.target.value as PackageItemPricingMode,
                                )
                              }
                              className={selectClass}
                              disabled={packageBusy}
                            >
                              <option value="automatic">
                                {
                                  t.finance_catalog_package_item_pricing_automatic
                                }
                              </option>
                              <option
                                value="specific"
                                disabled={!item.agencyServiceId}
                              >
                                {
                                  t.finance_catalog_package_item_pricing_specific
                                }
                              </option>
                              <option value="manual">
                                {t.finance_catalog_package_item_pricing_manual}
                              </option>
                            </NativeComboboxSelect>
                          </Field>
                          {item.pricingMode === "specific" ? (() => {
                            const selectedService = item.agencyServiceId
                              ? agencyServicesById.get(item.agencyServiceId)
                              : undefined;
                            const effectiveDate =
                              packageForm.validFrom || todayInputDate();
                            const selectableVersions =
                              packageItemSelectablePriceVersions(
                                selectedService,
                                packageForm.currency,
                                effectiveDate,
                              );
                            const recommendedVersionId =
                              recommendedPackageItemPriceVersion(
                                selectedService,
                                effectiveDate,
                                packageForm.currency,
                              )?.id ?? null;
                            return (
                              <Field
                                label={
                                  t.finance_catalog_package_item_specific_price
                                }
                              >
                                <NativeComboboxSelect
                                  value={item.agencyServicePriceVersionId}
                                  onChange={(event) =>
                                    updatePackageItem(index, {
                                      agencyServicePriceVersionId:
                                        event.target.value,
                                    })
                                  }
                                  className={selectClass}
                                  disabled={packageBusy || !item.agencyServiceId}
                                >
                                  <option value="">
                                    {t.finance_catalog_package_item_choose_price}
                                  </option>
                                  {selectableVersions.map((version) => {
                                    const isRecommended =
                                      recommendedVersionId === version.id;
                                    return (
                                      <option key={version.id} value={version.id}>
                                        {priceVersionDisplayName(version) ||
                                          t.finance_catalog_price_name}{" "}
                                        ·{" "}
                                        {formatMoney(
                                          version.unit_price as string | number,
                                          version.currency,
                                        )}{" "}
                                        · {catalogDate(version.valid_from)} —{" "}
                                        {version.valid_to
                                          ? catalogDate(version.valid_to)
                                          : t.finance_catalog_open_ended}
                                        {isRecommended
                                          ? ` · ${t.finance_catalog_package_item_recommended}`
                                          : ""}
                                      </option>
                                    );
                                  })}
                                </NativeComboboxSelect>
                              </Field>
                            );
                          })() : null}
                          {item.pricingMode === "manual" ? (
                            <Field label={t.finance_catalog_overage_net_price}>
                              <MoneyInput
                                allowZero
                                value={item.overageUnitPriceNet}
                                onChange={(event) =>
                                  updatePackageItem(index, {
                                    overageUnitPriceNet: event.target.value,
                                  })
                                }
                                className={inputClass}
                                disabled={packageBusy}
                              />
                            </Field>
                          ) : null}
                          <Field label={t.finance_catalog_item_vat_profile}>
                            <NativeComboboxSelect
                              value={item.taxProfileId || "__none__"}
                              onChange={(event) =>
                                updatePackageItem(index, {
                                  taxProfileId:
                                    event.target.value === "__none__"
                                      ? ""
                                      : event.target.value,
                                })
                              }
                              className={selectClass}
                              disabled={packageBusy}
                            >
                              <option value="__none__">
                                {t.finance_catalog_use_package_default_vat}
                              </option>
                              {selectableTaxProfiles(
                                taxProfiles,
                                item.taxProfileId,
                              ).map((profile) => (
                                <option key={profile.id} value={profile.id}>
                                  {taxProfileLabel(
                                    profile.name,
                                    profile.profile_key,
                                    t,
                                    lang,
                                  )}{" "}
                                  ({String(profile.vat_rate).replace(".", ",")}{" "}
                                  %)
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </Field>
                          <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                            <input
                              type="checkbox"
                              checked={item.requiresPatientApproval}
                              onChange={(event) =>
                                updatePackageItem(index, {
                                  requiresPatientApproval: event.target.checked,
                                })
                              }
                              disabled={packageBusy}
                            />
                            {t.finance_catalog_approval_required}
                          </label>
                        </div>
                        <div className="mt-4 flex justify-end border-t border-border/70 pt-3">
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            className="h-8 rounded-lg text-rose-700 hover:bg-rose-50 hover:text-rose-700"
                            onClick={() => removePackageItem(index)}
                            disabled={packageBusy}
                          >
                            <Trash2 className="size-4" />
                            {t.common_remove}
                          </Button>
                        </div>
                      </div>
                    ))}
                  </div>
                </Section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <DirtyDismissConfirmDialog
        open={packageRemoveConfirmOpen}
        destructive
        title={t.finance_catalog_remove_package_title}
        message={
          packageUsed
            ? t.finance_catalog_archive_package_message
            : t.finance_catalog_delete_package_message
        }
        cancelLabel={t.common_cancel}
        confirmLabel={packageUsed ? t.common_archive : t.common_delete}
        confirmDisabled={packageBusy}
        onCancel={() => setPackageRemoveConfirmOpen(false)}
        onConfirm={() => void handleRemoveServicePackage()}
      />
    </>
  );
}

export default ServicePackageSheet;
