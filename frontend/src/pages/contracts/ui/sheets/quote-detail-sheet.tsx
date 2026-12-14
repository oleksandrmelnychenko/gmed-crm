import { useCallback, useMemo, type SetStateAction } from "react";
import {
  ClipboardList,
  FileText,
  FolderOpen,
  History,
  Link2,
  ListOrdered,
  LoaderCircle,
  MessageSquare,
  ReceiptText,
  Route,
  Trash2,
} from "lucide-react";

import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { InternalNoteEditor } from "@/components/internal-note-editor";
import { Banner as ShellBanner } from "@/components/record-workspace/recipes";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { inputClass as shellInputClassName, tokens } from "@/components/ui-shell";
import {
  agencyServiceLineDescription,
  agencyServiceNameLabel,
} from "@/lib/agency-service-labels";
import { appDateKey } from "@/lib/app-time-zone";
import type { User } from "@/lib/auth";
import { formatEnumLabelFromKeys, type useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { quoteStatusClassName } from "../../appearance/status-appearance";
import { updateQuoteInternalNote } from "../../data/contracts-api";
import {
  enumLabel,
  formatCurrency,
  formatDate,
  formatDateTime,
  formatQuantity,
  isQuoteSuperseded,
  quoteValidityPassed,
  selectableQuoteStatuses,
} from "../../model/contracts-model";
import {
  QUOTE_VERSION_REASON_LABEL_KEYS,
  buildSubjectLinks,
  detailCardClassName,
  selectClassName,
  subjectReference,
  textareaClassName,
  type ContractsPageText,
} from "../../model/contracts-page-helpers";
import type {
  QuoteItem,
  QuoteLineItemRow,
  QuoteStatus,
  QuoteStatusFormState,
  QuoteVersionItem,
} from "../../model/types";
import {
  ContractSummaryLine,
  EmptyState,
  Field,
  LinkedRecordLinks,
  LoadingState,
} from "../shared/contracts-primitives";

export function QuoteDetailSheet({
  open,
  selectedQuoteId,
  acceptedQuoteKeptId,
  quoteDetail,
  quoteVersions,
  quoteDetailLoading,
  quoteDetailError,
  quoteVersionsLoading,
  quoteVersionsError,
  quoteStatusForm,
  quoteStatusDirty,
  quoteInternalNoteDirty,
  quoteStatusBusy,
  quoteStatusError,
  quoteDeleteBusy,
  canManageQuote,
  user,
  lang,
  locale,
  t,
  text,
  quoteStatusLabel,
  onStatusFormChange,
  onInternalNoteDirtyChange,
  onQuotesReload,
  onClose,
  onSaveStatus,
  onOpenDeleteConfirm,
}: {
  open: boolean;
  selectedQuoteId: string;
  acceptedQuoteKeptId: string;
  quoteDetail: QuoteItem | null;
  quoteVersions: QuoteVersionItem[];
  quoteDetailLoading: boolean;
  quoteDetailError: string | null;
  quoteVersionsLoading: boolean;
  quoteVersionsError: string | null;
  quoteStatusForm: QuoteStatusFormState;
  quoteStatusDirty: boolean;
  quoteInternalNoteDirty: boolean;
  quoteStatusBusy: boolean;
  quoteStatusError: string | null;
  quoteDeleteBusy: boolean;
  canManageQuote: boolean;
  user: User | null;
  lang: "de" | "ru";
  locale: string;
  t: ReturnType<typeof useLang>["t"];
  text: ContractsPageText;
  quoteStatusLabel: (status: string) => string;
  onStatusFormChange: (nextValue: SetStateAction<QuoteStatusFormState>) => void;
  onInternalNoteDirtyChange: (dirty: boolean) => void;
  onQuotesReload: () => void;
  onClose: () => void;
  onSaveStatus: () => void;
  onOpenDeleteConfirm: () => void;
}) {
  const tr = t as unknown as Record<string, string>;
  const roleLabel = useCallback(
    (roleValue: string) => {
      const translatedRole = tr[`role_${roleValue}`];
      return enumLabel(
        roleValue,
        translatedRole ? { [roleValue]: translatedRole } : {},
        t,
      );
    },
    [t, tr],
  );
  const quoteVersionChangeReasonLabel = useCallback(
    (reason: string | null | undefined) => {
      if (!reason) return text.snapshotFallback;
      return formatEnumLabelFromKeys(reason, QUOTE_VERSION_REASON_LABEL_KEYS, t);
    },
    [t, text.snapshotFallback],
  );

  const quotePatientFilter = quoteDetail?.patient_id ? `&patient=${quoteDetail.patient_id}` : "";
  const quoteSuperseded = isQuoteSuperseded(quoteDetail?.status);

  const quoteLineItemRows = useMemo<QuoteLineItemRow[]>(
    () =>
      (quoteDetail?.line_items ?? []).map((line, index) => ({
        ...line,
        id: `${index}-${line.description}-${line.quantity}-${line.unit_price}`,
      })),
    [quoteDetail?.line_items],
  );

  const quoteLineItemColumns = useMemo<ColumnDef<QuoteLineItemRow>[]>(
    () => [
      {
        id: "description",
        label: text.description,
        accessor: (row) => agencyServiceNameLabel(undefined, row.description, t),
        render: (row) => (
          <span className="text-xs text-foreground">
            {agencyServiceNameLabel(undefined, row.description, t)}
          </span>
        ),
        sortable: true,
        required: true,
        width: 320,
      },
      {
        id: "quantity",
        label: text.quantity,
        accessor: (row) => Number(row.quantity ?? 0),
        sortable: true,
        width: 90,
        render: (row) => formatQuantity(row.quantity),
      },
      {
        id: "unit_price",
        label: text.unitPrice,
        accessor: (row) => Number(row.unit_price ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => (
          <span className="money text-foreground">{formatCurrency(row.unit_price, quoteDetail?.currency)}</span>
        ),
      },
      {
        id: "discount_percent",
        label: lang === "de" ? "Rabatt" : "Скидка",
        accessor: (row) => Number(row.discount_percent ?? 0),
        filterType: "number",
        sortable: true,
        width: 100,
        render: (row) =>
          Number(row.discount_percent ?? 0) > 0 ? formatQuantity(String(row.discount_percent)) + " %" : "",
      },
      {
        id: "vat_rate",
        label: t.invoices_vat,
        accessor: (row) => Number(row.vat_rate ?? 0),
        filterType: "number",
        sortable: true,
        width: 110,
        render: (row) => `${row.vat_rate}%`,
      },
      {
        id: "line_net",
        label: text.net,
        accessor: (row) => Number(row.line_net ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.line_net, quoteDetail?.currency)}</span>,
      },
      {
        id: "line_vat",
        label: text.vatTotal,
        accessor: (row) => Number(row.line_vat ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.line_vat, quoteDetail?.currency)}</span>,
      },
      {
        id: "line_gross",
        label: text.gross,
        accessor: (row) => Number(row.line_gross ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.line_gross, quoteDetail?.currency)}</span>,
      },
      {
        id: "passthrough",
        label: t.orders_cost_pass_through_badge,
        accessor: (row) => (row.is_cost_passthrough ? "yes" : "no"),
        width: 180,
        render: (row) =>
          row.is_cost_passthrough ? (
            <Badge variant="outline" className="rounded-full border-orange-200 bg-orange-50 text-orange-700">
              {t.orders_cost_pass_through_badge}
            </Badge>
          ) : (
            <span className="text-foreground">-</span>
          ),
      },
      {
        id: "notes",
        label: t.contracts_notes,
        accessor: (row) => row.notes ?? "",
        width: 280,
        render: (row) => (
          <span className="block max-w-[280px] truncate text-xs text-foreground">
            {(row.notes ?? "")
              .split("\n")
              .map((part) => agencyServiceLineDescription(undefined, part, t))
              .join("\n")
              .trim() || t.common_not_set}
          </span>
        ),
      },
    ],
    [
      lang,
      quoteDetail?.currency,
      t,
      text.description,
      text.gross,
      text.net,
      text.quantity,
      text.unitPrice,
      text.vatTotal,
    ],
  );

  const quoteVersionColumns = useMemo<ColumnDef<QuoteVersionItem>[]>(
    () => [
      {
        id: "version_number",
        label: text.version,
        accessor: (row) => row.version_number,
        sortable: true,
        required: true,
        width: 120,
        render: (row) => (
          <span className="font-mono text-xs">
            {t.uiText.common_version_prefix}
            {row.version_number}
          </span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => row.status,
        sortable: true,
        width: 150,
        render: (row) => (
          <Badge variant="outline" className={cn("rounded-full", quoteStatusClassName(row.status))}>
            {quoteStatusLabel(row.status)}
          </Badge>
        ),
      },
      {
        id: "total_gross",
        label: text.gross,
        accessor: (row) => Number(row.total_gross ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.total_gross, row.currency ?? quoteDetail?.currency)}</span>,
      },
      {
        id: "paid_amount",
        label: t.invoices_paid,
        accessor: (row) => Number(row.paid_amount ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => <span className="money">{formatCurrency(row.paid_amount, row.currency ?? quoteDetail?.currency)}</span>,
      },
      {
        id: "valid_until",
        label: t.providers_service_valid_to,
        accessor: (row) => row.valid_until ?? "",
        sortable: true,
        width: 150,
        render: (row) => formatDate(row.valid_until, locale, t.common_not_set),
      },
      {
        id: "paid_at",
        label: t.invoices_paid_at,
        accessor: (row) => row.paid_at ?? "",
        sortable: true,
        width: 170,
        render: (row) => formatDate(row.paid_at, locale, t.common_not_set),
      },
      {
        id: "line_item_count",
        label: text.lineItemsCount,
        accessor: (row) => row.line_item_count,
        sortable: true,
        width: 120,
      },
      {
        id: "change_reason",
        label: t.contracts_notes,
        accessor: (row) => row.change_reason ?? "",
        width: 280,
        render: (row) => (
          <span className="block max-w-[280px] truncate text-xs text-foreground">
            {quoteVersionChangeReasonLabel(row.change_reason)}
          </span>
        ),
      },
      {
        id: "created_by_name",
        label: t.users_created,
        accessor: (row) => row.created_by_name,
        width: 200,
        render: (row) => <span className="text-xs text-foreground">{row.created_by_name}</span>,
      },
      {
        id: "created_by_role",
        label: t.users_role,
        accessor: (row) => row.created_by_role,
        width: 170,
        render: (row) => <span className="text-xs text-foreground">{roleLabel(row.created_by_role)}</span>,
      },
      {
        id: "created_at",
        label: text.updatedAt,
        accessor: (row) => row.created_at,
        sortable: true,
        width: 180,
        render: (row) => formatDateTime(row.created_at, locale, t.common_not_set),
      },
    ],
    [
      locale,
      quoteDetail?.currency,
      quoteStatusLabel,
      quoteVersionChangeReasonLabel,
      roleLabel,
      t.common_not_set,
      t.contracts_notes,
      t.invoices_paid,
      t.invoices_paid_at,
      t.providers_service_valid_to,
      t.uiText.common_version_prefix,
      t.users_created,
      t.users_role,
      t.users_status,
      text.gross,
      text.lineItemsCount,
      text.updatedAt,
      text.version,
    ],
  );

  return (
    <Sheet
      dirty={quoteStatusDirty || quoteInternalNoteDirty}
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-3xl">
        <AdminSheetScaffold
          icon={FileText}
          title={quoteDetail ? `${quoteDetail.quote_number} / ${quoteDetail.patient_name}` : text.quotesTab}
          description={text.quoteSheetDescription}
        >
          <div className="space-y-4 rounded-xl">
            {acceptedQuoteKeptId && acceptedQuoteKeptId === selectedQuoteId ? (
              <ShellBanner tone="warning" data-testid="quote-accepted-kept-notice">
                {t.revenue_contracts_new_quote_accepted_kept}
              </ShellBanner>
            ) : null}
            {quoteDetailLoading ? (
              <LoadingState label={t.common_loading} />
            ) : quoteDetailError ? (
              <ShellBanner tone="error">{quoteDetailError}</ShellBanner>
            ) : !quoteDetail ? (
              <EmptyState title={t.common_not_set} description={t.contracts_subtitle} />
            ) : (
              <>
                <section className={detailCardClassName}>
                  <div className="flex items-start justify-between gap-4">
                    <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ReceiptText}>{text.basicData}</SectionHeading></h2>
                    <Badge variant="outline" className={cn("rounded-full", quoteStatusClassName(quoteDetail.status))}>
                      {quoteStatusLabel(quoteDetail.status)}
                    </Badge>
                  </div>
                  <div className="space-y-5">
                    <div className="grid gap-x-8 gap-y-1 md:grid-cols-2">
                      <ContractSummaryLine
                        label={quoteDetail.lead_id && !quoteDetail.patient_id ? t.activity_entity_lead : t.contracts_patient}
                        value={subjectReference(quoteDetail) || t.common_not_set}
                      />
                      <ContractSummaryLine label={t.orders_title} value={quoteDetail.order_number} />
                      <ContractSummaryLine
                        label={t.providers_service_valid_to}
                        value={formatDate(quoteDetail.valid_until, locale, t.common_not_set)}
                      />
                      <ContractSummaryLine
                        label={t.invoices_paid_at}
                        value={formatDate(quoteDetail.paid_at, locale, t.common_not_set)}
                      />
                      <ContractSummaryLine label={t.invoices_subtotal} value={<span className="money">{formatCurrency(quoteDetail.total_net, quoteDetail.currency)}</span>} />
                      <ContractSummaryLine label={text.vatTotal} value={<span className="money">{formatCurrency(quoteDetail.total_vat, quoteDetail.currency)}</span>} />
                      <ContractSummaryLine label={text.grossTotal} value={<span className="money">{formatCurrency(quoteDetail.total_gross, quoteDetail.currency)}</span>} />
                      <ContractSummaryLine label={t.invoices_paid} value={<span className="money">{formatCurrency(quoteDetail.paid_amount, quoteDetail.currency)}</span>} />
                      <ContractSummaryLine
                        label={text.snapshotVersion}
                        value={
                          quoteDetail.current_version_number
                            ? `${quoteDetail.current_version_number} / ${quoteDetail.version_count ?? quoteDetail.current_version_number}`
                            : "0"
                        }
                      />
                    </div>
                    <div className="space-y-2.5">
                      <h2 className={tokens.text.sectionTitle}><SectionHeading icon={MessageSquare}>{t.finance_quote_printed_notes}</SectionHeading></h2>
                      <div className="rounded-xl border border-border bg-background/60 p-4 text-sm leading-snug text-muted-foreground">
                        {quoteDetail.notes || t.common_not_set}
                      </div>
                    </div>
                    <InternalNoteEditor
                      value={quoteDetail.internal_note}
                      canEdit={canManageQuote}
                      onDirtyChange={onInternalNoteDirtyChange}
                      testId="quote-internal-note"
                      onSave={async (note) => {
                        await updateQuoteInternalNote(quoteDetail.id, note);
                        onQuotesReload();
                      }}
                    />
                  </div>
                </section>

                <section className={detailCardClassName}>
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={Link2}>{text.linkedData}</SectionHeading></h2>
                  <LinkedRecordLinks records={[
                    ...buildSubjectLinks(quoteDetail, user, t),
                    { label: text.order, detail: quoteDetail.order_number, href: `/orders?order=${quoteDetail.order_id}${quotePatientFilter}`, icon: ClipboardList },
                    { label: text.invoices, href: `/invoices?quote=${quoteDetail.id}&order=${quoteDetail.order_id}${quotePatientFilter}`, icon: ReceiptText },
                    { label: text.documents, href: `/documents?order=${quoteDetail.order_id}${quotePatientFilter}`, icon: FolderOpen },
                  ]} />
                </section>

                <section className={detailCardClassName}>
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={Route}>{text.quoteLifecycle}</SectionHeading></h2>
                  <div className="space-y-4">
                    {quoteStatusError ? <ShellBanner tone="error">{quoteStatusError}</ShellBanner> : null}
                    {quoteSuperseded ? (
                      <ShellBanner tone="warning">
                        {text.supersededBy(quoteDetail.superseded_by_quote_number || t.common_not_set)}
                      </ShellBanner>
                    ) : null}
                    {!quoteSuperseded
                    && (quoteDetail.status === "expired"
                      || (quoteDetail.status !== "accepted"
                        && quoteDetail.status !== "rejected"
                        && quoteValidityPassed(quoteDetail.valid_until, appDateKey()))) ? (
                      <ShellBanner tone="warning">
                        {text.quoteExpired(formatDate(quoteDetail.valid_until, locale, t.common_not_set))}
                      </ShellBanner>
                    ) : null}
                    <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                      <Field label={t.users_status}>
                        <NativeComboboxSelect
                          value={quoteStatusForm.status}
                          disabled={quoteSuperseded || !canManageQuote}
                          onChange={(event) =>
                            onStatusFormChange((current) => ({
                              ...current,
                              status: event.target.value as QuoteStatus,
                            }))
                          }
                          className={selectClassName}
                        >
                          {quoteSuperseded ? (
                            <option value={quoteDetail.status}>{quoteStatusLabel(quoteDetail.status)}</option>
                          ) : null}
                          {selectableQuoteStatuses(
                            quoteDetail.status,
                            quoteDetail.valid_until,
                            appDateKey(),
                          ).map((status) => (
                            <option key={status} value={status}>
                              {quoteStatusLabel(status)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                      <Field label={t.invoices_paid}>
                        <Input
                          type="text"
                          className={shellInputClassName}
                          value={formatCurrency(quoteDetail.paid_amount, quoteDetail.currency)}
                          readOnly
                        />
                      </Field>
                      <Field label={t.invoices_paid_at}>
                        <Input
                          type="text"
                          className={shellInputClassName}
                          value={formatDate(quoteDetail.paid_at, locale, t.common_not_set)}
                          readOnly
                        />
                      </Field>
                      <Field label={t.finance_quote_printed_notes} className="sm:col-span-2 lg:col-span-3">
                        <textarea
                          className={textareaClassName}
                          value={quoteStatusForm.notes}
                          readOnly={quoteSuperseded || !canManageQuote}
                          onChange={(event) =>
                            onStatusFormChange((current) => ({ ...current, notes: event.target.value }))
                          }
                        />
                      </Field>
                    </div>
                    <div className="flex flex-wrap items-center justify-between gap-2 pt-1 pb-[max(0.25rem,var(--safe-area-bottom))]">
                      {(["draft", "rejected", "expired"] as string[]).includes(quoteDetail.status)
                      && !quoteDetail.superseded_quotes?.length ? (
                        <Button
                          type="button"
                          variant="destructive"
                          className="min-h-9 rounded-lg px-3.5 pointer-coarse:min-h-11"
                          onClick={onOpenDeleteConfirm}
                          disabled={quoteDeleteBusy || !canManageQuote}
                        >
                          {quoteDeleteBusy ? <LoaderCircle className="size-4 animate-spin" /> : <Trash2 className="size-4" />}
                          {text.deleteQuote}
                        </Button>
                      ) : <span />}
                      <Button
                        type="button"
                        className="min-h-9 rounded-lg px-3.5 pointer-coarse:min-h-11"
                        onClick={onSaveStatus}
                        disabled={quoteStatusBusy || !canManageQuote || !quoteStatusDirty || quoteSuperseded}
                      >
                        {quoteStatusBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                        {text.saveQuote}
                      </Button>
                    </div>
                  </div>
                </section>

                <section className={detailCardClassName}>
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ListOrdered}>{text.lineItems}</SectionHeading></h2>
                  <div>
                    <DataTableSurface
                      rows={quoteLineItemRows}
                      columns={quoteLineItemColumns}
                      rowId={(row) => row.id}
                      defaultDensity="compact"
                      mobilePrimaryColumnId="description"
                      mobileDetailColumnIds={[
                        "quantity",
                        "unit_price",
                        "discount_percent",
                        "vat_rate",
                        "line_net",
                        "line_vat",
                        "line_gross",
                        "passthrough",
                        "notes",
                      ]}
                      dictionary={t as unknown as Record<string, string>}
                      rowAccent={(row) => (row.is_cost_passthrough ? "bg-amber-500" : null)}
                      emptyState={<EmptyState title={text.noLineItems} description={text.noLineItemsDescription} />}
                    />
                  </div>
                </section>

                <section className={detailCardClassName}>
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={History}>{text.versionHistory}</SectionHeading></h2>
                  <div className="space-y-4">
                    {quoteVersionsError ? <ShellBanner tone="error">{quoteVersionsError}</ShellBanner> : null}
                    <DataTableSurface
                      rows={quoteVersions}
                      columns={quoteVersionColumns}
                      rowId={(row) => row.id}
                      defaultDensity="compact"
                      mobilePrimaryColumnId="version_number"
                      mobileDetailColumnIds={[
                        "status",
                        "total_gross",
                        "paid_amount",
                        "valid_until",
                        "paid_at",
                        "line_item_count",
                        "change_reason",
                        "created_by_name",
                        "created_at",
                      ]}
                      dictionary={t as unknown as Record<string, string>}
                      loading={quoteVersionsLoading}
                      emptyState={<EmptyState title={text.noVersions} description={text.noVersionsDescription} />}
                    />
                  </div>
                </section>
              </>
            )}
          </div>
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}
