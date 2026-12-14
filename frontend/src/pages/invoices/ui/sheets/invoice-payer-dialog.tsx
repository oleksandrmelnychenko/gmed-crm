import { useEffect, useState, type SetStateAction } from "react";
import { LoaderCircle, Search, Wallet } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Banner as ShellBanner,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { organisationAfterTypedName } from "@/pages/orders/model/order-payer";
import { usePatientDetailLabels } from "@/pages/patients/model/detail-model";
import { searchInvoiceRecipientDirectory } from "../../data/invoice-api";
import {
  isCounterpartyInvoice,
  payerRelationOptionLabel,
  recipientEntityTypeLabel,
} from "../../model/invoice-model";
import type { InvoicesPageText } from "../../model/invoices-page-helpers";
import type { InvoiceItem, PayerForm, RecipientDirectoryItem } from "../../model/types";
import { Field } from "../shared/invoices-primitives";

const selectClassName = shellSelectClassName;
const textareaClassName = shellTextareaClass;

export type InvoicePayerDialogProps = {
  open: boolean;
  dirty: boolean;
  detail: InvoiceItem | null;
  counterpartyDetail: boolean;
  payerSectionTitle: string;
  canManage: boolean;
  canEditPayer: boolean;
  payerForm: PayerForm;
  payerBusy: boolean;
  payerError: string | null;
  text: InvoicesPageText;
  onOpenChange: (open: boolean) => void;
  onPayerFormChange: (value: SetStateAction<PayerForm>) => void;
  onSavePayer: () => void;
};

