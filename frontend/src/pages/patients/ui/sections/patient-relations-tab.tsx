import { useMemo, useState } from "react";
import { ExternalLink, Link2, Pencil, Plus, Trash2, UserRoundPlus } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { TabsContent } from "@/components/ui/tabs";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import type { ColumnDef } from "@/components/data-table/types";
import {
  EmptyCell,
  TabLoader,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";

import type { RelationItem } from "../../model/detail-tab-types";

type Localize = (key: string) => string;

type PatientRelationsTabProps = {
  canManageRelations: boolean;
  formatDateTime: (value?: string | null, fallback?: string) => string;
  l: Localize;
  onCreateRelation: () => void;
  onDeleteRelation: (relationId: string) => void;
  onEditRelation: (relation: RelationItem) => void;
  /**
   * The same person is a patient already (full name and date of birth, owner decision
   * 2026-10-28): staff link the relation to that record. Given only to staff who manage relations.
   */
  onLinkRelation?: (relation: RelationItem) => void;
  /**
   * «Новая заявка для этого человека» (owner 2026-10-25): a relation without an
   * own patient record becomes a lead prefilled from what GMED holds. Given
   * only when the user may create leads; a linked relation offers «Открыть пациента».
   */
  onNewRequestForPerson?: (relation: RelationItem) => void;
  onOpenPatient: (patientId: string) => void;
  relationTypeLabel: (value: string) => string;
  relations: RelationItem[];
  tabLoading: boolean;
};

/**
 * The notes the lead conversion writes («Email: …», «Geburtsdatum: 1985-05-02»):
 * labels in the UI language and every ISO date as DD.MM.YYYY.
 */
export function localizeRelationNotes(value: string | null | undefined, lang: "de" | "ru") {
  if (!value) return "";
  const labels =
    lang === "de"
      ? { email: "E-Mail:", birthDate: "Geburtsdatum:", address: "Adresse:" }
      : { email: "Электронная почта:", birthDate: "Дата рождения:", address: "Адрес:" };
  return value
    .replace(/\bEmail:/gi, labels.email)
    .replace(/\bGeburtsdatum:/gi, labels.birthDate)
    .replace(/\bAdresse:/gi, labels.address)
    .replace(/\b(\d{4})-(\d{2})-(\d{2})\b/g, "$3.$2.$1");
}

/** «1972-07-05» → «05.07.1972»; anything else as given. */
export function isoDateToGerman(value: string): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(value.trim());
  return match ? `${match[3]}.${match[2]}.${match[1]}` : value.trim();
}

/** The contact's citizenships as country names («Польша, Австрия»), or "" (QA round 14). */
export function relationCitizenshipsLabel(
  relation: Pick<RelationItem, "citizenships">,
  lang: string,
): string {
  return (relation.citizenships ?? [])
    .map((code) => countryNameForDisplay(code, lang))
    .filter(Boolean)
    .join(", ");
}

/**
 * The question before a relation is deleted: it names the person and, for the
 * default payer, says that the invoices then go to the patient (QA T6-20).
 */
export function relationDeleteConfirmText(
  relation: Pick<RelationItem, "related_display_name" | "related_name" | "is_default_payer">,
  lang: string,
): { title: string; message: string } {
  const name = (relation.related_display_name || relation.related_name || "").trim();
  const de = lang === "de";
  return {
    title: de ? `Verbindung zu «${name}» löschen?` : `Удалить связь с «${name}»?`,
    message: relation.is_default_payer
      ? de
        ? `«${name}» ist der Zahler. Ohne diese Verbindung gehen die Rechnungen an den Patienten selbst.`
        : `«${name}» — плательщик. Без этой связи счета будут выставляться самому пациенту.`
      : de
        ? "Die Verbindung wird aus der Patientenakte entfernt."
        : "Связь будет удалена из карточки пациента.",
  };
}

