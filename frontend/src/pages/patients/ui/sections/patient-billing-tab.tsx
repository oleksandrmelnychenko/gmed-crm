import { ServiceDay } from "@/pages/invoices/ui/service-day";
import { ReleaseDueDateField } from "@/pages/invoices/ui/release-due-date-field";
import { Fragment, useCallback, useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Ban, BriefcaseMedical, CheckCircle2, ConciergeBell, Eye, FilePlus2, LoaderCircle, ReceiptText, RefreshCw, Undo2, Wallet } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { Banner, Field, StatusBadge, textareaClass } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount, moneyLinePartAmounts, roundCents } from "@/lib/money";
import { hasCapability } from "@/lib/permissions";
import { cn } from "@/lib/utils";
import {
  invoiceCreationErrorMessage,
} from "@/pages/invoices/model/billing-release";
import { INVOICE_LINE_COMMENT_MAX_LENGTH, invoiceLineQuantityAvailable, isOverageOnlyInvoice, isQuoteClosedForInvoicing, quoteHeldByDraft } from "@/pages/invoices/model/invoice-model";
import type { InvoiceLineItem, InvoiceType, QuoteOption } from "@/pages/invoices/model/types";
import { finalLineAmounts, finalServiceAmounts } from "@/pages/invoices/model/final-invoice";
import { PatientTerminationSettlements } from "@/pages/invoices/termination-settlement/ui";
import { runWithFinally } from "../../model/async-task";
import { doubleBillingWarnings } from "./patient-billing-double-billing";
import {
  conciergeLineAmounts,
  conciergeServiceState,
  formatBillingQuantity,
  hasSalePrice,
  type BillingConciergeService,
  type ConciergeServiceState,
} from "./patient-billing-concierge";

type BillingOrder = {
  id: string;
  order_number: string;
  status: string;
  phase: string;
  currency: string;
  package_coverage_status: string;
  services: Array<{ id: string; status: string; is_cost_passthrough?: boolean; name?: string | null }>;
  cancellation_reason?: string | null;
  termination_settlement?: {
    id: string;
    status: "open" | "settled";
    terminated_at: string;
    accrued_gross: string;
    balance_gross: string;
    uninvoiced_gross: string;
    final_invoice_id: string | null;
  } | null;
};

type BillingExpense = {
  id: string;
  external_invoice_number: string;
  provider_name: string | null;
  invoice_date: string | null;
  status: string;
  paid_by: "patient" | "agency" | "unpaid";
  currency: string;
  amount_gross: string;
  company_paid_gross: string;
  remaining_provider_liability_gross: string;
  patient_receivable_gross: string;
  allocated_receivable_gross: string;
  remaining_receivable_gross: string;
  order_service_billed?: boolean;
  waived_receivable_gross?: string;
  rebilling_waivers?: RebillingWaiver[];
  source_order_id: string | null;
  source_order_number: string | null;
  proposed_order_id?: string | null;
  concierge_receipt?: boolean;
  line_description?: string | null;
  concierge_service_id?: string | null;
  concierge_sale_billed?: boolean;
  concierge_sale_invoice_id?: string | null;
  concierge_sale_invoice_number?: string | null;
  settlement_closed?: boolean;
  latest_patient_invoice_id: string | null;
  latest_patient_invoice_number: string | null;
  latest_patient_invoice_status: string | null;
  billable: boolean;
};

type RebillingWaiver = {
  id: string;
  amount_gross: string;
  reason: string;
  created_at: string;
  created_by_name?: string | null;
  reversed_at?: string | null;
  reversal_reason?: string | null;
};

type WaiverAction =
  | { kind: "waive"; expense: BillingExpense; requestId: string }
  | { kind: "reverse"; expense: BillingExpense; waiver: RebillingWaiver };

export type BillingOpenService = {
  id: string;
  order_id: string;
  order_number: string;
  order_status: string;
  status: string;
  description: string;
  name: string;
  unit: string | null;
  service_date: string | null;
  service_date_to: string | null;
  quantity: string;
  billed_quantity: string;
  open_quantity: string;
  unit_price: string;
  vat_rate: string;
  discount_percent: string;
  currency: string;
  net: string;
  vat: string;
  gross: string;
  open_gross: string;
  is_cost_passthrough: boolean;
  outlay_kind?: string | null;
  invoice_note?: string | null;
  performed_by_name?: string | null;
};

type BillingWorkspace = {
  patient_id: string;
  patient_pid: string;
  patient_name: string;
  orders: BillingOrder[];
  open_services?: BillingOpenService[];
  expenses: BillingExpense[];
  concierge_services?: BillingConciergeService[];
  concierge_vat_rate?: string | null;
};

type CreatedInvoice = { id: string; invoice_number: string | null };

const checkboxClass = "size-4 rounded border-border accent-[var(--brand)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";

const BILLING_COPY_DE = {
  title: "Patientenabrechnung",
  order: "Bezugsauftrag (optional)", noOrder: "Ohne Auftrag", currency: "Währung", quote: "Angebot für Leistungen", noQuote: "Nur Fremdkosten – ohne Angebot", type: "Rechnungsart",
  interim: "Zwischenrechnung", final: "Schlussrechnung", due: "Zahlbar bis", services: "Leistungen", expenses: "Weiterberechenbare Kosten",
  waiting: "Weitere Kosten", amount: "Betrag", source: "Ursprung", payment: "Zahlung", patientInvoice: "Patientenrechnung",
  noServices: "Für diesen Auftrag gibt es keine offenen Angebotspositionen.", heldByDraft: "Die Positionen sind in einem Rechnungsentwurf. Entwurf ausstellen oder löschen.", selectQuote: "Kein Angebot gewählt: Wählen Sie oben ein Angebot, um seine Positionen abzurechnen.", noOrderQuotes: "Für diesen Auftrag gibt es kein offenes Angebot.", noOrderForQuote: "Angebotspositionen gibt es nur mit einem Bezugsauftrag.", noExpenses: "Keine von GMED bezahlten, noch nicht berechneten Kosten.",
  create: "Rechnungsentwurf erstellen", creating: "Entwurf wird erstellt…", retry: "Aktualisieren", failed: "Die Abrechnungsdaten konnten nicht geladen werden.",
  saveFailed: "Der Rechnungsentwurf konnte nicht erstellt werden. Prüfen Sie die ausgewählten Positionen.",
  success: "Der Rechnungsentwurf wurde erstellt und die gewählten Kosten wurden reserviert.", open: "Entwurf öffnen",
  total: "Summe des Entwurfs", choose: "Mindestens eine Leistung oder einen Kostenbeleg auswählen.", patientPaid: "Patient selbst", gmedPaid: "GMED", unpaid: "Unbezahlt",
  ready: "Nicht berechnet", reserved: "Im Entwurf / berechnet", afterPayment: "Nach Zahlung", notRequired: "Nicht erforderlich",
  orderService: "Über die Auftragsleistung",
  conciergeSale: "Bereits als Concierge-Leistung berechnet",
  conciergeChosen: "Concierge-Leistung gewählt",
  viaConciergeService: "Auftrag der Concierge-Leistung",
  openServices: "Offene Leistungen & Auslagen",
  noOpenServices: "Keine offenen, noch nicht berechneten Leistungen oder Auslagen.",
  selectAll: "Alle auswählen",
  clearSelection: "Auswahl aufheben",
  passthrough: "Kostenübernahme",
  otherCurrency: "Andere Währung",
  transitWarning: (order: string, lines: string) => `Auftrag ${order} enthält eine Durchlaufposition (${lines}). Concierge-Kosten werden über die Belege weiterberechnet; eine Durchlaufposition gilt nur für einen vorab bekannten Preis. Prüfen, dass diese Kosten nicht zusätzlich über die Durchlaufposition berechnet werden.`,
  rebilledWarning: (lines: string, receipts: string) => `Die Durchlaufposition (${lines}) wird berechnet, obwohl Belege dieses Auftrags bereits weiterberechnet werden (${receipts}). Prüfen, dass der Patient dieselben Kosten nicht doppelt zahlt.`,
  overageOnly: (amount: string) => `Alle Positionen sind abgerechnet. Der Entwurf wird eine Zwischenrechnung über den Mehrverbrauch aus dem Tarif: ${amount}.`,
  orderStatus: { active: "aktiv", paused: "pausiert", completed: "abgeschlossen", cancelled: "storniert" } as Record<string, string>,
  comment: "Anmerkung auf der Rechnung", commentHint: "z. B. 2. und 3. Quartal 2026",
  actions: "Aktion", waived: "Trägt GMED", waive: "Nicht weiterberechnen", unwaive: "Wieder weiterberechnen",
  waiveTitle: "Kosten trägt GMED",
  waiveDescription: (amount: string) => `Der nicht berechnete Rest von ${amount} ist keine Forderung an den Patienten mehr und verschwindet aus den weiterberechenbaren Kosten.`,
  unwaiveTitle: "Kosten wieder weiterberechnen",
  unwaiveDescription: (amount: string) => `${amount} sind wieder eine Forderung an den Patienten und erscheinen bei den weiterberechenbaren Kosten.`,
  reason: "Grund", reasonHint: "3 bis 1000 Zeichen.",
  cancel: "Abbrechen", waiverFailed: "Die Änderung konnte nicht gespeichert werden.",
  waivedBy: (amount: string, reason: string) => `${amount} trägt GMED: ${reason}`,
  concierge: "Concierge-Leistungen zur Abrechnung",
  conciergeEmpty: "Keine abrechnungsbereiten Concierge-Leistungen mit Verkaufspreis.",
  conciergeState: {
    in_draft: "Im Entwurf",
    billed_by_receipt: "Bereits als Beleg berechnet",
    receipt_selected: "Beleg gewählt",
    other_order: "Anderer Auftrag",
    other_currency: "Andere Währung",
    no_price: "Kein Verkaufspreis",
    selectable: "",
  } satisfies Record<ConciergeServiceState, string>,
  conciergeNoPrice: (count: number) => `${count} abrechnungsbereite Concierge-Leistung(en) ohne Verkaufspreis werden nicht angeboten. Preis in der Leistung erfassen:`,
  readOnly: "Nur Ansicht.",
  noOrderShort: "Ohne Auftrag",
  lineTexts: "Text der Belegpositionen auf der Rechnung",
  lineText: "Text auf der Rechnung",
  lineTextCyrillic: "Text in kyrillischer Schrift",
};

