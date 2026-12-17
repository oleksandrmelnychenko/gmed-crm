import { useCallback, useMemo, useState, type Dispatch, type SetStateAction } from "react";
import {
  RotateCcw,
  Search,
  SlidersHorizontal,
  UserRoundCheck,
} from "lucide-react";

import { DocumentsGrid, type DocumentsGridItem } from "@/components/documents-grid";
import { EmptyCell, TabLoader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import type { Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { cn } from "@/lib/utils";
import {
  canChangePatientConsents,
  PatientConsentChangeHost,
  PatientConsentChangeRowButton,
} from "@/pages/patients/ui/sections/patient-consent-choices";
import {
  documentFilterControlClassName,
  documentSectionClassName,
  documentSelectClassName as selectClassName,
} from "../../appearance/document-tones";
import {
  sensitivityBadge,
  statusBadge,
  visibilityBadge,
} from "../../appearance/status-appearance";
import {
  STATUS_OPTIONS,
  VISIBILITY_OPTIONS,
  formatDocumentStatusLabel,
  formatVisibilityLabel,
  patientOptionLabel,
} from "../../model/document-model";
import {
  DOCUMENT_ACCESS_CATEGORY_OPTIONS,
  DOCUMENT_DIRECTION_OPTIONS,
  DOCUMENT_FINANCIAL_STATUS_OPTIONS,
  DOCUMENT_VARIANT_OPTIONS,
  documentCategoryOptionLabel,
  documentTranslationActionLabel,
  formatSensitivityLabel,
  optionLabel,
  type DocumentsLocalizer,
  type DocumentsPageMetaText,
  type DocumentsPageText,
  type DocumentsPageTranslations,
  type TranslationDialogTarget,
} from "../../model/document-page-helpers";
import {
  isPatientConsentFormRow,
  parseSignatureStateFilter,
  signatureStateFilterOptions,
} from "../../model/document-versions";
import type {
  CategoryOption,
  DocumentItem,
  FiltersState,
  PatientOption,
} from "../../model/types";
import { DocumentPortalVisibilityBadge } from "../document-source-institution-field";
import { validityFilterOptions } from "../document-validity";
import { DocumentSection } from "../shared/document-page-primitives";

export type DocumentsListSectionProps = {
  filters: FiltersState;
  setFilters: Dispatch<SetStateAction<FiltersState>>;
  patients: PatientOption[];
  categories: CategoryOption[];
  arts: string[];
  documents: DocumentItem[];
  documentsPath: string;
  documentsHaveMore: boolean;
  documentsListedCount: number;
  documentsMoreBusy: boolean;
  busy: boolean;
  canManage: boolean;
  canUpdateTranslation: boolean;
  userRole: string | undefined;
  selectedDocumentIds: string[];
  setSelectedDocumentIds: Dispatch<SetStateAction<string[]>>;
  selectedId: string;
  onToggleSelection: (id: string, checked: boolean) => void;
  onOpenDocument: (id: string) => void;
  onPreviewDocument: (id: string, title: string) => void;
  onTranslateDocument: (target: TranslationDialogTarget) => void;
  onSigned: () => void;
  onRefresh: () => void;
  onOpenAssignPatient: () => void;
  onLoadMore: () => void;
  formatDateTime: (value?: string | null) => string;
  lang: Lang;
  t: DocumentsPageTranslations;
  l: DocumentsLocalizer;
  text: DocumentsPageText;
  metaText: DocumentsPageMetaText;
};

export function DocumentsListSection({
  filters,
  setFilters,
  patients,
  categories,
  arts,
  documents,
  documentsPath,
  documentsHaveMore,
  documentsListedCount,
  documentsMoreBusy,
  busy,
  canManage,
  canUpdateTranslation,
  userRole,
  selectedDocumentIds,
  setSelectedDocumentIds,
  selectedId,
  onToggleSelection,
  onOpenDocument,
  onPreviewDocument,
  onTranslateDocument,
  onSigned,
  onRefresh,
  onOpenAssignPatient,
  onLoadMore,
  formatDateTime,
  lang,
  t,
  l,
  text,
  metaText,
}: DocumentsListSectionProps) {
  const [mobileDocumentFiltersOpen, setMobileDocumentFiltersOpen] = useState(false);
  const [consentChangePatientId, setConsentChangePatientId] = useState<string | null>(null);

  const canChangeConsents = canChangePatientConsents(userRole);

  const renderRowActions = useCallback(
    (item: DocumentsGridItem) => (
      <div className="flex items-center justify-end gap-1">
        <DocumentPortalVisibilityBadge
          document={item}
          lang={lang}
          compact
        />
        {canChangeConsents &&
        isPatientConsentFormRow(item, item.patient_id) &&
        item.patient_id ? (
          <PatientConsentChangeRowButton
            title={localizeDocumentCode(item.auto_name, l)}
            onOpen={() => setConsentChangePatientId(item.patient_id ?? null)}
          />
        ) : null}
      </div>
    ),
    [canChangeConsents, l, lang],
  );

  const handleTranslateDocument = useCallback(
    (id: string, title: string, language: string | null) =>
      onTranslateDocument({ id, title, language }),
    [onTranslateDocument],
  );

  const translateLabel = useMemo(() => documentTranslationActionLabel(lang), [lang]);

  const {
    visibilityHeader,
    current: currentVersionLabel,
    pidFallback,
    needsCategorization,
  } = text;

  const gridLabels = useMemo(
    () => ({
      selectBulkShare: t.documents_select_bulk_share,
      preview: t.documents_preview,
      filename: t.documents_filename,
      patient: t.orders_patient,
      category: t.documents_category,
      status: t.users_status,
      visibility: visibilityHeader,
      uploadedBy: t.documents_uploaded_by,
      unclassified: t.documents_unclassified,
      current: currentVersionLabel,
      pidFallback,
      notSet: t.common_not_set,
      unknownUploader: t.documents_unknown_uploader,
      needsCategorization,
      lead: l("documents_grid_lead"),
    }),
    [
      currentVersionLabel,
      l,
      needsCategorization,
      pidFallback,
      t,
      visibilityHeader,
    ],
  );

  const localizeCode = useCallback(
    (value: string) => localizeDocumentCode(value, l),
    [l],
  );

  const formatStatus = useCallback(
    (value: string) => formatDocumentStatusLabel(value, t),
    [t],
  );

  const formatVisibility = useCallback(
    (value: string, portalReleased?: boolean, status?: string | null) =>
      formatVisibilityLabel(value, t, portalReleased, status),
    [t],
  );

  const formatSensitivity = useCallback(
    (value: string) => formatSensitivityLabel(value, lang),
    [lang],
  );

  return (
    <DocumentSection className={documentSectionClassName}>
      <div className="relative z-30 space-y-2 rounded-xl border border-border bg-card p-3">
        <div className="grid grid-cols-2 gap-2 md:gap-1.5 xl:grid-cols-6">
          <div className="relative col-span-2 xl:col-span-2">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={filters.search}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  search: event.target.value,
                }))
              }
              className={cn(documentFilterControlClassName, "pl-8")}
              placeholder={t.common_search}
            />
          </div>
          <NativeComboboxSelect
            value={filters.patientId}
            data-readonly="exempt"
            onChange={(event) =>
              setFilters((current) => ({
                ...current,
                patientId: event.target.value,
                orderId: "",
                appointmentId: "",
              }))
            }
            className={cn(selectClassName, documentFilterControlClassName, "col-span-2 md:col-span-1")}
          >
            <option value="">{text.allPatients}</option>
            {patients.map((patient) => (
              <option key={patient.id} value={patient.id}>
                {patientOptionLabel(patient)}
              </option>
            ))}
          </NativeComboboxSelect>
          <NativeComboboxSelect
            value={filters.status}
            data-readonly="exempt"
            onChange={(event) =>
              setFilters((current) => ({
                ...current,
                status: event.target.value,
              }))
            }
            className={cn(selectClassName, documentFilterControlClassName)}
          >
            <option value="">{text.allStatuses}</option>
            {STATUS_OPTIONS.map((status) => (
              <option key={status} value={status}>
                {formatDocumentStatusLabel(status, t)}
              </option>
            ))}
          </NativeComboboxSelect>
          <NativeComboboxSelect
            value={filters.visibility}
            data-readonly="exempt"
            onChange={(event) =>
              setFilters((current) => ({
                ...current,
                visibility: event.target.value,
              }))
            }
            className={cn(selectClassName, documentFilterControlClassName)}
          >
            <option value="">{text.allVisibility}</option>
            {VISIBILITY_OPTIONS.map((value) => (
              <option key={value} value={value}>
                {formatVisibilityLabel(value, t)}
              </option>
            ))}
          </NativeComboboxSelect>
          <Input
            value={filters.art}
            data-readonly="exempt"
            onChange={(event) =>
              setFilters((current) => ({ ...current, art: event.target.value }))
            }
            list="documents-art-options"
            className={cn(documentFilterControlClassName, "col-span-2 md:col-span-1")}
            placeholder={t.operations_document_type}
          />
        </div>
        <Button
          type="button"
          variant="ghost"
          className="h-10 w-fit aria-expanded:bg-transparent md:hidden"
          aria-expanded={mobileDocumentFiltersOpen}
          onClick={() => setMobileDocumentFiltersOpen((current) => !current)}
        >
          <SlidersHorizontal className="size-4" />
          {t.table_filter}
        </Button>
        <div className={cn("space-y-2 md:block", !mobileDocumentFiltersOpen && "hidden md:block")}>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 md:gap-1.5 xl:grid-cols-4">
            <Input
              value={filters.orderId}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  orderId: event.target.value,
                }))
              }
              className={documentFilterControlClassName}
              placeholder={t.orders_title}
            />
            <Input
              value={filters.appointmentId}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  appointmentId: event.target.value,
                }))
              }
              className={documentFilterControlClassName}
              placeholder={t.appointments_title}
            />
            <Input
              type="date"
              value={filters.dateFrom}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  dateFrom: event.target.value,
                }))
              }
              aria-label={t.documents_date_from}
              className={documentFilterControlClassName}
            />
            <Input
              type="date"
              value={filters.dateTo}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  dateTo: event.target.value,
                }))
              }
              aria-label={t.documents_date_to}
              className={documentFilterControlClassName}
            />
          </div>
          <div className="grid grid-cols-2 gap-2 md:grid-cols-2 md:gap-1.5 xl:grid-cols-4">
            <NativeComboboxSelect
              value={filters.category}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  category: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{text.allCategories}</option>
              {categories.filter((category) => !category.replaced_by).map((category) => (
                <option key={category.key} value={category.key}>
                  {documentCategoryOptionLabel(category, lang, true)}
                </option>
              ))}
            </NativeComboboxSelect>
            <Input
              value={filters.klinik}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  klinik: event.target.value,
                }))
              }
              className={documentFilterControlClassName}
              placeholder={t.documents_clinic}
            />
            <Input
              value={filters.ursprung}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  ursprung: event.target.value,
                }))
              }
              className={documentFilterControlClassName}
              placeholder={t.documents_source}
            />
            <NativeComboboxSelect
              value={filters.documentDirection}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  documentDirection: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{metaText.allDirections}</option>
              {DOCUMENT_DIRECTION_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {optionLabel(option, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.documentVariant}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  documentVariant: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{metaText.allVariants}</option>
              {DOCUMENT_VARIANT_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {optionLabel(option, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.accessCategory}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  accessCategory: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{metaText.allAccessCategories}</option>
              {DOCUMENT_ACCESS_CATEGORY_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {optionLabel(option, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.financialStatus}
              data-readonly="exempt"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  financialStatus: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{metaText.allFinancialStatuses}</option>
              {DOCUMENT_FINANCIAL_STATUS_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {optionLabel(option, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.validity}
              data-readonly="exempt"
              aria-label={metaText.validUntil}
              data-testid="documents-validity-filter"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  validity: event.target.value,
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              {validityFilterOptions(lang).map((option) => (
                <option key={option.value || "all"} value={option.value}>
                  {option.label}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.signatureState ?? ""}
              data-readonly="exempt"
              aria-label={lang === "de" ? "Unterschrift" : "Подпись"}
              data-testid="documents-signature-state-filter"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  signatureState: parseSignatureStateFilter(event.target.value),
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              {signatureStateFilterOptions(lang).map((option) => (
                <option key={option.value || "all"} value={option.value}>
                  {option.label}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={filters.sort ?? ""}
              data-readonly="exempt"
              aria-label={lang === "de" ? "Sortierung" : "Сортировка"}
              data-testid="documents-sort"
              onChange={(event) =>
                setFilters((current) => ({
                  ...current,
                  sort: event.target.value === "document_date" ? "document_date" : "",
                }))
              }
              className={cn(selectClassName, documentFilterControlClassName)}
            >
              <option value="">{lang === "de" ? "Nach Upload" : "По загрузке"}</option>
              <option value="document_date">{lang === "de" ? "Nach Dokumentdatum" : "По дате документа"}</option>
            </NativeComboboxSelect>
            <Button
              variant="ghost"
              size="sm"
              className="col-span-2 h-10 w-fit justify-self-end px-2 text-[13px] md:col-span-1 md:h-8"
              onClick={() =>
                setFilters({
                  search: "",
                  patientId: "",
                  orderId: "",
                  appointmentId: "",
                  status: "",
                  visibility: "",
                  art: "",
                  category: "",
                  dateFrom: "",
                  dateTo: "",
                  klinik: "",
                  ursprung: "",
                  documentDirection: "",
                  documentVariant: "",
                  accessCategory: "",
                  financialStatus: "",
                  validity: "",
                  signatureState: "",
                  sort: "",
                })
              }
            >
              <RotateCcw className="size-3.5" />
              {text.resetFilters}
            </Button>
          </div>
        </div>
      </div>
      <datalist id="documents-art-options">
        {arts.map((art) => (
          <option key={art} value={art} label={localizeDocumentCode(art, l)} />
        ))}
      </datalist>
      {selectedDocumentIds.length > 0 ? (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/50 bg-muted/25 px-4 py-3 text-sm text-foreground">
          <span>{text.selectedDocuments(selectedDocumentIds.length)}</span>
          <div className="flex flex-wrap gap-2">
            {canManage ? (
              <Button
                type="button"
                size="sm"
                className="h-8 gap-1.5 rounded-lg"
                onClick={onOpenAssignPatient}
              >
                <UserRoundCheck className="size-3.5" />
                {lang === "de" ? "Patient zuordnen" : "Привязать к пациенту"}
              </Button>
            ) : null}
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-lg"
              onClick={() =>
                setSelectedDocumentIds(documents.map((item) => item.id))
              }
            >
              {t.documents_select_all_shown}
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 rounded-lg"
              onClick={() => setSelectedDocumentIds([])}
            >
              {t.documents_clear_selection}
            </Button>
          </div>
        </div>
      ) : null}

      {busy ? (
        <TabLoader />
      ) : documents.length === 0 ? (
        <EmptyCell>{t.documents_no_documents_match}</EmptyCell>
      ) : (
        <DocumentsGrid
          rowActions={renderRowActions}
          rowActionsWidth={canChangeConsents ? 76 : 40}
          onSigned={onSigned}
          onTranslateDocument={
            canUpdateTranslation ? handleTranslateDocument : undefined
          }
          translateLabel={translateLabel}
          documents={documents}
          paginated
          showSelection={canManage}
          paginationResetKey={documentsPath}
          selectedDocumentIds={selectedDocumentIds}
          selectedId={selectedId}
          labels={gridLabels}
          localizeCode={localizeCode}
          onSelectionChange={setSelectedDocumentIds}
          onToggleSelection={onToggleSelection}
          onOpenDocument={onOpenDocument}
          onPreviewDocument={onPreviewDocument}
          statusBadge={statusBadge}
          visibilityBadge={visibilityBadge}
          sensitivityBadge={sensitivityBadge}
          formatStatusLabel={formatStatus}
          formatVisibilityLabel={formatVisibility}
          formatSensitivityLabel={formatSensitivity}
          formatDateTime={formatDateTime}
        />
      )}
      {canChangeConsents && consentChangePatientId ? (
        <PatientConsentChangeHost
          patientId={consentChangePatientId}
          onClose={() => setConsentChangePatientId(null)}
          onChanged={onRefresh}
        />
      ) : null}
      {!busy && documentsHaveMore ? (
        <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/70 bg-muted/30 px-3 py-2 text-xs text-muted-foreground">
          <span>
            {l("documents_list_more_hint").replace("{count}", String(documentsListedCount))}
          </span>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg bg-card"
            disabled={documentsMoreBusy}
            onClick={onLoadMore}
          >
            {l("documents_list_load_more")}
          </Button>
        </div>
      ) : null}
    </DocumentSection>
  );
}
