import { useEffect, useState } from "react";
import { BadgeCheck, LoaderCircle } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { StatusChip } from "@/components/ui/status-chip";
import { formatAppDate } from "@/lib/app-time-zone";
import { formatMoneyAmount } from "@/lib/money";
import { subscriptionKindLabel } from "@/pages/patients/model/list-model";

import {
  fetchOrderSubscription,
  orderTariffOptionLabels,
  setOrderSubscription,
  type OrderSubscription,
} from "../data/order-subscription-api";

/**
 * The tariff of an order — GMED One, GMED Reserve or the organisation of a
 * treatment (owner decision 2026-10-05). The chosen tariff becomes the
 * patient's subscription and shows as the account type in the patients table.
 */
export function OrderSubscriptionCard({
  orderId,
  orderStatus,
  lang,
}: {
  orderId: string;
  orderStatus?: string;
  lang: string;
}) {
  const de = lang === "de";
  const [data, setData] = useState<OrderSubscription | null>(null);
  const [unavailable, setUnavailable] = useState(false);
  const [choice, setChoice] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  useEffect(() => {
    let cancelled = false;
    setUnavailable(false);
    setError("");
    setNotice("");
    fetchOrderSubscription(orderId)
      .then((value) => {
        if (cancelled) return;
        setUnavailable(false);
        setData(value);
        setChoice(value.current?.package_id ?? "");
      })
      .catch(() => {
        // An order without a patient yet has no tariff to choose.
        if (!cancelled) setUnavailable(true);
      });
    return () => {
      cancelled = true;
    };
    // The status reloads it: a card opened before the cancellation kept its
    // Save, which then failed with 409 (QA 2026-11-01, T3-6).
  }, [orderId, orderStatus]);

  if (unavailable || !data) return null;

  const current = data.current;
  const dirty = choice !== (current?.package_id ?? "");
  const resetsConsumption = dirty && Boolean(current?.has_consumption);
  const optionLabels = orderTariffOptionLabels(
    data.options ?? [],
    (option) => subscriptionKindLabel(option, lang),
    (amount, currency) => formatMoneyAmount(amount, currency),
  );

  async function save() {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const next = await setOrderSubscription(orderId, { package_id: choice || null });
      setData(next);
      setChoice(next.current?.package_id ?? "");
      setNotice(
        next.current
          ? de
            ? "Tarif gespeichert: Er ist jetzt der Kontotyp des Patienten."
            : "Тариф сохранён: теперь это тип аккаунта пациента."
          : de
            ? "Tarif entfernt."
            : "Тариф снят.",
      );
    } catch {
      setError(de ? "Der Tarif konnte nicht gespeichert werden." : "Не удалось сохранить тариф.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <section
      className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5"
      data-testid="order-subscription"
      aria-label={de ? "Tarif" : "Тариф"}
    >
      <AdminSectionTitle icon={BadgeCheck}>
        {de ? "Tarif · Kontotyp des Patienten" : "Тариф · тип аккаунта пациента"}
      </AdminSectionTitle>
      <div className="space-y-3 text-[13px] leading-5">
        <p data-testid="order-subscription-current">
          {current ? (
            <>
              <span className="font-medium text-foreground">{subscriptionKindLabel(current, lang)}</span>
              <span className="text-muted-foreground">
                {" · "}
                {[
                  current.name,
                  current.ends_on
                    ? `${de ? "bis" : "до"} ${formatAppDate(current.ends_on)}`
                    : current.starts_on
                      ? `${de ? "seit" : "с"} ${formatAppDate(current.starts_on)}`
                      : null,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </>
          ) : (
            <span className="text-muted-foreground">{de ? "Kein Tarif gewählt" : "Тариф не выбран"}</span>
          )}
        </p>
        {data.can_edit ? (
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
            <NativeComboboxSelect
              className="h-9 min-w-0 flex-1 bg-field text-[13px]"
              value={choice}
              aria-label={de ? "Tarif wählen" : "Выбрать тариф"}
              onChange={(event) => setChoice(event.target.value)}
              data-testid="order-subscription-select"
            >
              <option value="">{de ? "Kein Tarif" : "Без тарифа"}</option>
              {data.options.map((option) => (
                <option key={option.id} value={option.id}>
                  {optionLabels.get(option.id)}
                </option>
              ))}
            </NativeComboboxSelect>
            <Button
              type="button"
              size="sm"
              className="h-9 shrink-0 rounded-lg text-xs"
              disabled={busy || !dirty}
              onClick={() => void save()}
              data-testid="order-subscription-save"
            >
              {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {de ? "Tarif speichern" : "Сохранить тариф"}
            </Button>
          </div>
        ) : null}
        {data.can_edit && resetsConsumption ? (
          <StatusChip tone="warning" role="status" data-testid="order-subscription-reset-warning">
            {de
              ? "Der bisherige Verbrauch bleibt beim alten Tarif: Der neue Tarif zählt von null."
              : "Записанный расход останется на старом тарифе: новый тариф считается с нуля."}
          </StatusChip>
        ) : null}
        {notice ? (
          <StatusChip tone="success" role="status">{notice}</StatusChip>
        ) : null}
        {error ? (
          <StatusChip tone="error" role="alert">{error}</StatusChip>
        ) : null}
      </div>
    </section>
  );
}