export function InvoicePayerDialog({
  open,
  dirty,
  detail,
  counterpartyDetail,
  payerSectionTitle,
  canManage,
  canEditPayer,
  payerForm,
  payerBusy,
  payerError,
  text,
  onOpenChange,
  onPayerFormChange,
  onSavePayer,
}: InvoicePayerDialogProps) {
  const { t, lang } = useLang();
  const { patientRelationTypeLabel } = usePatientDetailLabels();
  const [payerDirectoryQuery, setPayerDirectoryQuery] = useState("");
  const [payerDirectoryItems, setPayerDirectoryItems] = useState<RecipientDirectoryItem[]>([]);
  const [payerDirectoryBusy, setPayerDirectoryBusy] = useState(false);

  useEffect(() => {
    if (!open || !isCounterpartyInvoice(detail) || !canManage) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      setPayerDirectoryBusy(true);
      searchInvoiceRecipientDirectory({ search: payerDirectoryQuery, limit: 20 })
        .then((items) => {
          if (!cancelled) setPayerDirectoryItems(items);
        })
        .catch(() => {
          if (!cancelled) setPayerDirectoryItems([]);
        })
        .finally(() => {
          if (!cancelled) setPayerDirectoryBusy(false);
        });
    }, 180);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [open, detail, canManage, payerDirectoryQuery]);

  return (
    <Dialog dirty={dirty} open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-2xl">
        <div className="space-y-5">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={Wallet}>{payerSectionTitle}</SectionHeading>
            </DialogTitle>
          </DialogHeader>
          <div className="space-y-4 rounded-xl p-4">
            {payerError ? <ShellBanner tone="error">{payerError}</ShellBanner> : null}
            {isCounterpartyInvoice(detail) ? (
              <div className="space-y-2 rounded-lg border border-border/70 p-3">
                <p className="text-xs font-medium text-foreground">
                  {lang === "de"
                    ? "Klinik, Arzt oder Kontakt aus dem System wählen"
                    : "Выбрать клинику, врача или контакт из системы"}
                </p>
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    className={cn(shellInputClassName, "pl-8")}
                    value={payerDirectoryQuery}
                    onChange={(event) => setPayerDirectoryQuery(event.target.value)}
                    placeholder={
                      lang === "de"
                        ? "Klinik, Arzt, Patient, Lead, Dolmetscher suchen…"
                        : "Поиск клиники, врача, пациента, лида, переводчика…"
                    }
                  />
                </div>
                <div className="max-h-32 divide-y divide-border/60 overflow-y-auto rounded-md border border-border/60">
                  {payerDirectoryBusy ? (
                    <div className="flex items-center justify-center gap-1.5 py-3 text-xs text-muted-foreground">
                      <LoaderCircle className="size-3.5 animate-spin" />
                      {t.common_loading}
                    </div>
                  ) : payerDirectoryItems.length === 0 ? (
                    <div className="px-2.5 py-2 text-xs text-muted-foreground">
                      {lang === "de" ? "Keine Treffer" : "Ничего не найдено"}
                    </div>
                  ) : (
                    payerDirectoryItems.map((item) => (
                      <button
                        key={`${item.entity_type}:${item.entity_id}`}
                        type="button"
                        className="flex w-full items-center justify-between gap-2 px-2.5 py-1.5 text-left text-xs hover:bg-muted/40"
                        onClick={() =>
                          onPayerFormChange((current) => ({
                            ...current,
                            payerPatientRelationId: "",
                            payerPatientPid: item.patient_pid ?? "",
                            recipientProviderId:
                              item.provider_id ??
                              (item.entity_type === "provider" ? item.entity_id : ""),
                            recipientProviderDoctorId:
                              item.provider_doctor_id ??
                              (item.entity_type === "provider_doctor" ? item.entity_id : ""),
                            recipientEntityType: item.entity_type,
                            recipientEntityId: item.entity_id,
                            contactName: item.display_name,
                            isOrganisation: item.is_organisation,
                            organisationTouched: true,
                            contactEmail: item.email ?? "",
                            contactPhone: item.phone ?? "",
                            addressStreet: item.address_street ?? "",
                            addressZip: item.address_zip ?? "",
                            addressCity: item.address_city ?? "",
                            addressCountry: item.address_country ?? "",
                            vatId: item.vat_id ?? current.vatId ?? "",
                            taxNumber: item.tax_number ?? current.taxNumber ?? "",
                          }))
                        }
                      >
                        <span className="truncate font-medium text-foreground">
                          {item.display_name}
                        </span>
                        {recipientEntityTypeLabel(item.entity_type, lang === "de" ? "de" : "ru") ? (
                          <Badge variant="outline" className="shrink-0 text-[10px]">
                            {recipientEntityTypeLabel(
                              item.entity_type,
                              lang === "de" ? "de" : "ru",
                            )}
                          </Badge>
                        ) : null}
                      </button>
                    ))
                  )}
                </div>
              </div>
            ) : null}
            <div className="grid gap-3 sm:grid-cols-2">
              {!isCounterpartyInvoice(detail) ? (
                <>
                  <Field label={t.revenue_invoices_payer_relation}>
                    <NativeComboboxSelect
                      value={payerForm.payerPatientRelationId}
                      onChange={(event) =>
                        onPayerFormChange((current) => ({
                          ...current,
                          payerPatientRelationId: event.target.value,
                        }))
                      }
                      className={selectClassName}
                      disabled={!canEditPayer || payerBusy}
                    >
                      <option value="">{t.revenue_invoices_payer_relation_none}</option>
                      {(detail?.payer_relation_options ?? []).map((option) => (
                        <option key={option.id} value={option.id}>
                          {payerRelationOptionLabel(option, patientRelationTypeLabel)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={text.payerPatientPid}>
                    <Input
                      className={shellInputClassName}
                      value={payerForm.payerPatientPid}
                      placeholder="P-…"
                      onChange={(event) =>
                        onPayerFormChange((current) => ({
                          ...current,
                          payerPatientPid: event.target.value,
                        }))
                      }
                      disabled={
                        !canEditPayer || payerBusy || Boolean(payerForm.payerPatientRelationId)
                      }
                    />
                  </Field>
                  <Field label={text.payerRole} className="sm:col-span-2">
                    <NativeComboboxSelect
                      value={payerForm.payerRole}
                      onChange={(event) =>
                        onPayerFormChange((current) => ({
                          ...current,
                          payerRole: event.target.value as PayerForm["payerRole"],
                        }))
                      }
                      className={selectClassName}
                      disabled={!canEditPayer || payerBusy}
                    >
                      <option value="">{text.payerRoleUnset}</option>
                      <option value="contracting_party">{text.payerRoleContractingParty}</option>
                      <option value="cost_bearer">{text.payerRoleCostBearer}</option>
                      <option value="invoice_address">{text.payerRoleInvoiceAddress}</option>
                    </NativeComboboxSelect>
                    {payerForm.payerRole === "invoice_address" ? (
                      <p
                        className="mt-1 text-xs leading-5 text-amber-800 dark:text-amber-200"
                        data-testid="payer-invoice-address-hint"
                      >
                        {text.payerRoleInvoiceAddressHint.replace(
                          "{party}",
                          detail?.release_checks?.contracting_party?.debtor_name?.trim() ||
                            (lang === "de"
                              ? "Patient/in bzw. vertragschließender Elternteil"
                              : "пациент или заключивший договор родитель"),
                        )}
                      </p>
                    ) : null}
                  </Field>
                </>
              ) : null}
              <Field label={t.revenue_invoices_contact_name}>
                <Input
                  className={shellInputClassName}
                  value={payerForm.contactName}
                  onChange={(event) => {
                    const contactName = event.target.value;
                    onPayerFormChange((current) => ({
                      ...current,
                      contactName,
                      isOrganisation: organisationAfterTypedName(current, contactName),
                    }));
                  }}
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              {payerForm.contactName.trim() ? (
                <label className="flex min-h-9 items-center gap-2 rounded-lg border border-input bg-card px-3 py-2 text-sm text-foreground md:col-span-2">
                  <input
                    type="checkbox"
                    className="size-4"
                    checked={payerForm.isOrganisation}
                    onChange={(event) => {
                      const isOrganisation = event.target.checked;
                      onPayerFormChange((current) => ({
                        ...current,
                        isOrganisation,
                        organisationTouched: true,
                      }));
                    }}
                    disabled={!canEditPayer || payerBusy}
                  />
                  {lang === "de"
                    ? "Organisation (Firma, Stiftung, Versicherung), keine Privatperson"
                    : "Организация (компания, фонд, страховая), а не частное лицо"}
                </label>
              ) : null}
              <Field label={t.revenue_invoices_email}>
                <Input
                  className={shellInputClassName}
                  value={payerForm.contactEmail}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      contactEmail: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              <Field label={t.revenue_invoices_phone}>
                <Input
                  className={shellInputClassName}
                  value={payerForm.contactPhone}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      contactPhone: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              {counterpartyDetail ? null : (
                <Field label={t.revenue_invoices_relationship}>
                  <Input
                    className={shellInputClassName}
                    value={payerForm.contactRelationship}
                    onChange={(event) =>
                      onPayerFormChange((current) => ({
                        ...current,
                        contactRelationship: event.target.value,
                      }))
                    }
                    disabled={!canEditPayer || payerBusy}
                  />
                </Field>
              )}
              <Field label={t.revenue_invoices_payer_address_supplement} className="sm:col-span-2">
                <Input
                  className={shellInputClassName}
                  value={payerForm.addressSupplement}
                  placeholder={t.patients_address_supplement_placeholder}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      addressSupplement: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              <Field label={t.revenue_invoices_payer_address_street} className="sm:col-span-2">
                <Input
                  className={shellInputClassName}
                  value={payerForm.addressStreet}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      addressStreet: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              <Field label={t.revenue_invoices_payer_address_zip}>
                <Input
                  className={shellInputClassName}
                  value={payerForm.addressZip}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      addressZip: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              <Field label={t.revenue_invoices_payer_address_city}>
                <Input
                  className={shellInputClassName}
                  value={payerForm.addressCity}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      addressCity: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              <Field label={t.revenue_invoices_payer_address_country}>
                <Input
                  className={shellInputClassName}
                  value={payerForm.addressCountry}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      addressCountry: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              <Field label="USt-IdNr. (BT-48)">
                <Input
                  className={shellInputClassName}
                  placeholder="DE123456789"
                  value={payerForm.vatId ?? ""}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      vatId: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              <Field label="Steuernummer">
                <Input
                  className={shellInputClassName}
                  value={payerForm.taxNumber ?? ""}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      taxNumber: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              <Field
                label={
                  lang === "de"
                    ? "Leitweg-ID / Bestellreferenz (BT-10)"
                    : "Leitweg-ID / референс заказа (BT-10)"
                }
                className="sm:col-span-2"
              >
                <Input
                  className={shellInputClassName}
                  placeholder="PO-2026-001"
                  value={payerForm.buyerReference ?? ""}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      buyerReference: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
              <Field
                label={counterpartyDetail ? text.recipientNotes : t.revenue_invoices_payer_notes}
                className="sm:col-span-2"
              >
                <textarea
                  className={textareaClassName}
                  value={payerForm.notes}
                  onChange={(event) =>
                    onPayerFormChange((current) => ({
                      ...current,
                      notes: event.target.value,
                    }))
                  }
                  disabled={!canEditPayer || payerBusy}
                />
              </Field>
            </div>
            <div className="flex justify-end">
              <Button
                type="button"
                disabled={payerBusy || !canEditPayer || !dirty}
                onClick={onSavePayer}
              >
                {payerBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                {counterpartyDetail ? text.saveRecipient : t.revenue_invoices_save_payer}
              </Button>
            </div>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
