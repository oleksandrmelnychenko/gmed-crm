import { memo, useCallback, useMemo, useState } from "react";
import { ArrowRight, CalendarClock, ClipboardList, FileSpreadsheet, LoaderCircle, ReceiptText, Trash2 } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { SectionHeading } from "@/components/ui/section-heading";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { TabsContent } from "@/components/ui/tabs";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import {
  EmptyCell,
  TabLoader,
} from "@/components/ui-shell";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { hasCapability } from "@/lib/permissions";
import { cn } from "@/lib/utils";

import { discardOrderDraft } from "../../data/repeat-intakes-api";
import { runWithFinally } from "../../model/async-task";
import type { OrderItem } from "../../model/detail-tab-types";

const ORDER_TAB_LABELS = {
  period: { de: "Zeitraum", ru: "Период" },
} as const;

const ORDER_METADATA_LINE_RE = /^[^:]{1,40}:/;
const ORDER_PHASE_STEPS = ["discovery", "intake", "execution", "closure", "followup"] as const;
const ORDER_PHASE_INDEX = new Map<string, number>(
  ORDER_PHASE_STEPS.map((step, index) => [step, index]),
);

function extractOrderConcern(needsDescription: string | null | undefined): string {
  if (!needsDescription) return "";
  const lines = needsDescription.split("\n");
  let firstLine = "";
  for (const rawLine of lines) {
    const trimmed = rawLine.trim();
    if (!trimmed) continue;
    if (!firstLine) firstLine = trimmed;
    if (!ORDER_METADATA_LINE_RE.test(trimmed)) return trimmed;
  }
  return firstLine;
}

function orderAmount(item: OrderItem) {
  const raw = item.total_actual ?? item.total_estimated;
  if (raw == null || raw === "") return null;
  const value = Number(raw);
  if (!Number.isFinite(value)) return null;
  return formatMoneyAmount(value, item.currency || "EUR");
}

type PatientOrdersDictionary = {
  orders_title: string;
};

type PatientOrdersTabProps = {
  canCreateOrders?: boolean;
  emptyLabel: string;
  formatDate: (value?: string | null, fallback?: string) => string;
  onDraftDeleted: () => void;
  onOpenOrder: (orderId: string) => void;
  orderPhaseLabel: (value: string) => string;
  orders: OrderItem[];
  patientId?: string;
  statusColors: Record<string, string>;
  statusLabel: (status: string) => string;
  t: PatientOrdersDictionary;
  tabLoading: boolean;
};

