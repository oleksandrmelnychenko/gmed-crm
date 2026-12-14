import { useState, type FormEvent } from "react";
import {
  Fingerprint,
  ListChecks,
  NotebookPen,
  ReceiptEuro,
  ReceiptText,
  Trash2,
} from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import {
  Banner,
  Field,
  Section,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { hasFormChanges } from "@/lib/form-changes";
import { useLang } from "@/lib/i18n";

import { runAsyncAction } from "../../model/async-action";
import {
  removeTaxProfile,
  saveTaxProfile,
} from "../../data/finance-catalog-api";
import {
  BLANK_TAX_PROFILE_FORM,
  VAT_CATEGORIES,
  taxProfileErrorCode,
  taxProfileRemovable,
  taxProfileToForm,
  taxProfileVatRateIsValid,
  vatCategoryLabel,
} from "../../model/finance-catalog-model";
import type { TaxProfile, TaxProfileForm } from "../../model/types";

export type TaxProfileSheetProps = {
  profile: TaxProfile | null;
  onClose: () => void;
  onSaved: () => Promise<void> | void;
};

export function TaxProfileSheet({
  profile,
  onClose,
  onSaved,
}: TaxProfileSheetProps) {
  const { t, lang } = useLang();
  const isEdit = Boolean(profile);

  const [initialForm] = useState<TaxProfileForm | null>(() =>
    profile ? taxProfileToForm(profile) : null,
  );
  const [form, setForm] = useState<TaxProfileForm>(() =>
    profile ? taxProfileToForm(profile) : BLANK_TAX_PROFILE_FORM,
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [removeConfirmOpen, setRemoveConfirmOpen] = useState(false);

  const taxFormDirty =
    isEdit && initialForm !== null && hasFormChanges(form, initialForm);
  const taxProfileUsed = (profile?.usage_count ?? 0) > 0;

  function closeSheet() {
    if (busy) return;
    setRemoveConfirmOpen(false);
    onClose();
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (isEdit && (!taxFormDirty || busy)) return;
    if (!isEdit && busy) return;
    setError("");

    const vatRate = Number(form.vatRate.replace(",", "."));
    if (!form.profileKey.trim() || !form.name.trim()) {
      setError(t.finance_catalog_error_profile_required);
      return;
    }
    if (!taxProfileVatRateIsValid(vatRate)) {
      setError(t.finance_catalog_error_vat_rate);
      return;
    }

    setBusy(true);
    await runAsyncAction(
      async () => {
        await saveTaxProfile(profile?.id ?? null, {
          profile_key: form.profileKey.trim(),
          name: form.name.trim(),
          description: form.description.trim() || null,
          exemption_reason: form.exemptionReason.trim() || null,
          exemption_reason_code:
            form.exemptionReasonCode.trim().toUpperCase() || null,
          vat_rate: vatRate,
          vat_category: form.vatCategory,
          is_default: form.isDefault,
          is_active: form.isActive,
          valid_from: form.validFrom || null,
          valid_to: form.validTo || null,
        });
        await onSaved();
      },
      (err) => {
        setError(
          taxProfileErrorCode(err) === "vat_rate_out_of_range"
            ? t.finance_catalog_error_vat_rate
            : err instanceof Error
              ? err.message
              : isEdit
                ? t.finance_catalog_error_update_tax_profile
                : t.finance_catalog_error_create_tax_profile,
        );
      },
      () => setBusy(false),
    );
  }

  async function handleRemove() {
    if (!profile || busy) return;
    setRemoveConfirmOpen(false);
    setBusy(true);
    setError("");
    await runAsyncAction(
      async () => {
        await removeTaxProfile(profile.id);
        await onSaved();
      },
      (err) => {
        setError(
          err instanceof Error ? err.message : t.finance_catalog_error_remove,
        );
      },
      () => setBusy(false),
    );
  }

  const ids = isEdit
    ? {
        key: "tax-edit-profile-key",
        name: "tax-edit-profile-name",
        vat: "tax-edit-profile-vat",
        category: "tax-edit-profile-category",
        validFrom: "tax-edit-valid-from",
        validTo: "tax-edit-valid-to",
        description: "tax-edit-profile-description",
        exemptionReason: "tax-edit-profile-exemption-reason",
        exemptionCode: "tax-edit-profile-exemption-code",
      }
    : {
        key: "tax-profile-key",
        name: "tax-profile-name",
        vat: "tax-profile-vat",
        category: "tax-profile-category",
        validFrom: "tax-profile-valid-from",
        validTo: "tax-profile-valid-to",
        description: "tax-profile-description",
        exemptionReason: "tax-profile-exemption-reason",
        exemptionCode: "tax-profile-exemption-code",
      };

  return (
    <>
      <Sheet
        requireChanges={isEdit}
        dirty={isEdit ? taxFormDirty : undefined}
        open
        onOpenChange={(open) => {
          if (!open) closeSheet();
        }}
      >
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 sm:max-w-[720px]"
        >
          <form className="flex h-full min-h-0 flex-col" onSubmit={handleSubmit}>
            <AdminSheetScaffold
              icon={isEdit ? ReceiptText : ReceiptEuro}
              title={
                isEdit
                  ? t.finance_catalog_edit_tax_profile
                  : t.finance_catalog_new_tax_profile
              }
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={
                    isEdit
                      ? t.finance_catalog_save_vat_profile
                      : t.finance_catalog_create
                  }
                  submitting={busy}
                  onCancel={closeSheet}
                  secondaryAction={
                    profile ? (
                      taxProfileRemovable(profile) ? (
                        <Button
                          type="button"
                          variant="ghost"
                          className="h-9 rounded-lg text-destructive hover:bg-destructive/10 hover:text-destructive"
                          disabled={busy}
                          data-testid="tax-profile-remove"
                          onClick={() => setRemoveConfirmOpen(true)}
                        >
                          <Trash2 className="size-4" />
                          {taxProfileUsed ? t.common_archive : t.common_delete}
                        </Button>
                      ) : (
                        <span className="text-xs text-muted-foreground">
                          {t.finance_catalog_tax_profile_locked_hint}
                        </span>
                      )
                    ) : undefined
                  }
                />
              }
            >
              <div className="space-y-3 rounded-xl p-4">
                {error ? (
                  <Banner tone="error" withIcon>
                    {error}
                  </Banner>
                ) : null}

                <Section
                  icon={Fingerprint}
                  title={t.finance_catalog_tax_profile_identity}
                >
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field
                      label={t.finance_catalog_profile_key}
                      htmlFor={ids.key}
                    >
                      <Input
                        id={ids.key}
                        value={form.profileKey}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            profileKey: event.target.value,
                          }))
                        }
                        className={inputClass}
                        placeholder={
                          isEdit
                            ? undefined
                            : t.uiText.finance_catalog_standard_code_placeholder
                        }
                        disabled={busy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_name} htmlFor={ids.name}>
                      <Input
                        id={ids.name}
                        value={form.name}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            name: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={busy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_vat_rate} htmlFor={ids.vat}>
                      <Input
                        id={ids.vat}
                        value={form.vatRate}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            vatRate: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={busy}
                      />
                    </Field>
                    <Field
                      label={t.finance_catalog_vat_category}
                      htmlFor={ids.category}
                    >
                      <NativeComboboxSelect
                        id={ids.category}
                        value={form.vatCategory}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            vatCategory: event.target.value,
                          }))
                        }
                        className={selectClass}
                        disabled={busy}
                      >
                        {VAT_CATEGORIES.map((category) => (
                          <option key={category} value={category}>
                            {vatCategoryLabel(category, t)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                  </div>
                </Section>

                <Section
                  icon={ListChecks}
                  title={t.finance_catalog_tax_profile_rules}
                >
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field
                      label={t.finance_catalog_valid_from}
                      htmlFor={ids.validFrom}
                    >
                      <Input
                        id={ids.validFrom}
                        type="date"
                        value={form.validFrom}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            validFrom: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={busy}
                      />
                    </Field>
                    <Field
                      label={t.finance_catalog_valid_to}
                      htmlFor={ids.validTo}
                    >
                      <Input
                        id={ids.validTo}
                        type="date"
                        value={form.validTo}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            validTo: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={busy}
                      />
                    </Field>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={form.isDefault}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            isDefault: event.target.checked,
                          }))
                        }
                        disabled={busy}
                      />
                      {t.finance_catalog_default_profile}
                    </label>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={form.isActive}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            isActive: event.target.checked,
                          }))
                        }
                        disabled={busy}
                      />
                      {t.finance_catalog_active}
                    </label>
                  </div>
                </Section>

                <Section
                  icon={NotebookPen}
                  title={t.finance_catalog_tax_profile_notes}
                >
                  <Field
                    label={t.finance_catalog_description_label}
                    htmlFor={ids.description}
                  >
                    <textarea
                      id={ids.description}
                      value={form.description}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          description: event.target.value,
                        }))
                      }
                      className={textareaClass}
                      rows={3}
                      disabled={busy}
                    />
                  </Field>
                  <Field
                    label={
                      lang === "de"
                        ? "Befreiungsgrund (für Dokumente)"
                        : "Основание освобождения (для документов)"
                    }
                    htmlFor={ids.exemptionReason}
                  >
                    <Input
                      id={ids.exemptionReason}
                      value={form.exemptionReason}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          exemptionReason: event.target.value,
                        }))
                      }
                      maxLength={300}
                      disabled={busy}
                    />
                  </Field>
                  <Field
                    label={lang === "de" ? "VATEX-Code" : "Код VATEX"}
                    htmlFor={ids.exemptionCode}
                  >
                    <Input
                      id={ids.exemptionCode}
                      value={form.exemptionReasonCode}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          exemptionReasonCode: event.target.value,
                        }))
                      }
                      placeholder="VATEX-EU-132"
                      maxLength={32}
                      disabled={busy}
                    />
                  </Field>
                </Section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <DirtyDismissConfirmDialog
        open={removeConfirmOpen}
        destructive
        title={t.finance_catalog_remove_tax_profile_title}
        message={
          taxProfileUsed
            ? t.finance_catalog_archive_tax_profile_message
            : t.finance_catalog_delete_tax_profile_message
        }
        cancelLabel={t.common_cancel}
        confirmLabel={taxProfileUsed ? t.common_archive : t.common_delete}
        confirmDisabled={busy}
        onCancel={() => setRemoveConfirmOpen(false)}
        onConfirm={() => void handleRemove()}
      />
    </>
  );
}

export default TaxProfileSheet;
