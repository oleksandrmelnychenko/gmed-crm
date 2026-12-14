import {
  BadgeCheck,
  Contact,
  ContactRound,
  IdCard,
  Network,
  NotebookPen,
  Phone,
  Plus,
  Stethoscope,
  Trash2,
} from "lucide-react";

import { AdminSheetScaffold, SheetActionsFooter } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { Section } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";

import {
  compactDate,
  doctorListDisplayName,
  doctorRelationshipTargetLabel,
  outgoingDoctorRelationships,
  useProviderListLabels,
} from "../../model/list-model";
import {
  insuranceCoverageSummary,
  specializationText,
  type DoctorDetailView,
} from "../../model/providers-page-helpers";
import type { DoctorSummary } from "../../model/types";
import {
  DoctorLinkedPatientsSection,
  LabelWithCount,
  ReadOnlyAvailabilityLine,
  ReadOnlyContacts,
  ReadOnlyLine,
} from "../shared/provider-detail-primitives";

export function ProviderDoctorDetailSheet({
  open,
  view,
  canManage,
  onOpenChange,
  onEdit,
  onNewRelationship,
  onDeleteRelationship,
}: {
  open: boolean;
  view: DoctorDetailView | null;
  canManage: boolean;
  onOpenChange: (open: boolean) => void;
  onEdit: (view: DoctorDetailView) => void;
  onNewRelationship: (doctor: DoctorSummary) => void;
  onDeleteRelationship: (sourceDoctorId: string, relationshipId: string, doctorName: string) => void;
}) {
  const {
    doctorRelationshipTypeLabel,
    doctorRoleLabel,
    personGenderLabel,
  } = useProviderListLabels();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  if (!view) return null;

  const isProviderDoctor = view.source === "provider";
  const doctor = isProviderDoctor ? view.doctor : null;
  const row = view.source === "catalog" ? view.row : null;
  const providerType = isProviderDoctor ? view.providerType : row?.provider_type ?? "medical";
  const isMedicalProvider = providerType === "medical";
  const displayName = doctor
    ? doctorListDisplayName(doctor)
    : doctorListDisplayName({
        name: row?.name ?? "",
        title: row?.title ?? null,
        gender: row?.gender ?? "unknown",
      });
  const providerName = view.source === "provider" ? view.providerName : row?.provider_name ?? "";
  const role = doctor
    ? doctor.role_label || (doctor.role_code ? doctorRoleLabel(doctor.role_code) : "")
    : row?.role_label || (row?.role_code ? doctorRoleLabel(row.role_code) : "");
  const specializations = doctor
    ? specializationText(doctor.specializations, doctor.fachbereich, lang)
    : specializationText(row?.specializations, row?.fachbereich, lang);
  const insuranceCoverage = insuranceCoverageSummary(
    doctor ? doctor.insurance_providers : row?.insurance_providers,
    t,
  );
  const contacts = doctor?.contacts ?? row?.contacts;
  const phone = doctor?.phone ?? row?.phone;
  const email = doctor?.email ?? row?.email;
  const openingHours = doctor?.opening_hours ?? row?.opening_hours;
  const linkedPatients = doctor?.linked_patients ?? row?.linked_patients ?? [];
  const licenseNumber = doctor?.license_number ?? row?.license_number;
  const licensingCountry = doctor?.licensing_country ?? row?.licensing_country;
  const licensingValidUntil = doctor?.licensing_valid_until ?? row?.licensing_valid_until;
  const notes = doctor?.notes ?? row?.notes;

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <AdminSheetScaffold
          icon={isMedicalProvider ? Stethoscope : ContactRound}
          title={
            displayName ||
            (isMedicalProvider ? t.providers_doctor_detail : t.providers_contact_person_detail)
          }
          description={providerName}
          footer={
            canManage ? (
              <SheetActionsFooter>
                <Button
                  type="button"
                  variant="outline"
                  className="h-9 rounded-lg"
                  onClick={() => onOpenChange(false)}
                >
                  {t.common_cancel}
                </Button>
                {doctor && isMedicalProvider ? (
                  <Button
                    type="button"
                    variant="outline"
                    className="h-9 rounded-lg"
                    onClick={() => onNewRelationship(doctor)}
                  >
                    <Plus className="size-4" />
                    {l("providers_relationship_add")}
                  </Button>
                ) : null}
                <Button type="button" className="h-9 rounded-lg" onClick={() => onEdit(view)}>
                  {l("patients_edit")}
                </Button>
              </SheetActionsFooter>
            ) : null
          }
        >
          <div className="space-y-3 rounded-xl p-4">
            <Section
              icon={isMedicalProvider ? IdCard : Contact}
              title={isMedicalProvider ? l("providers_doctor_profile") : t.providers_contact_profile}
            >
              <ReadOnlyLine label={l("patients_display_name")} value={displayName || t.common_not_set} wrap />
              {isMedicalProvider ? (
                <ReadOnlyLine label={l("providers_doctor_role")} value={role || t.common_not_set} />
              ) : null}
              <ReadOnlyLine
                label={isMedicalProvider ? l("providers_doctor_subrole") : t.providers_contact_position}
                value={(doctor?.subrole ?? row?.subrole) || t.common_not_set}
              />
              <ReadOnlyLine label={t.patients_gender} value={personGenderLabel(doctor?.gender ?? row?.gender ?? "unknown")} />
              {isMedicalProvider ? (
                <ReadOnlyLine label={l("providers_doctor_specializations")} value={specializations || t.common_not_set} />
              ) : null}
              {isMedicalProvider ? (
                <ReadOnlyLine
                  label={<LabelWithCount label={t.patients_insurance_type} count={insuranceCoverage.count} />}
                  value={insuranceCoverage.text || t.common_not_set}
                  wrap
                />
              ) : null}
              {isMedicalProvider ? (
                <ReadOnlyLine
                  label={l("providers_doctor_schwerpunkt")}
                  value={(doctor?.schwerpunkt ?? row?.schwerpunkt) || t.common_not_set}
                />
              ) : null}
              {isMedicalProvider ? (
                <ReadOnlyLine
                  label={l("providers_doctor_website")}
                  value={(doctor?.website ?? row?.website) || t.common_not_set}
                  wrap
                />
              ) : null}
              <ReadOnlyAvailabilityLine
                label={l("providers_opening_hours")}
                value={openingHours}
              />
            </Section>
            <Section icon={Phone} title={l("providers_contacts")}>
              <ReadOnlyContacts contacts={contacts} fallbackPhone={phone} fallbackEmail={email} />
            </Section>
            {isMedicalProvider ? (
              <DoctorLinkedPatientsSection patients={linkedPatients} />
            ) : null}
            {isMedicalProvider ? (
              <Section icon={BadgeCheck} title={l("providers_license")}>
                <ReadOnlyLine label={l("providers_license_number")} value={licenseNumber || t.common_not_set} />
                <ReadOnlyLine
                  label={l("providers_licensing_country")}
                  value={countryNameForDisplay(licensingCountry, lang) || t.common_not_set}
                />
                <ReadOnlyLine label={l("providers_license_valid_until")} value={compactDate(licensingValidUntil, t.common_not_set)} />
              </Section>
            ) : null}
            {doctor && isMedicalProvider ? (
              <Section icon={Network} title={l("providers_doctor_relationships")}>
                {doctor.relationships.length === 0 ? (
                  <p className="text-sm text-muted-foreground">{l("providers_relationships_empty")}</p>
                ) : (
                  <div className="space-y-2">
                    {outgoingDoctorRelationships(doctor.id, doctor.relationships).map((relationship) => {
                      const targetName = [
                        doctorRelationshipTargetLabel(relationship),
                        relationship.target_provider_name,
                      ]
                        .filter(Boolean)
                        .join(" - ");
                      return (
                        <div key={relationship.id} className="flex items-start gap-2">
                          <div className="min-w-0 flex-1">
                            <ReadOnlyLine
                              label={doctorRelationshipTypeLabel(relationship.relationship_type)}
                              value={targetName}
                            />
                          </div>
                          {canManage ? (
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon-sm"
                              className="mt-1 shrink-0 text-destructive hover:text-destructive"
                              aria-label={t.common_delete}
                              title={t.common_delete}
                              onClick={() => onDeleteRelationship(doctor.id, relationship.id, targetName)}
                            >
                              <Trash2 className="size-3.5" />
                            </Button>
                          ) : null}
                        </div>
                      );
                    })}
                  </div>
                )}
              </Section>
            ) : null}
            <Section icon={NotebookPen} title={l("appointments_notes")}>
              <p className="whitespace-pre-wrap text-sm leading-6 text-foreground">
                {notes || t.common_not_set}
              </p>
            </Section>
          </div>
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}

export default ProviderDoctorDetailSheet;
