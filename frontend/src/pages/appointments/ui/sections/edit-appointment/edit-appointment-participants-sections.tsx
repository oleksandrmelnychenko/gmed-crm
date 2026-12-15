import type { SetStateAction } from "react";
import { ClipboardList, Hospital, NotebookPen, Video } from "lucide-react";

import { Banner, checkboxClass, textareaClass } from "@/components/ui-shell";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { FieldAudienceBadge, fieldAudienceInputClass } from "@/components/ui/field-audience-badge";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import { isOnlineAppointmentAllowed } from "@/lib/video-call/appointment-window";
import { videoCallTexts } from "@/lib/video-call/texts";
import { cn } from "@/lib/utils";
import {
  appointmentSelectControlClassName,
  appointmentSlateInputClassName,
} from "@/pages/appointments/appearance/surface-appearance";
import type { PatientOrderOption } from "@/pages/appointments/data/use-patient-order-options";
import { CHECKLIST_PHASES } from "@/pages/appointments/model/constants";
import { doctorLabel, useAppointmentLabels } from "@/pages/appointments/model/labels";
import {
  assignableInterpreterOptions,
  type AppointmentDetail,
  type AppointmentFormState,
  type DoctorOption,
  type InterpreterOption,
  type ProviderSummary,
  type StaffOption,
} from "@/pages/appointments/model/types";
import { AdditionalDoctorsField } from "@/pages/appointments/ui/shared/additional-doctors-field";
import { Field } from "@/pages/appointments/ui/shared/workspace-primitives";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";

const selectClassName = appointmentSelectControlClassName;
const inputClassName = appointmentSlateInputClassName;

