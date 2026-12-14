import { type ReactNode, useEffect, useId, useMemo, useRef, useState } from "react";
import { LoaderCircle, Plus, ReceiptText, ShoppingBasket, Trash2, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  FieldLabelWithAudience,
  fieldAudienceInputClass,
} from "@/components/ui/field-audience-badge";
import { FilePicker } from "@/components/ui/file-picker";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { Field } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { moneyInputProblem, parseMoneyInput } from "@/lib/money";
import { cn } from "@/lib/utils";
import {
  approveProviderInvoice,
  createCompanyProviderPayment,
  fetchCompanyFinancialAccounts,
} from "@/pages/company-finance/data";
import type { CompanyFinancialAccount } from "@/pages/company-finance/types";
import { fetchAgencyServices } from "@/pages/contracts/data/contracts-api";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { GuardedDateInput } from "@/pages/invoices/ui/guarded-date-input";

import {
  addOrderBasketItem,
  removeOrderBasketItem,
  updateOrderBasketItem,
  uploadOutlayDocument,
} from "../../data/order-basket-api";
import { runWithFinally } from "../../model/async-task";
import {
  DAY_BEFORE_ORDER_WARNING_DAYS,
  amountInputText,
  basketCatalogServiceLabel,
  basketDateLabel,
  basketQuantityProblem,
  basketQuantityProblemMessage,
  basketUnitRequiresWholeNumber,
  dayFarBeforeOrder,
  formatBasketQuantityInput,
  outlayKindLabel,
  parseBasketQuantity,
  type BasketItem,
  type OrderBasket,
  type OutlayKind,
} from "../../model/order-basket";
import { localizeBasketError } from "../../model/order-basket-errors";
import { serviceBillingUnitLabel } from "../../model/order-service-presentation";
import {
  NUMBER,
  OUTLAY_RECEIPT_ACCEPT,
  OUTLAY_RECEIPT_MAX_BYTES,
  accountPaymentMethod,
  type BasketOutlayDraft,
  type BasketProviderOption,
  type PaymentMethod,
  type Tx,
} from "./basket-shared";

const OUTLAY_PREFIX_RE = /^Kostenübernahme:\s*/;
const OUTLAY_KINDS = ["patient_invoice", "subcontractor"] as const;
const EMPTY_PROVIDER_OPTIONS: BasketProviderOption[] = [];

