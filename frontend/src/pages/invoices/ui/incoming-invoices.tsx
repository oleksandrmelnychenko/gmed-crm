import { SectionHeading } from "@/components/ui/section-heading";
import { Suspense, lazy, useEffect, useRef, useState } from "react";
import { FileInput, HandCoins, Building2, Eye, LoaderCircle, RefreshCw, Search, UserRound, UserRoundCheck } from "lucide-react";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { DataTablePager } from "@/components/data-table/data-table-pager";
import type { ColumnDef } from "@/components/data-table/types";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { GuardedDateInput } from "./guarded-date-input";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Banner, StatusBadge } from "@/components/ui-shell";
import { StaffLink } from "@/components/staff-link";
import { apiFetch } from "@/lib/api";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { fetchDocumentBlob, openDocumentPreview } from "@/pages/documents/data/document-api";
import { fetchCompanyFinancialAccounts } from "@/pages/company-finance/data";
import { useFinanceAutoRefresh } from "@/pages/company-finance/use-finance-auto-refresh";
import type { CompanyFinancialAccount, CompanyProviderLiability } from "@/pages/company-finance/types";
import { formatMoneyAmount } from "@/lib/money";
import { runAsyncAction } from "@/pages/invoices/model/async-action";
import {
  canMarkInvoicePaidByPatient,
  patientBillingState,
  patientPaymentErrorReason,
  type PatientPaymentErrorReason,
} from "@/pages/invoices/model/incoming-invoice-payment";

const LazyProviderSettlementDialog = lazy(async () => {
  const mod = await import("@/pages/company-finance/provider-settlement-dialog");
  return { default: mod.ProviderSettlementDialog };
});

const EMPTY_ACCOUNTS: CompanyFinancialAccount[] = [];

type IncomingInvoice = CompanyProviderLiability & {
  currency: string;
  invoice_scope: string;
  patient_receivable_gross: string;
  allocated_receivable_gross: string;
  remaining_receivable_gross: string;
  order_service_billed?: boolean;
};
type Props = { canManage: boolean; patientId: string; orderId: string; reloadToken: number; onChanged: () => void };