export const PatientOrdersTab = memo(function PatientOrdersTab({
  canCreateOrders,
  emptyLabel,
  formatDate,
  onDraftDeleted,
  onOpenOrder,
  orderPhaseLabel,
  orders,
  patientId,
  statusColors,
  statusLabel,
  tabLoading,
}: PatientOrdersTabProps) {
  const { user } = useAuth();
  const { t: dict, lang } = useLang();
  const canDeleteDraft = canCreateOrders ?? hasCapability(user, "orders.edit");
  const labelLang = lang === "de" ? "de" : "ru";
  const orderNumberLabel = dict.uiText["orders_auftrag"] ?? "orders_auftrag";
  const [deleteTarget, setDeleteTarget] = useState<OrderItem | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState("");

  async function deleteDraft() {
    if (!canDeleteDraft || !deleteTarget) return;
    setDeleteBusy(true);
    setDeleteError("");
    await runWithFinally(
      async () => {
        try {
          await discardOrderDraft(deleteTarget.id, deleteTarget.repeat_lead_id);
          setDeleteTarget(null);
          onDraftDeleted();
        } catch (error) {
          setDeleteError(error instanceof Error ? error.message : String(error));
        }
      },
      () => {
        setDeleteBusy(false);
      },
    );
  }
  const allColumns = useMemo<ColumnDef<OrderItem>[]>(
    () => [
      {
        id: "order_number",
        label: orderNumberLabel,
        accessor: (item) => item.order_number,
        sortable: true,
        searchable: true,
        required: true,
        width: 180,
        render: (item) => (
          <span className="font-mono text-xs tracking-[0.12em] text-foreground">
            {item.order_number}
          </span>
        ),
      },
      {
        id: "needs",
        label: dict.leads_needs,
        accessor: (item) => item.needs_description ?? "",
        searchable: true,
        width: 520,
        render: (item) => {
          const concern = extractOrderConcern(item.needs_description);
          return (
            <span
              className="block truncate text-xs text-foreground"
              title={item.needs_description ?? undefined}
            >
              {concern || dict.common_not_set}
            </span>
          );
        },
      },
      {
        id: "phase",
        label: dict.orders_phase,
        accessor: (item) => orderPhaseLabel(item.phase),
        sortable: true,
        width: 170,
        render: (item) => (
          <Badge variant="outline" className="rounded-full font-mono text-[10px]">
            {orderPhaseLabel(item.phase)}
          </Badge>
        ),
      },
      {
        id: "status",
        label: dict.users_status,
        accessor: (item) => item.intake_state === "draft" && item.status !== "cancelled" ? (labelLang === "de" ? "Entwurf" : "Черновик") : statusLabel(item.status),
        sortable: true,
        width: 150,
        render: (item) => (
          <Badge
            variant="outline"
            className={cn("rounded-full font-mono text-[10px]", statusColors[item.status] ?? "")}
          >
            {item.intake_state === "draft" && item.status !== "cancelled" ? (labelLang === "de" ? "Entwurf · Fortsetzen" : "Черновик · Продолжить") : statusLabel(item.status)}
          </Badge>
        ),
      },
      {
        id: "amount",
        label: dict.invoices_amount,
        accessor: (item) => Number(item.total_actual ?? item.total_estimated ?? 0),
        sortable: true,
        filterType: "number",
        width: 130,
        render: (item) => {
          const amount = orderAmount(item);
          return amount ? (
            <span className="block text-right font-mono text-xs tabular-nums text-foreground">
              {amount}
            </span>
          ) : (
            <span className="block text-right text-xs text-muted-foreground">
              {dict.common_not_set}
            </span>
          );
        },
      },
      {
        id: "period",
        label: ORDER_TAB_LABELS.period[labelLang],
        accessor: (item) => item.date_from ?? "",
        sortable: true,
        filterType: "date",
        width: 190,
        render: (item) => {
          const period = [
            item.date_from ? formatDate(item.date_from) : "",
            item.date_to ? formatDate(item.date_to) : "",
          ]
            .filter(Boolean)
            .join(" – ");
          return period ? (
            <span className="font-mono text-xs tabular-nums text-foreground">{period}</span>
          ) : (
            <span className="text-xs text-muted-foreground">{dict.common_not_set}</span>
          );
        },
      },
      {
        id: "signed",
        label: dict.contracts_signed_at,
        accessor: (item) => item.signed_at ?? "",
        sortable: true,
        filterType: "date",
        width: 150,
        render: (item) =>
          item.signed_at ? (
            <span className="font-mono text-xs tabular-nums text-foreground">
              {formatDate(item.signed_at)}
            </span>
          ) : item.signed_patient || item.signed_agency ? (
            <Badge variant="outline" className="rounded-full font-mono text-[10px]">
              {item.signed_patient ? "P✓" : "P—"} · {item.signed_agency ? "A✓" : "A—"}
            </Badge>
          ) : (
            <span className="text-xs text-muted-foreground">{dict.common_not_set}</span>
          ),
      },
      {
        id: "created_at",
        label: dict.users_created,
        accessor: (item) => item.created_at,
        sortable: true,
        filterType: "date",
        width: 150,
        render: (item) => (
          <span className="font-mono text-xs tabular-nums text-foreground">
            {formatDate(item.created_at)}
          </span>
        ),
      },
    ],
    [dict, formatDate, labelLang, orderNumberLabel, orderPhaseLabel, statusColors, statusLabel],
  );
  const { readsOrderPart, activeOrders, ordersPagination } = useMemo(() => {
    let hasReadScope = false;
    const active: OrderItem[] = [];
    const ids: string[] = [];
    for (const item of orders) {
      ids.push(item.id);
      if (item.read_scope) hasReadScope = true;
      if (
        item.status === "active" ||
        item.status === "paused" ||
        (item.intake_state === "draft" && item.status !== "cancelled")
      ) {
        active.push(item);
      }
    }
    return {
      readsOrderPart: hasReadScope,
      activeOrders: active,
      ordersPagination: { pageSize: 50, resetKey: ids.join(":") },
    };
  }, [orders]);

  const visibleColumns = useMemo(
    () =>
      readsOrderPart
        ? allColumns.filter((column) => column.id !== "needs" && column.id !== "amount")
        : allColumns,
    [allColumns, readsOrderPart],
  );

  const orderRowId = useCallback((item: OrderItem) => item.id, []);
  const handleOrderRowClick = useCallback(
    (item: OrderItem) => onOpenOrder(item.id),
    [onOpenOrder],
  );
  const emptyOrdersState = useMemo(() => <EmptyCell>{emptyLabel}</EmptyCell>, [emptyLabel]);
  const draftDeleteLabel = labelLang === "de" ? "Entwurf löschen" : "Удалить черновик";
  const renderOrderRowActions = useMemo(
    () =>
      canDeleteDraft
        ? (item: OrderItem) =>
            item.intake_state === "draft" && item.status !== "cancelled" ? (
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="size-7 rounded-full text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                aria-label={draftDeleteLabel}
                title={draftDeleteLabel}
                onClick={(event) => {
                  event.stopPropagation();
                  setDeleteError("");
                  setDeleteTarget(item);
                }}
              >
                <Trash2 aria-hidden="true" className="size-3.5" />
              </Button>
            ) : null
        : undefined,
    [canDeleteDraft, draftDeleteLabel],
  );

  return (
    <>
      <TabsContent value="orders" className="space-y-4 mt-4 min-h-[400px]">
        {tabLoading ? (
          <TabLoader />
        ) : orders.length === 0 ? (
          <EmptyCell>{emptyLabel}</EmptyCell>
        ) : (
          <>
            {activeOrders.length > 0 ? (
              <section
                data-testid="patient-active-orders-spotlight"
                className="space-y-2.5"
              >
                <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                  <ClipboardList className="size-3.5" />
                  {labelLang === "de"
                    ? `Aktive Aufträge & Entwürfe (${activeOrders.length})`
                    : `Активные заказы и черновики (${activeOrders.length})`}
                </div>
                <div className="grid gap-3 md:grid-cols-2">
                  {activeOrders.map((order) => {
                    const phaseIdx = ORDER_PHASE_INDEX.get(order.phase) ?? -1;
                    const amount = orderAmount(order);
                    const isDraft =
                      order.intake_state === "draft" && order.status !== "cancelled";
                    const period = [
                      order.date_from ? formatDate(order.date_from) : "",
                      order.date_to ? formatDate(order.date_to) : "",
                    ]
                      .filter(Boolean)
                      .join(" – ");
                    const concern = !readsOrderPart
                      ? extractOrderConcern(order.needs_description)
                      : "";

                    return (
                      <article
                        key={order.id}
                        className="flex flex-col justify-between gap-3 rounded-xl border border-border/70 bg-card p-3.5 shadow-[0_1px_2px_rgba(15,23,42,0.03)] [content-visibility:auto] [contain-intrinsic-size:auto_160px]"
                      >
                        <div className="space-y-2">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span className="font-mono text-xs font-semibold text-foreground">
                                {order.order_number}
                              </span>
                              <Badge
                                variant="outline"
                                className={cn(
                                  "rounded-full text-[10px]",
                                  statusColors[order.status] ?? "",
                                )}
                              >
                                {isDraft
                                  ? labelLang === "de"
                                    ? "Entwurf"
                                    : "Черновик"
                                  : statusLabel(order.status)}
                              </Badge>
                              <Badge variant="secondary" className="rounded-full text-[10px]">
                                {phaseIdx >= 0
                                  ? `${phaseIdx + 1}/5 · ${orderPhaseLabel(order.phase)}`
                                  : orderPhaseLabel(order.phase)}
                              </Badge>
                            </div>
                            {!readsOrderPart && amount ? (
                              <span className="font-mono text-xs font-semibold tabular-nums text-foreground">
                                {amount}
                              </span>
                            ) : null}
                          </div>

                          {phaseIdx >= 0 ? (
                            <div className="grid grid-cols-5 gap-1" aria-hidden>
                              {ORDER_PHASE_STEPS.map((step, index) => (
                                <div
                                  key={step}
                                  className={cn(
                                    "h-1.5 rounded-full",
                                    index < phaseIdx
                                      ? "bg-emerald-500"
                                      : index === phaseIdx
                                        ? "bg-primary"
                                        : "bg-muted",
                                  )}
                                />
                              ))}
                            </div>
                          ) : null}

                          {concern ? (
                            <p className="line-clamp-2 text-xs text-foreground">{concern}</p>
                          ) : null}
                          {period ? (
                            <p className="text-[11px] text-muted-foreground">
                              {ORDER_TAB_LABELS.period[labelLang]}:{" "}
                              <span className="font-mono text-foreground">{period}</span>
                            </p>
                          ) : null}
                        </div>

                        <div className="flex flex-wrap items-center gap-1.5">
                          <Button
                            type="button"
                            size="sm"
                            className="h-8 gap-1.5 rounded-lg text-xs"
                            onClick={() => onOpenOrder(order.id)}
                          >
                            {isDraft
                              ? labelLang === "de"
                                ? "Entwurf fortsetzen"
                                : "Продолжить"
                              : labelLang === "de"
                                ? "Öffnen"
                                : "Открыть заказ"}
                            <ArrowRight className="size-3.5" />
                          </Button>
                          {!isDraft && !readsOrderPart ? (
                            <>
                              <StaffLink
                                to={`/orders/${order.id}${patientId ? `?patient=${encodeURIComponent(patientId)}&` : "?"}section=planning`}
                                className={buttonVariants({ variant: "outline", size: "sm" })}
                              >
                                <CalendarClock className="size-3.5" />
                                {labelLang === "de" ? "Plan" : "План"}
                              </StaffLink>
                              <StaffLink
                                to={`/orders/${order.id}${patientId ? `?patient=${encodeURIComponent(patientId)}&` : "?"}section=commercial`}
                                className={buttonVariants({ variant: "outline", size: "sm" })}
                              >
                                <FileSpreadsheet className="size-3.5" />
                                {labelLang === "de" ? "KV" : "Смета"}
                              </StaffLink>
                              <StaffLink
                                to={`/orders/${order.id}${patientId ? `?patient=${encodeURIComponent(patientId)}&` : "?"}section=commercial&sub=invoices`}
                                className={buttonVariants({ variant: "outline", size: "sm" })}
                              >
                                <ReceiptText className="size-3.5" />
                                {labelLang === "de" ? "Rechnungen" : "Счета"}
                              </StaffLink>
                            </>
                          ) : null}
                        </div>
                      </article>
                    );
                  })}
                </div>
              </section>
            ) : null}

            <DataTableSurface
              rows={orders}
              pagination={ordersPagination}
              columns={visibleColumns}
              rowId={orderRowId}
              dictionary={dict as unknown as Record<string, string>}
              emptyState={emptyOrdersState}
              onRowClick={handleOrderRowClick}
              rowActions={renderOrderRowActions}
              rowActionsWidth={52}
            />
          </>
        )}
      </TabsContent>

      {canDeleteDraft && deleteTarget ? (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open && !deleteBusy) {
              setDeleteTarget(null);
              setDeleteError("");
            }
          }}
        >
          <DialogContent className="sm:max-w-md">
            <DialogHeader>
              <DialogTitle>
                <SectionHeading icon={Trash2}>{labelLang === "de" ? "Entwurf löschen?" : "Удалить черновик?"}</SectionHeading>
              </DialogTitle>
              <DialogDescription>
                {labelLang === "de"
                  ? "Der Entwurf wird aus der aktiven Liste entfernt."
                  : "Черновик будет удалён из активного списка."}
              </DialogDescription>
            </DialogHeader>
            {deleteError ? <p role="alert" className="text-sm text-destructive">{deleteError}</p> : null}
            <DialogFooter>
              <Button type="button" variant="outline" disabled={deleteBusy} onClick={() => setDeleteTarget(null)}>
                {labelLang === "de" ? "Abbrechen" : "Отмена"}
              </Button>
              <Button type="button" variant="destructive" data-action="write" disabled={deleteBusy} onClick={() => void deleteDraft()}>
                {deleteBusy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Trash2 aria-hidden="true" className="size-3.5" />}
                {labelLang === "de" ? "Entwurf löschen" : "Удалить черновик"}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
});
