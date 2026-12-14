import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { History, Link2, LoaderCircle, RotateCcw } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { Banner, EmptyCell, Field, InfoRow, StatusBadge, tokens } from "@/components/ui-shell";
import { formatAppDateTime } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount, moneyInputText, normalizeMoneyInput } from "@/lib/money";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";

import {
  createExternalInvoiceAllocation,
  fetchExternalInvoiceAllocations,
  reverseExternalInvoiceAllocation,
} from "../data/order-api";
import { runWithFinally } from "../model/async-task";
import type { ExternalInvoiceAllocationWorkspace } from "../model/types";

type ExternalInvoiceAllocationSheetProps = {
  open: boolean;
  orderId: string;
  externalInvoiceId: string | null;
  onOpenChange: (open: boolean) => void;
  onChanged: () => void | Promise<void>;
};

const ALLOCATION_ERROR_MESSAGES: Record<string, [de: string, ru: string]> = {
  "insufficient permissions": [
    "Für diese Aktion fehlen die Berechtigungen.",
    "Недостаточно прав для этого действия.",
  ],
  forbidden: [
    "Für diese Aktion fehlen die Berechtigungen.",
    "Недостаточно прав для этого действия.",
  ],
  "external invoice not found": [
    "Die Eingangsrechnung wurde nicht gefunden. Seite neu laden.",
    "Входящий счёт не найден. Обновите страницу.",
  ],
  "failed to load invoice allocations": [
    "Die Zuordnungen konnten nicht geladen werden.",
    "Не удалось загрузить распределения.",
  ],
  "positive allocation amount is required": [
    "Bitte einen positiven Zuordnungsbetrag angeben.",
    "Укажите положительную сумму распределения.",
  ],
  "request_id was already used for another receivable allocation": [
    "Diese Anfrage wurde bereits mit anderen Angaben gesendet. Bitte erneut versuchen.",
    "Этот запрос уже был отправлен с другими параметрами. Повторите попытку.",
  ],
  "external invoice has no allocatable patient receivable": [
    "Diese Eingangsrechnung hat keine zuordenbare Patientenforderung (storniert oder nicht weiterberechenbar).",
    "У этого входящего счёта нет суммы к распределению (счёт отменён или не перевыставляется пациенту).",
  ],
  "patient invoice not found": [
    "Die Patientenrechnung wurde nicht gefunden. Seite neu laden.",
    "Счёт пациента не найден. Обновите данные.",
  ],
  "invoices must share order, patient and currency": [
    "Eingangs- und Patientenrechnung müssen zu demselben Auftrag, Patienten und derselben Währung gehören.",
    "Входящий счёт и счёт пациента должны относиться к одному заказу, пациенту и валюте.",
  ],
  "patient invoice is not eligible for allocation": [
    "Diese Patientenrechnung kann nicht zugeordnet werden (Entwurf, storniert oder Anzahlungsrechnung).",
    "Этот счёт пациента нельзя использовать для распределения (черновик, отменён или авансовый счёт).",
  ],
  "allocation exceeds remaining external receivable": [
    "Der Betrag übersteigt die noch offene Forderung der Eingangsrechnung.",
    "Сумма превышает оставшееся требование по входящему счёту.",
  ],
  "allocation exceeds adjusted patient invoice total": [
    "Der Betrag übersteigt die verfügbare Summe der Patientenrechnung.",
    "Сумма превышает доступную сумму счёта пациента.",
  ],
  "allocation conflicts with current balances": [
    "Die Zuordnung steht im Konflikt mit den aktuellen Salden. Bitte neu laden und erneut versuchen.",
    "Распределение противоречит текущим балансам. Обновите данные и повторите попытку.",
  ],
  "failed to allocate receivable": [
    "Die Zuordnung konnte nicht gespeichert werden.",
    "Не удалось сохранить распределение.",
  ],
  "reversal note is required": [
    "Bitte geben Sie einen Grund für die Stornierung an.",
    "Укажите причину сторнирования.",
  ],
  "active allocation not found": [
    "Aktive Zuordnung nicht gefunden (möglicherweise bereits storniert).",
    "Активное распределение не найдено (возможно, оно уже сторнировано).",
  ],
  "failed to reverse allocation": [
    "Die Zuordnung konnte nicht storniert werden.",
    "Не удалось сторнировать распределение.",
  ],
};

