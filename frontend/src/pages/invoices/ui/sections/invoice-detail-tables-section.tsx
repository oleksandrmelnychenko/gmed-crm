import {
  BellRing,
  CircleAlert,
  Download,
  FileText,
  Files,
  ListOrdered,
} from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { Banner as ShellBanner, StatusBadge } from "@/components/ui-shell";
import { agencyServiceNameLabel, agencyServiceUnitShortCount } from "@/lib/agency-service-labels";
import { useLang, type TranslationKey } from "@/lib/i18n";
import { byServiceDay } from "@/lib/service-day-order";
import { dunningLevelTone } from "../../appearance/status-appearance";
import { formatQuantity } from "../../model/final-invoice";
import {
  automaticDunningNote,
  dunningDeadlineHint,
} from "../../model/invoice-dunning";
import {
  dunningLetterFileName,
  formatDate,
  formatDateTime,
} from "../../model/invoice-model";
import {
  getDunningLevelLabel,
  getTaxProfileLabel,
  getVatSourceLabel,
  type InvoicesPageText,
} from "../../model/invoices-page-helpers";
import type { DunningEvent, InvoiceItem, InvoiceLineItem } from "../../model/types";
import { DunningBlockPanel, StornoDocumentCard } from "../invoice-corrections-panel";
import { InvoiceLineComment } from "../invoice-line-comment";
import { ServiceDay } from "../service-day";
import { downloadDunningLetter } from "../shared/invoice-downloads";
import { EmptyState, SectionCard } from "../shared/invoices-primitives";

type PositionRow = { line: InvoiceLineItem; index: number; position: number };

export type InvoiceDetailTablesSectionProps = {
  detail: InvoiceItem;
  dunningEvents: DunningEvent[];
  canManage: boolean;
  dunningBlockKey: TranslationKey | null;
  dunningError: string | null;
  dunningDialogOpen: boolean;
  dunningDeadline: string | null;
  canOverrideDunningDeadline: boolean;
  canCreateDunning: boolean;
  dunningActionLabel: string;
  lineCommentsEditable: boolean;
  text: InvoicesPageText;
  locale: string;
  formatMoney: (value: unknown, currency?: string) => string;
  onReload: () => void;
  onDunningError: (message: string | null) => void;
  onOpenDunningDialog: () => void;
  onSaveLineComment: (lineIndex: number, comment: string) => Promise<void>;
};