function isStandalonePwa(): boolean {
  return (
    (typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(display-mode: standalone)").matches) ||
    Boolean(
      typeof window !== "undefined" &&
        (window.navigator as Navigator & { standalone?: boolean }).standalone,
    )
  );
}

async function downloadIncomingInvoiceDocument(documentId: string, fallbackName: string) {
  const { blob, filename } = await fetchDocumentBlob(documentId, true);
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename || `${fallbackName || "invoice"}.pdf`;
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

export function IncomingInvoices({ canManage, patientId, orderId, reloadToken, onChanged }: Props) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const [rows, setRows] = useState<IncomingInvoice[]>([]);
  const [total, setTotal] = useState(0);
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(0);
  const [refresh, setRefresh] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<IncomingInvoice | null>(null);
  const pendingSettlementRef = useRef<IncomingInvoice | null>(null);
  const [paymentChoice, setPaymentChoice] = useState<IncomingInvoice | null>(null);
  const [paymentBusy, setPaymentBusy] = useState(false);
  const paymentBusyRef = useRef(false);
  const [paymentError, setPaymentError] = useState<string | null>(null);
  const [paidOn, setPaidOn] = useState(() => appDateKey());
  const [paidOnRefused, setPaidOnRefused] = useState(false);
  const [loadedAccounts, setLoadedAccounts] = useState<{
    currency: string;
    items: CompanyFinancialAccount[];
  } | null>(null);
  const [opening, setOpening] = useState<string | null>(null);
  const { staffGo } = useStaffNavigate();
  useFinanceAutoRefresh(() => setRefresh((value) => value + 1), busy);
  const loadFailed = tx("Не удалось загрузить входящие счета.", "Eingangsrechnungen konnten nicht geladen werden.");
  const accountsFailed = tx("Не удалось загрузить счета компании.", "Unternehmenskonten konnten nicht geladen werden.");
  const loadFailedRef = useRef(loadFailed);
  const accountsFailedRef = useRef(accountsFailed);
  useEffect(() => {
    loadFailedRef.current = loadFailed;
    accountsFailedRef.current = accountsFailed;
  }, [accountsFailed, loadFailed]);

  useEffect(() => {
    let active = true;
    const params = new URLSearchParams({ page: String(page + 1), per_page: "25", search });
    if (patientId) params.set("patient_id", patientId);
    if (orderId) params.set("order_id", orderId);
    const timer = window.setTimeout(() => {
      if (!active) return;
      setBusy(true);
      void apiFetch<{ items: IncomingInvoice[]; total: number }>(`/external-invoices?${params}`, { forceFresh: true })
        .then((data) => { if (active) { setRows(data.items ?? []); setTotal(data.total ?? 0); setError(null); } })
        .catch(() => { if (active) setError(loadFailedRef.current); })
        .finally(() => { if (active) setBusy(false); });
    }, 150);
    return () => { active = false; window.clearTimeout(timer); };
  }, [page, search, patientId, orderId, refresh, reloadToken]);

  const selectedCurrency = selected?.currency;
  useEffect(() => {
    if (!selectedCurrency || !canManage) return;
    let active = true;
    void fetchCompanyFinancialAccounts(selectedCurrency, true)
      .then((data) => {
        if (active) setLoadedAccounts({ currency: selectedCurrency, items: data.items });
      })
      .catch(() => { if (active) setError(accountsFailedRef.current); });
    return () => { active = false; };
  }, [selectedCurrency, canManage, refresh]);

  const accounts =
    selectedCurrency && canManage && loadedAccounts?.currency === selectedCurrency
      ? loadedAccounts.items
      : EMPTY_ACCOUNTS;

  useEffect(() => {
    if (paymentChoice || !pendingSettlementRef.current) return;
    const nextSettlement = pendingSettlementRef.current;
    pendingSettlementRef.current = null;
    setSelected(nextSettlement);
  }, [paymentChoice]);

  async function preview(row: IncomingInvoice) {
    if (!row.source_document_id || opening) return;
    const standalonePwa = isStandalonePwa();
    const popup = standalonePwa ? null : window.open("", "_blank");
    if (!standalonePwa && !popup) {
      setError(tx("Разрешите открытие документа в новой вкладке.", "Erlauben Sie das Öffnen des Dokuments in einem neuen Tab."));
      return;
    }
    if (popup) popup.opener = null;
    setOpening(row.id);
    const sourceDocumentId = row.source_document_id;
    await runAsyncAction(
      async () => {
        if (standalonePwa) {
          await downloadIncomingInvoiceDocument(sourceDocumentId, row.external_invoice_number);
        } else {
          await openDocumentPreview(sourceDocumentId, loadFailed, popup);
        }
      },
      () => {
        popup?.close();
        setError(tx("Не удалось открыть оригинал счёта.", "Das Rechnungsoriginal konnte nicht geöffnet werden."));
      },
      () => setOpening(null),
    );
  }
  const money = (amount: string, currency: string) => formatMoneyAmount(amount, currency);
  const statusLabel = (row: IncomingInvoice) => {
    if (row.status === "cancelled") return tx("Отменён", "Storniert");
    if (row.status === "expected") return tx("Ожидается", "Erwartet");
    if (row.settlement_status === "paid_by_patient") return tx("Оплачен пациентом", "Vom Patienten bezahlt");
    if (row.settlement_status === "paid") return tx("Оплачен", "Bezahlt");
    if (row.status === "overdue") return tx("Просрочен", "Überfällig");
    if (row.settlement_status === "partial") return tx("Частично оплачен", "Teilweise bezahlt");
    if (row.status === "received") return tx("На проверке", "Zu prüfen");
    return tx("К оплате", "Zu zahlen");
  };
  const payerLabel = (row: IncomingInvoice) => row.paid_by === "patient"
    ? tx("Пациент", "Patient")
    : Number(row.company_paid_gross) > 0
      ? Number(row.remaining_gross) > 0 ? tx("GMED, частично", "GMED, teilweise") : "GMED"
      : tx("Не оплачен", "Unbezahlt");
  const patientBillingLabel = (row: IncomingInvoice) => {
    switch (patientBillingState(row)) {
      case "not_required": return tx("Не требуется", "Nicht erforderlich");
      case "order_service": return tx("Через услугу заказа", "Über die Auftragsleistung");
      case "billed": return tx("Выставлено / в черновике", "Berechnet / im Entwurf");
      case "partially_billed": return tx("Частично выставлено", "Teilweise berechnet");
      case "not_billed": return tx("Не выставлено", "Nicht berechnet");
      case "after_payment": return tx("После оплаты", "Nach Zahlung");
    }
  };
  const paymentErrorLabel = (reason: PatientPaymentErrorReason | null) => {
    if (reason === "company_invoice") return tx("Этот счёт не привязан к пациенту. Для него доступна только оплата GMED.", "Diese Rechnung ist keinem Patienten zugeordnet. Dafür ist nur eine Zahlung durch GMED möglich.");
    if (reason === "company_payment_exists") return tx("Сначала отмените проведённые оплаты GMED.", "Stornieren Sie zuerst die bereits gebuchten GMED-Zahlungen.");
    if (reason === "invalid_date") return tx("Укажите корректную дату оплаты, не позднее сегодняшней.", "Geben Sie ein gültiges Zahlungsdatum ein, das nicht nach dem heutigen Datum liegt.");
    if (reason === "not_approved") return tx("Сначала подтвердите неоплаченный входящий счёт.", "Prüfen Sie zuerst die unbezahlte Eingangsrechnung.");
    if (reason === "not_patient_paid") return tx("Счёт уже был изменён. Обновите список и повторите действие.", "Die Rechnung wurde bereits geändert. Aktualisieren Sie die Liste und versuchen Sie es erneut.");
    if (reason === "invoice_changed") return tx("Счёт был изменён. Обновите список и повторите действие.", "Die Rechnung wurde geändert. Aktualisieren Sie die Liste und versuchen Sie es erneut.");
    if (reason === "cancelled") return tx("У отменённого счёта нельзя менять способ оплаты.", "Bei einer stornierten Rechnung kann die Zahlungsart nicht geändert werden.");
    return tx("Не удалось изменить способ оплаты.", "Die Zahlungsart konnte nicht geändert werden.");
  };
  async function updatePatientPayment(row: IncomingInvoice, paid: boolean) {
    if (paid && !canMarkInvoicePaidByPatient(row)) {
      setPaymentError(paymentErrorLabel("company_invoice"));
      return;
    }
    const normalizedPaidOn = paidOn.trim();
    if (!normalizedPaidOn || paidOnRefused) {
      setPaymentError(paymentErrorLabel("invalid_date"));
      return;
    }
    if (paymentBusyRef.current) return;
    paymentBusyRef.current = true;
    setPaymentBusy(true);
    setPaymentError(null);
    setError(null);
    setPaymentChoice(null);
    await runAsyncAction(
      async () => {
        await apiFetch(`/external-invoices/${row.id}/patient-payment`, {
          method: "POST",
          body: JSON.stringify({ request_id: crypto.randomUUID(), paid, paid_on: normalizedPaidOn }),
        });
        setRefresh((value) => value + 1);
        onChanged();
      },
      (cause) => setError(paymentErrorLabel(patientPaymentErrorReason(cause))),
      () => {
        paymentBusyRef.current = false;
        setPaymentBusy(false);
      },
    );
  }
  async function approvePaymentChoice(row: IncomingInvoice) {
    if (paymentBusyRef.current) return;
    paymentBusyRef.current = true;
    setPaymentBusy(true);
    setPaymentError(null);
    await runAsyncAction(
      async () => {
        await apiFetch(`/external-invoices/${row.id}/approve`, { method: "POST", body: "{}" });
        setPaymentChoice(current => current?.id === row.id ? { ...current, status: "approved" } : current);
        setRefresh(value => value + 1);
        onChanged();
      },
      () => setPaymentError(tx("Не удалось подтвердить входящий счёт.", "Die Eingangsrechnung konnte nicht bestätigt werden.")),
      () => {
        paymentBusyRef.current = false;
        setPaymentBusy(false);
      },
    );
  }
  const columns: ColumnDef<IncomingInvoice>[] = [
    { id: "document", label: tx("Входящий счёт", "Eingangsrechnung"), accessor: row => row.external_invoice_number, required: true, pinned: "left", width: 200, render: row => <span className="font-mono font-semibold">{row.external_invoice_number}</span> },
    { id: "provider", label: tx("Поставщик", "Lieferant"), accessor: row => row.provider_name ?? "", width: 220, render: row => row.provider_name || "—" },
    { id: "status", label: tx("Статус", "Status"), accessor: statusLabel, width: 190, render: row => <StatusBadge tone={row.status === "cancelled" ? "neutral" : Number(row.remaining_gross) === 0 ? "success" : row.status === "received" || row.status === "expected" ? "warning" : row.status === "overdue" ? "error" : "info"}>{statusLabel(row)}</StatusBadge> },
    { id: "payer", label: tx("Кто оплатил", "Bezahlt von"), accessor: payerLabel, width: 145, render: row => <StatusBadge tone={row.paid_by === "patient" ? "info" : Number(row.company_paid_gross) > 0 ? "success" : "neutral"}>{payerLabel(row)}</StatusBadge> },
    { id: "patient_billing", label: tx("Счёт пациенту", "Patientenrechnung"), accessor: patientBillingLabel, width: 195, render: row => {
      const badge = <StatusBadge tone={patientBillingLabel(row) === tx("Не выставлено", "Nicht berechnet") ? "warning" : Number(row.remaining_receivable_gross) <= 0 && Number(row.patient_receivable_gross) > 0 ? "success" : "neutral"}>{patientBillingLabel(row)}</StatusBadge>;
      return row.patient_id && row.paid_by === "agency" ? <StaffLink to={`/patients/${row.patient_id}?tab=billing`} aria-label={`${tx("Открыть выставление пациенту", "Patientenabrechnung öffnen")}: ${row.patient_name}`}>{badge}</StaffLink> : badge;
    } },
    { id: "amount", label: tx("Сумма счёта", "Rechnungsbetrag"), accessor: row => Number(row.amount_gross), width: 150, render: row => <span className="font-mono tabular-nums">{money(row.amount_gross, row.currency)}</span> },
    { id: "paid", label: tx("Выплачено компанией", "Vom Unternehmen bezahlt"), accessor: row => Number(row.company_paid_gross), width: 180, render: row => <span className="font-mono tabular-nums">{money(row.company_paid_gross, row.currency)}</span> },
    { id: "remaining", label: tx("Осталось выплатить", "Noch zu zahlen"), accessor: row => Number(row.remaining_gross), width: 180, render: row => <span className={`font-mono font-semibold tabular-nums ${Number(row.remaining_gross) > 0 ? "text-rose-700 dark:text-rose-400" : ""}`}>{money(row.remaining_gross, row.currency)}</span> },
    { id: "due", label: tx("Срок оплаты", "Fällig am"), accessor: row => row.due_date, width: 140, render: row => row.due_date ? formatAppDate(row.due_date) || row.due_date : "—" },
    { id: "patient", label: tx("Пациент", "Patient"), accessor: row => row.patient_name, width: 210, render: row => row.patient_id ? <StaffLink to={`/patients/${row.patient_id}`}>{row.patient_name || row.patient_pid}</StaffLink> : tx("Расход компании", "Unternehmensausgabe") },
    { id: "order", label: tx("Заказ", "Auftrag"), accessor: row => row.order_number ?? "", width: 155, render: row => row.order_id ? <StaffLink to={`/orders/${row.order_id}`}>{row.order_number}</StaffLink> : row.patient_id ? <StatusBadge tone="warning">{tx("Без заказа", "Ohne Auftrag")}</StatusBadge> : "—" },
  ];
  return <section className="space-y-3" aria-label={tx("Входящие счета", "Eingangsrechnungen")}>
    {error ? <Banner tone="error">{error}</Banner> : null}
    <DataTableSurface rows={rows} columns={columns} rowId={row => row.id} loading={busy} defaultDensity="compact" storageKey="incoming-invoices"
      toolbarClassName="items-center"
      mobilePrimaryColumnId="document" mobileDetailColumnIds={["provider", "status", "payer", "patient_billing", "amount", "remaining", "patient", "order"]}
      toolbarStart={<>
        <span className="flex h-8 shrink-0 items-center"><AdminSectionTitle icon={FileInput}>{tx("Входящие счета", "Eingangsrechnungen")}</AdminSectionTitle></span>
        <span aria-hidden="true" className="mx-1 hidden h-4 w-px shrink-0 bg-border sm:inline-block" />
        <div className="relative w-full min-w-0 flex-1 max-sm:basis-full sm:min-w-48 sm:max-w-xs"><Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" /><Input className="h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs" type="search" aria-label={tx("Поиск входящих счетов", "Eingangsrechnungen suchen")} placeholder={tx("Номер, поставщик или пациент", "Nummer, Lieferant oder Patient")} value={search} onChange={event => { setSearch(event.target.value); setPage(0); }} /></div>
        <Button type="button" variant="outline" size="sm" className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" disabled={busy} onClick={() => setRefresh(value => value + 1)}><RefreshCw className="size-3.5" />{tx("Обновить", "Aktualisieren")}</Button>
      </>}
      toolbarAfter={<DataTablePager pageIndex={page} pageSize={25} totalRows={total} totalPages={Math.max(1, Math.ceil(total / 25))} previousLabel={tx("Назад", "Zurück")} nextLabel={tx("Далее", "Weiter")} onPageChange={setPage} />}
      emptyState={tx("Входящих счетов пока нет", "Noch keine Eingangsrechnungen")}
      onRowClick={row => {
        if (row.order_id && row.order_id !== orderId) {
          staffGo(`/orders/${row.order_id}?section=commercial&sub=supplier-invoices`);
        } else if (row.source_document_id) {
          void preview(row);
        } else if (row.patient_id && row.patient_id !== patientId) {
          staffGo(`/patients/${row.patient_id}?tab=billing`);
        }
      }}
      rowActionsWidth={canManage ? 124 : 44} rowActions={row => <div className="flex flex-wrap items-center justify-end gap-1.5">
        {row.source_document_id ? <Button type="button" size="icon-xs" variant="ghost" className="size-9 text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-6" disabled={Boolean(opening)} title={tx("Оригинал счёта", "Rechnungsoriginal")} aria-label={`${tx("Оригинал счёта", "Rechnungsoriginal")}: ${row.external_invoice_number}`} onClick={() => void preview(row)}>{opening === row.id ? <LoaderCircle className="size-3.5 animate-spin" /> : <Eye className="size-3.5" />}</Button> : null}
        {canManage && !["cancelled", "expected"].includes(row.status) ? <Button type="button" size="xs" variant="outline" className={row.paid_by === "unpaid" ? "min-h-9 border-primary/35 bg-primary/10 px-2.5 text-xs font-medium text-primary hover:border-primary hover:bg-primary hover:text-primary-foreground pointer-coarse:min-h-11 lg:pointer-fine:h-6 lg:pointer-fine:min-h-0" : "min-h-9 px-2.5 text-xs font-medium text-muted-foreground hover:text-foreground pointer-coarse:min-h-11 lg:pointer-fine:h-6 lg:pointer-fine:min-h-0"} disabled={paymentBusy} onClick={() => { setPaymentError(null); setPaidOn(appDateKey()); setPaidOnRefused(false); setPaymentChoice(row); }}>{tx("Оплата", "Zahlung")}</Button> : null}
      </div>} />
    {selected ? (
      <Suspense fallback={null}>
        <LazyProviderSettlementDialog
          liability={selected}
          accounts={accounts}
          locale={locale}
          onClose={() => setSelected(null)}
          onChanged={() => { setRefresh(value => value + 1); onChanged(); }}
        />
      </Suspense>
    ) : null}
    <Dialog open={Boolean(paymentChoice)} onOpenChange={(open) => { if (!open && !paymentBusy) { setPaymentError(null); setPaymentChoice(null); } }}>
      <DialogContent className="flex max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-xl sm:pb-0">
        <DialogHeader className="shrink-0 gap-1.5 border-b border-border/70 bg-muted/20 px-4 py-3.5 pr-12 sm:px-5 sm:pr-14">
          <DialogTitle className="flex min-w-0 items-center gap-2 text-base">
            <SectionHeading icon={HandCoins}>{tx("Оплата входящего счёта", "Zahlung der Eingangsrechnung")}</SectionHeading>
          </DialogTitle>
          <DialogDescription className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs leading-5">
            {paymentChoice ? <><span className="font-mono font-medium text-foreground">{paymentChoice.external_invoice_number}</span><span aria-hidden>·</span><span className="min-w-0 break-words">{paymentChoice.provider_name || "—"}</span></> : null}
          </DialogDescription>
        </DialogHeader>
        {paymentChoice ? <div className="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-4 sm:p-5">
          {paymentError ? <Banner tone="error">{paymentError}</Banner> : null}
          {paymentChoice.status === "received" ? <Banner tone="warning"><div className="flex flex-wrap items-center justify-between gap-3"><span>{tx("Сначала подтвердите реквизиты входящего счёта.", "Prüfen Sie zuerst die Eingangsrechnung.")}</span><Button type="button" size="sm" variant="outline" disabled={paymentBusy} onClick={() => void approvePaymentChoice(paymentChoice)}>{paymentBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}{tx("Подтвердить счёт", "Rechnung freigeben")}</Button></div></Banner> : null}
          {!canMarkInvoicePaidByPatient(paymentChoice) ? <Banner tone="warning">{tx("Это расход компании без привязки к пациенту. Его можно оплатить только через GMED.", "Dies ist eine Unternehmensausgabe ohne Patientenzuordnung. Sie kann nur über GMED bezahlt werden.")}</Banner> : null}
          {canMarkInvoicePaidByPatient(paymentChoice) && paymentChoice.paid_by !== "agency" ? (
            <label className="block space-y-1.5 text-xs font-medium text-muted-foreground">
              <span>{paymentChoice.paid_by === "patient" ? tx("Дата отмены оплаты пациентом", "Datum der Rücknahme (Patientenzahlung)") : tx("Дата оплаты пациентом", "Zahlungsdatum (Patient)")}</span>
              <GuardedDateInput key={paymentChoice.id} className="h-9 rounded-md bg-background text-base text-foreground pointer-coarse:text-base lg:text-sm" max={appDateKey()} value={paidOn} disabled={paymentBusy} onRefusedChange={setPaidOnRefused} onChange={(event) => { setPaidOn(event.target.value); setPaymentError(null); }} />
            </label>
          ) : null}
          <fieldset className="space-y-2">
            <legend><SectionHeading icon={UserRoundCheck}>{tx("Кто оплатил счёт?", "Wer hat die Rechnung bezahlt?")}</SectionHeading></legend>
            <div className={`grid gap-3 ${canMarkInvoicePaidByPatient(paymentChoice) ? "sm:grid-cols-2" : "sm:grid-cols-1"}`}>
              {canMarkInvoicePaidByPatient(paymentChoice) ? <button type="button" disabled={paymentBusy || !paidOn.trim() || paidOnRefused || paymentChoice.status === "received" || paymentChoice.paid_by === "agency"}
                className="group flex min-h-32 flex-col rounded-lg border border-border/70 bg-card p-3.5 text-left shadow-sm transition-colors hover:border-sky-300 hover:bg-sky-50/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50 dark:hover:border-sky-800 dark:hover:bg-sky-950/20"
                onClick={() => void updatePatientPayment(paymentChoice, paymentChoice.paid_by !== "patient")}>
                <span className="mb-3 flex items-center text-foreground"><UserRound className="size-5" /></span>
                <span className="block text-sm font-semibold text-foreground">{paymentChoice.paid_by === "patient" ? tx("Снова не оплачен", "Wieder unbezahlt") : tx("Пациент оплатил сам", "Patient hat selbst bezahlt")}</span>
              </button> : null}
              <button type="button" disabled={paymentBusy || paymentChoice.paid_by === "patient" || ["received", "expected"].includes(paymentChoice.status)}
                className="group flex min-h-32 flex-col rounded-lg border border-border/70 bg-card p-3.5 text-left shadow-sm transition-colors hover:border-primary/40 hover:bg-primary/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50"
                onClick={() => { setPaymentError(null); pendingSettlementRef.current = paymentChoice; setPaymentChoice(null); }}>
                <span className="mb-3 flex items-center text-foreground"><Building2 className="size-5" /></span>
                <span className="block text-sm font-semibold text-foreground">{Number(paymentChoice.company_paid_gross) > 0 ? tx("История оплат GMED", "GMED-Zahlungsverlauf") : tx("Оплатила GMED", "Von GMED bezahlt")}</span>
                <span className="mt-1 block text-xs text-muted-foreground">{tx("Дата, счёт и сумма выплаты указываются далее.", "Datum, Konto und Betrag werden im nächsten Schritt erfasst.")}</span>
              </button>
            </div>
          </fieldset>
        </div> : null}
        <div className="flex shrink-0 justify-end border-t border-border/70 bg-muted/20 px-4 py-3 pb-[max(0.75rem,var(--safe-area-bottom))] sm:px-5">
          <Button type="button" variant="outline" size="sm" className="min-h-9 w-full rounded-md pointer-coarse:min-h-11 sm:w-auto lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" disabled={paymentBusy} onClick={() => { setPaymentError(null); setPaymentChoice(null); }}>
            {tx("Закрыть", "Schließen")}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  </section>;
}
