import type { FormEvent } from "react";
import { GitBranch } from "lucide-react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { Section, checkboxClass } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";

import {
  formSelectClassName,
  textareaClassName,
} from "../../appearance/providers-page-appearance";
import {
  doctorListDisplayName,
  useProviderListLabels,
} from "../../model/list-model";
import type { DoctorRelationshipFormState } from "../../model/providers-page-helpers";
import type {
  DoctorSummary,
  ProviderSummary,
  ProviderTaxonomyNode,
} from "../../model/types";
import { ProviderSelectWithTaxonomyFilter } from "../provider-select-with-taxonomy-filter";
import { Banner, Field, FieldGroup } from "../shared/provider-basic-primitives";

export function ProviderDoctorRelationshipFormSheet({
  open,
  onOpenChange,
  form,
  sourceDoctors,
  targetProviders,
  taxonomyNodes,
  targetDoctors,
  targetDoctorsBusy,
  busy,
  error,
  onSubmit,
  onChange,
  onTargetProviderChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  form: DoctorRelationshipFormState;
  sourceDoctors: DoctorSummary[];
  targetProviders: ProviderSummary[];
  taxonomyNodes: ProviderTaxonomyNode[];
  targetDoctors: DoctorSummary[];
  targetDoctorsBusy: boolean;
  busy: boolean;
  error: string;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onChange: (patch: Partial<DoctorRelationshipFormState>) => void;
  onTargetProviderChange: (providerId: string) => void;
}) {
  const { doctorRelationshipTypeLabel } = useProviderListLabels();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const sourceDoctor = sourceDoctors.find((doctor) => doctor.id === form.sourceDoctorId);
  const availableTargetDoctors = targetDoctors.filter(
    (doctor) => doctor.id !== form.sourceDoctorId,
  );
  const noAvailableTargetDoctors =
    Boolean(form.targetProviderId) && !targetDoctorsBusy && availableTargetDoctors.length === 0;
  const submitLabel = form.id ? t.common_save : l("providers_relationship_add");

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <form onSubmit={onSubmit} className="flex min-h-0 flex-1 flex-col">
          <AdminSheetScaffold
            icon={GitBranch}
            title={form.id ? l("providers_relationship_edit") : l("providers_relationship_add")}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={submitLabel}
                submittingLabel={submitLabel}
                submitting={busy}
                submitDisabled={
                  targetDoctorsBusy ||
                  !form.targetProviderId ||
                  !form.targetDoctorId ||
                  noAvailableTargetDoctors ||
                  !availableTargetDoctors.some((doctor) => doctor.id === form.targetDoctorId)
                }
                onCancel={() => onOpenChange(false)}
              />
            }
          >
            <div className="space-y-3 rounded-xl p-4">
              {error ? <Banner tone="error">{error}</Banner> : null}
              <Section icon={GitBranch} title={l("providers_doctor_relationships")}>
                <div className="grid gap-3 md:grid-cols-2">
                  <Field label={l("providers_relationship_source")} required>
                    <NativeComboboxSelect
                      value={form.sourceDoctorId}
                      onChange={(event) => onChange({ sourceDoctorId: event.target.value })}
                      className={formSelectClassName}
                      disabled
                      required
                    >
                      {sourceDoctor ? (
                        <option value={sourceDoctor.id}>{doctorListDisplayName(sourceDoctor)}</option>
                      ) : (
                        <option value="">{t.common_not_set}</option>
                      )}
                    </NativeComboboxSelect>
                  </Field>
                  <FieldGroup label={l("providers_relationship_target_provider")}>
                    <ProviderSelectWithTaxonomyFilter
                      value={form.targetProviderId}
                      providers={targetProviders}
                      taxonomyNodes={taxonomyNodes}
                      providerPlaceholder={t.common_select_placeholder}
                      taxonomyPlaceholder={t.providers_category}
                      taxonomyAllLabel={t.providers_all}
                      restrictTaxonomyToAvailable
                      noProvidersLabel={t.providers_none_in_category}
                      containerClassName="grid gap-2"
                      taxonomySelectClassName={formSelectClassName}
                      providerSelectClassName={formSelectClassName}
                      providerLabel={(provider) =>
                        [
                          provider.name,
                          provider.address_city,
                          countryNameForDisplay(provider.address_country, lang),
                        ]
                          .filter(Boolean)
                          .join(" - ")
                      }
                      onChange={onTargetProviderChange}
                    />
                  </FieldGroup>
                  <Field label={l("providers_relationship_target_doctor")} required>
                    <div className="space-y-1.5">
                      <NativeComboboxSelect
                        value={form.targetDoctorId}
                        onChange={(event) => onChange({ targetDoctorId: event.target.value })}
                        className={formSelectClassName}
                        disabled={!form.targetProviderId || targetDoctorsBusy || noAvailableTargetDoctors}
                        required
                      >
                        <option value="">
                          {targetDoctorsBusy ? l("providers_loading_provider") : t.common_select_placeholder}
                        </option>
                        {availableTargetDoctors.map((doctor) => (
                          <option key={doctor.id} value={doctor.id}>
                            {doctorListDisplayName(doctor)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                      {!form.targetProviderId ? (
                        <p className="text-xs text-muted-foreground">
                          {l("providers_relationship_select_target_provider_first")}
                        </p>
                      ) : noAvailableTargetDoctors ? (
                        <p className="text-xs text-muted-foreground">
                          {l("providers_relationship_no_target_doctors")}
                        </p>
                      ) : null}
                    </div>
                  </Field>
                  <Field label={l("providers_relationship_type")}>
                    <NativeComboboxSelect
                      value={form.relationshipType}
                      onChange={(event) =>
                        onChange({
                          relationshipType:
                            event.target.value === "referral" ||
                            event.target.value === "knows" ||
                            event.target.value === "approach_via" ||
                            event.target.value === "other"
                              ? event.target.value
                              : "professional",
                        })
                      }
                      className={formSelectClassName}
                    >
                      <option value="professional">{doctorRelationshipTypeLabel("professional")}</option>
                      <option value="referral">{doctorRelationshipTypeLabel("referral")}</option>
                      <option value="knows">{doctorRelationshipTypeLabel("knows")}</option>
                      <option value="approach_via">{doctorRelationshipTypeLabel("approach_via")}</option>
                      <option value="other">{doctorRelationshipTypeLabel("other")}</option>
                    </NativeComboboxSelect>
                  </Field>
                </div>
                <Field label={l("providers_relationship_description")}>
                  <textarea
                    value={form.description}
                    onChange={(event) => onChange({ description: event.target.value })}
                    className={textareaClassName}
                    rows={3}
                  />
                </Field>
                <Field label={l("appointments_notes")}>
                  <textarea
                    value={form.notes}
                    onChange={(event) => onChange({ notes: event.target.value })}
                    className={textareaClassName}
                    rows={3}
                  />
                </Field>
                <label className="flex items-center gap-2 text-xs text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={form.isActive}
                    onChange={(event) => onChange({ isActive: event.target.checked })}
                    className={checkboxClass}
                  />
                  {t.common_active}
                </label>
              </Section>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}

export default ProviderDoctorRelationshipFormSheet;