export function InvoiceDetailTablesSection({
  detail,
  dunningEvents,
  canManage,
  dunningBlockKey,
  dunningError,
  dunningDialogOpen,
  dunningDeadline,
  canOverrideDunningDeadline,
  canCreateDunning,
  dunningActionLabel,
  lineCommentsEditable,
  text,
  locale,
  formatMoney,
  onReload,
  onDunningError,
  onOpenDunningDialog,
  onSaveLineComment,
}: InvoiceDetailTablesSectionProps) {
  const { t, lang } = useLang();
  const dunningLevelLabel = (level: string) => getDunningLevelLabel(level, t);
  const vatSourceLabel = (source: string | null | undefined) => getVatSourceLabel(source, t, lang);
  const taxProfileLabel = (
    name: string | null | undefined,
    key: string | null | undefined,
    source: string | null | undefined,
  ) => getTaxProfileLabel(name, key, source, t, lang, text.vatSource);

  return (
    <>
      <StornoDocumentCard key={`storno-${detail.id}`} invoice={detail} />
      <DunningBlockPanel
        key={`dunning-${detail.id}`}
        invoice={detail}
        canManage={canManage}
        onChanged={onReload}
      />
      {dunningBlockKey && dunningBlockKey !== "invoices_workspace_dunning_not_sent" ? (
        <StatusChip id="invoice-dunning-block-reason" role="status" tone="warning" className="w-fit">
          <CircleAlert aria-hidden="true" className="size-3.5" />
          {t[dunningBlockKey]}
        </StatusChip>
      ) : null}
      {dunningError && !dunningDialogOpen ? (
        <ShellBanner tone="error">{dunningError}</ShellBanner>
      ) : null}
      {canManage && dunningDeadline && !dunningBlockKey ? (
        <p id="invoice-dunning-deadline" className="text-sm text-muted-foreground">
          {dunningDeadlineHint(dunningDeadline, lang, canOverrideDunningDeadline)}
        </p>
      ) : null}
      <DataTableSurface
        rows={dunningEvents}
        columns={
          [
            {
              id: "level",
              label: text.dunningTitle,
              accessor: (event) => dunningLevelLabel(event.level),
              sortable: true,
              required: true,
              width: 190,
              render: (event) => (
                <StatusBadge tone={dunningLevelTone(event.level)}>
                  {dunningLevelLabel(event.level)}
                </StatusBadge>
              ),
            },
            {
              id: "sent_at",
              label: t.appointments_date,
              accessor: (event) => event.sent_at ?? "",
              filterType: "date",
              sortable: true,
              width: 170,
              render: (event) => (
                <span className="whitespace-nowrap font-mono text-xs tabular-nums text-foreground">
                  {formatDateTime(event.sent_at, locale, t.common_not_set)}
                </span>
              ),
            },
            {
              id: "payment_due_date",
              label: t.revenue_invoices_dunning_new_deadline,
              accessor: (event) => event.payment_due_date ?? "",
              filterType: "date",
              sortable: true,
              width: 150,
              render: (event) => (
                <span className="whitespace-nowrap font-mono text-xs tabular-nums text-foreground">
                  {formatDate(event.payment_due_date, locale, t.common_not_set)}
                </span>
              ),
            },
            {
              id: "letter",
              label: t.revenue_invoices_dunning_letter,
              accessor: (event) => dunningLetterFileName(event, detail?.invoice_number),
              width: 170,
              render: (event) => (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-7 gap-1.5 rounded-lg text-xs"
                  title={dunningLetterFileName(event, detail?.invoice_number)}
                  onClick={() => {
                    void downloadDunningLetter(
                      detail.id,
                      event.id,
                      dunningLetterFileName(event, detail.invoice_number),
                    ).catch((error) =>
                      onDunningError(
                        error instanceof Error ? error.message : text.pdfDownloadError,
                      ),
                    );
                  }}
                >
                  <Download className="size-3.5" />
                  {t.revenue_invoices_dunning_letter_download}
                </Button>
              ),
            },
            {
              id: "balance_due",
              label: text.dunningBalanceDue,
              accessor: (event) => Number(event.balance_due),
              sortable: true,
              width: 140,
              render: (event) => (
                <span className="block text-right font-mono text-xs font-semibold tabular-nums text-foreground">
                  {formatMoney(event.balance_due, detail?.currency)}
                </span>
              ),
            },
            {
              id: "responsible",
              label: text.dunningResponsible,
              accessor: (event) =>
                event.automatic ? text.system : event.created_by_name ?? text.system,
              sortable: true,
              width: 200,
              render: (event) => (
                <span className="block truncate font-mono text-xs text-foreground">
                  {event.automatic ? text.system : event.created_by_name ?? text.system}
                </span>
              ),
            },
            {
              id: "note",
              label: text.dunningNote,
              accessor: (event) =>
                event.automatic ? automaticDunningNote(event.level, lang) : event.note ?? "",
              searchable: true,
              width: 320,
              render: (event) => {
                const note = event.automatic
                  ? automaticDunningNote(event.level, lang)
                  : event.note?.trim();
                return (
                  <span className="block truncate text-xs text-foreground" title={note || undefined}>
                    {note || t.common_not_set}
                  </span>
                );
              },
            },
          ] satisfies ColumnDef<DunningEvent>[]
        }
        rowId={(event) => event.id}
        dictionary={t as unknown as Record<string, string>}
        emptyState={
          <div className="px-4 py-6 text-center text-sm text-muted-foreground">
            {text.noDunningEvents}
          </div>
        }
        toolbarStart={
          <>
            <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={BellRing}>{text.dunningTitle}</SectionHeading>
            </span>
            {detail.status === "draft" || detail.status === "cancelled" ? null : (
              <Button
                type="button"
                size="sm"
                className="h-8 shrink-0 self-center rounded-lg"
                onClick={onOpenDunningDialog}
                disabled={!canCreateDunning}
                title={dunningBlockKey ? t[dunningBlockKey] : undefined}
                aria-describedby={
                  dunningBlockKey && dunningBlockKey !== "invoices_workspace_dunning_not_sent"
                    ? "invoice-dunning-block-reason"
                    : dunningDeadline
                      ? "invoice-dunning-deadline"
                      : undefined
                }
              >
                {dunningActionLabel}
              </Button>
            )}
            <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
          </>
        }
      />

      {!detail.line_items || detail.line_items.length === 0 ? (
        <SectionCard icon={ListOrdered} title={text.lineItems}>
          <EmptyState title={text.noLineItems} description={text.noLineItemsDescription} />
        </SectionCard>
      ) : (
        <DataTableSurface
          rows={byServiceDay(
            // `index` addresses the stored position (remarks), `position` is its printed place.
            detail.line_items.map((line, index) => ({ line, index })),
            (row) => row.line,
          ).map((row, place) => ({ ...row, position: place + 1 }))}
          rowHeightOverrides={{
            comfortable: lineCommentsEditable
              ? 108
              : detail.line_items.some((line) => line.comment?.trim())
                ? 104
                : 72,
          }}
          mobilePrimaryColumnId="description"
          mobileDetailColumnIds={[
            "quantity",
            "unit_price",
            "vat_source",
            "vat_rate",
            "net",
            "vat",
            "gross",
          ]}
          columns={
            [
              {
                id: "num",
                label: "#",
                accessor: (row) => row.position,
                sortable: true,
                required: true,
                width: 56,
                cellClassName: "h-full py-2",
                render: (row) => (
                  <span className="font-mono text-xs font-semibold tabular-nums text-muted-foreground">
                    {row.position}
                  </span>
                ),
              },
              ...(detail.line_items.some((line) => line.service_date)
                ? [
                    {
                      id: "service_date",
                      label: lang === "de" ? "Datum" : "Дата",
                      accessor: (row: PositionRow) =>
                        row.line.service_date ?? "",
                      sortable: true,
                      width: detail.line_items.some((line) => line.service_date_to) ? 216 : 132,
                      cellClassName: "h-full py-2",
                      render: (row: PositionRow) => (
                        <ServiceDay date={row.line.service_date} until={row.line.service_date_to} />
                      ),
                    },
                  ]
                : []),
              {
                id: "description",
                label: text.lineItems,
                accessor: (row) => agencyServiceNameLabel(undefined, row.line.description, t),
                sortable: true,
                searchable: true,
                required: true,
                minWidth: 320,
                cellClassName: "h-full py-2",
                render: (row) => {
                  const lineDescription = agencyServiceNameLabel(
                    undefined,
                    row.line.description,
                    t,
                  );
                  return (
                    <div className="min-w-0 w-full space-y-1">
                      <span
                        className="line-clamp-2 break-words text-xs font-medium leading-4 text-foreground"
                        title={lineDescription}
                      >
                        {lineDescription}
                      </span>
                      {row.line.is_cost_passthrough ? (
                        <span
                          className="inline-block max-w-full truncate rounded-full border border-amber-200 bg-amber-50 px-2 text-[10px] font-medium leading-4 text-amber-700"
                          title={t.orders_cost_pass_through_badge}
                        >
                          {t.orders_cost_pass_through_badge}
                        </span>
                      ) : null}
                      <InvoiceLineComment
                        comment={row.line.comment}
                        editable={lineCommentsEditable}
                        label={`${lang === "de" ? "Anmerkung zur Position" : "Примечание к позиции"}: ${lineDescription}`}
                        placeholder={
                          lang === "de" ? "Anmerkung auf der Rechnung" : "Примечание в счёте"
                        }
                        onSave={(comment) => onSaveLineComment(row.index, comment)}
                      />
                    </div>
                  );
                },
              },
              {
                id: "quantity",
                label: t.invoices_workspace_quantity,
                accessor: (row) => Number(row.line.quantity),
                filterType: "number",
                sortable: true,
                width: 96,
                align: "right",
                cellClassName: "h-full py-2",
                render: (row) => (
                  <span className="whitespace-nowrap font-mono text-xs leading-4 tabular-nums text-foreground">
                    {Number.isFinite(Number(row.line.quantity)) &&
                    String(row.line.quantity ?? "").trim() !== ""
                      ? agencyServiceUnitShortCount(
                          formatQuantity(Number(row.line.quantity)),
                          row.line.unit,
                          t,
                          lang,
                        )
                      : "—"}
                  </span>
                ),
              },
              {
                id: "unit_price",
                label: t.invoices_workspace_unit_price,
                accessor: (row) => Number(row.line.unit_price),
                filterType: "number",
                sortable: true,
                width: 120,
                align: "right",
                cellClassName: "h-full py-2",
                render: (row) => (
                  <span className="whitespace-nowrap text-right font-mono text-xs leading-4 tabular-nums text-foreground">
                    {formatMoney(row.line.unit_price, detail?.currency)}
                  </span>
                ),
              },
              {
                id: "vat_source",
                label: text.vatSource,
                accessor: (row) =>
                  taxProfileLabel(
                    row.line.tax_profile_name,
                    row.line.tax_profile_key,
                    row.line.vat_source,
                  ),
                filterType: "text",
                sortable: true,
                searchable: true,
                width: 192,
                cellClassName: "h-full py-2",
                render: (row) => (
                  <div
                    className="min-w-0 w-full"
                    title={[
                      row.line.vat_source ? vatSourceLabel(row.line.vat_source) : null,
                      taxProfileLabel(
                        row.line.tax_profile_name,
                        row.line.tax_profile_key,
                        row.line.vat_source,
                      ),
                      row.line.vat_rate && Number.isFinite(Number(row.line.vat_rate))
                        ? `${String(Number(row.line.vat_rate)).replace(".", ",")} %`
                        : null,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  >
                    <StatusBadge tone="brand" className="max-w-full normal-case tracking-normal">
                      <span className="truncate">
                        {taxProfileLabel(
                          row.line.tax_profile_name,
                          row.line.tax_profile_key,
                          row.line.vat_source,
                        )}
                      </span>
                    </StatusBadge>
                  </div>
                ),
              },
              {
                id: "vat_rate",
                label: `${t.invoices_vat} %`,
                accessor: (row) => Number(row.line.vat_rate),
                filterType: "number",
                sortable: true,
                width: 80,
                align: "right",
                cellClassName: "h-full py-2",
                render: (row) => (
                  <span className="whitespace-nowrap font-mono text-xs leading-4 tabular-nums text-foreground">
                    {row.line.vat_rate === null ||
                    row.line.vat_rate === undefined ||
                    String(row.line.vat_rate).trim() === ""
                      ? "—"
                      : `${row.line.vat_rate}%`}
                  </span>
                ),
              },
              {
                id: "net",
                label: text.net,
                accessor: (row) => Number(row.line.line_net),
                filterType: "number",
                sortable: true,
                width: 120,
                align: "right",
                cellClassName: "h-full py-2",
                render: (row) => (
                  <span className="whitespace-nowrap text-right font-mono text-xs leading-4 tabular-nums text-foreground">
                    {formatMoney(row.line.line_net, detail?.currency)}
                  </span>
                ),
              },
              {
                id: "vat",
                label: t.invoices_vat,
                accessor: (row) => Number(row.line.line_vat),
                filterType: "number",
                sortable: true,
                width: 120,
                align: "right",
                cellClassName: "h-full py-2",
                render: (row) => (
                  <span className="whitespace-nowrap text-right font-mono text-xs leading-4 tabular-nums text-foreground">
                    {formatMoney(row.line.line_vat, detail?.currency)}
                  </span>
                ),
              },
              {
                id: "gross",
                label: text.gross,
                accessor: (row) => Number(row.line.line_gross),
                filterType: "number",
                sortable: true,
                width: 128,
                align: "right",
                cellClassName: "h-full py-2",
                render: (row) => (
                  <span className="whitespace-nowrap text-right font-mono text-xs font-semibold leading-4 tabular-nums text-foreground">
                    {formatMoney(row.line.line_gross, detail?.currency)}
                  </span>
                ),
              },
            ] satisfies ColumnDef<PositionRow>[]
          }
          rowId={(row) => String(row.index)}
          dictionary={t as unknown as Record<string, string>}
          toolbarStart={
            <>
              <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                <SectionHeading icon={ListOrdered}>{text.lineItems}</SectionHeading>
              </span>
              <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
            </>
          }
        />
      )}

      <DataTableSurface
        rows={detail.supporting_documents ?? []}
        columns={
          [
            {
              id: "name",
              label: t.users_name,
              accessor: (document) =>
                document.auto_name || document.original_filename || document.id,
              sortable: true,
              searchable: true,
              required: true,
              width: 300,
              render: (document) => (
                <span className="flex min-w-0 items-center gap-2">
                  <FileText className="size-3.5 shrink-0 text-orange-600" />
                  <span className="truncate font-mono text-xs font-medium text-foreground">
                    {document.auto_name || document.original_filename || document.id}
                  </span>
                </span>
              ),
            },
            {
              id: "art",
              label: t.providers_type,
              accessor: (document) => document.art ?? "",
              sortable: true,
              width: 170,
              render: (document) =>
                document.art ? (
                  <span className="inline-flex rounded-full border border-border/60 bg-muted/25 px-2 py-0.5 font-mono text-[10px] font-medium text-foreground">
                    {document.art}
                  </span>
                ) : (
                  <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
                ),
            },
            {
              id: "category",
              label: t.documents_category,
              accessor: (document) => document.category ?? "",
              sortable: true,
              width: 180,
              render: (document) =>
                document.category ? (
                  <span className="inline-flex rounded-full border border-sky-200 bg-sky-50 px-2 py-0.5 font-mono text-[10px] font-medium text-sky-700">
                    {document.category}
                  </span>
                ) : (
                  <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
                ),
            },
            {
              id: "file",
              label: text.linkedOrderDocument,
              accessor: (document) => document.original_filename ?? "",
              searchable: true,
              width: 280,
              render: (document) => (
                <span
                  className="block truncate font-mono text-xs text-foreground"
                  title={document.original_filename ?? undefined}
                >
                  {document.original_filename || text.linkedOrderDocument}
                </span>
              ),
            },
          ] satisfies ColumnDef<NonNullable<InvoiceItem["supporting_documents"]>[number]>[]
        }
        rowId={(document) => document.id}
        dictionary={t as unknown as Record<string, string>}
        onRowClick={
          detail.patient_id
            ? () =>
                window.open(
                  detail.order_id
                    ? `/documents?order=${detail.order_id}&patient=${detail.patient_id}`
                    : `/documents?patient=${detail.patient_id}`,
                  "_blank",
                  "noopener,noreferrer",
                )
            : undefined
        }
        emptyState={
          <div className="px-4 py-6 text-center text-sm text-muted-foreground">
            {text.noSupportingDocuments}
          </div>
        }
        toolbarStart={
          <>
            <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={Files}>{text.supportingDocuments}</SectionHeading>
            </span>
            <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
          </>
        }
      />
    </>
  );
}