const BILLING_COPY_RU: typeof BILLING_COPY_DE = {
  title: "Выставление пациенту",
  order: "Заказ (необязательно)", noOrder: "Без заказа", currency: "Валюта", quote: "Предложение с услугами", noQuote: "Только расходы — без предложения", type: "Тип счёта",
  interim: "Промежуточный", final: "Финальный", due: "Оплатить до", services: "Услуги", expenses: "Расходы для перевыставления",
  waiting: "Остальные расходы", amount: "Сумма", source: "Источник", payment: "Оплата", patientInvoice: "Счёт пациенту",
  noServices: "По этому заказу нет доступных позиций предложения.", heldByDraft: "Позиции в черновике счёта. Выставьте или удалите черновик.", selectQuote: "Предложение не выбрано: выберите предложение выше, чтобы выставить его позиции.", noOrderQuotes: "По этому заказу нет открытого предложения.", noOrderForQuote: "Позиции предложения доступны только при выбранном заказе.", noExpenses: "Нет оплаченных GMED расходов, которые ещё не выставлены пациенту.",
  create: "Создать черновик счёта", creating: "Создаём черновик…", retry: "Обновить", failed: "Не удалось загрузить данные для выставления.",
  saveFailed: "Не удалось создать черновик. Проверьте выбранные позиции.",
  success: "Черновик создан, выбранные расходы зарезервированы за ним.", open: "Открыть черновик",
  total: "Сумма черновика", choose: "Выберите хотя бы одну услугу или расход.", patientPaid: "Сам пациент", gmedPaid: "GMED", unpaid: "Не оплачен",
  ready: "Не выставлено", reserved: "В черновике / выставлено", afterPayment: "После оплаты", notRequired: "Не требуется",
  orderService: "Через услугу заказа",
  conciergeSale: "Уже выставлено как услуга Concierge",
  conciergeChosen: "Выбрана услуга Concierge",
  viaConciergeService: "Заказ услуги Concierge",
  openServices: "Открытые услуги и расходы",
  noOpenServices: "Нет открытых, ещё не выставленных услуг или возмещений расходов.",
  selectAll: "Выбрать все",
  clearSelection: "Снять выбор",
  passthrough: "Возмещение расходов",
  otherCurrency: "Другая валюта",
  transitWarning: (order: string, lines: string) => `В заказе ${order} есть транзитная позиция (${lines}). Расходы Concierge выставляются через перевыставление чеков; транзитная позиция — только для заранее известной цены. Проверьте, что эти расходы не выставляются ещё раз через транзитную позицию.`,
  rebilledWarning: (lines: string, receipts: string) => `Выставляется транзитная позиция (${lines}), хотя расходы этого заказа уже перевыставлены по чекам (${receipts}). Проверьте, что пациент не оплатит одни и те же расходы дважды.`,
  overageOnly: (amount: string) => `Все позиции выставлены. Черновик станет промежуточным счётом на превышение по тарифу: ${amount}.`,
  orderStatus: { active: "активен", paused: "на паузе", completed: "завершён", cancelled: "отменён" } as Record<string, string>,
  comment: "Примечание в счёте", commentHint: "например: за 2 и 3 квартал 2026",
  actions: "Действие", waived: "За счёт GMED", waive: "Не перевыставлять", unwaive: "Вернуть в перевыставление",
  waiveTitle: "Расход за счёт GMED",
  waiveDescription: (amount: string) => `Невыставленный остаток ${amount} больше не будет долгом пациента и исчезнет из расходов для перевыставления.`,
  unwaiveTitle: "Вернуть расход в перевыставление",
  unwaiveDescription: (amount: string) => `${amount} снова станут долгом пациента и появятся в расходах для перевыставления.`,
  reason: "Причина", reasonHint: "От 3 до 1000 символов.",
  cancel: "Отмена", waiverFailed: "Не удалось сохранить изменение.",
  waivedBy: (amount: string, reason: string) => `${amount} за счёт GMED: ${reason}`,
  concierge: "Услуги Concierge к выставлению",
  conciergeEmpty: "Нет готовых к выставлению услуг Concierge с ценой продажи.",
  conciergeState: {
    in_draft: "В черновике",
    billed_by_receipt: "Уже выставлено как расход по чеку",
    receipt_selected: "Выбран чек услуги",
    other_order: "Другой заказ",
    other_currency: "Другая валюта",
    no_price: "Нет цены продажи",
    selectable: "",
  } satisfies Record<ConciergeServiceState, string>,
  conciergeNoPrice: (count: number) => `Готовые услуги Concierge без цены продажи (${count}) не предлагаются. Укажите цену в услуге:`,
  readOnly: "Только просмотр.",
  noOrderShort: "Без заказа",
  lineTexts: "Текст позиций расходов в счёте",
  lineText: "Текст в счёте",
  lineTextCyrillic: "Текст кириллицей",
};

const EMPTY_BILLING_ORDERS: BillingOrder[] = [];
const EMPTY_OPEN_SERVICES: BillingOpenService[] = [];
const EMPTY_EXPENSES: BillingExpense[] = [];
const EMPTY_CONCIERGE_SERVICES: BillingConciergeService[] = [];
const getExpenseRowId = (row: BillingExpense) => row.id;
const READ_ONLY_EXPENSE_MOBILE_DETAIL_COLS = ["provider", "payment", "patient_invoice", "amount"];
const EXPENSE_MOBILE_DETAIL_COLS = ["provider", "payment", "patient_invoice", "amount", "waiver"];

function availableQuantity(line: InvoiceLineItem, invoiceType: InvoiceType = "interim") {
  if (invoiceType !== "final") return invoiceLineQuantityAvailable(line, invoiceType);
  const value = Number(line.final_quantity ?? line.remaining_quantity ?? line.quantity);
  return Number.isFinite(value) ? Math.max(0, value) : 0;
}

export function visibleOpenServicesForDraft(
  services: readonly BillingOpenService[],
  orderId: string,
): BillingOpenService[] {
  return services.filter(service => !orderId || service.order_id === orderId);
}

export function selectableOpenServicesForDraft(
  services: readonly BillingOpenService[],
  orderId: string,
  currency: string,
): BillingOpenService[] {
  const normalized = currency.trim().toUpperCase();
  return visibleOpenServicesForDraft(services, orderId).filter(
    service => service.currency.trim().toUpperCase() === normalized,
  );
}

