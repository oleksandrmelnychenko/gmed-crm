import type { FormEvent, SetStateAction } from "react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { EmailDomainWarning } from "@/components/email-domain-warning";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Banner as ShellBanner,
  inputClass as shellInputClassName,
  textareaClass as shellTextareaClass,
  tokens,
} from "@/components/ui-shell";
import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { LEAD_SOURCE_SELECT_OPTIONS, useLeadLabels } from "../../model/leads-model";
import type { LeadTranslator } from "../../model/leads-page-helpers";
import type { LeadForm } from "../../model/types";
import { ServicesInternalNoteField } from "../lead-wizard-visibility";
import {
  LeadField,
  LeadSectionTitle,
  leadDetailCardClass,
} from "../sections/lead-detail-primitives";

export function CreateLeadSheet({
  open,
  createBusy,
  createError,
  existingParentPatientId,
  createForm,
  lang,
  t,
  tx,
  onOpenChange,
  onSetCreateForm,
  onSubmit,
  onOpenExistingParentPatient,
}: {
  open: boolean;
  createBusy: boolean;
  createError: string;
  existingParentPatientId: string | null;
  createForm: LeadForm;
  lang: Lang;
  t: Translations;
  tx: LeadTranslator;
  onOpenChange: (open: boolean) => void;
  onSetCreateForm: (value: SetStateAction<LeadForm>) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onOpenExistingParentPatient: (patientId: string) => void;
}) {
  const { leadSourceLabel } = useLeadLabels();

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full gap-0 border-l border-border p-0 sm:max-w-2xl">
        <form onSubmit={onSubmit} className="flex h-full flex-col">
          <AdminSheetScaffold
            title={t.leads_new}
            description={t.lead_create_description}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.common_save}
                submittingLabel={t.patients_creating}
                submitting={createBusy}
                onCancel={() => onOpenChange(false)}
              />
            }
          >
            <div className="space-y-4 rounded-xl">
              {createError ? (
                <ShellBanner tone="error">
                  <p>{createError}</p>
                  {existingParentPatientId ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="mt-2"
                      onClick={() => onOpenExistingParentPatient(existingParentPatientId)}
                    >
                      {tx("Открыть пациента", "Patientenakte öffnen")}
                    </Button>
                  ) : null}
                </ShellBanner>
              ) : null}

              <section className={leadDetailCardClass("p-4")}>
                <LeadSectionTitle>{t.lead_section_identity}</LeadSectionTitle>
                <div className="mt-5 grid gap-4 md:grid-cols-2">
                  <LeadField label={`${t.patients_first_name} *`} htmlFor="lead-create-first-name">
                    <Input
                      id="lead-create-first-name"
                      autoComplete="off"
                      className={shellInputClassName}
                      value={createForm.firstName}
                      onChange={(event) =>
                        onSetCreateForm((current) => ({ ...current, firstName: event.target.value }))
                      }
                      required
                    />
                  </LeadField>
                  <LeadField label={`${t.patients_last_name} *`} htmlFor="lead-create-last-name">
                    <Input
                      id="lead-create-last-name"
                      autoComplete="off"
                      className={shellInputClassName}
                      value={createForm.lastName}
                      onChange={(event) =>
                        onSetCreateForm((current) => ({ ...current, lastName: event.target.value }))
                      }
                      required
                    />
                  </LeadField>
                </div>
              </section>

              <section className={leadDetailCardClass("p-4")}>
                <LeadSectionTitle>{t.lead_section_contact_origin}</LeadSectionTitle>
                <div className="mt-5 grid gap-4 md:grid-cols-2">
                  <LeadField label={t.field_phone} htmlFor="lead-create-phone">
                    <Input
                      id="lead-create-phone"
                      className={shellInputClassName}
                      value={createForm.phone}
                      onChange={(event) =>
                        onSetCreateForm((current) => ({ ...current, phone: event.target.value }))
                      }
                    />
                  </LeadField>
                  <LeadField label={`${t.patients_email} *`} htmlFor="lead-create-email">
                    <Input
                      id="lead-create-email"
                      type="email"
                      required
                      autoComplete="email"
                      className={shellInputClassName}
                      value={createForm.email}
                      onChange={(event) =>
                        onSetCreateForm((current) => ({ ...current, email: event.target.value }))
                      }
                    />
                    <EmailDomainWarning email={createForm.email} lang={lang} />
                  </LeadField>
                  <LeadField label={t.leads_source} htmlFor="lead-create-source">
                    <NativeComboboxSelect
                      id="lead-create-source"
                      className={shellInputClassName}
                      value={createForm.source}
                      onChange={(event) =>
                        onSetCreateForm((current) => ({ ...current, source: event.target.value }))
                      }
                    >
                      <option value="">{tx("Не указан", "Nicht angegeben")}</option>
                      {LEAD_SOURCE_SELECT_OPTIONS.map((value) => (
                        <option key={value} value={value}>
                          {leadSourceLabel(value, t)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </LeadField>
                  <LeadField label={t.providers_country} htmlFor="lead-create-country">
                    <Input
                      id="lead-create-country"
                      className={shellInputClassName}
                      value={createForm.country}
                      onChange={(event) =>
                        onSetCreateForm((current) => ({ ...current, country: event.target.value }))
                      }
                    />
                  </LeadField>
                </div>
              </section>

              <section className={leadDetailCardClass("p-4")}>
                <ServicesInternalNoteField
                  id="lead-create-internal-note"
                  value={createForm.notes}
                  onChange={(value) => onSetCreateForm((current) => ({ ...current, notes: value }))}
                  tx={tx}
                  labelClassName={tokens.text.label}
                  textareaClassName={cn(shellTextareaClass, "min-h-[104px]")}
                />
              </section>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