export function PatientRelationsTab({
  canManageRelations,
  formatDateTime,
  l,
  onCreateRelation,
  onDeleteRelation,
  onEditRelation,
  onLinkRelation,
  onNewRequestForPerson,
  onOpenPatient,
  relationTypeLabel,
  relations,
  tabLoading,
}: PatientRelationsTabProps) {
  const { lang, t } = useLang();
  // The relation asked about before it is deleted (QA T6-20: a bare browser «Удалить»).
  const [pendingDelete, setPendingDelete] = useState<RelationItem | null>(null);
  const newRequestLabel = lang === "de" ? "Neue Anfrage für diese Person" : "Новая заявка для этого человека";
  const linkLabel = lang === "de" ? "Verknüpfen" : "Привязать";
  const pagination = useDataTablePagination(
    relations,
    relations.map((item) => item.id).join(":"),
  );
  const columns = useMemo<ColumnDef<RelationItem>[]>(
    () => [
      {
        id: "name",
        label: t.users_name,
        accessor: (relation) => relation.related_display_name || relation.related_name,
        sortable: true,
        searchable: true,
        required: true,
        width: 220,
        render: (relation) => (
          <span className="truncate font-mono text-xs font-medium text-foreground">
            {relation.related_display_name || relation.related_name}
          </span>
        ),
      },
      {
        id: "relation_type",
        label: t.providers_type,
        accessor: (relation) => relationTypeLabel(relation.relation_type),
        sortable: true,
        width: 220,
        render: (relation) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <Badge variant="outline" className="rounded-full font-mono text-[10px]">
              {relationTypeLabel(relation.relation_type)}
            </Badge>
            {relation.is_emergency_contact ? (
              <Badge
                variant="outline"
                className="rounded-full border-rose-200 bg-rose-50 font-mono text-[10px] text-rose-700"
              >
                {l("patients_emergency")}
              </Badge>
            ) : null}
            {relation.is_default_payer ? (
              <Badge
                variant="outline"
                className="rounded-full border-emerald-200 bg-emerald-50 font-mono text-[10px] text-emerald-700 dark:border-emerald-500/40 dark:bg-emerald-950/40 dark:text-emerald-200"
              >
                {lang === "de" ? "Zahler" : "Плательщик"}
              </Badge>
            ) : null}
          </div>
        ),
      },
      {
        id: "pid",
        label: l("documents_pid_fallback"),
        accessor: (relation) => relation.related_patient_pid ?? "",
        sortable: true,
        searchable: true,
        // Room for the link suggestion «P-… · Привязать».
        width: 210,
        render: (relation) => {
          if (relation.related_patient_pid) {
            return (
              <span className="truncate font-mono text-xs text-foreground">
                {relation.related_patient_pid}
              </span>
            );
          }
          const suggestion = relation.link_suggestion;
          if (suggestion && onLinkRelation) {
            const pid = suggestion.patient_pid ?? "";
            const hint = lang === "de"
              ? `Gleicher Name und Geburtsdatum wie Patient ${pid} (${suggestion.name}). Mit dieser Patientenakte verknüpfen?`
              : `То же имя и дата рождения, что у пациента ${pid} (${suggestion.name}). Привязать к этой карточке?`;
            return (
              <Button
                type="button"
                variant="outline"
                size="xs"
                className="h-6 gap-1 rounded-full px-2 font-mono text-[10px]"
                title={hint}
                aria-label={hint}
                data-testid="relation-link-suggestion"
                onClick={(event) => {
                  event.stopPropagation();
                  onLinkRelation(relation);
                }}
              >
                <Link2 className="size-3" />
                {pid ? `${pid} · ${linkLabel}` : linkLabel}
              </Button>
            );
          }
          return <span className="text-xs text-muted-foreground">{t.common_not_set}</span>;
        },
      },
      {
        id: "phone",
        label: t.field_phone,
        accessor: (relation) => relation.phone ?? "",
        searchable: true,
        width: 160,
        render: (relation) =>
          relation.phone ? (
            <span className="truncate font-mono text-xs tabular-nums text-foreground">
              {relation.phone}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
      {
        id: "birth_date",
        label: t.patients_birth_date,
        accessor: (relation) => relation.birth_date ?? "",
        sortable: true,
        width: 130,
        render: (relation) =>
          relation.birth_date ? (
            <span className="font-mono text-xs tabular-nums text-foreground">
              {isoDateToGerman(relation.birth_date)}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          ),
      },
      {
        id: "citizenships",
        label: t.patients_nationality,
        accessor: (relation) => relationCitizenshipsLabel(relation, lang),
        searchable: true,
        width: 200,
        render: (relation) => {
          const label = relationCitizenshipsLabel(relation, lang);
          return label ? (
            <span className="block truncate text-xs text-foreground" title={label}>{label}</span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          );
        },
      },
      {
        id: "notes",
        label: t.patients_notes,
        accessor: (relation) => localizeRelationNotes(relation.notes, lang),
        searchable: true,
        width: 240,
        render: (relation) => (
          <span
            className="block truncate text-xs text-muted-foreground"
            title={localizeRelationNotes(relation.notes, lang) || undefined}
          >
            {localizeRelationNotes(relation.notes, lang) || t.common_not_set}
          </span>
        ),
      },
      {
        id: "created_at",
        label: t.users_created,
        accessor: (relation) => relation.created_at,
        sortable: true,
        filterType: "date",
        width: 150,
        render: (relation) => (
          <span className="font-mono text-xs tabular-nums text-muted-foreground">
            {formatDateTime(relation.created_at)}
          </span>
        ),
      },
    ],
    [formatDateTime, l, lang, linkLabel, onLinkRelation, relationTypeLabel, t],
  );

  // Also offered in the empty state: the table toolbar only exists once there is a row.
  const newRelationButton = canManageRelations ? (
    <Button
      type="button"
      size="sm"
      className="h-8 shrink-0 rounded-lg gap-1.5"
      onClick={onCreateRelation}
    >
      <Plus className="size-3.5" />
      {l("patients_new_relation")}
    </Button>
  ) : null;

  return (
    <TabsContent value="relations" className="mt-4 min-h-[400px]">
        {tabLoading ? (
          <TabLoader />
        ) : relations.length === 0 ? (
          <EmptyCell>
            <div className="flex flex-col items-center gap-3">
              <span>{l("patients_not_recorded_yet")}</span>
              {newRelationButton}
            </div>
          </EmptyCell>
        ) : (
          <DataTableSurface
            rows={pagination.pagedRows}
            columns={columns}
            rowId={(relation) => relation.id}
            onRowClick={canManageRelations ? onEditRelation : undefined}
            dictionary={t as unknown as Record<string, string>}
            emptyState={<EmptyCell>{l("patients_not_recorded_yet")}</EmptyCell>}
            toolbarStart={
              <>
                {newRelationButton}
                <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
              </>
            }
            rowActions={(relation) => (
              <div className="flex items-center gap-1">
                {relation.related_patient_id ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    className="size-7 rounded-full text-muted-foreground hover:text-foreground"
                    onClick={() => onOpenPatient(relation.related_patient_id as string)}
                    aria-label={l("patients_open_patient")}
                    title={l("patients_open_patient")}
                  >
                    <ExternalLink className="size-3.5" />
                  </Button>
                ) : onNewRequestForPerson ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    className="size-7 rounded-full text-muted-foreground hover:text-foreground"
                    onClick={() => onNewRequestForPerson(relation)}
                    aria-label={`${newRequestLabel}: ${relation.related_display_name || relation.related_name}`}
                    title={newRequestLabel}
                    data-testid="relation-new-request"
                  >
                    <UserRoundPlus className="size-3.5" />
                  </Button>
                ) : null}
                {canManageRelations ? (
                  <>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      className="size-7 rounded-full text-muted-foreground hover:text-foreground"
                      onClick={() => onEditRelation(relation)}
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
                      onClick={() => setPendingDelete(relation)}
                      aria-label={l("patients_delete")}
                      title={l("patients_delete")}
                    >
                      <Trash2 className="size-3.5" />
                    </Button>
                  </>
                ) : null}
              </div>
            )}
            rowActionsWidth={120}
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
          />
        )}
      {pendingDelete ? (
        <DirtyDismissConfirmDialog
          open
          destructive
          title={relationDeleteConfirmText(pendingDelete, lang).title}
          message={relationDeleteConfirmText(pendingDelete, lang).message}
          cancelLabel={t.common_cancel}
          confirmLabel={t.common_delete}
          onCancel={() => setPendingDelete(null)}
          onConfirm={() => {
            const relationId = pendingDelete.id;
            setPendingDelete(null);
            onDeleteRelation(relationId);
          }}
        />
      ) : null}
    </TabsContent>
  );
}