export function RemoveBasketItemDialog({
  item,
  orderId,
  lang,
  tx,
  money,
  onClose,
  onRemoved,
}: {
  item: BasketItem;
  orderId: string;
  lang?: Lang;
  tx: Tx;
  money?: (value: unknown) => string;
  onClose: () => void;
  onRemoved: () => void;
}) {
  const resolvedLang: Lang = lang ?? (tx("ru", "de") === "de" ? "de" : "ru");
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fieldId = useId();
  const trimmedReason = reason.trim();
  const valid = trimmedReason.length >= 3;

  async function submit() {
    if (!valid || busy) return;
    setBusy(true);
    setError(null);
    await runWithFinally(
      async () => {
        try {
          await removeOrderBasketItem(orderId, item.id, trimmedReason);
          toast.success(tx("Позиция удалена из корзины", "Position aus dem Leistungskorb entfernt"));
          onRemoved();
          onClose();
        } catch (reason_) {
          setError(localizeBasketError(reason_, resolvedLang, tx("Не удалено", "Nicht entfernt")));
        }
      },
      () => setBusy(false),
    );
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent className="sm:max-w-md" data-testid="remove-basket-item-dialog">
        <DialogHeader>
          <DialogTitle>
            <SectionHeading icon={Trash2}>{tx("Удалить из корзины", "Aus dem Leistungskorb entfernen")}</SectionHeading>
          </DialogTitle>
        </DialogHeader>
        <div className="space-y-1 rounded-lg border border-border/70 bg-muted/25 px-3 py-2">
          <p className="break-words text-sm font-medium text-foreground">{item.description}</p>
          <p className={cn(NUMBER, "text-xs text-muted-foreground")}>
            {basketDateLabel(item)}
            {" · "}
            {Number(item.quantity).toLocaleString("de-DE")}
            {money ? ` × ${money(item.unit_price)} · ${money(item.gross)}` : ""}
          </p>
        </div>
        <Field htmlFor={fieldId} label={tx("Причина", "Grund")} required>
          <Input
            id={fieldId}
            value={reason}
            maxLength={1000}
            disabled={busy}
            placeholder={tx("Например: добавлено по ошибке или дубликат", "z. B. versehentlich erfasst oder Duplikat")}
            onChange={(event) => setReason(event.target.value)}
          />
        </Field>
        {trimmedReason.length > 0 && trimmedReason.length < 3 ? (
          <p className="text-xs text-muted-foreground">
            {tx("Укажите не менее 3 символов.", "Bitte mindestens 3 Zeichen angeben.")}
          </p>
        ) : null}
        {error ? <p role="alert" className="text-sm text-destructive">{error}</p> : null}
        <DialogFooter>
          <Button type="button" variant="outline" disabled={busy} onClick={onClose}>{tx("Отмена", "Abbrechen")}</Button>
          <Button
            type="button"
            variant="destructive"
            disabled={!valid || busy}
            data-testid="remove-basket-item-confirm"
            onClick={() => void submit()}
          >
            {busy ? <LoaderCircle className="size-4 animate-spin" /> : <Trash2 className="size-4" />}
            {tx("Удалить", "Entfernen")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function FieldProblem({ show, testId, children }: { show: boolean; testId: string; children: ReactNode }) {
  if (!show) return null;
  return (
    <p role="alert" className="text-xs text-destructive" data-testid={testId}>
      {children}
    </p>
  );
}

export function basketItemFormProblems(input: {
  outlay: boolean;
  editing: boolean;
  factsEditable: boolean;
  serviceId: string;
  quantityProblem: ReturnType<typeof basketQuantityProblem>;
  description: string;
  amountValue: number | null;
  outlayKind: OutlayKind | "";
  reasonRequired: boolean;
  billable: boolean;
  reason: string;
  fileTooLarge: boolean;
}) {
  return {
    service: !input.outlay && !input.editing && !input.serviceId,
    quantity: !input.outlay && input.factsEditable && input.quantityProblem !== null,
    description: input.outlay && !input.description.trim(),
    amount: input.outlay && (input.amountValue === null || input.amountValue <= 0),
    kind: input.outlay && !input.outlayKind,
    reason: input.reasonRequired && !input.billable && !input.reason.trim(),
    receiptTooLarge: input.outlay && input.factsEditable && input.fileTooLarge,
  };
}

type OutlayFieldsProps = {
  ids: {
    provider: string;
    description: string;
    amount: string;
    from: string;
    account: string;
    method: string;
    file: string;
  };
  lang: Lang;
  tx: Tx;
  de: boolean;
  today: string;
  editing: boolean;
  item: BasketItem | null;
  factsEditable: boolean;
  billable: boolean;
  recordsPayment: boolean;
  selectedProvider: BasketProviderOption | null;
  providerOptions: readonly BasketProviderOption[];
  providerLookup: { query: string; items: BasketProviderOption[]; error: boolean } | null;
  providerQuery: string;
  description: string;
  outlayKind: OutlayKind | "";
  amount: string;
  from: string;
  accountId: string;
  method: PaymentMethod;
  accounts: readonly CompanyFinancialAccount[];
  file: File | null;
  fileTooLarge: boolean;
  filePickerKey: number;
  paymentDayMissing: boolean;
  showDescriptionError: boolean;
  showKindError: boolean;
  showAmountError: boolean;
  showPaymentDayError: boolean;
  onProviderSearchChange: (value: string) => void;
  onSelectProvider: (providerId: string) => void;
  onDescriptionChange: (value: string) => void;
  onOutlayKindChange: (value: OutlayKind) => void;
  onAmountChange: (value: string) => void;
  onFromChange: (value: string) => void;
  onDateRefusedChange: (refused: boolean) => void;
  onAccountChange: (accountId: string) => void;
  onMethodChange: (method: PaymentMethod) => void;
  onChooseReceipt: (file: File | null) => void;
  onRemoveReceipt: () => void;
};

function OutlayItemFields({
  ids,
  lang,
  tx,
  de,
  today,
  editing,
  item,
  factsEditable,
  billable,
  recordsPayment,
  selectedProvider,
  providerOptions,
  providerLookup,
  providerQuery,
  description,
  outlayKind,
  amount,
  from,
  accountId,
  method,
  accounts,
  file,
  fileTooLarge,
  filePickerKey,
  paymentDayMissing,
  showDescriptionError,
  showKindError,
  showAmountError,
  showPaymentDayError,
  onProviderSearchChange,
  onSelectProvider,
  onDescriptionChange,
  onOutlayKindChange,
  onAmountChange,
  onFromChange,
  onDateRefusedChange,
  onAccountChange,
  onMethodChange,
  onChooseReceipt,
  onRemoveReceipt,
}: OutlayFieldsProps) {
  return (
    <>
      <Field
        htmlFor={ids.provider}
        label={tx("Провайдер (необязательно)", "Anbieter (optional)")}
        className="sm:col-span-2"
      >
        <NativeComboboxSelect
          id={ids.provider}
          data-testid="basket-outlay-provider"
          value={selectedProvider?.id ?? ""}
          disabled={!factsEditable}
          onSearchChange={onProviderSearchChange}
          emptyLabel={
            providerLookup?.query !== providerQuery
              ? tx("Поиск…", "Suche…")
              : providerLookup?.error
                ? tx("Список провайдеров недоступен — введите название ниже вручную.", "Anbieterliste nicht verfügbar — Namen unten manuell eingeben.")
                : tx("Провайдер не найден — оставьте пустым и введите вручную ниже.", "Kein Anbieter gefunden — leer lassen und unten manuell eingeben.")
          }
          onChange={(event) => onSelectProvider(event.target.value)}
        >
          <option value="">{tx("Не выбран (ввести вручную ниже)", "Kein Anbieter (unten manuell)")}</option>
          {providerOptions.map((candidate) => (
            <option
              key={candidate.id}
              value={candidate.id}
              data-search-text={[candidate.name, candidate.legal_name, candidate.address_city, candidate.address_street].filter(Boolean).join(" ")}
            >
              {[candidate.name, candidate.address_city, candidate.address_street].filter(Boolean).join(" · ")}
            </option>
          ))}
        </NativeComboboxSelect>
      </Field>
      <Field
        htmlFor={ids.description}
        label={
          <FieldLabelWithAudience audience={billable ? "patient" : "internal"} lang={lang}>
            {tx("Счёт: кем выставлен, №", "Rechnung: Aussteller, Nr.")}
          </FieldLabelWithAudience>
        }
        required
        className="sm:col-span-2"
      >
        <Input
          id={ids.description}
          value={description}
          maxLength={400}
          disabled={!factsEditable}
          aria-invalid={showDescriptionError || undefined}
          className={cn(
            fieldAudienceInputClass(billable ? "patient" : "internal"),
            showDescriptionError && "border-destructive",
          )}
          onChange={(event) => onDescriptionChange(event.target.value)}
        />
        <FieldProblem show={showDescriptionError} testId="basket-item-problem-description">
          {tx("Укажите, кем выставлен счёт.", "Bitte den Aussteller der Rechnung angeben.")}
        </FieldProblem>
      </Field>
      <div className="sm:col-span-2">
        <span className="mb-1.5 block text-xs font-medium">
          {tx("Вид счёта", "Art der Rechnung")} <span className="text-destructive">*</span>
        </span>
        <div role="radiogroup" className="inline-flex flex-wrap rounded-lg border border-border/70 p-0.5">
          {OUTLAY_KINDS.map((kind) => (
            <button
              key={kind}
              type="button"
              role="radio"
              aria-checked={outlayKind === kind}
              disabled={!factsEditable}
              className={cn(
                "rounded-md px-2.5 py-1 text-xs font-medium",
                outlayKind === kind ? "bg-primary text-primary-foreground" : "text-muted-foreground hover:bg-muted/60",
              )}
              onClick={() => onOutlayKindChange(kind)}
            >
              {outlayKindLabel(kind, de)}
            </button>
          ))}
        </div>
        <FieldProblem show={showKindError} testId="basket-item-problem-kind">
          {tx("Выберите вид счёта.", "Bitte die Art der Rechnung wählen.")}
        </FieldProblem>
      </div>
      <Field htmlFor={ids.amount} label={tx("Сумма (без НДС)", "Betrag (ohne USt.)")} required>
        <MoneyInput
          id={ids.amount}
          value={amount}
          disabled={!factsEditable}
          className={NUMBER}
          onChange={(event) => onAmountChange(event.target.value)}
        />
        <FieldProblem show={showAmountError} testId="basket-item-problem-amount">
          {tx("Укажите сумму.", "Bitte den Betrag angeben.")}
        </FieldProblem>
      </Field>
      <Field
        htmlFor={ids.from}
        label={recordsPayment && accountId ? tx("Дата оплаты", "Zahlungsdatum") : tx("Дата оплаты (необязательно)", "Zahlungsdatum (optional)")}
        required={recordsPayment && Boolean(accountId)}
      >
        <GuardedDateInput
          id={ids.from}
          max={today}
          value={from}
          disabled={!factsEditable}
          onChange={(event) => onFromChange(event.target.value)}
          onRefusedChange={onDateRefusedChange}
        />
        <FieldProblem show={showPaymentDayError && paymentDayMissing} testId="basket-outlay-payment-day-missing">
          {tx("Укажите дату оплаты.", "Bitte das Zahlungsdatum angeben.")}
        </FieldProblem>
      </Field>
      {recordsPayment ? (
        <>
          <Field htmlFor={ids.account} label={tx("Оплачено GMED со счёта", "Von GMED bezahlt über Konto")}>
            <NativeComboboxSelect
              id={ids.account}
              value={accountId}
              onChange={(event) => onAccountChange(event.target.value)}
            >
              <option value="">—</option>
              {accounts.map((account) => (
                <option key={account.id} value={account.id}>{account.name}</option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <Field htmlFor={ids.method} label={tx("Способ оплаты", "Zahlungsart")}>
            <NativeComboboxSelect
              id={ids.method}
              value={method}
              disabled={!accountId}
              onChange={(event) => onMethodChange(event.target.value as PaymentMethod)}
            >
              <option value="bank_transfer">{tx("Банковский перевод", "Überweisung")}</option>
              <option value="cash">{tx("Наличные", "Bar")}</option>
              <option value="card">{tx("Карта", "Karte")}</option>
              <option value="other">{tx("Другое", "Sonstiges")}</option>
            </NativeComboboxSelect>
          </Field>
        </>
      ) : null}
      {factsEditable ? (
        <Field htmlFor={ids.file} label={tx("Счёт / чек (PDF, JPG, PNG)", "Rechnung / Beleg (PDF, JPG, PNG)")} className="sm:col-span-2">
          <div className="flex min-w-0 items-center gap-1.5">
            <FilePicker
              key={filePickerKey}
              id={ids.file}
              accept={OUTLAY_RECEIPT_ACCEPT}
              selected={file}
              className="min-w-0 flex-1"
              emptyLabel={editing && item?.document_id ? item.document_name || undefined : undefined}
              onChange={(event) => onChooseReceipt(event.target.files?.[0] ?? null)}
            />
            {file || fileTooLarge ? (
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="shrink-0"
                aria-label={tx("Убрать файл", "Datei entfernen")}
                title={tx("Убрать файл", "Datei entfernen")}
                data-testid="basket-outlay-receipt-remove"
                onClick={onRemoveReceipt}
              >
                <X className="size-3.5" />
              </Button>
            ) : null}
          </div>
          {fileTooLarge ? (
            <p role="alert" className="mt-1 text-xs text-destructive" data-testid="basket-outlay-receipt-too-large">
              {tx("Файл больше 25 МБ.", "Die Datei ist größer als 25 MB.")}
            </p>
          ) : null}
        </Field>
      ) : null}
    </>
  );
}

type ServiceFieldsProps = {
  ids: {
    catalog: string;
    quantity: string;
    price: string;
    from: string;
    to: string;
    discount: string;
  };
  tx: Tx;
  de: boolean;
  today: string;
  editing: boolean;
  item: BasketItem | null;
  factsEditable: boolean;
  catalog: readonly AgencyServiceItem[];
  serviceId: string;
  chosenService: AgencyServiceItem | undefined;
  unitLabel: string | null;
  wholeNumberOnly: boolean;
  quantity: string;
  quantityProblem: ReturnType<typeof basketQuantityProblem>;
  unitPrice: string;
  from: string;
  to: string;
  discount: string;
  showServiceError: boolean;
  showQuantityError: boolean;
  onServiceIdChange: (value: string) => void;
  onQuantityChange: (value: string) => void;
  onUnitPriceChange: (value: string) => void;
  onFromChange: (value: string) => void;
  onToChange: (value: string) => void;
  onDiscountChange: (value: string) => void;
  onDateRefusedChange: (refused: boolean) => void;
};

function ServiceItemFields({
  ids,
  tx,
  de,
  today,
  editing,
  item,
  factsEditable,
  catalog,
  serviceId,
  chosenService,
  unitLabel,
  wholeNumberOnly,
  quantity,
  quantityProblem,
  unitPrice,
  from,
  to,
  discount,
  showServiceError,
  showQuantityError,
  onServiceIdChange,
  onQuantityChange,
  onUnitPriceChange,
  onFromChange,
  onToChange,
  onDiscountChange,
  onDateRefusedChange,
}: ServiceFieldsProps) {
  const quantityErrorVisible = (factsEditable && quantityProblem === "whole_number_required") || showQuantityError;

  return (
    <>
      {!editing ? (
        <Field htmlFor={ids.catalog} label={tx("Услуга", "Leistung")} required className="sm:col-span-2">
          <NativeComboboxSelect id={ids.catalog} value={serviceId} onChange={(event) => onServiceIdChange(event.target.value)}>
            <option value="">{tx("Выберите услугу", "Leistung wählen")}</option>
            {catalog.map((service) => (
              <option key={service.id} value={service.id}>
                {basketCatalogServiceLabel(service, de)}
              </option>
            ))}
          </NativeComboboxSelect>
          <FieldProblem show={showServiceError} testId="basket-item-problem-service">
            {tx("Выберите услугу.", "Bitte eine Leistung wählen.")}
          </FieldProblem>
        </Field>
      ) : (
        <p className="text-sm font-medium sm:col-span-2">{item?.description}</p>
      )}
      <Field
        htmlFor={ids.quantity}
        label={unitLabel ? `${tx("Кол-во", "Menge")} (${serviceBillingUnitLabel(unitLabel, tx)})` : tx("Кол-во", "Menge")}
        required
      >
        <Input
          id={ids.quantity}
          data-testid="basket-item-quantity"
          className={cn(NUMBER, quantityErrorVisible && "border-destructive")}
          inputMode={wholeNumberOnly ? "numeric" : "decimal"}
          step={wholeNumberOnly ? "1" : "any"}
          min={wholeNumberOnly ? "1" : undefined}
          aria-invalid={quantityErrorVisible || undefined}
          value={quantity}
          disabled={!factsEditable}
          onChange={(event) => onQuantityChange(event.target.value)}
        />
        <FieldProblem show={quantityErrorVisible} testId="basket-item-problem-quantity">
          {basketQuantityProblemMessage(quantityProblem ?? "invalid", de, unitLabel)}
        </FieldProblem>
      </Field>
      <Field htmlFor={ids.price} label={tx("Цена за ед.", "Einzelpreis")}>
        <MoneyInput
          id={ids.price}
          className={NUMBER}
          value={unitPrice}
          disabled={!factsEditable}
          allowZero
          placeholder={chosenService ? String(chosenService.unit_price ?? "").replace(".", ",") : undefined}
          onChange={(event) => onUnitPriceChange(event.target.value)}
        />
      </Field>
      <Field htmlFor={ids.from} label={tx("Дата", "Datum")} required>
        <GuardedDateInput
          id={ids.from}
          max={today}
          value={from}
          disabled={!factsEditable}
          onChange={(event) => onFromChange(event.target.value || today)}
          onRefusedChange={onDateRefusedChange}
        />
      </Field>
      <Field htmlFor={ids.to} label={tx("по (период)", "bis (Zeitraum)")}>
        <Input
          id={ids.to}
          type="date"
          min={from}
          value={to}
          disabled={!factsEditable}
          onChange={(event) => onToChange(event.target.value)}
        />
      </Field>
      {editing ? (
        <Field htmlFor={ids.discount} label={tx("Скидка, %", "Rabatt, %")}>
          <Input
            id={ids.discount}
            className={NUMBER}
            inputMode="decimal"
            value={discount}
            disabled={item?.quoted}
            onChange={(event) => onDiscountChange(event.target.value)}
          />
        </Field>
      ) : null}
    </>
  );
}

export function BasketItemDialog({
  mode,
  item,
  draft = null,
  canRecordPayment = false,
  basket,
  orderId,
  patientId,
  currentUserId,
  tx,
  de,
  onClose,
  onSaved,
}: {
  mode: "service" | "outlay";
  item: BasketItem | null;
  draft?: BasketOutlayDraft | null;
  canRecordPayment?: boolean;
  basket: OrderBasket;
  orderId: string;
  patientId: string | null;
  currentUserId: string | null;
  tx: Tx;
  de: boolean;
  onClose: () => void;
  onSaved: () => void;
}) {
  const ids = {
    catalog: useId(), quantity: useId(), price: useId(), from: useId(), to: useId(), note: useId(),
    performer: useId(), provider: useId(), description: useId(), amount: useId(), file: useId(),
    discount: useId(), reason: useId(), account: useId(), method: useId(),
  };
  const lang: Lang = de ? "de" : "ru";
  const [today] = useState(() => appDateKey(new Date()));
  const editing = item !== null;
  const outlay = mode === "outlay";
  const factsEditable = !editing || item.basket_item;
  const [catalog, setCatalog] = useState<AgencyServiceItem[]>([]);
  const [serviceId, setServiceId] = useState(item?.agency_service_id ?? "");
  const [quantity, setQuantity] = useState(() =>
    item ? formatBasketQuantityInput(item.quantity, item.unit_label) : "1",
  );
  const [unitPrice, setUnitPrice] = useState(() => (item && !outlay ? amountInputText(item.unit_price) : ""));
  const [discount, setDiscount] = useState(() =>
    item && Number(item.discount_percent) > 0 ? item.discount_percent.replace(".", ",") : "",
  );
  const [from, setFrom] = useState(() => item?.service_date ?? (outlay ? "" : today));
  const [to, setTo] = useState(item?.service_date_to ?? "");
  const [note, setNote] = useState(item?.invoice_note ?? "");
  const [performer, setPerformer] = useState(item ? item.performed_by ?? "" : currentUserId ?? "");
  const [billable, setBillable] = useState(item?.patient_billable ?? true);
  const [reason, setReason] = useState(item?.not_billable_reason ?? "");
  const [description, setDescription] = useState(() =>
    item ? item.description.replace(OUTLAY_PREFIX_RE, "") : draft?.description ?? "",
  );
  const [selectedProvider, setSelectedProvider] = useState<BasketProviderOption | null>(() => {
    if (item?.provider_id) {
      return { id: item.provider_id, name: item.provider_name || item.provider_id };
    }
    if (!editing && draft?.providerId) {
      return { id: draft.providerId, name: draft.providerName || draft.supplierName || draft.providerId };
    }
    return null;
  });
  const [providerSearch, setProviderSearch] = useState("");
  const [providerLookup, setProviderLookup] = useState<{ query: string; items: BasketProviderOption[]; error: boolean } | null>(null);
  const [amount, setAmount] = useState(() => (item && outlay ? amountInputText(item.unit_price) : draft?.amount ?? ""));
  const [outlayKind, setOutlayKind] = useState<OutlayKind | "">(item?.outlay_kind ?? "");
  const [file, setFile] = useState<File | null>(null);
  const [fileTooLarge, setFileTooLarge] = useState(false);
  const [filePickerKey, setFilePickerKey] = useState(0);
  const uploadedFile = useRef<{ file: File; id: string } | null>(null);
  const [dateRefused, setDateRefused] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<{ message: string; snapshot: string } | null>(null);
  const [showErrors, setShowErrors] = useState(false);
  const [requestId] = useState(() => crypto.randomUUID());
  const [paymentRequestId] = useState(() => crypto.randomUUID());
  const [accounts, setAccounts] = useState<CompanyFinancialAccount[]>([]);
  const [accountId, setAccountId] = useState("");
  const [method, setMethod] = useState<PaymentMethod>("bank_transfer");

  const formSnapshot = [
    serviceId, quantity, unitPrice, discount, from, to, note, performer, String(billable), reason, description,
    selectedProvider?.id ?? "", amount, outlayKind, file ? `${file.name}:${file.size}:${file.lastModified}` : "",
    String(fileTooLarge), accountId, method,
  ].join("\u0001");
  const error = failure?.snapshot === formSnapshot ? failure.message : null;
  const recordsPayment = outlay && !editing && canRecordPayment;
  const currency = basket.currency || "EUR";
  const providerQuery = providerSearch.trim();
  const providerOptions = useMemo(() => {
    const results = providerLookup?.query === providerQuery ? providerLookup.items : EMPTY_PROVIDER_OPTIONS;
    return selectedProvider && !results.some((candidate) => candidate.id === selectedProvider.id)
      ? [selectedProvider, ...results]
      : results;
  }, [providerLookup, providerQuery, selectedProvider]);
  const providerOptionById = useMemo(
    () => new Map(providerOptions.map((candidate) => [candidate.id, candidate])),
    [providerOptions],
  );
  const catalogById = useMemo(() => new Map(catalog.map((service) => [service.id, service])), [catalog]);
  const accountById = useMemo(() => new Map(accounts.map((account) => [account.id, account])), [accounts]);

  useEffect(() => {
    if (!outlay || !factsEditable) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      const params = new URLSearchParams({ active_only: "true" });
      if (providerQuery) params.set("search", providerQuery);
      void apiFetch<BasketProviderOption[]>(`/providers?${params}`, { signal: controller.signal })
        .then((items) => {
          if (!controller.signal.aborted) {
            setProviderLookup({
              query: providerQuery,
              items: items.filter((candidate) => candidate.is_active !== false),
              error: false,
            });
          }
        })
        .catch(() => {
          if (!controller.signal.aborted) {
            setProviderLookup({ query: providerQuery, items: [], error: true });
          }
        });
    }, 180);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [outlay, factsEditable, providerQuery]);

  useEffect(() => {
    if (!recordsPayment) return;
    let active = true;
    fetchCompanyFinancialAccounts(currency)
      .then((payload) => {
        if (!active) return;
        const usable = payload.items.filter((account) => account.is_active && account.currency === currency);
        setAccounts(usable);
        if (usable.length === 1) {
          setAccountId(usable[0].id);
          setMethod(accountPaymentMethod(usable[0]));
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [recordsPayment, currency]);

  useEffect(() => {
    if (outlay || editing) return;
    let active = true;
    fetchAgencyServices("/agency-services?active_only=true")
      .then((services) => {
        if (active) setCatalog(services.filter((service) => service.is_active));
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [outlay, editing]);

  const chosenService = catalogById.get(serviceId);
  const unitLabel = outlay ? null : editing ? item.unit_label : chosenService?.unit_label ?? null;
  const wholeNumberOnly = !outlay && basketUnitRequiresWholeNumber(unitLabel);
  const quantityValue = parseBasketQuantity(quantity);
  const quantityProblem = !outlay && factsEditable ? basketQuantityProblem(quantity, unitLabel) : null;
  const amountValue = parseMoneyInput(amount);
  const periodValid = !to || (Boolean(from) && to >= from);
  const unitPriceValid = !factsEditable || moneyInputProblem(unitPrice, { allowZero: true }) === null;
  const paymentDayMissing = recordsPayment && Boolean(accountId) && !from;
  const reasonRequired = !editing || item.patient_billable || Boolean(item.not_billable_reason);
  const problems = basketItemFormProblems({
    outlay,
    editing,
    factsEditable,
    serviceId,
    quantityProblem,
    description,
    amountValue,
    outlayKind,
    reasonRequired,
    billable,
    reason,
    fileTooLarge,
  });
  const valid =
    !dateRefused &&
    (outlay || Boolean(from)) &&
    (!from || from <= today) &&
    periodValid &&
    !paymentDayMissing &&
    (outlay || unitPriceValid) &&
    !Object.values(problems).some(Boolean);
  const shown = (problem: boolean) => showErrors && problem;

  async function uploadedReceiptId(): Promise<string | null> {
    if (!file || !patientId) return null;
    if (uploadedFile.current?.file !== file) {
      const uploaded = await uploadOutlayDocument(file, patientId, orderId, description, from);
      uploadedFile.current = { file, id: uploaded.id };
    }
    return uploadedFile.current.id;
  }

  function handleSelectProvider(providerId: string) {
    const next = providerOptionById.get(providerId) ?? null;
    const previousName = selectedProvider?.name?.trim() ?? "";
    const current = description.trim();
    setSelectedProvider(next);
    if (next && (!current || (previousName && current === previousName))) {
      setDescription(next.name);
    } else if (next && previousName && current.startsWith(previousName)) {
      setDescription(`${next.name}${current.slice(previousName.length)}`);
    }
  }

  function handleAccountChange(nextAccountId: string) {
    setAccountId(nextAccountId);
    setMethod(accountPaymentMethod(accountById.get(nextAccountId)));
  }

  function chooseReceipt(chosen: File | null) {
    const tooLarge = chosen !== null && chosen.size > OUTLAY_RECEIPT_MAX_BYTES;
    setFileTooLarge(tooLarge);
    setFile(tooLarge ? null : chosen);
    if (tooLarge) setFilePickerKey((key) => key + 1);
  }

  function removeReceipt() {
    setFile(null);
    setFileTooLarge(false);
    setFilePickerKey((key) => key + 1);
  }

  async function submit() {
    if (busy) return;
    if (!valid) {
      setShowErrors(true);
      return;
    }
    setBusy(true);
    setFailure(null);
    await runWithFinally(
      async () => {
        try {
          const common = {
            invoice_note: note.trim() || null,
            patient_billable: billable,
            not_billable_reason: billable ? null : reason.trim() || null,
            performed_by: performer || null,
          };
          if (!editing) {
            if (outlay) {
              const handedOver = draft && description.trim() === draft.description.trim() ? draft : null;
              const documentId = await uploadedReceiptId();
              const created = await addOrderBasketItem(orderId, {
                request_id: requestId,
                kind: "kostenuebernahme",
                description: description.trim(),
                amount_gross: amountValue,
                paid_on: from || null,
                outlay_kind: outlayKind,
                document_id: documentId,
                ...(selectedProvider ? { provider_id: selectedProvider.id, supplier_name: selectedProvider.name } : {}),
                ...(!selectedProvider && handedOver?.supplierName ? { supplier_name: handedOver.supplierName } : {}),
                ...(handedOver?.invoiceNumber ? { external_invoice_number: handedOver.invoiceNumber } : {}),
                ...(handedOver?.invoiceDate && handedOver.invoiceDate <= today ? { invoice_date: handedOver.invoiceDate } : {}),
                ...common,
              });
              const externalInvoiceId = created.external_invoice_id;
              if (recordsPayment && accountId && from && externalInvoiceId && amountValue !== null) {
                try {
                  await approveProviderInvoice(externalInvoiceId).catch(() => undefined);
                  await createCompanyProviderPayment(externalInvoiceId, {
                    request_id: paymentRequestId,
                    financial_account_id: accountId,
                    amount_gross: amountValue.toFixed(2),
                    paid_on: from,
                    payment_method: method,
                    reference: null,
                    note: description.trim().slice(0, 1000),
                  });
                } catch (paymentError) {
                  const detail = localizeBasketError(paymentError, lang, "", currency);
                  const prefix = tx("Расход добавлен, оплата GMED не записана", "Kostenübernahme erfasst, Zahlung von GMED nicht gebucht");
                  toast.error(detail ? `${prefix}: ${detail}` : `${prefix}.`, 8000);
                }
              }
            } else {
              await addOrderBasketItem(orderId, {
                request_id: requestId,
                kind: "service",
                agency_service_id: serviceId,
                quantity: quantityValue,
                ...(unitPrice.trim() ? { unit_price: parseMoneyInput(unitPrice) } : {}),
                service_date: from,
                service_date_to: to || null,
                ...common,
              });
            }
          } else {
            const receiptId = outlay && factsEditable ? await uploadedReceiptId() : null;
            const facts = factsEditable
              ? outlay
                ? {
                    description: description.trim(),
                    amount_gross: amountValue,
                    ...(receiptId ? { document_id: receiptId } : {}),
                    ...(from !== (item.service_date ?? "") ? { service_date: from } : {}),
                    outlay_kind: outlayKind || undefined,
                    ...((selectedProvider?.id ?? null) !== (item.provider_id ?? null)
                      ? { provider_id: selectedProvider?.id ?? null }
                      : {}),
                  }
                : {
                    quantity: quantityValue,
                    ...(unitPrice.trim() ? { unit_price: parseMoneyInput(unitPrice) } : {}),
                    service_date: from,
                    service_date_to: to || null,
                  }
              : {};
            await updateOrderBasketItem(orderId, item.id, {
              ...facts,
              ...(outlay ? {} : { discount_percent: discount.trim() || "0" }),
              ...common,
              not_billable_reason: billable ? null : reason.trim() || null,
            });
          }
          onSaved();
          onClose();
        } catch (reason_) {
          setFailure({
            message: localizeBasketError(reason_, lang, tx("Не сохранено", "Nicht gespeichert"), currency),
            snapshot: formSnapshot,
          });
        }
      },
      () => setBusy(false),
    );
  }

  const title = editing
    ? tx("Изменить позицию", "Position bearbeiten")
    : outlay
      ? tx("Возмещение расходов", "Kostenübernahme")
      : tx("Добавить услугу", "Leistung hinzufügen");

  return (
    <Dialog open onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent className="sm:max-w-lg" data-testid="basket-item-dialog">
        <DialogHeader>
          <DialogTitle><SectionHeading icon={outlay ? ReceiptText : ShoppingBasket}>{title}</SectionHeading></DialogTitle>
        </DialogHeader>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {outlay ? (
            <OutlayItemFields
              ids={ids}
              lang={lang}
              tx={tx}
              de={de}
              today={today}
              editing={editing}
              item={item}
              factsEditable={factsEditable}
              billable={billable}
              recordsPayment={recordsPayment}
              selectedProvider={selectedProvider}
              providerOptions={providerOptions}
              providerLookup={providerLookup}
              providerQuery={providerQuery}
              description={description}
              outlayKind={outlayKind}
              amount={amount}
              from={from}
              accountId={accountId}
              method={method}
              accounts={accounts}
              file={file}
              fileTooLarge={fileTooLarge}
              filePickerKey={filePickerKey}
              paymentDayMissing={paymentDayMissing}
              showDescriptionError={shown(problems.description)}
              showKindError={shown(problems.kind)}
              showAmountError={shown(outlay && amount.trim() === "")}
              showPaymentDayError={shown(paymentDayMissing)}
              onProviderSearchChange={setProviderSearch}
              onSelectProvider={handleSelectProvider}
              onDescriptionChange={setDescription}
              onOutlayKindChange={setOutlayKind}
              onAmountChange={setAmount}
              onFromChange={setFrom}
              onDateRefusedChange={setDateRefused}
              onAccountChange={handleAccountChange}
              onMethodChange={setMethod}
              onChooseReceipt={chooseReceipt}
              onRemoveReceipt={removeReceipt}
            />
          ) : (
            <ServiceItemFields
              ids={ids}
              tx={tx}
              de={de}
              today={today}
              editing={editing}
              item={item}
              factsEditable={factsEditable}
              catalog={catalog}
              serviceId={serviceId}
              chosenService={chosenService}
              unitLabel={unitLabel}
              wholeNumberOnly={wholeNumberOnly}
              quantity={quantity}
              quantityProblem={quantityProblem}
              unitPrice={unitPrice}
              from={from}
              to={to}
              discount={discount}
              showServiceError={shown(problems.service)}
              showQuantityError={shown(problems.quantity)}
              onServiceIdChange={setServiceId}
              onQuantityChange={setQuantity}
              onUnitPriceChange={setUnitPrice}
              onFromChange={setFrom}
              onToChange={setTo}
              onDiscountChange={setDiscount}
              onDateRefusedChange={setDateRefused}
            />
          )}
          <Field htmlFor={ids.performer} label={tx("Исполнитель", "Ausgeführt von")}>
            <NativeComboboxSelect id={ids.performer} value={performer} onChange={(event) => setPerformer(event.target.value)}>
              <option value="">—</option>
              {basket.staff.map((person) => (
                <option key={person.id} value={person.id}>{person.name}</option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <Field
            htmlFor={ids.note}
            label={
              <FieldLabelWithAudience audience={billable ? "patient" : "internal"} lang={lang}>
                {tx("Примечание в счёте", "Hinweis auf der Rechnung")}
              </FieldLabelWithAudience>
            }
            className="sm:col-span-2"
          >
            <Input
              id={ids.note}
              value={note}
              maxLength={300}
              className={fieldAudienceInputClass(billable ? "patient" : "internal")}
              onChange={(event) => setNote(event.target.value)}
            />
          </Field>
          <label className="flex items-center gap-2 text-sm sm:col-span-2">
            <input type="checkbox" checked={!billable} onChange={(event) => setBillable(!event.target.checked)} />
            {tx("Не выставлять пациенту", "Nicht an Patient berechnen")}
          </label>
          {!billable ? (
            <Field
              htmlFor={ids.reason}
              label={
                <FieldLabelWithAudience audience="internal" lang={lang}>
                  {tx("Причина", "Grund")}
                </FieldLabelWithAudience>
              }
              required={reasonRequired}
              className="sm:col-span-2"
            >
              <Input
                id={ids.reason}
                value={reason}
                maxLength={300}
                aria-invalid={shown(problems.reason) || undefined}
                className={cn(
                  fieldAudienceInputClass("internal"),
                  shown(problems.reason) && "border-destructive",
                )}
                onChange={(event) => setReason(event.target.value)}
              />
              <FieldProblem show={shown(problems.reason)} testId="basket-item-problem-reason">
                {tx("Укажите причину.", "Bitte den Grund angeben.")}
              </FieldProblem>
            </Field>
          ) : null}
        </div>
        {from > today ? <p role="alert" className="text-xs text-destructive">{tx("Дата не может быть в будущем.", "Das Datum darf nicht in der Zukunft liegen.")}</p> : null}
        {factsEditable && basket.order_created_on && dayFarBeforeOrder(from, basket.order_created_on) ? (
          <p className="text-xs text-amber-700 dark:text-amber-400" data-testid="basket-item-day-before-order">
            {tx(
              `Дата более чем на ${DAY_BEFORE_ORDER_WARNING_DAYS} дней раньше заказа от ${formatAppDate(basket.order_created_on)}.`,
              `Das Datum liegt über ${DAY_BEFORE_ORDER_WARNING_DAYS} Tage vor dem Auftrag vom ${formatAppDate(basket.order_created_on)}.`,
            )}
          </p>
        ) : null}
        {!periodValid ? <p role="alert" className="text-xs text-destructive">{tx("Конец периода раньше начала.", "Das Ende liegt vor dem Beginn.")}</p> : null}
        {error ? <p role="alert" className="text-sm text-destructive">{error}</p> : null}
        <DialogFooter>
          <Button type="button" variant="outline" disabled={busy} onClick={onClose}>{tx("Отмена", "Abbrechen")}</Button>
          <Button type="button" disabled={busy} onClick={() => void submit()} data-testid="basket-item-save">
            {busy ? <LoaderCircle className="size-4 animate-spin" /> : <Plus className="size-4" />}
            {editing ? tx("Сохранить", "Speichern") : tx("Добавить", "Hinzufügen")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
