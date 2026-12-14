import { useCallback, useMemo } from "react";
import { Contact, ExternalLink, Pencil, Plus, Stethoscope, Trash2 } from "lucide-react";

import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { languageLabel } from "@/components/ui/language-multi-select";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  doctorListDisplayName,
  doctorRelationshipTargetLabel,
  outgoingDoctorRelationships,
  useProviderListLabels,
} from "../../model/list-model";
import { contactSummary, specializationText } from "../../model/providers-page-helpers";
import type {
  DoctorRelationship,
  DoctorSummary,
  ProviderDetail,
} from "../../model/types";
import { WeeklyAvailabilityBadgeList } from "../shared/provider-detail-primitives";

export function DoctorSection({
  detail,
  busy,
  relationshipBusy,
  canManage,
  onOpenProvider,
  onNew,
  onOpen,
  onEdit,
  onDelete,
  onNewRelationship,
  onEditRelationship,
  onDeleteRelationship,
}: {
  detail: ProviderDetail;
  busy: boolean;
  relationshipBusy: boolean;
  canManage: boolean;
  onOpenProvider: (providerId: string) => void;
  onNew: () => void;
  onOpen: (doctor: DoctorSummary) => void;
  onEdit: (doctor: DoctorSummary) => void;
  onDelete: (doctorId: string, doctorName: string) => void;
  onNewRelationship: (sourceDoctorId: string) => void;
  onEditRelationship: (sourceDoctorId: string, relationship: DoctorRelationship) => void;
  onDeleteRelationship: (sourceDoctorId: string, relationshipId: string, doctorName: string) => void;
}) {
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const isMedicalProvider = detail.provider_type === "medical";
  const title = isMedicalProvider ? t.providers_doctors : l("providers_contacts");
  const createLabel = isMedicalProvider
    ? t.providers_doctor_new
    : t.providers_contact_person_new;

  if (isMedicalProvider) {
    return (
      <ProviderDoctorsTable
        title={title}
        createLabel={canManage ? createLabel : undefined}
        onNew={onNew}
        doctors={detail.doctors}
        busy={busy}
        canManage={canManage}
        relationshipBusy={relationshipBusy}
        onOpen={onOpen}
        onDelete={onDelete}
        onDeleteRelationship={onDeleteRelationship}
        onEdit={onEdit}
        onEditRelationship={onEditRelationship}
        onOpenProvider={onOpenProvider}
        onNewRelationship={onNewRelationship}
      />
    );
  }

  return (
    <ContactPersonsTable
      contacts={detail.doctors}
      busy={busy}
      canManage={canManage}
      title={title}
      createLabel={createLabel}
      onNew={onNew}
      onOpen={onOpen}
      onEdit={onEdit}
      onDelete={onDelete}
    />
  );
}

type ProviderDoctorTableRow = {
  key: string;
  kind: "doctor" | "relationship";
  doctor: DoctorSummary;
  rel?: DoctorRelationship;
};

const doctorTableRowId = (row: ProviderDoctorTableRow) => row.key;
const contactTableRowId = (contact: DoctorSummary) => contact.id;

