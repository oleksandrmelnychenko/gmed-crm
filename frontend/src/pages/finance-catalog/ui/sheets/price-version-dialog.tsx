import { useState, type FormEvent } from "react";
import { BadgeEuro, Tag, Trash2 } from "lucide-react";

import {
  Banner,
  Field,
  Section,
  inputClass,
  selectClass,
} from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";

import { runAsyncAction } from "../../model/async-action";
import {
  removePriceVersion,
  savePriceVersion,
} from "../../data/finance-catalog-api";
import {
  decimalInputIsValid,
  decimalPayload,
  moneyInputIsValid,
  moneyPayload,
  priceVersionDirty,
  selectableTaxProfiles,
  taxProfileLabel,
} from "../../model/finance-catalog-model";
import type { PriceVersionForm, TaxProfile } from "../../model/types";

export type PriceVersionDialogProps = {
  initialForm: PriceVersionForm;
  taxProfiles: TaxProfile[];
  onClose: () => void;
  onSaved: () => Promise<void> | void;
};

export function PriceVersionDialog({
  initialForm,
  taxProfiles,
  onClose,
  onSaved,
}: PriceVersionDialogProps) {
  const { t, lang } = useLang();
  const [priceVersionForm, setPriceVersionForm] =
    useState<PriceVersionForm>(initialForm);
  const [priceDeleteConfirmOpen, setPriceDeleteConfirmOpen] = useState(false);

  function closeDialog() {
    if (priceVersionForm.busy) return;
    setPriceDeleteConfirmOpen(false);
    onClose();
  }

  async function handleSavePriceVersion(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (
      !priceVersionForm.parentId ||
      !priceVersionForm.name.trim() ||
      !priceVersionForm.validFrom
    ) {
      setPriceVersionForm((current) => ({
        ...current,
        error: t.finance_catalog_error_price_version_required,
      }));
      return;
    }
    if (
      !moneyInputIsValid(priceVersionForm.netPrice) ||
      moneyPayload(priceVersionForm.netPrice) < 0
    ) {
      setPriceVersionForm((current) => ({
        ...current,
        error: t.finance_catalog_error_base_price_numeric,
      }));
      return;
    }
    if (
      priceVersionForm.kind === "agency-service" &&
      (!decimalInputIsValid(priceVersionForm.vatRate) ||
        decimalPayload(priceVersionForm.vatRate) < 0 ||
        decimalPayload(priceVersionForm.vatRate) > 100)
    ) {
      setPriceVersionForm((current) => ({
        ...current,
        error: t.finance_catalog_error_agency_service_vat_rate,
      }));
      return;
    }
    if (
      priceVersionForm.validTo &&
      priceVersionForm.validTo < priceVersionForm.validFrom
    ) {
      setPriceVersionForm((current) => ({
        ...current,
        error: t.finance_catalog_error_price_period,
      }));
      return;
    }
    setPriceVersionForm((current) => ({ ...current, busy: true, error: "" }));
    await runAsyncAction(
      async () => {
        const payload =
          priceVersionForm.kind === "agency-service"
            ? {
                name: priceVersionForm.name.trim(),
                unit_price: moneyPayload(priceVersionForm.netPrice),
                currency: priceVersionForm.currency.trim() || "EUR",
                vat_rate: decimalPayload(priceVersionForm.vatRate, 19),
                valid_from: priceVersionForm.validFrom,
                valid_to: priceVersionForm.validTo || null,
              }
            : {
                name: priceVersionForm.name.trim(),
                base_price_net: moneyPayload(priceVersionForm.netPrice),
                currency: priceVersionForm.currency.trim() || "EUR",
                tax_profile_id: priceVersionForm.taxProfileId || null,
                valid_from: priceVersionForm.validFrom,
                valid_to: priceVersionForm.validTo || null,
              };
        await savePriceVersion(
          priceVersionForm.kind,
          priceVersionForm.parentId,
          priceVersionForm.versionId || null,
          payload,
        );
        setPriceDeleteConfirmOpen(false);
        await onSaved();
      },
      (err) => {
        const errorMessage =
          err instanceof Error
            ? err.message
            : t.finance_catalog_error_save_price_version;
        setPriceVersionForm((current) => ({
          ...current,
          busy: false,
          error: errorMessage,
        }));
      },
    );
  }

  async function handleDeletePriceVersion() {
    if (
      !priceVersionForm.parentId ||
      !priceVersionForm.versionId ||
      priceVersionForm.busy
    ) {
      return;
    }
    setPriceDeleteConfirmOpen(false);
    setPriceVersionForm((current) => ({ ...current, busy: true, error: "" }));
    await runAsyncAction(
      async () => {
        await removePriceVersion(
          priceVersionForm.kind,
          priceVersionForm.parentId,
          priceVersionForm.versionId,
        );
        await onSaved();
      },
      (err) => {
        const errorMessage =
          err instanceof Error
            ? err.message
            : t.finance_catalog_error_delete_price_version;
        setPriceVersionForm((current) => ({
          ...current,
          busy: false,
          error: errorMessage,
        }));
      },
    );
  }

  return (
    <>
      <Dialog
        dirty={priceVersionDirty(priceVersionForm)}
        requireChanges={Boolean(priceVersionForm.versionId)}
        open
        onOpenChange={(open) => {
          if (!open) closeDialog();
        }}
      >
        <DialogContent
          className="z-[70] flex max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col gap-0 overflow-hidden p-0 sm:max-w-2xl sm:pb-0"
          overlayClassName="z-[69]"
        >
          <DialogHeader className="shrink-0 border-b border-border px-5 py-4 pr-12">
            <DialogTitle>
              <SectionHeading icon={BadgeEuro}>
                {priceVersionForm.versionId
                  ? t.finance_catalog_edit_price_version
                  : t.finance_catalog_add_price_version}
              </SectionHeading>
            </DialogTitle>
          </DialogHeader>
          <form
            className="flex min-h-0 flex-1 flex-col overflow-hidden"
            onSubmit={handleSavePriceVersion}
          >
            <div className="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-5">
              {priceVersionForm.error ? (
                <Banner tone="error" withIcon>
                  {priceVersionForm.error}
                </Banner>
              ) : null}
              <Section icon={Tag} title={priceVersionForm.title}>
                <div className="grid gap-3 sm:grid-cols-2">
                  <div className="sm:col-span-2">
                    <Field
                      label={t.finance_catalog_price_name}
                      htmlFor="catalog-price-version-name"
                    >
                      <Input
                        id="catalog-price-version-name"
                        required
                        maxLength={160}
                        autoFocus
                        value={priceVersionForm.name}
                        onChange={(event) =>
                          setPriceVersionForm((current) => ({
                            ...current,
                            name: event.target.value,
                          }))
                        }
                        className={inputClass}
                        placeholder={t.finance_catalog_price_name_placeholder}
                        disabled={priceVersionForm.busy}
                      />
                    </Field>
                  </div>
                  <Field
                    label={
                      priceVersionForm.kind === "agency-service"
                        ? t.revenue_agency_service_unit_price
                        : t.finance_catalog_base_net_price
                    }
                    htmlFor="catalog-price-version-net"
                  >
                    <MoneyInput
                      id="catalog-price-version-net"
                      allowZero
                      required
                      value={priceVersionForm.netPrice}
                      onChange={(event) =>
                        setPriceVersionForm((current) => ({
                          ...current,
                          netPrice: event.target.value,
                        }))
                      }
                      className={inputClass}
                      disabled={priceVersionForm.busy}
                    />
                  </Field>
                  <Field
                    label={t.finance_catalog_currency}
                    htmlFor="catalog-price-version-currency"
                  >
                    <Input
                      id="catalog-price-version-currency"
                      value={priceVersionForm.currency}
                      onChange={(event) =>
                        setPriceVersionForm((current) => ({
                          ...current,
                          currency: event.target.value.toUpperCase(),
                        }))
                      }
                      className={inputClass}
                      disabled={priceVersionForm.busy}
                    />
                  </Field>
                  {priceVersionForm.kind === "agency-service" ? (
                    <Field
                      label={t.finance_catalog_vat_rate}
                      htmlFor="catalog-price-version-vat"
                    >
                      <Input
                        id="catalog-price-version-vat"
                        inputMode="decimal"
                        required
                        value={priceVersionForm.vatRate}
                        onChange={(event) =>
                          setPriceVersionForm((current) => ({
                            ...current,
                            vatRate: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={priceVersionForm.busy}
                      />
                    </Field>
                  ) : (
                    <Field
                      label={t.finance_catalog_package_vat_profile}
                      htmlFor="catalog-price-version-tax-profile"
                    >
                      <NativeComboboxSelect
                        id="catalog-price-version-tax-profile"
                        value={priceVersionForm.taxProfileId}
                        onChange={(event) =>
                          setPriceVersionForm((current) => ({
                            ...current,
                            taxProfileId: event.target.value,
                          }))
                        }
                        className={selectClass}
                        disabled={priceVersionForm.busy}
                      >
                        <option value="">{t.finance_catalog_no_vat_profile}</option>
                        {selectableTaxProfiles(
                          taxProfiles,
                          priceVersionForm.taxProfileId,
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
                  )}
                  <Field
                    label={t.finance_catalog_valid_from}
                    htmlFor="catalog-price-version-from"
                  >
                    <Input
                      id="catalog-price-version-from"
                      type="date"
                      required
                      value={priceVersionForm.validFrom}
                      onChange={(event) =>
                        setPriceVersionForm((current) => ({
                          ...current,
                          validFrom: event.target.value,
                        }))
                      }
                      className={inputClass}
                      disabled={priceVersionForm.busy}
                    />
                  </Field>
                  <Field
                    label={t.finance_catalog_valid_to}
                    htmlFor="catalog-price-version-to"
                  >
                    <Input
                      id="catalog-price-version-to"
                      type="date"
                      value={priceVersionForm.validTo}
                      onChange={(event) =>
                        setPriceVersionForm((current) => ({
                          ...current,
                          validTo: event.target.value,
                        }))
                      }
                      className={inputClass}
                      disabled={priceVersionForm.busy}
                    />
                  </Field>
                </div>
              </Section>
            </div>
            <DialogFooter className="mx-0 mb-0 shrink-0 flex-wrap gap-2 rounded-none px-5 py-3 pb-[max(0.75rem,var(--safe-area-bottom))] sm:justify-between">
              <div>
                {priceVersionForm.versionId ? (
                  <Button
                    type="button"
                    variant="ghost"
                    className="min-h-9 rounded-lg text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:min-h-11"
                    disabled={priceVersionForm.busy}
                    onClick={() => setPriceDeleteConfirmOpen(true)}
                  >
                    <Trash2 className="size-4" />
                    {t.common_delete}
                  </Button>
                ) : null}
              </div>
              <div className="flex flex-wrap items-center justify-end gap-2">
                <Button
                  type="button"
                  variant="outline"
                  className="min-h-9 rounded-lg pointer-coarse:min-h-11"
                  disabled={priceVersionForm.busy}
                  onClick={closeDialog}
                >
                  {t.common_cancel}
                </Button>
                <Button
                  type="submit"
                  className="min-h-9 rounded-lg pointer-coarse:min-h-11"
                  disabled={priceVersionForm.busy}
                >
                  {t.common_save}
                </Button>
              </div>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <DirtyDismissConfirmDialog
        open={priceDeleteConfirmOpen}
        destructive
        title={t.finance_catalog_delete_price_version_title}
        message={t.finance_catalog_confirm_delete_price_version}
        cancelLabel={t.common_cancel}
        confirmLabel={t.common_delete}
        confirmDisabled={priceVersionForm.busy}
        onCancel={() => setPriceDeleteConfirmOpen(false)}
        onConfirm={() => void handleDeletePriceVersion()}
      />
    </>
  );
}

export default PriceVersionDialog;
