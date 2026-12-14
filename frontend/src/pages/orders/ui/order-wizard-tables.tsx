import { memo, useCallback, useMemo, useState, type ReactNode } from "react";
import { ArrowRight, Check, Download, ListOrdered, Trash2, type LucideIcon } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { Field, Section } from "@/components/ui-shell";
import type { Lang } from "@/lib/i18n";
import { formatMoneyLabel, moneyLineAmounts, roundCents } from "@/lib/money";
import { serviceDescriptionItems, serviceDescriptionText } from "@/lib/service-description";
import { listAgencyServicePriceChoices } from "@/pages/contracts/model/contracts-model";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import type { DocumentItem } from "@/pages/documents/model/types";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { PaperSignatureConfirmButton } from "@/pages/documents/ui/paper-signature-confirm";

import { usePositionTaxProfiles } from "../data/use-position-tax-profiles";
import { PASSPORT_REVIEW_LABELS } from "../model/order-document-review";
import { formatIntakeDate, INTAKE_CHECK_LABELS } from "../model/order-intake";
import type { IntakeCheck, IntakeLine } from "../model/order-intake";
import type { ServiceLine } from "../model/order-service-line";
import {
  germanDateLabel,
  money,
  parseServicePriceOptionValue,
  resolveServiceDescriptionItems,
  serviceBillingUnitLabel,
  servicePriceOptionValue,
} from "../model/order-service-presentation";
import { OrderCatalogServicesTable, serviceLineDiscount } from "./order-catalog-services-table";

const TABLE_CLASS = "rounded-none border-0 bg-transparent shadow-none sm:max-h-[420px]";
const DOCUMENTS_ROW_HEIGHT = { compact: 48 };
const CHECKS_ROW_HEIGHT = { compact: 60 };
const documentRowId = (doc: DocumentItem) => doc.id;
const checkRowId = (check: IntakeCheck) => check.key;

export function OrderWizardSection({ icon, title, accessory, children, flush = false }: {
  icon: LucideIcon;
  title: ReactNode;
  accessory?: ReactNode;
  children: ReactNode;
  flush?: boolean;
}) {
  return (
    <section className="min-w-0 rounded-lg border border-border/70 bg-card shadow-sm">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-3 py-2.5">
        <AdminSectionTitle icon={icon}>{title}</AdminSectionTitle>
        {accessory}
      </div>
      <div className={flush ? "min-w-0" : "space-y-3 p-3 sm:p-4"}>{children}</div>
    </section>
  );
}

