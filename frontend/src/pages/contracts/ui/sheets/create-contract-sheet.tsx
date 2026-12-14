import type { FormEvent, SetStateAction } from "react";
import { CalendarDays, ContactRound, FileSignature, ListChecks } from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { inputClass as shellInputClassName, tokens } from "@/components/ui-shell";
import type { useLang } from "@/lib/i18n";

import {
  CONTRACT_CREATE_STATUSES,
  patientOptionLabel,
} from "../../model/contracts-model";
import {
  selectClassName,
  textareaClassName,
  type ContractsPageText,
} from "../../model/contracts-page-helpers";
import type {
  ContractFormState,
  ContractStatus,
  PatientOption,
} from "../../model/types";
import { Field } from "../shared/contracts-primitives";

export function CreateContractSheet({
  open,
  form,
  busy,
  error,
  patients,
  lang,
  t,
  text,
  contractStatusLabel,
  onFormChange,
  onOpenChange,
  onSubmit,
}: {
  open: boolean;
  form: ContractFormState;
  busy: boolean;
  error: string | null;
  patients: PatientOption[];
  lang: "de" | "ru";
  t: ReturnType<typeof useLang>["t"];
  text: ContractsPageText;
  contractStatusLabel: (status: string) => string;
  onFormChange: (nextValue: SetStateAction<ContractFormState>) => void;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <form className="flex h-full flex-col" onSubmit={onSubmit}>
          <AdminSheetScaffold
            icon={FileSignature}
            title={text.newContract}
            description={text.createContractDescription}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                error={error}
                submitLabel={text.createContract}
                submitting={busy}
                onCancel={() => onOpenChange(false)}
              />
            }
          >
            <div className="space-y-4 rounded-xl">
              <section className="rounded-lg border border-border/70 bg-card p-5">
                <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ContactRound}>{text.contractPatientStatus}</SectionHeading></h2>
                <div className="mt-5 grid gap-4 sm:grid-cols-2">
                  <Field label={t.contracts_patient} required>
                    <NativeComboboxSelect
                      aria-invalid={Boolean(error && !form.patientId)}
                      value={form.patientId || "__empty__"}
                      onChange={(event) =>
                        onFormChange((current) => ({
                          ...current,
                          patientId:
                            event.target.value && event.target.value !== "__empty__"
                              ? event.target.value
                              : "",
                        }))
                      }
                      className={selectClassName}
                    >
                      <option value="__empty__">{text.selectPatient}</option>
                      {patients.map((patient) => (
                        <option key={patient.id} value={patient.id}>
                          {patientOptionLabel(patient)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={t.users_status}>
                    <NativeComboboxSelect
                      value={form.status}
                      onChange={(event) =>
                        onFormChange((current) => ({
                          ...current,
                          status: event.target.value as ContractStatus,
                        }))
                      }
                      className={selectClassName}
                    >
                      {CONTRACT_CREATE_STATUSES.map((status) => (
                        <option key={status} value={status}>
                          {contractStatusLabel(status)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                    <span className="text-[11px] leading-4 text-muted-foreground">
                      {lang === "de"
                        ? "Unterschrieben wird der Vertrag über sein Dokument: elektronische Unterschrift oder „Auf Papier unterschrieben“ mit Scan."
                        : "Подписанным договор становится через свой документ: электронная подпись или «Подписано на бумаге» со сканом."}
                    </span>
                  </Field>
                </div>
              </section>

              <section className="rounded-lg border border-border/70 bg-card p-5">
                <h2 className={tokens.text.sectionTitle}><SectionHeading icon={CalendarDays}>{text.contractDates}</SectionHeading></h2>
                <div className="mt-5 grid gap-4 sm:grid-cols-2">
                  <Field label={t.contracts_valid_from} required>
                    <Input
                      id="create-contract-valid-from"
                      type="date"
                      required
                      className={shellInputClassName}
                      value={form.validFrom}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, validFrom: event.target.value }))
                      }
                    />
                  </Field>
                  <Field label={t.contracts_signed_at}>
                    <Input
                      type="datetime-local"
                      className={shellInputClassName}
                      value={form.signedAt}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, signedAt: event.target.value }))
                      }
                    />
                  </Field>
                </div>
              </section>

              <section className="rounded-lg border border-border/70 bg-card p-5">
                <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ListChecks}>{text.contractConditions}</SectionHeading></h2>
                <div className="mt-5">
                  <Field label={t.contracts_notes}>
                    <textarea
                      className={textareaClassName}
                      value={form.conditionsText}
                      onChange={(event) =>
                        onFormChange((current) => ({
                          ...current,
                          conditionsText: event.target.value,
                        }))
                      }
                      placeholder={t.uiText.contracts_conditions_placeholder}
                    />
                  </Field>
                </div>
              </section>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