export function openServicesGrossTotal(services: readonly BillingOpenService[]): number {
  return roundCents(services.reduce((sum, service) => sum + Number(service.open_gross || 0), 0));
}

export function buildDirectOrderServicesPayload(
  selectedServices: readonly BillingOpenService[],
  comments: Readonly<Record<string, string>>,
) {
  return selectedServices.map(service => {
    const editedComment = comments[service.id];
    return {
      order_leistung_id: service.id,
      quantity: service.open_quantity,
      ...(editedComment !== undefined ? { comment: editedComment.trim() } : {}),
    };
  });
}

export const REBILLED_LINE_TEXT_MAX_LENGTH = 500;

/** The invoice is German: a line a concierge wrote in Russian needs Billing's eye. */
export function hasCyrillicText(value: string | null | undefined): boolean {
  return /[\u0400-\u04FF]/.test(value ?? "");
}

export function buildExternalInvoiceDescriptions(
  selectedIds: readonly string[],
  defaults: Readonly<Record<string, string | null | undefined>>,
  texts: Readonly<Record<string, string>>,
): Record<string, string> {
  const result: Record<string, string> = {};
  for (const id of selectedIds) {
    const edited = texts[id]?.trim();
    if (edited && edited !== (defaults[id] ?? "").trim()) result[id] = edited;
  }
  return result;
}

export function lineGross(line: InvoiceLineItem, invoiceType: InvoiceType) {
  const quantity = availableQuantity(line, invoiceType);
  if (!(quantity > 0)) return 0;
  if (invoiceType === "final") {
    return finalLineAmounts(line, quantity).gross;
  }
  const unitPriceRaw = String(line.unit_price ?? "").trim();
  const unitPrice = unitPriceRaw !== "" ? Number(unitPriceRaw) : Number.NaN;
  const vatRate = Number(line.vat_rate ?? 0);
  if (Number.isFinite(unitPrice) && Number.isFinite(vatRate)) {
    const billedKnown = line.invoiced_net !== undefined && line.invoiced_gross !== undefined;
    return moneyLinePartAmounts({
      quantity,
      unitPriceNet: unitPrice,
      vatRatePercent: vatRate,
      discountPercent: Number(line.discount_percent ?? 0) || 0,
      lineQuantity: Number(line.quantity),
      billedQuantity: Number(line.invoiced_quantity ?? 0) || 0,
      lineNet: billedKnown ? Number(line.line_net) : Number.NaN,
      lineGross: billedKnown ? Number(line.line_gross) : Number.NaN,
      billedNet: Number(line.invoiced_net ?? 0) || 0,
      billedGross: Number(line.invoiced_gross ?? 0) || 0,
    }).gross;
  }
  const lineQty = Number(line.quantity);
  if (!(lineQty > 0)) return 0;
  return roundCents((quantity * Number(line.line_gross || 0)) / lineQty);
}