export const OrderWizardLinesTable = memo(function OrderWizardLinesTable({
  lines,
  catalog,
  effectiveOn,
  dateTo,
  specialties,
  lang,
  busy,
  onChange,
  children,
}: {
  lines: IntakeLine[];
  catalog: AgencyServiceItem[];
  effectiveOn: string | null;
  dateTo: string | null;
  specialties: string[];
  lang: Lang;
  busy: boolean;
  onChange: (lines: IntakeLine[]) => void;
  children?: ReactNode;
}) {
  const tx = useCallback((ru: string, de: string) => (lang === "de" ? de : ru), [lang]);
  const [deleteLine, setDeleteLine] = useState<ServiceLine | null>(null);
  const taxProfiles = usePositionTaxProfiles(lines.length > 0);

  const catalogById = useMemo(
    () => new Map(catalog.map((service) => [service.id, service])),
    [catalog],
  );
  const pickedServiceIds = useMemo(() => {
    const ids = new Set<string>();
    for (const line of lines) {
      if (line.agency_service_id) ids.add(line.agency_service_id);
    }
    return ids;
  }, [lines]);
  const priceChoicesByServiceId = useMemo(
    () =>
      new Map(
        catalog.map((service) => [
          service.id,
          listAgencyServicePriceChoices(service, effectiveOn ?? undefined),
        ]),
      ),
    [catalog, effectiveOn],
  );

  const rows: ServiceLine[] = useMemo(
    () =>
      lines.map((line) => {
        const service = catalogById.get(line.agency_service_id ?? "");
        return {
          id: line.id,
          agencyServiceId: line.agency_service_id,
          agencyServicePriceVersionId: line.agency_service_price_version_id,
          clientReference: null,
          description: line.description,
          catalogDescription: service?.description ?? "",
          catalogDescriptionItems: serviceDescriptionItems(service?.description_items, service?.description),
          catalogUnitLabel: service?.unit_label ?? "",
          currency: "EUR",
          quantity: line.quantity,
          price: line.unit_price,
          vat: line.vat_rate,
          discount: line.discount_percent ?? "",
          taxProfileId: line.tax_profile_id ?? null,
        };
      }),
    [catalogById, lines],
  );

  const totals = useMemo(
    () =>
      rows.reduce(
        (result, line) => {
          const { net, vat, gross } = moneyLineAmounts(
            money(line.quantity),
            money(line.price),
            money(line.vat),
            serviceLineDiscount(line),
          );
          return {
            net: roundCents(result.net + net),
            vat: roundCents(result.vat + vat),
            gross: roundCents(result.gross + gross),
          };
        },
        { net: 0, vat: 0, gross: 0 },
      ),
    [rows],
  );

  const updateLine = useCallback(
    (id: string, patch: Partial<IntakeLine>) => {
      onChange(lines.map((line) => (line.id === id ? { ...line, ...patch } : line)));
    },
    [lines, onChange],
  );

  const describe = useCallback(
    (line: ServiceLine) =>
      serviceDescriptionText(
        resolveServiceDescriptionItems(line.catalogDescriptionItems ?? [], {
          dateFrom: effectiveOn ?? "",
          dateTo: dateTo ?? "",
          specialties,
        }),
      ),
    [dateTo, effectiveOn, specialties],
  );

  const selectedPriceId = useCallback(
    (line: ServiceLine, service: AgencyServiceItem) =>
      line.agencyServicePriceVersionId
      ?? (priceChoicesByServiceId.get(service.id) ?? listAgencyServicePriceChoices(service, effectiveOn ?? undefined)).find(
        (price) => money(price.unit_price) === money(line.price) && money(price.vat_rate) === money(line.vat),
      )?.id
      ?? "",
    [effectiveOn, priceChoicesByServiceId],
  );

  return (
    <Section
      icon={ListOrdered}
      title={tx("Позиции заказа", "Auftragspositionen")}
      className="rounded-xl border border-border/70 bg-card p-4"
      accessory={<Badge variant="secondary">{lines.length}</Badge>}
    >
      {children}
      <Field label={tx("Добавить услугу из каталога", "Leistung aus dem Katalog hinzufügen")}>
        <NativeComboboxSelect
          aria-label={tx("Выбрать услугу из каталога", "Leistung aus dem Katalog auswählen")}
          className="w-full md:max-w-2xl"
          value=""
          hidePlaceholderOption
          disabled={busy}
          onChange={(event) => {
            const selection = parseServicePriceOptionValue(event.target.value);
            const service = catalogById.get(selection?.serviceId ?? "");
            const choices = service ? (priceChoicesByServiceId.get(service.id) ?? []) : [];
            const price = choices.find((item) => item.id === selection?.priceVersionId);
            if (!service || !price || price.currency.toUpperCase() !== "EUR" || pickedServiceIds.has(service.id)) return;
            onChange([
              ...lines,
              {
                id: crypto.randomUUID(),
                description: service.service_name,
                quantity: "1",
                unit_price: String(price.unit_price),
                vat_rate: String(price.vat_rate),
                agency_service_id: service.id,
                agency_service_price_version_id: price.id || null,
              },
            ]);
          }}
        >
          <option value="">{tx("Выберите услугу и цену", "Leistung und Preis auswählen")}</option>
          {catalog.map((service) => {
            const picked = pickedServiceIds.has(service.id);
            const choices = priceChoicesByServiceId.get(service.id) ?? [];
            return (
              <optgroup key={service.id} label={service.service_name} data-variant="pill">
                {choices.map((price) => (
                  <option
                    key={price.id || "catalog"}
                    value={servicePriceOptionValue(service.id, price.id)}
                    data-variant="catalog-price"
                    data-picked={picked}
                    disabled={picked || price.currency.toUpperCase() !== "EUR"}
                  >
                    {formatMoneyLabel(money(price.unit_price), price.currency)} / {serviceBillingUnitLabel(service.unit_label, tx)} · {price.name || germanDateLabel(price.valid_from)}{price.is_effective ? ` · ${tx("Рекомендуемая", "Empfohlen")}` : ""}
                  </option>
                ))}
              </optgroup>
            );
          })}
        </NativeComboboxSelect>
      </Field>
      {lines.length ? (
        <OrderCatalogServicesTable
          lines={rows}
          catalogById={catalogById}
          effectiveOn={effectiveOn ?? undefined}
          lang={lang}
          tx={tx}
          disabled={busy}
          totals={totals}
          describe={describe}
          selectedPriceId={selectedPriceId}
          onQuantityChange={(line, quantity) => updateLine(line.id, { quantity })}
          onDiscountChange={(line, discount) => updateLine(line.id, { discount_percent: discount })}
          taxProfiles={taxProfiles}
          onTaxProfileChange={(line, profile) => {
            const service = catalogById.get(line.agencyServiceId ?? "");
            const choices = service ? (priceChoicesByServiceId.get(service.id) ?? []) : [];
            const price = choices.find((item) => item.id === (line.agencyServicePriceVersionId ?? ""));
            updateLine(
              line.id,
              profile
                ? { tax_profile_id: profile.id, vat_rate: String(Number(profile.vat_rate)) }
                : { tax_profile_id: null, ...(price ? { vat_rate: String(price.vat_rate) } : {}) },
            );
          }}
          onPriceChange={(line, service, priceId) => {
            const choices = priceChoicesByServiceId.get(service.id) ?? listAgencyServicePriceChoices(service, effectiveOn ?? undefined);
            const price = choices.find((item) => item.id === priceId);
            if (price && price.currency.toUpperCase() === "EUR") {
              updateLine(line.id, {
                agency_service_price_version_id: price.id || null,
                unit_price: String(price.unit_price),
                vat_rate: String(price.vat_rate),
              });
            }
          }}
          onDelete={setDeleteLine}
        />
      ) : (
        <p className="py-3 text-xs text-muted-foreground">
          {tx("Услуги из каталога не выбраны", "Keine Katalogleistungen ausgewählt")}
        </p>
      )}
      {deleteLine ? (
        <Dialog open onOpenChange={(open) => { if (!open) setDeleteLine(null); }}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle><SectionHeading icon={Trash2}>{tx("Удалить услугу?", "Leistung entfernen?")}</SectionHeading></DialogTitle>
              <DialogDescription>{deleteLine.description}</DialogDescription>
            </DialogHeader>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setDeleteLine(null)}>
                {tx("Отмена", "Abbrechen")}
              </Button>
              <Button
                type="button"
                variant="destructive"
                disabled={busy}
                onClick={() => {
                  onChange(lines.filter((line) => line.id !== deleteLine.id));
                  setDeleteLine(null);
                }}
              >
                {tx("Удалить", "Entfernen")}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
    </Section>
  );
});

export const OrderWizardDocumentsTable = memo(function OrderWizardDocumentsTable({
  documents,
  currentIds,
  lang,
  busy,
  documentTitle,
  onDownload,
  onSigned,
  onReview,
}: {
  documents: DocumentItem[];
  currentIds: string[];
  lang: Lang;
  busy: boolean;
  documentTitle: (doc: DocumentItem) => string;
  onDownload: (doc: DocumentItem) => void;
  onSigned: (doc: DocumentItem) => void;
  onReview: () => void;
}) {
  const tx = useCallback((ru: string, de: string) => (lang === "de" ? de : ru), [lang]);
  const currentIdSet = useMemo(() => new Set(currentIds), [currentIds]);

  const columns: ColumnDef<DocumentItem>[] = useMemo(
    () => [
      {
        id: "name",
        label: tx("Документ", "Dokument"),
        accessor: documentTitle,
        minWidth: 250,
        render: (doc) => (
          <span className="block min-w-0 truncate font-medium" title={documentTitle(doc)}>
            {documentTitle(doc)}
          </span>
        ),
      },
      {
        id: "status",
        label: tx("Статус", "Status"),
        accessor: (doc) => doc.signed_at,
        minWidth: 270,
        render: (doc) => {
          const isCurrent = currentIdSet.has(doc.id);
          return (
            <Badge
              variant="outline"
              className={`h-auto min-h-5 max-w-full whitespace-normal! text-[11px] leading-4 ${isCurrent && doc.signed_at ? "border-emerald-200 bg-emerald-50 text-emerald-700" : "border-amber-200 bg-amber-50 text-amber-800"}`}
            >
              {!isCurrent
                ? tx("Нужна новая версия", "Neue Version erforderlich")
                : doc.signed_at
                  ? tx("Подписано", "Unterschrieben")
                  : tx("Ожидает подписи / ознакомления", "Unterschrift / Kenntnisnahme ausstehend")}
            </Badge>
          );
        },
      },
      {
        id: "signed",
        label: tx("Дата подписи", "Unterschrieben am"),
        accessor: (doc) => doc.signed_at,
        width: 145,
        render: (doc) => <span className="font-mono tabular-nums">{formatIntakeDate(doc.signed_at)}</span>,
      },
    ],
    [currentIdSet, documentTitle, tx],
  );

  const renderRowActions = useCallback(
    (doc: DocumentItem) => {
      const isCurrent = currentIdSet.has(doc.id);
      return (
        <div className="flex flex-wrap items-center justify-end gap-1">
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={busy}
            aria-label={`${tx("Скачать PDF", "PDF herunterladen")}: ${documentTitle(doc)}`}
            onClick={() => onDownload(doc)}
          >
            <Download className="size-3.5" />PDF
          </Button>
          <DocumentSignatureAction
            iconOnly
            documentId={doc.id}
            title={doc.auto_name}
            disabled={busy || !isCurrent}
            onDone={onReview}
          />
          {!doc.signed_at && isCurrent ? (
            <PaperSignatureConfirmButton
              documentId={doc.id}
              title={documentTitle(doc)}
              lang={lang}
              size="sm"
              disabled={busy}
              label={tx("Подписано на бумаге", "Auf Papier unterschrieben")}
              onDone={() => onSigned(doc)}
            />
          ) : null}
        </div>
      );
    },
    [busy, currentIdSet, documentTitle, lang, onDownload, onReview, onSigned, tx],
  );

  return (
    <DataTable
      rows={documents}
      columns={columns}
      rowId={documentRowId}
      density="compact"
      rowHeightOverrides={DOCUMENTS_ROW_HEIGHT}
      mobilePrimaryColumnId="name"
      className={TABLE_CLASS}
      rowActionsWidth={340}
      rowActions={renderRowActions}
      emptyState={
        <p className="px-4 py-8 text-center text-xs text-muted-foreground">
          {tx("Документы ещё не созданы. Выберите документ для подготовки.", "Noch keine Dokumente erstellt. Wählen Sie ein Dokument zur Erstellung aus.")}
        </p>
      }
    />
  );
});

export const OrderWizardChecksTable = memo(function OrderWizardChecksTable({
  checks,
  lang,
  busy,
  onStepChange,
}: {
  checks: IntakeCheck[];
  lang: Lang;
  busy: boolean;
  onStepChange: (step: number) => void;
}) {
  const tx = useCallback((ru: string, de: string) => (lang === "de" ? de : ru), [lang]);
  const label = useCallback(
    (check: IntakeCheck) => INTAKE_CHECK_LABELS[check.key]?.[lang === "de" ? 1 : 0] ?? check.key,
    [lang],
  );

  const columns: ColumnDef<IntakeCheck>[] = useMemo(
    () => [
      {
        id: "check",
        label: tx("Проверка", "Prüfung"),
        accessor: label,
        minWidth: 360,
        render: (check) => (
          <div>
            <span>{label(check)}</span>
            {check.key === "passport" && check.reason ? (
              <p className="mt-1 text-[11px] text-muted-foreground">
                {PASSPORT_REVIEW_LABELS[check.reason]?.[lang === "de" ? 1 : 0]}
                {check.expiry ? ` · ${formatIntakeDate(check.expiry)}` : ""}
              </p>
            ) : null}
          </div>
        ),
      },
      {
        id: "status",
        label: tx("Статус", "Status"),
        accessor: (check) => check.status,
        width: 185,
        render: (check) => (
          <Badge
            variant="outline"
            className={check.status === "passed" ? "border-emerald-200 bg-emerald-50 text-emerald-700" : "border-amber-200 bg-amber-50 text-amber-800"}
          >
            {check.status === "passed" ? <><Check />{tx("Готово", "Erledigt")}</> : check.status === "warning" ? tx("Внимание", "Hinweis") : tx("Нужно завершить", "Offen")}
          </Badge>
        ),
      },
    ],
    [label, lang, tx],
  );

  const handleRowClick = useCallback(
    (check: IntakeCheck) => onStepChange(check.step),
    [onStepChange],
  );

  const renderRowActions = useCallback(
    (check: IntakeCheck) => (
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        disabled={busy}
        aria-label={`${tx("Открыть этап", "Schritt öffnen")}: ${label(check)}`}
        onClick={() => onStepChange(check.step)}
      >
        <ArrowRight className="size-3.5" />
      </Button>
    ),
    [busy, label, onStepChange, tx],
  );

  return (
    <DataTable
      rows={checks}
      columns={columns}
      rowId={checkRowId}
      density="compact"
      rowHeightOverrides={CHECKS_ROW_HEIGHT}
      mobilePrimaryColumnId="check"
      className="sm:max-h-[480px]"
      onRowClick={busy ? undefined : handleRowClick}
      rowActions={renderRowActions}
    />
  );
});