function ProviderDoctorsTable({
  title,
  createLabel,
  onNew,
  doctors,
  busy,
  canManage,
  relationshipBusy,
  onOpen,
  onOpenProvider,
  onDelete,
  onDeleteRelationship,
  onEdit,
  onEditRelationship,
  onNewRelationship,
}: {
  title?: string;
  createLabel?: string;
  onNew?: () => void;
  doctors: DoctorSummary[];
  busy: boolean;
  canManage: boolean;
  relationshipBusy: boolean;
  onOpen: (doctor: DoctorSummary) => void;
  onOpenProvider: (providerId: string) => void;
  onDelete: (doctorId: string, doctorName: string) => void;
  onDeleteRelationship: (sourceDoctorId: string, relationshipId: string, doctorName: string) => void;
  onEdit: (doctor: DoctorSummary) => void;
  onEditRelationship: (sourceDoctorId: string, relationship: DoctorRelationship) => void;
  onNewRelationship: (sourceDoctorId: string) => void;
}) {
  const { doctorRelationshipTypeLabel, doctorRoleLabel } = useProviderListLabels();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  const rows = useMemo<ProviderDoctorTableRow[]>(
    () =>
      doctors.map((doctor) => ({
        key: doctor.id,
        kind: "doctor" as const,
        doctor,
      })),
    [doctors],
  );
  const pagination = useDataTablePagination(
    rows,
    rows.map((row) => row.key).join(":"),
  );

  const expandRow = useCallback((row: ProviderDoctorTableRow) => {
    if (row.kind !== "doctor") return null;
    const relationships = outgoingDoctorRelationships(
      row.doctor.id,
      row.doctor.relationships,
    );
    return relationships.length > 0
      ? relationships.map((rel) => ({
          key: `${row.doctor.id}:${rel.id}`,
          kind: "relationship" as const,
          doctor: row.doctor,
          rel,
        }))
      : null;
  }, []);

  const columns = useMemo<ColumnDef<ProviderDoctorTableRow>[]>(
    () => [
      {
        id: "name",
        label: t.users_name,
        accessor: (row) =>
          row.kind === "doctor"
            ? doctorListDisplayName(row.doctor)
            : row.rel
              ? [doctorRelationshipTargetLabel(row.rel), row.rel.target_provider_name]
                  .filter(Boolean)
                  .join(" ")
              : "",
        sortable: true,
        searchable: true,
        required: true,
        width: 280,
        render: (row) =>
          row.kind === "doctor" ? (
            <div className="flex min-w-0 items-center gap-1.5">
              <span className="truncate font-mono text-xs font-medium text-foreground">
                {doctorListDisplayName(row.doctor)}
              </span>
              {row.doctor.role_label || row.doctor.role_code ? (
                <Badge variant="outline" className="rounded-full font-mono text-[10px]">
                  {row.doctor.role_label ||
                    (row.doctor.role_code ? doctorRoleLabel(row.doctor.role_code) : "")}
                </Badge>
              ) : null}
            </div>
          ) : (
            <div className="flex min-w-0 items-center gap-1.5 pl-5">
              <span aria-hidden className="text-muted-foreground/60">↳</span>
              <span className="truncate font-mono text-xs font-medium text-foreground">
                {row.rel ? doctorRelationshipTargetLabel(row.rel) : ""}
              </span>
              {row.rel?.target_provider_name ? (
                <button
                  type="button"
                  className="truncate font-mono text-[11px] text-sky-700 hover:underline"
                  title={row.rel.target_provider_name}
                  onClick={(event) => {
                    event.stopPropagation();
                    if (row.rel) onOpenProvider(row.rel.target_provider_id);
                  }}
                >
                  {row.rel.target_provider_name}
                </button>
              ) : null}
              <Badge variant="outline" className="rounded-full font-mono text-[10px]">
                {doctorRelationshipTypeLabel(row.rel?.relationship_type)}
              </Badge>
            </div>
          ),
      },
      {
        id: "specializations",
        label: t.uiText.providers_doctor_specializations ?? "providers_doctor_specializations",
        accessor: (row) =>
          row.kind === "doctor"
            ? specializationText(row.doctor.specializations, row.doctor.fachbereich, lang)
            : row.rel?.description ?? "",
        searchable: true,
        width: 260,
        render: (row) => {
          const text =
            row.kind === "doctor"
              ? specializationText(row.doctor.specializations, row.doctor.fachbereich, lang)
              : row.rel?.description ?? "";
          return text ? (
            <span className="block truncate text-xs text-foreground" title={text}>
              {text}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          );
        },
      },
      {
        id: "languages",
        label: t.patients_languages,
        accessor: (row) =>
          row.kind === "doctor" ? row.doctor.languages.join(" ") : "",
        width: 190,
        render: (row) =>
          row.kind === "doctor" && row.doctor.languages.length > 0 ? (
            <span className="flex flex-wrap items-center gap-1">
              {row.doctor.languages.map((language) => (
                <Badge
                  key={`${row.doctor.id}-${language}`}
                  variant="outline"
                  className="rounded-full border-amber-200 bg-amber-50 font-mono text-[10px] text-amber-700"
                >
                  {languageLabel(language, lang)}
                </Badge>
              ))}
            </span>
          ) : row.kind === "relationship" ? (
            <Badge
              variant="outline"
              className={cn(
                "rounded-full font-mono text-[10px]",
                row.rel?.is_active
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : "border-border bg-muted/40 text-muted-foreground",
              )}
            >
              {row.rel?.is_active ? t.common_active : t.common_inactive}
            </Badge>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
      {
        id: "contacts",
        label: t.uiText.providers_contacts ?? "providers_contacts",
        accessor: (row) =>
          row.kind === "doctor"
            ? contactSummary(row.doctor.contacts, row.doctor.phone, row.doctor.email)
            : row.rel?.notes ?? "",
        searchable: true,
        width: 260,
        render: (row) => {
          const text =
            row.kind === "doctor"
              ? contactSummary(row.doctor.contacts, row.doctor.phone, row.doctor.email)
              : row.rel?.notes ?? "";
          return text ? (
            <span className="block truncate font-mono text-xs text-muted-foreground" title={text}>
              {text}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          );
        },
      },
      {
        id: "patients",
        label: t.uiText.providers_patients ?? "providers_patients",
        accessor: (row) => (row.kind === "doctor" ? row.doctor.patient_count : -1),
        sortable: true,
        width: 110,
        render: (row) =>
          row.kind === "doctor" ? (
            <span className="block text-right font-mono text-xs tabular-nums text-foreground">
              {row.doctor.patient_count}
            </span>
          ) : null,
      },
      {
        id: "appointments",
        label: t.appointments_title,
        accessor: (row) => (row.kind === "doctor" ? row.doctor.appointment_count : -1),
        sortable: true,
        width: 110,
        render: (row) =>
          row.kind === "doctor" ? (
            <span className="block text-right font-mono text-xs tabular-nums text-foreground">
              {row.doctor.appointment_count}
            </span>
          ) : null,
      },
    ],
    [doctorRelationshipTypeLabel, doctorRoleLabel, lang, onOpenProvider, t],
  );

  return (
    <DataTableSurface
      rows={pagination.pagedRows}
      columns={columns}
      rowId={doctorTableRowId}
      dictionary={t as unknown as Record<string, string>}
      emptyState={t.providers_no_doctors}
      expandRow={expandRow}
      toolbarStart={
        title ? (
          <>
            <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={Stethoscope}>{title}</SectionHeading>
            </span>
            {createLabel && onNew ? (
              <>
                <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
                <Button
                  type="button"
                  size="sm"
                  className="h-8 shrink-0 rounded-lg gap-1.5"
                  onClick={onNew}
                >
                  <Plus className="size-3.5" />
                  {createLabel}
                </Button>
              </>
            ) : null}
          </>
        ) : undefined
      }
      toolbarAfter={
        <DataTablePager
          pageIndex={pagination.pageIndex}
          pageSize={pagination.pageSize}
          totalPages={pagination.totalPages}
          totalRows={pagination.totalRows}
          previousLabel={t.pagination_previous}
          nextLabel={t.pagination_next}
          onPageChange={pagination.onPageChange}
        />
      }
      onRowClick={(row) => {
        if (row.kind === "doctor") onOpen(row.doctor);
      }}
      rowActions={(row) =>
        row.kind === "doctor" ? (
          <div className="flex items-center gap-1">
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="size-7 rounded-full text-muted-foreground hover:text-foreground"
              onClick={() => onOpen(row.doctor)}
              aria-label={t.providers_open}
              title={t.providers_open}
            >
              <ExternalLink className="size-3.5" />
            </Button>
            {canManage ? (
              <>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-7 rounded-full text-muted-foreground hover:text-foreground"
                  onClick={() => onEdit(row.doctor)}
                  aria-label={t.common_edit}
                  title={t.common_edit}
                >
                  <Pencil className="size-3.5" />
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-7 rounded-full text-muted-foreground hover:text-foreground"
                  onClick={() => onNewRelationship(row.doctor.id)}
                  aria-label={l("providers_relationship_add")}
                  title={l("providers_relationship_add")}
                >
                  <Plus className="size-3.5" />
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-7 rounded-full text-rose-600 hover:bg-rose-50 hover:text-rose-700"
                  disabled={busy}
                  onClick={() => onDelete(row.doctor.id, doctorListDisplayName(row.doctor))}
                  aria-label={t.common_delete}
                  title={t.common_delete}
                >
                  <Trash2 className="size-3.5" />
                </Button>
              </>
            ) : null}
          </div>
        ) : canManage && row.rel ? (
          <div className="flex items-center gap-1">
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="size-7 rounded-full text-muted-foreground hover:text-foreground"
              disabled={relationshipBusy}
              onClick={() => onEditRelationship(row.doctor.id, row.rel as DoctorRelationship)}
              aria-label={t.common_edit}
              title={t.common_edit}
            >
              <Pencil className="size-3.5" />
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="size-7 rounded-full text-rose-600 hover:bg-rose-50 hover:text-rose-700"
              disabled={relationshipBusy}
              onClick={() =>
                onDeleteRelationship(
                  row.doctor.id,
                  (row.rel as DoctorRelationship).id,
                  doctorRelationshipTargetLabel(row.rel as DoctorRelationship),
                )
              }
              aria-label={t.common_delete}
              title={t.common_delete}
            >
              <Trash2 className="size-3.5" />
            </Button>
          </div>
        ) : null
      }
      rowActionsWidth={150}
    />
  );
}

function ContactPersonsTable({
  contacts,
  busy,
  canManage,
  title,
  createLabel,
  onNew,
  onOpen,
  onEdit,
  onDelete,
}: {
  contacts: DoctorSummary[];
  busy: boolean;
  canManage: boolean;
  title: string;
  createLabel: string;
  onNew: () => void;
  onOpen: (doctor: DoctorSummary) => void;
  onEdit: (doctor: DoctorSummary) => void;
  onDelete: (doctorId: string, doctorName: string) => void;
}) {
  const { personGenderLabel } = useProviderListLabels();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  const contactColumns = useMemo<ColumnDef<DoctorSummary>[]>(
    () => [
      {
        id: "name",
        label: t.users_name,
        accessor: (contact) => doctorListDisplayName(contact),
        sortable: true,
        searchable: true,
        required: true,
        width: 230,
        render: (contact) => (
          <span className="block truncate font-mono text-xs font-medium text-foreground">
            {doctorListDisplayName(contact)}
          </span>
        ),
      },
      {
        id: "position",
        label: t.users_role,
        accessor: (contact) => contact.subrole?.trim() ?? "",
        sortable: true,
        width: 190,
        render: (contact) =>
          contact.subrole?.trim() ? (
            <span className="inline-flex rounded-full border border-sky-200 bg-sky-50 px-2 py-0.5 font-mono text-[10px] font-medium text-sky-700">
              {contact.subrole}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
      {
        id: "gender",
        label: t.patients_gender,
        accessor: (contact) => personGenderLabel(contact.gender),
        sortable: true,
        width: 130,
        render: (contact) => (
          <span className="inline-flex rounded-full border border-border/60 bg-muted/25 px-2 py-0.5 font-mono text-[10px] font-medium text-foreground">
            {personGenderLabel(contact.gender)}
          </span>
        ),
      },
      {
        id: "languages",
        label: t.uiText.providers_languages ?? "providers_languages",
        accessor: (contact) =>
          contact.languages.map((language) => languageLabel(language, lang)).join(" "),
        width: 200,
        render: (contact) =>
          contact.languages.length > 0 ? (
            <span className="flex flex-wrap items-center gap-1">
              {contact.languages.map((language) => (
                <span
                  key={`${contact.id}-${language}`}
                  className="inline-flex rounded-full border border-amber-200 bg-amber-50 px-2 py-0.5 font-mono text-[10px] font-medium text-amber-700"
                >
                  {languageLabel(language, lang)}
                </span>
              ))}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
      {
        id: "contacts",
        label: t.uiText.providers_contacts ?? "providers_contacts",
        accessor: (contact) =>
          contactSummary(contact.contacts, contact.phone, contact.email) ?? "",
        searchable: true,
        width: 260,
        render: (contact) => {
          const summary = contactSummary(contact.contacts, contact.phone, contact.email);
          return summary ? (
            <span className="block truncate font-mono text-xs text-foreground" title={summary}>
              {summary}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          );
        },
      },
      {
        id: "opening_hours",
        label: t.uiText.providers_opening_hours ?? "providers_opening_hours",
        accessor: (contact) => contact.opening_hours ?? "",
        width: 260,
        render: (contact) =>
          contact.opening_hours ? (
            <WeeklyAvailabilityBadgeList value={contact.opening_hours} />
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
    ],
    [lang, personGenderLabel, t],
  );

  return (
    <DataTableSurface
      rows={contacts}
      columns={contactColumns}
      rowId={contactTableRowId}
      dictionary={t as unknown as Record<string, string>}
      onRowClick={(contact) => onOpen(contact)}
      emptyState={
        <div className="px-4 py-6 text-center text-sm text-muted-foreground">
          {t.providers_no_contacts}
        </div>
      }
      toolbarStart={
        <>
          <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
            <SectionHeading icon={Contact}>{title}</SectionHeading>
          </span>
          {canManage ? (
            <Button
              type="button"
              size="sm"
              className="h-8 shrink-0 self-center rounded-lg"
              onClick={onNew}
            >
              <Plus className="size-3.5" />
              {createLabel}
            </Button>
          ) : null}
          <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
        </>
      }
      rowActions={
        canManage
          ? (contact) => (
              <div className="flex items-center gap-1">
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-7 rounded-full text-muted-foreground hover:text-foreground"
                  onClick={() => onEdit(contact)}
                  aria-label={l("patients_edit")}
                  title={l("patients_edit")}
                >
                  <Pencil className="size-3.5" />
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-7 rounded-full text-rose-600 hover:bg-rose-50 hover:text-rose-700"
                  disabled={busy}
                  onClick={() => onDelete(contact.id, contact.name)}
                  aria-label={l("patients_delete")}
                  title={l("patients_delete")}
                >
                  <Trash2 className="size-3.5" />
                </Button>
              </div>
            )
          : undefined
      }
      rowActionsWidth={100}
    />
  );
}
