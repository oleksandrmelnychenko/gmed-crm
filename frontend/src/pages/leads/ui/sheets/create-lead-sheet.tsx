import { useState, type FormEvent } from "react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { EmailDomainWarning, knownNoMailEmailError } from "@/components/email-domain-warning";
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
import type { CreateLeadBody } from "@/lib/api/types";
import { isValidEmailAddress } from "@/lib/contact-validation";
import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { createLead, type CreateLeadResponse } from "../../data/leads-api";
import { runWithFinally } from "../../model/async-runner";
import { LEAD_SOURCE_SELECT_OPTIONS, blankLeadForm, useLeadLabels } from "../../model/leads-model";
import { buildCreateLeadPayload, type LeadTranslator } from "../../model/leads-page-helpers";
import { existingParentPatientFromError } from "../../model/parent-profile-reuse";
import type { LeadForm } from "../../model/types";
import { ServicesInternalNoteField } from "../lead-wizard-visibility";
import {
  LeadField,
  LeadSectionTitle,
  leadDetailCardClass,
} from "../sections/lead-detail-primitives";

export function CreateLeadSheet({
  open,
  canCreate,
  lang,
  t,
  tx,
  localizeLeadError,
  onOpenChange,
  onCreated,
  onOpenExistingParentPatient,
}: {
  open: boolean;
  canCreate: boolean;
  lang: Lang;
  t: Translations;
  tx: LeadTranslator;
  localizeLeadError: (error: unknown, fallback?: string) => string;
  onOpenChange: (open: boolean) => void;
  onCreated: (created: CreateLeadResponse, payload: CreateLeadBody) => void;
  onOpenExistingParentPatient: (patientId: string) => void;
}) {
  const { leadSourceLabel } = useLeadLabels();
  const [createForm, setCreateForm] = useState<LeadForm>(blankLeadForm);
  const [createBusy, setCreateBusy] = useState(false);
  const [createError, setCreateError] = useState("");
  const [existingParentPatientId, setExistingParentPatientId] = useState<string | null>(null);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!canCreate) return;
    if (!isValidEmailAddress(createForm.email)) {
      setExistingParentPatientId(null);
      setCreateError(t.login_error_email_invalid);
      return;
    }
    const createEmailNoMail = knownNoMailEmailError(createForm.email, lang);
    if (createEmailNoMail) {
      setExistingParentPatientId(null);
      setCreateError(createEmailNoMail);
      return;
    }
    setCreateBusy(true);
    setCreateError("");
    setExistingParentPatientId(null);

    const payload = buildCreateLeadPayload(createForm);

    await runWithFinally(
      async () => {
        try {
          const created = await createLead(payload);
          setCreateForm(blankLeadForm());
          onCreated(created, payload);
        } catch (createFetchError) {
          setExistingParentPatientId(
            existingParentPatientFromError(createFetchError)?.patientId ?? null,
          );
          setCreateError(localizeLeadError(createFetchError, t.common_failed_create));
        }
      },
      () => {
        setCreateBusy(false);
      },
    );
  }

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full gap-0 border-l border-border p-0 sm:max-w-2xl">
        <form onSubmit={(event) => void handleSubmit(event)} className="flex h-full flex-col">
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
                        setCreateForm((current) => ({ ...current, firstName: event.target.value }))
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
                        setCreateForm((current) => ({ ...current, lastName: event.target.value }))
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
                        setCreateForm((current) => ({ ...current, phone: event.target.value }))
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
                        setCreateForm((current) => ({ ...current, email: event.target.value }))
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
                        setCreateForm((current) => ({ ...current, source: event.target.value }))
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
                        setCreateForm((current) => ({ ...current, country: event.target.value }))
                      }
                    />
                  </LeadField>
                </div>
              </section>

              <section className={leadDetailCardClass("p-4")}>
                <ServicesInternalNoteField
                  id="lead-create-internal-note"
                  value={createForm.notes}
                  onChange={(value) => setCreateForm((current) => ({ ...current, notes: value }))}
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