export function EditAppointmentPhaseSection({
  form,
  canManageChecklist,
  setFormFromUser,
}: {
  form: AppointmentFormState;
  canManageChecklist: boolean;
  setFormFromUser: (value: SetStateAction<AppointmentFormState>) => void;
}) {
  const { appointmentText, checklistPhaseLabel } = useAppointmentLabels();
  const { t } = useLang();

  return (
    <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
      <h3>
        <SectionHeading icon={ClipboardList}>
          {appointmentText("appointments_status_and_responsibilities")}
        </SectionHeading>
      </h3>
      <div className="grid grid-cols-1 gap-4">
        <Field compact label={t.orders_phase}>
          <NativeComboboxSelect
            value={form.checklistPhase}
            onChange={(event) =>
              setFormFromUser((current) => ({
                ...current,
                checklistPhase: event.target.value,
              }))
            }
            className={selectClassName}
            disabled={!canManageChecklist}
          >
            {CHECKLIST_PHASES.map((phase) => (
              <option key={phase} value={phase}>
                {checklistPhaseLabel(phase)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
      </div>
    </section>
  );
}

export function EditAppointmentProviderSection({
  detail,
  form,
  providers,
  providersError: providersErrorProp,
  taxonomyNodes,
  doctors,
  setFormFromUser,
}: {
  detail: AppointmentDetail;
  form: AppointmentFormState;
  providers: ProviderSummary[];
  providersError?: string;
  taxonomyNodes: ProviderTaxonomyNode[];
  doctors: DoctorOption[];
  setFormFromUser: (value: SetStateAction<AppointmentFormState>) => void;
}) {
  const providersError = providersErrorProp ?? "";
  const { appointmentText } = useAppointmentLabels();
  const { t, lang } = useLang();
  const selectedProvider = providers.find((provider) => provider.id === form.providerId);

  return (
    <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
      <h3>
        <SectionHeading icon={Hospital}>
          {appointmentText("appointments_provider_and_doctor")}
        </SectionHeading>
      </h3>
      {providersError ? (
        <Banner tone="error">{providersError}</Banner>
      ) : null}
      <div className="grid grid-cols-1 gap-4 @lg:grid-cols-3">
        <div className="@container min-w-0 @lg:col-span-2">
          <ProviderSelectWithTaxonomyFilter
            containerClassName="sm:grid-cols-1 @sm:grid-cols-[repeat(auto-fit,minmax(8rem,1fr))]"
            value={form.providerId}
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            providerType={
              form.appointmentType === "medical" || form.appointmentType === "non_medical"
                ? form.appointmentType
                : ""
            }
            taxonomyValue={form.providerTaxonomyNodeId}
            providerPlaceholder={t.common_not_set}
            taxonomyPlaceholder={t.appointments_provider_category}
            taxonomyAllLabel={t.providers_all}
            noProvidersLabel={t.providers_none_in_category}
            restrictTaxonomyToAvailable
            showInsuranceFilter
            insuranceLabel={t.patients_insurance_provider}
            insurancePlaceholder={t.providers_all}
            taxonomyLabel={t.appointments_provider_category}
            providerSelectLabel={t.common_provider}
            taxonomySelectClassName={selectClassName}
            providerSelectClassName={selectClassName}
            providerLabel={(provider) => provider.name}
            onTaxonomyChange={(providerTaxonomyNodeId) => {
              setFormFromUser((current) => ({
                ...current,
                providerTaxonomyNodeId,
              }));
            }}
            onChange={(providerId) =>
              setFormFromUser((current) => ({
                ...current,
                providerId,
                doctorId: "",
                skipMedicalProviderBinding: providerId
                  ? false
                  : current.skipMedicalProviderBinding,
              }))
            }
            disabled={form.appointmentType === "internal"}
          />
        </div>
        <Field compact label={t.common_doctor}>
          <NativeComboboxSelect
            value={form.doctorId}
            onChange={(event) => {
              const nextDoctorId = event.target.value;
              setFormFromUser((current) => ({
                ...current,
                doctorId: nextDoctorId,
                additionalDoctors: (current.additionalDoctors ?? []).filter(
                  (item) => item.doctor_id !== nextDoctorId,
                ),
              }));
            }}
            className={selectClassName}
            disabled={!form.providerId}
          >
            <option value="">{t.common_not_set}</option>
            {doctors.map((doctor) => (
              <option key={doctor.id} value={doctor.id}>
                {doctorLabel(doctor, lang)}
              </option>
            ))}
          </NativeComboboxSelect>
          {form.providerId && doctors.length === 0 ? (
            <p className="mt-1 text-[11px] leading-tight text-muted-foreground">
              {t.providers_no_doctors}
            </p>
          ) : null}
        </Field>
      </div>
      {form.appointmentType === "medical" ? (
        <AdditionalDoctorsField
          primaryProviderId={form.providerId}
          primaryProviderName={selectedProvider?.name ?? detail.provider_name ?? ""}
          primaryDoctorId={form.doctorId}
          sameClinicDoctors={doctors}
          providers={providers}
          value={form.additionalDoctors ?? []}
          onChange={(additionalDoctors) =>
            setFormFromUser((current) => ({
              ...current,
              additionalDoctors,
            }))
          }
          selectClassName={selectClassName}
        />
      ) : null}
      {form.appointmentType === "medical" ? (
        <div className="space-y-2">
          <label className="flex items-start gap-3 rounded-lg border border-border/60 bg-card px-3 py-2 text-sm text-foreground">
            <input
              type="checkbox"
              checked={form.skipMedicalProviderBinding}
              onChange={(event) =>
                setFormFromUser((current) => ({
                  ...current,
                  skipMedicalProviderBinding: event.target.checked,
                }))
              }
              disabled={Boolean(form.providerId)}
              className={`${checkboxClass} mt-0.5`}
            />
            <span>
              <span className="block font-medium text-foreground">
                {appointmentText("appointments_medical_provider_opt_out")}
              </span>
              <span className="block text-xs text-muted-foreground">
                {appointmentText(
                  "appointments_medical_provider_opt_out_hint",
                )}
              </span>
            </span>
          </label>
          {!form.providerId && !form.skipMedicalProviderBinding ? (
            <div className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-800">
              {appointmentText(
                "appointments_medical_provider_required_hint",
              )}
            </div>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}

export function EditAppointmentCoordinationSection({
  detail,
  form,
  ownerOptions,
  patientOrders,
  interpreters,
  setFormFromUser,
}: {
  detail: AppointmentDetail;
  form: AppointmentFormState;
  ownerOptions: StaffOption[];
  patientOrders: PatientOrderOption[];
  interpreters: InterpreterOption[];
  setFormFromUser: (value: SetStateAction<AppointmentFormState>) => void;
}) {
  const { appointmentText, roleLabel } = useAppointmentLabels();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const interpreterFieldLabel = appointmentText("appointments_interpreter");

  return (
    <section className="space-y-3 rounded-xl border border-border/50 bg-card/40 p-3.5">
      <h3>
        <SectionHeading icon={NotebookPen}>
          {appointmentText("appointments_coordination_and_notes")}
        </SectionHeading>
      </h3>
      <div className="grid grid-cols-1 gap-4 @sm:grid-cols-2">
        <Field compact label={t.patients_assign_owner}>
          <NativeComboboxSelect
            value={form.ownerUserId}
            onChange={(event) =>
              setFormFromUser((current) => ({
                ...current,
                ownerUserId: event.target.value,
              }))
            }
            className={selectClassName}
          >
            <option value="">{t.common_not_set}</option>
            {ownerOptions.map((member) => (
              <option key={member.id} value={member.id}>
                {member.name} · {roleLabel(member.role)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field compact label={appointmentText("appointments_order")}>
          <NativeComboboxSelect
            value={form.orderId}
            onChange={(event) =>
              setFormFromUser((current) => ({
                ...current,
                orderId: event.target.value,
              }))
            }
            className={selectClassName}
          >
            <option value="">{t.common_not_set}</option>
            {patientOrders.map((order) => (
              <option key={order.id} value={order.id}>
                {order.order_number}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field compact label={interpreterFieldLabel}>
          <NativeComboboxSelect
            value={form.interpreterId}
            onChange={(event) =>
              setFormFromUser((current) => ({
                ...current,
                interpreterId: event.target.value,
              }))
            }
            className={selectClassName}
          >
            <option value="">{t.common_not_set}</option>
            {assignableInterpreterOptions(interpreters, form.interpreterId).map((member) => (
              <option key={member.id} value={member.id}>
                {member.name} · {roleLabel(member.role)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
      </div>
      {form.appointmentType === "medical" ? (
        <label className="flex items-start gap-3 rounded-lg border border-border/60 bg-card px-3 py-2 text-sm text-foreground">
          <input
            type="checkbox"
            checked={form.interpreterNeeded ?? Boolean(detail.interpreter_needed)}
            onChange={(event) => {
              const checked = event.target.checked;
              setFormFromUser((current) => ({
                ...current,
                interpreterNeeded:
                  checked === Boolean(detail.interpreter_needed)
                    ? undefined
                    : checked,
              }));
            }}
            className={`${checkboxClass} mt-0.5`}
          />
          <span>
            <span className="block font-medium text-foreground">
              {appointmentText("appointments_interpreter_needed")}
            </span>
          </span>
        </label>
      ) : null}
      <div className="grid grid-cols-1 gap-4 @sm:grid-cols-2">
        <div className="space-y-2">
          <Field compact label={t.appointments_location}>
            <Input
              value={form.location}
              onChange={(event) =>
                setFormFromUser((current) => ({
                  ...current,
                  location: event.target.value,
                }))
              }
              className={inputClassName}
            />
          </Field>
          <label
            className={cn(
              "inline-flex items-center gap-2 text-sm text-foreground",
              !isOnlineAppointmentAllowed(form) && "opacity-50",
            )}
          >
            <input
              type="checkbox"
              data-testid="appointment-is-online"
              checked={Boolean(form.isOnline && isOnlineAppointmentAllowed(form))}
              disabled={!isOnlineAppointmentAllowed(form)}
              onChange={(event) =>
                setFormFromUser((current) => ({
                  ...current,
                  isOnline: event.target.checked,
                }))
              }
              className={checkboxClass}
            />
            <Video aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
            <span className="font-medium">{videoCallTexts(lang).online}</span>
          </label>
        </div>
        <Field compact label={tr.documents_category}>
          <Input
            value={form.category}
            onChange={(event) =>
              setFormFromUser((current) => ({
                ...current,
                category: event.target.value,
              }))
            }
            className={inputClassName}
          />
        </Field>
      </div>
      <Field
        compact
        label={t.patients_notes}
        labelAccessory={<FieldAudienceBadge audience="internal" lang={lang} />}
      >
        <textarea
          value={form.notes}
          onChange={(event) =>
            setFormFromUser((current) => ({
              ...current,
              notes: event.target.value,
            }))
          }
          className={cn(textareaClass, fieldAudienceInputClass("internal"))}
          rows={3}
        />
      </Field>
      <Field
        compact
        label={lang === "de" ? "Text für den Patienten (Untersuchungsplan)" : "Текст для пациента (программа обследований)"}
        labelAccessory={<FieldAudienceBadge audience="patient" lang={lang} />}
      >
        <Input
          value={form.patientPlanText ?? ""}
          maxLength={300}
          onChange={(event) =>
            setFormFromUser((current) => ({
              ...current,
              patientPlanText: event.target.value,
            }))
          }
          className={cn(inputClassName, fieldAudienceInputClass("patient"))}
        />
      </Field>
      <Field
        compact
        label={lang === "de" ? "Hinweis für den Patienten zum Tag" : "Указание пациенту на этот день"}
        labelAccessory={<FieldAudienceBadge audience="patient" lang={lang} />}
      >
        <Input
          value={form.patientPreparationNote ?? ""}
          maxLength={300}
          onChange={(event) =>
            setFormFromUser((current) => ({
              ...current,
              patientPreparationNote: event.target.value,
            }))
          }
          className={cn(inputClassName, fieldAudienceInputClass("patient"))}
        />
      </Field>
    </section>
  );
}