export function PatientBillingTab({ patientId }: { patientId: string }) {
  const { lang, t } = useLang();
  const { user } = useAuth();
  const de = lang === "de";
  const canCreate = ["ceo", "patient_manager", "billing"].includes(user?.role ?? "");
  const canWaive = ["ceo", "billing"].includes(user?.role ?? "");
  const [waiverAction, setWaiverAction] = useState<WaiverAction | null>(null);
  const [waiverReason, setWaiverReason] = useState("");
  const [waiverBusy, setWaiverBusy] = useState(false);
  const [waiverError, setWaiverError] = useState<string | null>(null);
  const [workspace, setWorkspace] = useState<BillingWorkspace | null>(null);
  const [quotes, setQuotes] = useState<QuoteOption[]>([]);
  const [orderId, setOrderId] = useState("");
  const [billingCurrency, setBillingCurrency] = useState("EUR");
  const [quoteId, setQuoteId] = useState("");
  const [invoiceType, setInvoiceType] = useState<InvoiceType>("final");
  const [dueDate, setDueDate] = useState("");
  const [selectedExpenses, setSelectedExpenses] = useState<string[]>([]);
  const [expenseTexts, setExpenseTexts] = useState<Record<string, string>>({});
  const [selectedConcierge, setSelectedConcierge] = useState<string[]>([]);
  const [selectedOpenServices, setSelectedOpenServices] = useState<string[]>([]);
  const [openServiceComments, setOpenServiceComments] = useState<Record<string, string>>({});
  const [selectedLines, setSelectedLines] = useState<number[]>([]);
  const [lineComments, setLineComments] = useState<Record<number, string>>({});
  const requestIdRef = useRef<string | null>(null);
  const [revision, setRevision] = useState(0);
  const loadKey = `${patientId}:${revision}`;
  const [settledLoadKey, setSettledLoadKey] = useState("");
  const busy = settledLoadKey !== loadKey;
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [created, setCreated] = useState<CreatedInvoice | null>(null);
  const createdRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (created) createdRef.current?.scrollIntoView({ block: "center", behavior: "smooth" });
  }, [created]);

  const copy = de ? BILLING_COPY_DE : BILLING_COPY_RU;

  const deRef = useRef(de);
  useEffect(() => {
    deRef.current = de;
  }, [de]);

  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    const { signal } = controller;

    void Promise.all([
      apiFetch<BillingWorkspace>(`/patients/${patientId}/billing-workspace`, { forceFresh: true, signal }),
      apiFetch<QuoteOption[]>(`/quotes?patient_id=${encodeURIComponent(patientId)}`, { forceFresh: true, signal }),
    ])
      .then(([nextWorkspace, nextQuotes]) => {
        if (cancelled) return;
        if (signal.aborted) return;
        setWorkspace(nextWorkspace);
        setQuotes(nextQuotes);
        setOrderId((current) => (current && nextWorkspace.orders.some((item) => item.id === current) ? current : ""));
        setBillingCurrency((current) => {
          const currencies = [
            ...nextWorkspace.orders,
            ...(nextWorkspace.open_services ?? []),
            ...nextWorkspace.expenses,
            ...(nextWorkspace.concierge_services ?? []),
          ]
            .map((item) => item.currency?.trim().toUpperCase())
            .filter(Boolean);
          return currencies.includes(current) ? current : currencies[0] ?? "EUR";
        });
        setError(null);
        setSettledLoadKey(loadKey);
      })
      .catch(() => {
        if (cancelled) return;
        if (signal.aborted) return;
        setError(
          deRef.current
            ? "Die Abrechnungsdaten konnten nicht geladen werden."
            : "Не удалось загрузить данные для выставления.",
        );
        setSettledLoadKey(loadKey);
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [loadKey, patientId]);

  const workspaceOrders = workspace?.orders ?? EMPTY_BILLING_ORDERS;
  const workspaceOpenServices = workspace?.open_services ?? EMPTY_OPEN_SERVICES;
  const workspaceExpenses = workspace?.expenses ?? EMPTY_EXPENSES;
  const conciergeServices = workspace?.concierge_services ?? EMPTY_CONCIERGE_SERVICES;

  const ordersById = useMemo(() => {
    const map = new Map<string, BillingOrder>();
    for (const item of workspaceOrders) {
      if (!map.has(item.id)) map.set(item.id, item);
    }
    return map;
  }, [workspaceOrders]);
  const order = orderId ? ordersById.get(orderId) ?? null : null;
  const orderQuotes = useMemo(
    () => quotes.filter((item) => item.order_id === orderId && !isQuoteClosedForInvoicing(item.status)),
    [orderId, quotes],
  );
  const quote = useMemo(
    () => orderQuotes.find((item) => item.id === quoteId) ?? null,
    [orderQuotes, quoteId],
  );
  const effectiveQuoteId = quote?.id ?? "";
  const effectiveSelectedLines = useMemo(() => (quote ? selectedLines : []), [quote, selectedLines]);
  const serviceLines = useMemo(() => quote?.line_items ?? [], [quote]);
  const heldDraft = quoteHeldByDraft(quote, invoiceType);
  const currencyOptions = useMemo(() => {
    const set = new Set<string>();
    for (const item of workspaceOrders) {
      const code = item.currency?.trim().toUpperCase();
      if (code) set.add(code);
    }
    for (const item of workspaceOpenServices) {
      const code = item.currency?.trim().toUpperCase();
      if (code) set.add(code);
    }
    for (const item of workspaceExpenses) {
      const code = item.currency?.trim().toUpperCase();
      if (code) set.add(code);
    }
    for (const item of conciergeServices) {
      const code = item.currency?.trim().toUpperCase();
      if (code) set.add(code);
    }
    set.add("EUR");
    return Array.from(set);
  }, [conciergeServices, workspaceExpenses, workspaceOpenServices, workspaceOrders]);
  const activeCurrency = order?.currency || billingCurrency;
  const visibleOpenServices = useMemo(
    () => visibleOpenServicesForDraft(workspaceOpenServices, orderId),
    [orderId, workspaceOpenServices],
  );
  const selectableOpenServices = useMemo(
    () => selectableOpenServicesForDraft(workspaceOpenServices, orderId, activeCurrency),
    [activeCurrency, orderId, workspaceOpenServices],
  );
  const selectableOpenServiceIds = useMemo(
    () => new Set(selectableOpenServices.map((service) => service.id)),
    [selectableOpenServices],
  );
  const effectiveSelectedOpenServices = useMemo(
    () => (quote ? [] : selectedOpenServices.filter((id) => selectableOpenServiceIds.has(id))),
    [quote, selectableOpenServiceIds, selectedOpenServices],
  );
  const selectedOpenServiceIds = useMemo(
    () => new Set(effectiveSelectedOpenServices),
    [effectiveSelectedOpenServices],
  );
  const { readyExpenses, readyExpenseIds, allExpenses } = useMemo(() => {
    const ready: BillingExpense[] = [];
    const other: BillingExpense[] = [];
    const ids = new Set<string>();
    for (const expense of workspaceExpenses) {
      if (expense.billable && expense.currency === activeCurrency) {
        ready.push(expense);
        ids.add(expense.id);
      } else {
        other.push(expense);
      }
    }
    return {
      readyExpenses: ready,
      readyExpenseIds: ids,
      allExpenses: [...ready, ...other],
    };
  }, [activeCurrency, workspaceExpenses]);
  const effectiveSelectedExpenses = useMemo(
    () => selectedExpenses.filter((id) => readyExpenseIds.has(id)),
    [readyExpenseIds, selectedExpenses],
  );
  const selectedExpenseIds = useMemo(
    () => new Set(effectiveSelectedExpenses),
    [effectiveSelectedExpenses],
  );
  const selectedConciergeIds = useMemo(() => new Set(selectedConcierge), [selectedConcierge]);
  const selectedLineSet = useMemo(() => new Set(effectiveSelectedLines), [effectiveSelectedLines]);
  const activeSelectedOpenServices = useMemo(
    () => (quote ? [] : selectableOpenServices.filter((service) => selectedOpenServiceIds.has(service.id))),
    [quote, selectableOpenServices, selectedOpenServiceIds],
  );
  const readOnly = !canCreate;
  const { pricedConcierge, pricedConciergeById, unpricedConcierge } = useMemo(() => {
    const priced: BillingConciergeService[] = [];
    const byId = new Map<string, BillingConciergeService>();
    const unpriced: BillingConciergeService[] = [];
    for (const service of conciergeServices) {
      if (hasSalePrice(service)) {
        priced.push(service);
        if (!byId.has(service.id)) byId.set(service.id, service);
      } else if (!service.receipt_invoice_id) {
        unpriced.push(service);
      }
    }
    return { pricedConcierge: priced, pricedConciergeById: byId, unpricedConcierge: unpriced };
  }, [conciergeServices]);
  const conciergeVatRate = workspace?.concierge_vat_rate ?? null;
  const conciergeDraft = useMemo(
    () => ({ orderId, currency: activeCurrency, selectedExpenseIds: effectiveSelectedExpenses }),
    [activeCurrency, effectiveSelectedExpenses, orderId],
  );
  const billableConciergeIds = useMemo(
    () =>
      selectedConcierge.filter((id) => {
        const service = pricedConciergeById.get(id);
        return Boolean(service) && conciergeServiceState(service as BillingConciergeService, conciergeDraft) === "selectable";
      }),
    [conciergeDraft, pricedConciergeById, selectedConcierge],
  );
  const billableConciergeIdSet = useMemo(() => new Set(billableConciergeIds), [billableConciergeIds]);

  const finalExtras = invoiceType === "final" ? quote?.delivered_services_outside_quote ?? [] : [];
  const creditLines = invoiceType === "final"
    ? serviceLines.filter((line) => !(availableQuantity(line, "final") > 0) && Number(line.not_delivered_credit_gross ?? 0) > 0)
    : [];
  const creditTotal = creditLines.reduce((sum, line) => sum + Number(line.not_delivered_credit_gross ?? 0), 0);
  const openServicesTotal = openServicesGrossTotal(activeSelectedOpenServices);
  const serviceTotal = quote
    ? roundCents(
      effectiveSelectedLines.reduce((sum, index) => {
        const line = serviceLines[index];
        return sum + (line ? lineGross(line, invoiceType) : 0);
      }, 0)
      + finalExtras.reduce((sum, extra) => sum + finalServiceAmounts(extra, Number(extra.quantity)).gross, 0)
      - creditTotal,
    )
    : openServicesTotal;
  const selectedReadyExpenses = readyExpenses.filter((expense) => selectedExpenseIds.has(expense.id));
  const expenseTotal = selectedReadyExpenses
    .reduce((sum, expense) => sum + Number(expense.remaining_receivable_gross || 0), 0);
  const billsAllOpenLines = effectiveSelectedLines.length > 0
    && serviceLines.every((line, index) => availableQuantity(line, invoiceType) <= 0 || selectedLineSet.has(index));
  const overageOnly = isOverageOnlyInvoice(quote, { invoiceType });
  const overageTotal = billsAllOpenLines || overageOnly ? Number(quote?.open_package_overage_gross ?? 0) : 0;
  const conciergeTotal = billableConciergeIds.reduce((sum, id) => {
    const service = pricedConciergeById.get(id);
    return sum + (service ? conciergeLineAmounts(service, conciergeVatRate).gross : 0);
  }, 0);
  const total = roundCents(serviceTotal + expenseTotal + overageTotal + conciergeTotal);
  const canSubmitDraft = total > 0 || (creditLines.length > 0 && total >= 0);
  const billingWarnings = useMemo(
    () =>
      doubleBillingWarnings({
        orders: workspaceOrders,
        ordersById,
        expenses: workspaceExpenses,
        selectedExpenseIds: effectiveSelectedExpenses,
        orderId,
        selectedQuoteLines: effectiveSelectedLines
          .map((index) => serviceLines[index])
          .filter((line): line is InvoiceLineItem => Boolean(line)),
      }),
    [
      effectiveSelectedExpenses,
      effectiveSelectedLines,
      orderId,
      ordersById,
      serviceLines,
      workspaceExpenses,
      workspaceOrders,
    ],
  );

  function selectQuote(nextId: string) {
    const next = orderQuotes.find((item) => item.id === nextId) ?? null;
    setQuoteId(next?.id ?? "");
    setSelectedLines(next ? next.line_items.map((line, index) => (availableQuantity(line, invoiceType) > 0 ? index : -1)).filter((index) => index >= 0) : []);
    if (next) {
      setSelectedOpenServices([]);
      setOpenServiceComments({});
    }
    setLineComments({});
    setCreated(null);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!canSubmitDraft || saving) return;
    setSaving(true);
    setError(null);
    const billedQuote =
      effectiveSelectedLines.length > 0 || (invoiceType === "final" && (finalExtras.length > 0 || creditLines.length > 0)) || overageOnly
        ? quote
        : null;
    const directOrderServices = !billedQuote && activeSelectedOpenServices.length > 0
      ? buildDirectOrderServicesPayload(activeSelectedOpenServices, openServiceComments)
      : null;
    if (!requestIdRef.current) requestIdRef.current = crypto.randomUUID();
    const requestBody = JSON.stringify({
      request_id: requestIdRef.current,
      order_id: order?.id ?? null,
      quote_id: billedQuote?.id || null,
      currency: activeCurrency,
      invoice_type: overageOnly ? "interim" : invoiceType,
      due_date: dueDate || null,
      line_items: billedQuote && !overageOnly ? effectiveSelectedLines.map((line_index) => {
        const comment = (lineComments[line_index] ?? "").trim();
        return { line_index, quantity: String(availableQuantity(serviceLines[line_index], invoiceType)), ...(comment ? { comment } : {}) };
      }) : null,
      external_invoice_ids: effectiveSelectedExpenses,
      external_invoice_descriptions: buildExternalInvoiceDescriptions(
        effectiveSelectedExpenses,
        Object.fromEntries(readyExpenses.map((expense) => [expense.id, expense.line_description])),
        expenseTexts,
      ),
      concierge_service_ids: billableConciergeIds,
      ...(billedQuote && invoiceType === "final" && finalExtras.length > 0
        ? { order_services: finalExtras.map((extra) => ({ order_leistung_id: extra.order_leistung_id, quantity: extra.quantity, ...(extra.invoice_note?.trim() ? { comment: extra.invoice_note.trim() } : {}) })) }
        : directOrderServices
          ? { order_services: directOrderServices }
          : {}),
    });
    await runWithFinally(
      async () => {
        let invoice: CreatedInvoice;
        try {
          invoice = await apiFetch<CreatedInvoice>(`/patients/${patientId}/billing-invoices`, {
            method: "POST",
            body: requestBody,
          });
        } catch (saveError) {
          setError(invoiceCreationErrorMessage(saveError, lang, copy.saveFailed));
          return;
        }
        setCreated(invoice);
        const number = invoice.invoice_number ? ` ${invoice.invoice_number}` : "";
        toast.success(de ? `Rechnungsentwurf${number} erstellt` : `Черновик счёта${number} создан`, 6000);
        requestIdRef.current = crypto.randomUUID();
        setSelectedExpenses([]);
        setExpenseTexts({});
        setSelectedConcierge([]);
        setSelectedOpenServices([]);
        setOpenServiceComments({});
        setQuoteId("");
        setSelectedLines([]);
        setLineComments({});
        setRevision((value) => value + 1);
      },
      () => {
        setSaving(false);
      },
    );
  }

  const openWaiverAction = useCallback((action: WaiverAction) => {
    setWaiverAction(action);
    setWaiverReason("");
    setWaiverError(null);
  }, []);

  async function submitWaiverAction(event: FormEvent) {
    event.preventDefault();
    if (!waiverAction || waiverBusy) return;
    const reason = waiverReason.trim();
    if (reason.length < 3 || reason.length > 1000) return;
    setWaiverBusy(true);
    setWaiverError(null);
    await runWithFinally(
      async () => {
        try {
          const base = `/external-invoices/${waiverAction.expense.id}/rebilling-waivers`;
          if (waiverAction.kind === "waive") {
            await apiFetch(base, {
              method: "POST",
              body: JSON.stringify({ request_id: waiverAction.requestId, reason }),
            });
          } else {
            await apiFetch(`${base}/${waiverAction.waiver.id}/reversal`, {
              method: "POST",
              body: JSON.stringify({ reason }),
            });
          }
          setWaiverAction(null);
          setSelectedExpenses((current) => current.filter((id) => id !== waiverAction.expense.id));
          setRevision((value) => value + 1);
        } catch (actionError) {
          setWaiverError(actionError instanceof Error ? actionError.message : copy.waiverFailed);
        }
      },
      () => {
        setWaiverBusy(false);
      },
    );
  }

  const toggleExpense = useCallback((expense: BillingExpense, checked: boolean) => {
    setCreated(null);
    setSelectedExpenses(current => checked ? [...current, expense.id] : current.filter(id => id !== expense.id));
  }, []);
  function toggleConcierge(service: BillingConciergeService, checked: boolean) {
    setCreated(null);
    setSelectedConcierge(current => checked ? [...current, service.id] : current.filter(id => id !== service.id));
  }
  function toggleOpenService(service: BillingOpenService, checked: boolean) {
    setCreated(null);
    setSelectedOpenServices(current => checked ? [...current, service.id] : current.filter(id => id !== service.id));
  }
  const allOpenServicesSelected = selectableOpenServices.length > 0
    && selectableOpenServices.every(service => selectedOpenServiceIds.has(service.id));
  function toggleAllOpenServices() {
    setCreated(null);
    setSelectedOpenServices(allOpenServicesSelected ? [] : selectableOpenServices.map(service => service.id));
  }
  const expenseColumns = useMemo<ColumnDef<BillingExpense>[]>(() => {
    const conciergeChosenFor = (expense: BillingExpense) =>
      Boolean(expense.concierge_service_id) && billableConciergeIdSet.has(expense.concierge_service_id as string);
    const activeWaivers = (expense: BillingExpense) =>
      (expense.rebilling_waivers ?? []).filter(waiver => !waiver.reversed_at);
    const expenseState = (expense: BillingExpense) => {
      if (expense.paid_by === "patient") return copy.notRequired;
      if (expense.order_service_billed) return copy.orderService;
      if (expense.concierge_sale_billed) return copy.conciergeSale;
      if (conciergeChosenFor(expense)) return copy.conciergeChosen;
      if (Number(expense.remaining_receivable_gross) <= 0
        && Number(expense.waived_receivable_gross ?? 0) > 0
        && Number(expense.allocated_receivable_gross) <= 0) return copy.waived;
      if (Number(expense.remaining_receivable_gross) <= 0 && Number(expense.patient_receivable_gross) > 0) return copy.reserved;
      if (expense.billable) return copy.ready;
      return copy.afterPayment;
    };
    const linkedOrderNumber = (expense: BillingExpense) => expense.proposed_order_id
      ? ordersById.get(expense.proposed_order_id)?.order_number ?? null
      : null;
    const paymentLabel = (expense: BillingExpense) => expense.paid_by === "patient"
      ? copy.patientPaid : Number(expense.company_paid_gross) > 0 ? copy.gmedPaid : copy.unpaid;
    return [
      { id: "select", label: "", accessor: row => selectedExpenseIds.has(row.id), width: 52, required: true, render: row => <input className={checkboxClass} type="checkbox" disabled={!row.billable || row.currency !== activeCurrency || conciergeChosenFor(row) || saving} checked={selectedExpenseIds.has(row.id)} aria-label={`${copy.expenses}: ${row.external_invoice_number}`} onChange={event => toggleExpense(row, event.target.checked)} /> },
      { id: "document", label: de ? "Beleg" : "Документ", accessor: row => row.external_invoice_number, width: 190, render: row => <span className="font-mono font-semibold">{row.external_invoice_number}</span> },
      { id: "provider", label: de ? "Leistungserbringer" : "Поставщик", accessor: row => row.provider_name ?? "", width: 210, render: row => row.provider_name || "—" },
      { id: "source", label: copy.source, accessor: row => row.source_order_number ?? linkedOrderNumber(row) ?? "", width: 170, render: row => row.source_order_number ? <span className="font-mono text-xs">{row.source_order_number}</span> : linkedOrderNumber(row) ? <span className="font-mono text-xs" title={copy.viaConciergeService}>{linkedOrderNumber(row)}</span> : <StatusBadge tone="neutral">{de ? "Ohne Auftrag" : "Без заказа"}</StatusBadge> },
      { id: "payment", label: copy.payment, accessor: paymentLabel, width: 135, render: row => <StatusBadge tone={row.paid_by === "patient" ? "info" : Number(row.company_paid_gross) > 0 ? "success" : "neutral"}>{paymentLabel(row)}</StatusBadge> },
      { id: "patient_invoice", label: copy.patientInvoice, accessor: expenseState, width: 190, render: row => row.concierge_sale_billed && row.concierge_sale_invoice_id ? <StaffLink className="text-xs font-semibold text-primary" to={`/invoices?invoice=${row.concierge_sale_invoice_id}`}>{[copy.conciergeSale, row.concierge_sale_invoice_number].filter(Boolean).join(" · ")}</StaffLink> : row.latest_patient_invoice_id ? <StaffLink className="font-mono text-xs font-semibold text-primary" to={`/invoices?invoice=${row.latest_patient_invoice_id}`}>{row.latest_patient_invoice_number || expenseState(row)}</StaffLink> : <StatusBadge tone={row.billable ? "warning" : "neutral"}>{expenseState(row)}</StatusBadge> },
      { id: "amount", label: copy.amount, accessor: row => Number(row.remaining_receivable_gross), width: 145, render: row => <span className="block text-right font-mono font-semibold tabular-nums">{formatMoneyAmount(row.billable ? row.remaining_receivable_gross : row.amount_gross, row.currency)}</span> },
      { id: "waiver", label: copy.actions, accessor: row => activeWaivers(row).length, width: 230, render: row => {
        const waivers = activeWaivers(row);
        const canWaiveRow = canWaive && row.paid_by !== "patient" && !row.order_service_billed
          && Number(row.remaining_receivable_gross) > 0;
        if (!waivers.length && !canWaiveRow) return null;
        return <div className="flex flex-col items-end gap-1">
          {waivers.map(waiver => <span key={waiver.id} className="flex flex-wrap items-center justify-end gap-1">
            <span title={copy.waivedBy(formatMoneyAmount(waiver.amount_gross, row.currency), waiver.reason)}><StatusBadge tone="neutral">{copy.waived} · {formatMoneyAmount(waiver.amount_gross, row.currency)}</StatusBadge></span>
            {canWaive && !row.settlement_closed ? <Button type="button" size="sm" variant="ghost" className="h-7 px-2 text-xs" disabled={saving} onClick={() => openWaiverAction({ kind: "reverse", expense: row, waiver })}><Undo2 className="size-3.5" />{copy.unwaive}</Button> : null}
          </span>)}
          {canWaiveRow ? <Button type="button" size="sm" variant="outline" className="h-7 px-2 text-xs" disabled={saving} onClick={() => openWaiverAction({ kind: "waive", expense: row, requestId: crypto.randomUUID() })}><Ban className="size-3.5" />{copy.waive}</Button> : null}
        </div>;
      } },
    ];
  }, [activeCurrency, billableConciergeIdSet, canWaive, copy, de, openWaiverAction, ordersById, saving, selectedExpenseIds, toggleExpense]);
  const readOnlyExpenseColumns = useMemo(
    () => expenseColumns.filter(column => column.id !== "select" && column.id !== "waiver"),
    [expenseColumns],
  );
  const expensesToolbarStart = useMemo(
    () => <AdminSectionTitle icon={ReceiptText}>{copy.expenses}</AdminSectionTitle>,
    [copy.expenses],
  );
  const waiverAmount = waiverAction
    ? formatMoneyAmount(waiverAction.kind === "waive" ? waiverAction.expense.remaining_receivable_gross : waiverAction.waiver.amount_gross, waiverAction.expense.currency)
    : "";
  const waiverReasonValid = waiverReason.trim().length >= 3 && waiverReason.trim().length <= 1000;

  const conciergeSection = <section className="overflow-hidden rounded-xl border border-border/70" data-testid="patient-billing-concierge">
    <div className="border-b border-border/60 px-4 py-3">
      <AdminSectionTitle icon={ConciergeBell}>{copy.concierge}</AdminSectionTitle>
    </div>
    {pricedConcierge.length === 0 ? <p className="px-4 py-5 text-sm text-muted-foreground">{copy.conciergeEmpty}</p> : <div className="divide-y divide-border/60">
      {pricedConcierge.map(service => {
        const state: ConciergeServiceState = service.order_id && !ordersById.has(service.order_id)
          ? "other_order"
          : conciergeServiceState(service, conciergeDraft);
        const checked = state === "selectable" && selectedConciergeIds.has(service.id);
        const amounts = conciergeLineAmounts(service, conciergeVatRate);
        const formattedServiceDate = service.service_date ? formatAppDate(service.service_date) : "";
        const rawDetailParts: ({ key: string; content: ReactNode } | null)[] = [
          formattedServiceDate ? { key: "date", content: formattedServiceDate } : null,
          { key: "order", content: service.order_number ?? copy.noOrderShort },
          {
            key: "amount",
            content: <span className="money">{`${formatBillingQuantity(service.quantity)} × ${formatMoneyAmount(service.unit_price ?? "0", service.currency)}`}</span>,
          },
          conciergeVatRate !== null ? { key: "vat", content: `${de ? "MwSt." : "НДС"} ${conciergeVatRate}%` } : null,
        ];
        const detailParts = rawDetailParts.filter((part): part is { key: string; content: ReactNode } => Boolean(part && part.content));
        const details = detailParts.map((part, index) => <Fragment key={part.key}>{index > 0 ? " · " : null}{part.content}</Fragment>);
        const body = <>
          <span className="min-w-0">
            <span className="block text-sm font-medium">{service.title}</span>
            <span className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
              <span>{details}</span>
              {state !== "selectable" ? <StatusBadge tone="neutral">{copy.conciergeState[state]}</StatusBadge> : null}
              {service.invoice_id ? <StaffLink className="font-mono font-semibold text-primary hover:underline" to={`/invoices?invoice=${encodeURIComponent(service.invoice_id)}`}>{service.invoice_number || copy.open}</StaffLink> : null}
              {!service.invoice_id && service.receipt_invoice_id ? <StaffLink className="font-mono font-semibold text-primary hover:underline" to={`/invoices?invoice=${encodeURIComponent(service.receipt_invoice_id)}`}>{service.receipt_invoice_number || copy.open}</StaffLink> : null}
            </span>
          </span>
          <span className="whitespace-nowrap font-mono text-sm font-semibold tabular-nums">{formatMoneyAmount(String(amounts.gross), service.currency)}</span>
        </>;
        if (readOnly) {
          return <div key={service.id} className="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-3 px-4 py-3">{body}</div>;
        }
        return <label key={service.id} className={cn("grid cursor-pointer grid-cols-[1.25rem_minmax(0,1fr)_auto] items-start gap-3 px-4 py-3", !checked && "bg-muted/15")}>
          <input className={checkboxClass} type="checkbox" checked={checked} disabled={saving || state !== "selectable"} aria-label={`${copy.concierge}: ${service.title}`} onChange={event => toggleConcierge(service, event.target.checked)} />
          {body}
        </label>;
      })}
    </div>}
    {unpricedConcierge.length ? <p className="border-t border-border/60 px-4 py-3 text-xs text-muted-foreground" data-testid="patient-billing-concierge-no-price">
      {hasCapability(user, "services.edit")
        ? copy.conciergeNoPrice(unpricedConcierge.length)
        : (lang === "de"
          ? `${unpricedConcierge.length} Leistung(en) ohne Verkaufspreis (Preis wird durch PM/CEO erfasst):`
          : `${unpricedConcierge.length} услуг(и) без цены продажи (цену указывает PM/CEO):`)}{" "}
      {unpricedConcierge.map((service, index) => <span key={service.id}>{index ? ", " : ""}<StaffLink className="font-medium text-primary hover:underline" to={`/services?service=${encodeURIComponent(service.id)}`}>{service.title}</StaffLink></span>)}
    </p> : null}
  </section>;

  const openServicesSection = <section className="overflow-hidden rounded-xl border border-border/70" data-testid="patient-billing-open-services">
    <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-3">
      <AdminSectionTitle icon={BriefcaseMedical}>{copy.openServices}</AdminSectionTitle>
      {!readOnly && selectableOpenServices.length > 0 ? (
        <Button type="button" variant="outline" size="sm" className="h-7 px-2.5 text-xs" disabled={saving} onClick={toggleAllOpenServices}>
          {allOpenServicesSelected ? copy.clearSelection : copy.selectAll}
        </Button>
      ) : null}
    </div>
    {visibleOpenServices.length === 0 ? (
      <p className="px-4 py-5 text-sm text-muted-foreground">
        {order && orderQuotes.length > 0 ? copy.selectQuote : copy.noOpenServices}
      </p>
    ) : <div className="divide-y divide-border/60">
      {visibleOpenServices.map(service => {
        const currencyMatches = service.currency.toUpperCase() === activeCurrency.toUpperCase();
        const checked = !readOnly && currencyMatches && selectedOpenServiceIds.has(service.id);
        const orderStatusLabel = copy.orderStatus[service.order_status] ?? service.order_status;
        const rawDetailParts: ({ key: string; content: ReactNode } | null)[] = [
          {
            key: "amount",
            content: <span className="money">{`${formatBillingQuantity(service.open_quantity)} × ${formatMoneyAmount(service.unit_price, service.currency)}`}</span>,
          },
          { key: "vat", content: `${de ? "MwSt." : "НДС"} ${service.vat_rate}%` },
          service.performed_by_name ? { key: "performer", content: service.performed_by_name } : null,
        ];
        const detailParts = rawDetailParts.filter((part): part is { key: string; content: ReactNode } => part !== null);
        const details = detailParts.map((part, index) => <Fragment key={part.key}>{index > 0 ? " · " : null}{part.content}</Fragment>);
        const body = <>
          <span className="min-w-0">
            <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium">
              <ServiceDay date={service.service_date} />
              {service.service_date_to && service.service_date_to !== service.service_date ? (
                <span className="text-xs text-muted-foreground">– {formatAppDate(service.service_date_to) || service.service_date_to}</span>
              ) : null}
              <span className="min-w-0">{service.description}</span>
              <span className="font-mono text-xs text-muted-foreground">{service.order_number} · {orderStatusLabel}</span>
              {service.is_cost_passthrough ? <StatusBadge tone="neutral">{copy.passthrough}</StatusBadge> : null}
              {!readOnly && !currencyMatches ? <StatusBadge tone="neutral">{copy.otherCurrency}</StatusBadge> : null}
            </span>
            <span className="mt-1 block text-xs text-muted-foreground">{details}</span>
          </span>
          <span className="whitespace-nowrap font-mono text-sm font-semibold tabular-nums">{formatMoneyAmount(service.open_gross, service.currency)}</span>
        </>;
        if (readOnly) {
          return <div key={service.id} data-testid="patient-billing-open-service" className="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-3 px-4 py-3">{body}</div>;
        }
        return <div key={service.id} data-testid="patient-billing-open-service" className={cn(!checked && "bg-muted/15")}>
          <label className="grid cursor-pointer grid-cols-[1.25rem_minmax(0,1fr)_auto] items-start gap-3 px-4 py-3">
            <input
              className={checkboxClass}
              type="checkbox"
              checked={checked}
              disabled={saving || !currencyMatches}
              aria-label={`${copy.openServices}: ${service.description}`}
              onChange={event => toggleOpenService(service, event.target.checked)}
            />
            {body}
          </label>
          {checked ? (
            <label className="block space-y-1 px-4 pb-3 pl-[2.75rem] text-xs text-muted-foreground">
              <span>{copy.comment}</span>
              <Input
                type="text"
                maxLength={INVOICE_LINE_COMMENT_MAX_LENGTH}
                disabled={saving}
                aria-label={`${copy.comment}: ${service.description}`}
                placeholder={copy.commentHint}
                value={openServiceComments[service.id] ?? service.invoice_note ?? ""}
                onChange={event => setOpenServiceComments(current => ({ ...current, [service.id]: event.target.value }))}
              />
            </label>
          ) : null}
        </div>;
      })}
    </div>}
  </section>;

  return <div className="mt-4 min-w-0 space-y-4" data-testid="patient-billing">
    <PatientTerminationSettlements patientId={patientId} lang={lang} onChanged={() => setRevision(value => value + 1)} />
    <section className="overflow-hidden rounded-xl border border-border/70 bg-card shadow-sm">
      <div className="flex flex-wrap items-start justify-between gap-3 border-b border-border/60 px-4 py-3">
        <h2 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={Wallet}>{copy.title}</SectionHeading></h2>
        <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => setRevision(value => value + 1)}><RefreshCw className={cn("size-3.5", busy && "animate-spin")} />{copy.retry}</Button>
      </div>
      {readOnly ? <div className="space-y-4 p-4" data-testid="patient-billing-read-only">
        <p className="flex items-center gap-2 rounded-xl border border-border/70 bg-muted/30 px-4 py-3 text-sm text-muted-foreground"><Eye className="size-4 shrink-0" />{copy.readOnly}</p>
        {error ? <Banner tone="error">{error}</Banner> : null}
        {openServicesSection}
        {conciergeSection}
        <DataTableSurface rows={allExpenses} columns={readOnlyExpenseColumns} rowId={getExpenseRowId} dictionary={t as unknown as Record<string, string>} defaultDensity="compact" storageKey={`patient-billing-expenses-read-${patientId}`} mobilePrimaryColumnId="document" mobileDetailColumnIds={READ_ONLY_EXPENSE_MOBILE_DETAIL_COLS} emptyState={copy.noExpenses} toolbarStart={expensesToolbarStart} />
      </div> : <form className="space-y-4 p-4" onSubmit={submit}>
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
          <Field label={copy.order}><NativeComboboxSelect value={orderId || "__none__"} disabled={busy || saving} onChange={event => { const nextOrderId = event.target.value === "__none__" ? "" : event.target.value; const nextOrder = nextOrderId ? ordersById.get(nextOrderId) : undefined; setOrderId(nextOrderId); if (nextOrder) setBillingCurrency(nextOrder.currency); setQuoteId(""); setSelectedLines([]); setLineComments({}); setSelectedOpenServices([]); setOpenServiceComments({}); setSelectedExpenses([]); setSelectedConcierge([]); setCreated(null); }}><option value="__none__">{copy.noOrder}</option>{workspace?.orders.map(item => <option key={item.id} value={item.id}>{item.order_number} · {item.cancellation_reason === "contract_terminated" ? (de ? "gekündigt" : "расторгнут") : copy.orderStatus[item.status] ?? item.status} · {item.currency}</option>)}</NativeComboboxSelect></Field>
          <Field label={copy.currency}><NativeComboboxSelect value={activeCurrency} disabled={Boolean(order) || busy || saving} onChange={event => { setBillingCurrency(event.target.value); setSelectedExpenses([]); setSelectedOpenServices([]); setOpenServiceComments({}); setSelectedConcierge([]); setCreated(null); }}>{currencyOptions.map(currency => <option key={currency} value={currency}>{currency}</option>)}</NativeComboboxSelect></Field>
          <Field label={copy.quote}><NativeComboboxSelect value={effectiveQuoteId || "__empty__"} disabled={!order || busy || saving} onChange={event => selectQuote(event.target.value === "__empty__" ? "" : event.target.value)}><option value="__empty__">{copy.noQuote}</option>{orderQuotes.map(item => <option key={item.id} value={item.id}>{item.quote_number}</option>)}</NativeComboboxSelect></Field>
          <Field label={copy.type}><NativeComboboxSelect value={invoiceType} disabled={saving} onChange={event => { const value = event.target.value as InvoiceType; setInvoiceType(value); setSelectedLines(serviceLines.map((line, index) => availableQuantity(line, value) > 0 ? index : -1).filter(index => index >= 0)); }}><option value="interim">{copy.interim}</option><option value="final">{copy.final}</option></NativeComboboxSelect></Field>
          <Field label={copy.due}><ReleaseDueDateField ariaLabel={copy.due} disabled={saving} value={dueDate} onChange={setDueDate} /></Field>
        </div>
        {error ? <Banner tone="error">{error}</Banner> : null}
        {billingWarnings.transitForSelectedExpenses.map(item => <div key={item.order.id} data-testid="patient-billing-transit-warning"><Banner tone="warning">{copy.transitWarning(item.order.order_number, item.names.join(", "))}</Banner></div>)}
        {billingWarnings.rebilledForTransitLines ? <div data-testid="patient-billing-rebilled-warning"><Banner tone="warning">{copy.rebilledWarning(billingWarnings.rebilledForTransitLines.lines.join(", "), billingWarnings.rebilledForTransitLines.expenses.map(expense => expense.latest_patient_invoice_number || expense.external_invoice_number).join(", "))}</Banner></div> : null}
        {created ? <div ref={createdRef} data-testid="patient-billing-created" role="status" className="rounded-xl border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"><div className="flex flex-wrap items-center justify-between gap-3"><span className="flex items-center gap-2"><CheckCircle2 className="size-4" />{created.invoice_number ? `${created.invoice_number}: ` : ""}{copy.success}</span><StaffLink className="inline-flex h-8 items-center rounded-lg bg-primary px-3 text-sm font-semibold text-primary-foreground" to={`/invoices?invoice=${created.id}`}>{copy.open}</StaffLink></div></div> : null}

        {!quote ? openServicesSection : <section className="overflow-hidden rounded-xl border border-border/70">
          <div className="border-b border-border/60 px-4 py-3"><AdminSectionTitle icon={BriefcaseMedical}>{copy.services}</AdminSectionTitle></div>
          {!serviceLines.some(line => availableQuantity(line, invoiceType) > 0) && !finalExtras.length && !creditLines.length ? <p className="px-4 py-5 text-sm text-muted-foreground">{overageOnly ? copy.overageOnly(formatMoneyAmount(String(overageTotal), activeCurrency)) : heldDraft ? <span data-testid="patient-billing-held-by-draft" className="flex flex-wrap items-center justify-between gap-3 text-amber-800 dark:text-amber-300"><span>{copy.heldByDraft}</span><StaffLink className="inline-flex h-8 items-center rounded-lg border border-border bg-card px-3 text-sm font-medium text-foreground hover:bg-muted" to={`/invoices?invoice=${heldDraft.id}`}>{copy.open}</StaffLink></span> : copy.noServices}</p> : <div className="divide-y divide-border/60">
            {serviceLines.map((line, index) => {
              const available = availableQuantity(line, invoiceType);
              if (available <= 0) return null;
              const checked = selectedLineSet.has(index);
              return <div key={`${quote.id}-${index}`} className={cn(!checked && "bg-muted/15")}><label className="grid cursor-pointer grid-cols-[1.25rem_minmax(0,1fr)_auto] items-start gap-3 px-4 py-3">
                <input className={checkboxClass} type="checkbox" checked={checked} disabled={saving || invoiceType === "final"} onChange={event => setSelectedLines(current => event.target.checked ? [...current, index] : current.filter(value => value !== index))} />
                <span className="min-w-0"><span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium"><ServiceDay date={line.service_date} /><span className="min-w-0">{line.description}</span></span><span className="mt-1 block text-xs text-muted-foreground"><span className="money">{formatBillingQuantity(available)} × {formatMoneyAmount(line.unit_price, activeCurrency)}</span> · {de ? "MwSt." : "НДС"} {line.vat_rate}%</span></span>
                <span className="whitespace-nowrap font-mono text-sm font-semibold tabular-nums">{formatMoneyAmount(String(lineGross(line, invoiceType)), activeCurrency)}</span>
              </label>
                {checked ? <label className="block space-y-1 px-4 pb-3 pl-[2.75rem] text-xs text-muted-foreground"><span>{copy.comment}</span><Input type="text" maxLength={INVOICE_LINE_COMMENT_MAX_LENGTH} disabled={saving} aria-label={`${copy.comment}: ${line.description}`} placeholder={copy.commentHint} value={lineComments[index] ?? ""} onChange={event => setLineComments(current => ({ ...current, [index]: event.target.value }))} /></label> : null}
              </div>;
            })}
            {creditLines.map((line, index) => {
              const creditQty = Number(line.not_delivered_credit_quantity ?? 0);
              return <div key={`${quote.id}-credit-${line.quote_line_index ?? index}`} data-testid="patient-billing-credit-line" className="grid grid-cols-[1.25rem_minmax(0,1fr)_auto] items-start gap-3 px-4 py-3">
                <span />
                <span className="min-w-0">
                  <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium"><ServiceDay date={line.service_date} /><span className="min-w-0">{line.description}</span></span>
                  <span className="mt-1 block text-xs text-amber-700 dark:text-amber-300">
                    {Number.isFinite(creditQty) && creditQty > 0 ? <><span className="money">{formatBillingQuantity(creditQty)} × {formatMoneyAmount(line.unit_price, activeCurrency)}</span> · </> : ""}
                    {de ? "MwSt." : "НДС"} {line.vat_rate}% · {de ? "nicht erbracht – Gutschrift" : "не оказано — возврат"}
                  </span>
                </span>
                <span className="whitespace-nowrap font-mono text-sm font-semibold tabular-nums text-amber-700 dark:text-amber-300">−{formatMoneyAmount(line.not_delivered_credit_gross, activeCurrency)}</span>
              </div>;
            })}
            {finalExtras.map(extra => <div key={extra.order_leistung_id} data-testid="patient-billing-final-extra" className="grid grid-cols-[1.25rem_minmax(0,1fr)_auto] items-start gap-3 px-4 py-3">
              <span />
              <span className="min-w-0"><span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-medium"><ServiceDay date={extra.service_date} /><span className="min-w-0">{extra.description}</span></span><span className="mt-1 block text-xs text-muted-foreground"><span className="money">{formatBillingQuantity(Number(extra.quantity))} × {formatMoneyAmount(extra.unit_price, activeCurrency)}</span> · {de ? "MwSt." : "НДС"} {extra.vat_rate}% · {de ? "nicht im Angebot" : "вне сметы"}</span></span>
              <span className="whitespace-nowrap font-mono text-sm font-semibold tabular-nums">{formatMoneyAmount(String(finalServiceAmounts(extra, Number(extra.quantity)).gross), activeCurrency)}</span>
            </div>)}
          </div>}
        </section>}

        {conciergeSection}

        <DataTableSurface rows={allExpenses} columns={expenseColumns} rowId={getExpenseRowId} dictionary={t as unknown as Record<string, string>} defaultDensity="compact" storageKey={`patient-billing-expenses-${patientId}`} mobilePrimaryColumnId="document" mobileDetailColumnIds={EXPENSE_MOBILE_DETAIL_COLS} emptyState={copy.noExpenses} toolbarStart={expensesToolbarStart} />
        {selectedReadyExpenses.length ? <section className="overflow-hidden rounded-xl border border-border/70" data-testid="patient-billing-expense-texts">
          <div className="border-b border-border/60 px-4 py-3"><AdminSectionTitle icon={ReceiptText}>{copy.lineTexts}</AdminSectionTitle></div>
          <div className="divide-y divide-border/60">
            {selectedReadyExpenses.map(expense => <label key={expense.id} className="block space-y-1 px-4 py-3 text-xs text-muted-foreground">
              <span className="font-mono">{expense.external_invoice_number}{expense.provider_name ? ` · ${expense.provider_name}` : ""}</span>
              <Input
                type="text"
                maxLength={REBILLED_LINE_TEXT_MAX_LENGTH}
                disabled={saving}
                aria-label={`${copy.lineText}: ${expense.external_invoice_number}`}
                aria-invalid={hasCyrillicText(expenseTexts[expense.id] ?? expense.line_description) || undefined}
                value={expenseTexts[expense.id] ?? expense.line_description ?? ""}
                onChange={event => setExpenseTexts(current => ({ ...current, [expense.id]: event.target.value }))}
              />
              {hasCyrillicText(expenseTexts[expense.id] ?? expense.line_description) ? <span className="block text-amber-700" data-testid="patient-billing-expense-text-cyrillic">{copy.lineTextCyrillic}</span> : null}
            </label>)}
          </div>
        </section> : null}

        <div className="sticky bottom-0 -mx-4 -mb-4 flex flex-wrap items-center justify-between gap-3 border-t border-border bg-card/95 px-4 py-3 backdrop-blur">
          <div><p className="text-xs text-muted-foreground">{copy.total}</p><p className="font-mono text-lg font-semibold tabular-nums">{formatMoneyAmount(String(total), activeCurrency)}</p></div>
          <div className="text-right"><Button type="submit" disabled={!canCreate || saving || !canSubmitDraft}>{saving ? <LoaderCircle className="size-4 animate-spin" /> : <FilePlus2 className="size-4" />}{saving ? copy.creating : copy.create}</Button>{!canSubmitDraft ? <p className="mt-1 text-xs text-muted-foreground">{copy.choose}</p> : null}</div>
        </div>
      </form>}
    </section>
    {waiverAction !== null ? (
    <Dialog open onOpenChange={open => { if (!open && !waiverBusy) setWaiverAction(null); }}>
      <DialogContent className="sm:max-w-lg">
        <form className="space-y-4" onSubmit={submitWaiverAction} data-testid="rebilling-waiver-dialog">
          <DialogHeader>
            <DialogTitle><SectionHeading icon={ReceiptText}>{waiverAction.kind === "reverse" ? copy.unwaiveTitle : copy.waiveTitle}</SectionHeading></DialogTitle>
            <DialogDescription>
              {waiverAction.expense.external_invoice_number}
              {waiverAction.expense.provider_name ? ` · ${waiverAction.expense.provider_name}` : ""}
            </DialogDescription>
          </DialogHeader>
          <p className="text-sm leading-6 text-foreground">
            {waiverAction.kind === "reverse" ? copy.unwaiveDescription(waiverAmount) : copy.waiveDescription(waiverAmount)}
          </p>
          <Field label={copy.reason}>
            <textarea className={cn(textareaClass, "min-h-20")} value={waiverReason} maxLength={1000} disabled={waiverBusy} aria-label={copy.reason} onChange={event => setWaiverReason(event.target.value)} />
            <p className="text-xs text-muted-foreground">{copy.reasonHint}</p>
          </Field>
          {waiverError ? <Banner tone="error">{waiverError}</Banner> : null}
          <div className="flex justify-end gap-2">
            <Button type="button" variant="outline" disabled={waiverBusy} onClick={() => setWaiverAction(null)}>{copy.cancel}</Button>
            <Button type="submit" disabled={waiverBusy || !waiverReasonValid}>
              {waiverBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
              {waiverAction.kind === "reverse" ? copy.unwaive : copy.waive}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
    ) : null}
  </div>;
}