export function localizeExternalInvoiceAllocationError(
  error: unknown,
  lang: string,
  fallback: string,
): string {
  const de = lang === "de";
  const status = error && typeof error === "object" && "status" in error
    ? (error as { status?: unknown }).status
    : undefined;
  const rawMessage = error instanceof Error ? error.message.trim() : "";
  const matched =
    ALLOCATION_ERROR_MESSAGES[rawMessage.toLowerCase()]
    ?? (status === 403 ? ALLOCATION_ERROR_MESSAGES["insufficient permissions"] : undefined);
  if (matched) return de ? matched[0] : matched[1];
  return rawMessage || fallback;
}

function suggestedAmount(workspace: ExternalInvoiceAllocationWorkspace, invoiceId: string) {
  const candidate = workspace.candidate_invoices.find((item) => item.id === invoiceId);
  const remaining = Number(workspace.remaining_receivable_gross);
  const capacity = Number(candidate?.allocatable_capacity ?? 0);
  if (!Number.isFinite(remaining) || !Number.isFinite(capacity)) return "";
  return moneyInputText(Math.max(0, Math.min(remaining, capacity)));
}

function AllocationHistorySection({
  workspace,
  currency,
  lang,
  busy,
  reversalNote,
  onReversalNoteChange,
  onReverse,
  onOpenInvoice,
}: {
  workspace: ExternalInvoiceAllocationWorkspace;
  currency: string;
  lang: string;
  busy: boolean;
  reversalNote: string;
  onReversalNoteChange: (value: string) => void;
  onReverse: (allocationId: string) => void;
  onOpenInvoice: (patientInvoiceId: string) => void;
}) {
  const hasActiveAllocations = workspace.allocations.some((item) => item.is_effective);

  return (
    <section className="space-y-3 border-t border-border pt-5">
      <h3 className="text-sm font-semibold text-foreground">
        <SectionHeading icon={History}>
          {lang === "de" ? "Zuordnungshistorie" : "История распределений"}
        </SectionHeading>
      </h3>
      {hasActiveAllocations ? (
        <Field htmlFor="allocation-reversal-note" label={lang === "de" ? "Stornogrund" : "Причина сторнирования"}>
          <Input
            id="allocation-reversal-note"
            value={reversalNote}
            onChange={(event) => onReversalNoteChange(event.target.value)}
            placeholder={lang === "de" ? "Pflichtfeld vor Storno" : "Обязательно перед сторно"}
            disabled={busy}
          />
        </Field>
      ) : null}
      {workspace.allocations.length === 0 ? (
        <EmptyCell>
          {lang === "de" ? "Noch keine Zuordnungen." : "Распределений пока нет."}
        </EmptyCell>
      ) : (
        <div className="space-y-2">
          {workspace.allocations.map((allocation) => (
            <article key={allocation.id} className="rounded-xl border border-border p-3">
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0">
                  <button
                    type="button"
                    className="inline-flex items-center gap-1.5 text-sm font-semibold text-sky-700 hover:text-sky-800"
                    onClick={() => onOpenInvoice(allocation.patient_invoice_id)}
                  >
                    <Link2 className="size-4" />
                    {allocation.invoice_number}
                  </button>
                  <p className="mt-1 text-xs text-muted-foreground">
                    {allocation.created_by_name ?? "—"} · {formatAppDateTime(allocation.created_at)}
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <StatusBadge
                    tone={
                      allocation.is_effective
                        ? "success"
                        : allocation.reversed_at
                          ? "neutral"
                          : allocation.invoice_status === "draft"
                            ? "warning"
                            : "neutral"
                    }
                  >
                    {allocation.is_effective
                      ? lang === "de" ? "Aktiv" : "Активно"
                      : allocation.reversed_at
                        ? lang === "de" ? "Storniert" : "Сторнировано"
                        : allocation.invoice_status === "draft"
                          ? lang === "de" ? "Entwurf" : "Черновик"
                          : lang === "de" ? "Inaktiv" : "Неактивно"}
                  </StatusBadge>
                  <span className="money text-sm font-semibold">
                    {formatMoneyAmount(allocation.amount_gross, currency)}
                  </span>
                </div>
              </div>
              {allocation.reversal_note ? (
                <p className="mt-2 rounded-lg bg-muted/40 px-3 py-2 text-xs text-muted-foreground">
                  {allocation.reversal_note}
                </p>
              ) : null}
              {allocation.is_effective ? (
                <div className="mt-3 flex justify-end">
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => onReverse(allocation.id)}
                    disabled={busy}
                  >
                    <RotateCcw className="size-4" />
                    {lang === "de" ? "Stornieren" : "Сторнировать"}
                  </Button>
                </div>
              ) : null}
            </article>
          ))}
        </div>
      )}
    </section>
  );
}

