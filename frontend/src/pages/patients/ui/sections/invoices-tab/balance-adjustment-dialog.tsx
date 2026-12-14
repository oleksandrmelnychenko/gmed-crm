import type { FormEvent, SetStateAction } from "react";
import { MessageSquareText, Wallet } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { Banner, Field, inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import { parseMoneyInput } from "@/lib/money";
import type { OrderItem } from "../../../model/detail-tab-types";
import { PatientFormSection } from "../../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../../shared/patient-sheet-scaffold";

import {
  balanceAdjustmentCategoryLabel,
  type BalanceAdjustmentForm,
} from "./helpers";

export function BalanceAdjustmentDialog({
  open,
  lang,
  form,
  busy,
  error,
  patientOrders,
  onFormChange,
  onOpenChange,
  onSubmit,
}: {
  open: boolean;
  lang: string;
  form: BalanceAdjustmentForm;
  busy: boolean;
  error: string;
  patientOrders: OrderItem[];
  onFormChange: (nextValue: SetStateAction<BalanceAdjustmentForm>) => void;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <PatientSheetScaffold
      icon={Wallet}
      presentation="dialog"
      open={open}
      onOpenChange={onOpenChange}
      width="form-heavy"
      onSubmit={onSubmit}
      title={lang === "de" ? "Kontokorrektur buchen" : "Добавить корректировку баланса"}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={() => onOpenChange(false)}
            disabled={busy}
          >
            {lang === "de" ? "Abbrechen" : "Отмена"}
          </Button>
          <Button
            type="submit"
            size="sm"
            className="h-8 rounded-lg"
            disabled={
              busy ||
              !(parseMoneyInput(form.amount) > 0) ||
              !form.reason.trim()
            }
          >
            {busy
              ? lang === "de" ? "Wird gebucht…" : "Сохранение…"
              : lang === "de" ? "Buchen" : "Провести"}
          </Button>
        </>
      }
    >
      {error ? (
        <Banner tone="error" withIcon>
          {error}
        </Banner>
      ) : null}

      <Banner tone="warning" withIcon>
        {lang === "de"
          ? "Nur für Beträge, die nicht bereits durch Rechnung, Zahlung, Rückzahlung oder Gutschrift gebucht sind."
          : "Только для сумм, которые ещё не отражены счётом, оплатой, возвратом или кредит-нотой."}
      </Banner>

      <PatientFormSection icon={Wallet} title={lang === "de" ? "Buchung" : "Операция"}>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label={lang === "de" ? "Richtung" : "Направление"} htmlFor="balance-adjustment-direction">
            <NativeComboboxSelect
              id="balance-adjustment-direction"
              value={form.direction}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  direction: event.target.value as BalanceAdjustmentForm["direction"],
                }))
              }
              className={selectClass}
              disabled={busy}
            >
              <option value="debit">{lang === "de" ? "Forderung erhöhen" : "Увеличить долг"}</option>
              <option value="credit">{lang === "de" ? "Forderung mindern oder Guthaben bilden" : "Уменьшить долг или создать переплату"}</option>
            </NativeComboboxSelect>
          </Field>
          <Field label={lang === "de" ? "Kategorie" : "Категория"} htmlFor="balance-adjustment-category">
            <NativeComboboxSelect
              id="balance-adjustment-category"
              value={form.category}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  category: event.target.value as BalanceAdjustmentForm["category"],
                }))
              }
              className={selectClass}
              disabled={busy}
            >
              {(["opening_balance", "fee", "goodwill", "correction", "other"] as const).map((category) => (
                <option key={category} value={category}>
                  {balanceAdjustmentCategoryLabel(category, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
          <Field label={lang === "de" ? "Betrag" : "Сумма"} htmlFor="balance-adjustment-amount">
            <MoneyInput
              id="balance-adjustment-amount"
              value={form.amount}
              onChange={(event) =>
                onFormChange((current) => ({ ...current, amount: event.target.value }))
              }
              className={inputClass}
              disabled={busy}
              required
            />
          </Field>
          <Field label={lang === "de" ? "Währung" : "Валюта"} htmlFor="balance-adjustment-currency">
            <Input
              id="balance-adjustment-currency"
              value={form.currency}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  currency: event.target.value.toUpperCase().slice(0, 3),
                }))
              }
              className={inputClass}
              disabled={busy || Boolean(form.orderId)}
              maxLength={3}
              required
            />
          </Field>
          <Field label={lang === "de" ? "Buchungsdatum" : "Дата операции"} htmlFor="balance-adjustment-date">
            <Input
              id="balance-adjustment-date"
              type="date"
              value={form.effectiveOn}
              onChange={(event) =>
                onFormChange((current) => ({ ...current, effectiveOn: event.target.value }))
              }
              className={inputClass}
              disabled={busy}
              required
            />
          </Field>
          <Field label={lang === "de" ? "Auftrag (optional)" : "Заказ (необязательно)"} htmlFor="balance-adjustment-order">
            <NativeComboboxSelect
              id="balance-adjustment-order"
              value={form.orderId || "__none__"}
              onChange={(event) => {
                const orderId = event.target.value === "__none__" ? "" : event.target.value;
                const orderCurrency = patientOrders.find((order) => order.id === orderId)?.currency;
                onFormChange((current) => ({
                  ...current,
                  orderId,
                  currency: orderCurrency?.toUpperCase() || current.currency,
                }));
              }}
              className={selectClass}
              disabled={busy}
            >
              <option value="__none__">{lang === "de" ? "Ohne Auftrag" : "Без заказа"}</option>
              {patientOrders.map((order) => (
                <option key={order.id} value={order.id}>
                  {order.order_number}{order.currency ? ` · ${order.currency}` : ""}
                </option>
              ))}
            </NativeComboboxSelect>
          </Field>
        </div>
      </PatientFormSection>

      <PatientFormSection icon={MessageSquareText} title={lang === "de" ? "Begründung" : "Основание"}>
        <div className="space-y-3">
          <Field label={lang === "de" ? "Grund" : "Причина"} htmlFor="balance-adjustment-reason">
            <Input
              id="balance-adjustment-reason"
              value={form.reason}
              onChange={(event) =>
                onFormChange((current) => ({ ...current, reason: event.target.value }))
              }
              className={inputClass}
              disabled={busy}
              required
            />
          </Field>
          <Field label={lang === "de" ? "Interne Notiz (optional)" : "Внутренняя заметка (необязательно)"} htmlFor="balance-adjustment-note">
            <textarea
              id="balance-adjustment-note"
              value={form.note}
              onChange={(event) =>
                onFormChange((current) => ({ ...current, note: event.target.value }))
              }
              className={textareaClass}
              rows={3}
              disabled={busy}
            />
          </Field>
          <label className="flex items-start gap-2 rounded-lg border border-border/70 px-3 py-2.5 text-sm text-foreground">
            <input
              type="checkbox"
              className="mt-0.5 size-4 rounded border-border"
              checked={form.portalVisible}
              onChange={(event) =>
                onFormChange((current) => ({
                  ...current,
                  portalVisible: event.target.checked,
                }))
              }
              disabled={busy}
            />
            <span className="block font-medium">
              {lang === "de" ? "Begründung im Patientenportal anzeigen" : "Показывать причину в портале пациента"}
            </span>
          </label>
        </div>
      </PatientFormSection>
    </PatientSheetScaffold>
  );
}