export function ExternalInvoiceAllocationSheet(props: ExternalInvoiceAllocationSheetProps) {
  if (!props.open) return null;
  return (
    <ExternalInvoiceAllocationSheetContent
      key={`${props.orderId}:${props.externalInvoiceId ?? ""}`}
      orderId={props.orderId}
      externalInvoiceId={props.externalInvoiceId}
      onOpenChange={props.onOpenChange}
      onChanged={props.onChanged}
    />
  );
}

function ExternalInvoiceAllocationSheetContent({
  orderId,
  externalInvoiceId,
  onOpenChange,
  onChanged,
}: Omit<ExternalInvoiceAllocationSheetProps, "open">) {
  const { lang } = useLang();
  const { staffGo } = useStaffNavigate();
  const [workspace, setWorkspace] = useState<ExternalInvoiceAllocationWorkspace | null>(null);
  const [loading, setLoading] = useState(() => Boolean(orderId && externalInvoiceId));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [patientInvoiceId, setPatientInvoiceId] = useState("");
  const [amountGross, setAmountGross] = useState("");
  const allocationRequestIdRef = useRef<string | null>(null);
  const [reversalNote, setReversalNote] = useState("");

  const applyLoadedWorkspace = useCallback((next: ExternalInvoiceAllocationWorkspace) => {
    setWorkspace(next);
    const nextInvoiceId = next.candidate_invoices[0]?.id ?? "";
    setPatientInvoiceId(nextInvoiceId);
    setAmountGross(suggestedAmount(next, nextInvoiceId));
  }, []);

  const reloadWorkspace = useCallback(async () => {
    if (!orderId || !externalInvoiceId) return;
    setLoading(true);
    setError("");
    await runWithFinally(
      async () => {
        try {
          const next = await fetchExternalInvoiceAllocations(orderId, externalInvoiceId);
          applyLoadedWorkspace(next);
        } catch (loadError) {
          setError(
            localizeExternalInvoiceAllocationError(
              loadError,
              lang,
              lang === "de"
                ? "Die Zuordnungen konnten nicht geladen werden."
                : "Не удалось загрузить распределения.",
            ),
          );
        }
      },
      () => {
        setLoading(false);
      },
    );
  }, [applyLoadedWorkspace, externalInvoiceId, lang, orderId]);

  useEffect(() => {
    if (!orderId || !externalInvoiceId) return;
    let active = true;
    fetchExternalInvoiceAllocations(orderId, externalInvoiceId)
      .then((next) => {
        if (!active) return;
        applyLoadedWorkspace(next);
        setError("");
      })
      .catch((loadError) => {
        if (!active) return;
        setError(
          localizeExternalInvoiceAllocationError(
            loadError,
            lang,
            lang === "de"
              ? "Die Zuordnungen konnten nicht geladen werden."
              : "Не удалось загрузить распределения.",
          ),
        );
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [applyLoadedWorkspace, externalInvoiceId, lang, orderId]);

  const selectedCandidate = useMemo(
    () => workspace?.candidate_invoices.find((candidate) => candidate.id === patientInvoiceId),
    [patientInvoiceId, workspace?.candidate_invoices],
  );
  const normalizedAmount = normalizeMoneyInput(amountGross) ?? "";
  const numericAmount = Number(normalizedAmount);
  const allocationLimit = Math.min(
    Number(workspace?.remaining_receivable_gross ?? 0),
    Number(selectedCandidate?.allocatable_capacity ?? 0),
  );
  const canAllocate = Number.isFinite(numericAmount) && numericAmount > 0 && numericAmount <= allocationLimit;

  async function handleAllocate() {
    if (!externalInvoiceId || !patientInvoiceId || busy || loading || !canAllocate) return;
    const allocationRequestId = allocationRequestIdRef.current ?? crypto.randomUUID();
    allocationRequestIdRef.current = allocationRequestId;
    setBusy(true);
    setError("");
    await runWithFinally(
      async () => {
        try {
          await createExternalInvoiceAllocation(
            orderId,
            externalInvoiceId,
            allocationRequestId,
            patientInvoiceId,
            normalizedAmount,
          );
          allocationRequestIdRef.current = null;
          await reloadWorkspace();
          await onChanged();
        } catch (saveError) {
          if (
            saveError instanceof Error
            && saveError.message.toLowerCase().includes("request_id was already used")
          ) {
            allocationRequestIdRef.current = null;
          }
          setError(
            localizeExternalInvoiceAllocationError(
              saveError,
              lang,
              lang === "de"
                ? "Die Zuordnung konnte nicht gespeichert werden."
                : "Не удалось сохранить распределение.",
            ),
          );
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  async function handleReverse(allocationId: string) {
    if (busy || loading) return;
    if (!externalInvoiceId || !reversalNote.trim()) {
      setError(
        lang === "de"
          ? "Bitte geben Sie einen Grund für die Stornierung an."
          : "Укажите причину сторнирования.",
      );
      return;
    }
    setBusy(true);
    setError("");
    await runWithFinally(
      async () => {
        try {
          await reverseExternalInvoiceAllocation(
            orderId,
            externalInvoiceId,
            allocationId,
            reversalNote.trim(),
          );
          setReversalNote("");
          await reloadWorkspace();
          await onChanged();
        } catch (reverseError) {
          setError(
            localizeExternalInvoiceAllocationError(
              reverseError,
              lang,
              lang === "de"
                ? "Die Zuordnung konnte nicht storniert werden."
                : "Не удалось сторнировать распределение.",
            ),
          );
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  const currency = workspace?.currency ?? "EUR";

  return (
    <Sheet open onOpenChange={(next) => !busy && onOpenChange(next)}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <AdminSheetScaffold
          icon={Link2}
          title={lang === "de" ? "Patientenrechnung zuordnen" : "Связать со счётом пациента"}
          description={
            workspace
              ? `${workspace.external_invoice_number} · ${currency}`
              : lang === "de"
                ? "Eingangsrechnung und Patientenrechnung abstimmen."
                : "Сверка входящего счёта и счёта пациента."
          }
          footer={
            <SheetFormFooter
              cancelLabel={lang === "de" ? "Schließen" : "Закрыть"}
              submitLabel={lang === "de" ? "Zuordnung speichern" : "Сохранить распределение"}
              submittingLabel={lang === "de" ? "Wird gespeichert…" : "Сохранение…"}
              submitting={busy}
              submitDisabled={
                loading ||
                !workspace ||
                !patientInvoiceId ||
                !canAllocate ||
                Number(workspace.remaining_receivable_gross) <= 0
              }
              onCancel={() => onOpenChange(false)}
              onSubmit={() => void handleAllocate()}
            />
          }
        >
          {loading && !workspace ? (
            <div className="flex min-h-56 items-center justify-center">
              <LoaderCircle className="size-6 animate-spin text-muted-foreground" />
            </div>
          ) : (
            <div className="space-y-5 p-5">
              {error ? <Banner tone="error">{error}</Banner> : null}

              {workspace ? (
                <>
                  <div className="grid gap-3 sm:grid-cols-3">
                    <InfoRow
                      className={cn("rounded-xl px-3 py-3", tokens.surface.mutedCard)}
                      label={lang === "de" ? "Patientenforderung" : "Требование к пациенту"}
                      value={<span className="money">{formatMoneyAmount(workspace.patient_receivable_gross, currency)}</span>}
                    />
                    <InfoRow
                      className={cn("rounded-xl px-3 py-3", tokens.surface.mutedCard)}
                      label={lang === "de" ? "Bereits zugeordnet" : "Уже распределено"}
                      value={<span className="money">{formatMoneyAmount(workspace.allocated_receivable_gross, currency)}</span>}
                    />
                    <InfoRow
                      className={cn("rounded-xl px-3 py-3", tokens.surface.mutedCard)}
                      label={lang === "de" ? "Noch zuzuordnen" : "Осталось распределить"}
                      value={<span className="money">{formatMoneyAmount(workspace.remaining_receivable_gross, currency)}</span>}
                    />
                  </div>

                  <form
                    className="space-y-4"
                    onSubmit={(event) => {
                      event.preventDefault();
                      void handleAllocate();
                    }}
                  >
                    <Field htmlFor="allocation-patient-invoice" label={lang === "de" ? "Patientenrechnung" : "Счёт пациента"}>
                      <NativeComboboxSelect
                        id="allocation-patient-invoice"
                        className="h-10 w-full rounded-md border border-input bg-background px-3 text-sm"
                        value={patientInvoiceId}
                        onChange={(event) => {
                          const nextId = event.target.value;
                          setPatientInvoiceId(nextId);
                          setAmountGross(suggestedAmount(workspace, nextId));
                        }}
                        disabled={busy || workspace.candidate_invoices.length === 0}
                      >
                        {workspace.candidate_invoices.length === 0 ? (
                          <option value="">
                            {lang === "de" ? "Keine geeignete Rechnung" : "Нет подходящего счёта"}
                          </option>
                        ) : null}
                        {workspace.candidate_invoices.map((candidate) => (
                          <option key={candidate.id} value={candidate.id}>
                            {candidate.invoice_number} · {formatMoneyAmount(candidate.total_gross, currency)}
                            {` · ${lang === "de" ? "Kapazität" : "доступно"} ${formatMoneyAmount(candidate.allocatable_capacity, currency)}`}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                    {selectedCandidate ? (
                      <p className="text-xs text-muted-foreground">
                        {lang === "de" ? "Offener Rechnungsbetrag" : "Остаток по счёту"}: <span className="money">{formatMoneyAmount(selectedCandidate.balance_due, currency)}</span> · {lang === "de" ? "bereits aus Quellen zugeordnet" : "уже распределено из источников"}: <span className="money">{formatMoneyAmount(selectedCandidate.allocated_source_receivable, currency)}</span>
                      </p>
                    ) : null}
                    <Field htmlFor="allocation-amount" label={lang === "de" ? "Quellforderung zuordnen" : "Сумма требования к распределению"}>
                      <Input
                        id="allocation-amount"
                        inputMode="decimal"
                        value={amountGross}
                        onChange={(event) => setAmountGross(event.target.value)}
                        disabled={busy || !patientInvoiceId}
                      />
                    </Field>
                    <Banner tone="warning">
                      {lang === "de"
                        ? "Zugeordnet wird die ursprüngliche Patientenforderung aus der Eingangsrechnung – nicht der Aufschlag oder die MwSt. der Patientenrechnung."
                        : "Распределяется исходное требование из входящего счёта, а не наценка или НДС счёта пациента."}
                    </Banner>
                  </form>

                  <AllocationHistorySection
                    workspace={workspace}
                    currency={currency}
                    lang={lang}
                    busy={busy}
                    reversalNote={reversalNote}
                    onReversalNoteChange={setReversalNote}
                    onReverse={(id) => void handleReverse(id)}
                    onOpenInvoice={(id) => staffGo(`/invoices?invoice=${encodeURIComponent(id)}`)}
                  />
                </>
              ) : null}
            </div>
          )}
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}
