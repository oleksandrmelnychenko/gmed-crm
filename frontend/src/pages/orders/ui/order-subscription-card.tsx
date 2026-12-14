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
import { runWithFinally } from "../model/async-task";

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
  const loadKey = `${orderId}:${orderStatus ?? ""}`;
  const [subState, setSubState] = useState<{
    key: string;
    data: OrderSubscription | null;
    unavailable: boolean;
  } | null>(null);
  const [choiceState, setChoiceState] = useState<{ key: string; value: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<{
    key: string;
    error: string;
    notice: string;
  } | null>(null);

  useEffect(() => {
    let cancelled = false;
    fetchOrderSubscription(orderId)
      .then((value) => {
        if (cancelled) return;
        setSubState({ key: loadKey, data: value, unavailable: false });
        setChoiceState({ key: loadKey, value: value.current?.package_id ?? "" });
      })
      .catch(() => {
        if (!cancelled) setSubState({ key: loadKey, data: null, unavailable: true });
      });
    return () => {
      cancelled = true;
    };
  }, [loadKey, orderId]);

  const data = subState?.key === loadKey ? subState.data : null;
  const unavailable = subState?.key === loadKey ? subState.unavailable : false;
  if (unavailable || !data) return null;

  const current = data.current;
  const choice = choiceState?.key === loadKey ? choiceState.value : (current?.package_id ?? "");
  const error = feedback?.key === loadKey ? feedback.error : "";
  const notice = feedback?.key === loadKey ? feedback.notice : "";
  const dirty = choice !== (current?.package_id ?? "");
  const resetsConsumption = dirty && Boolean(current?.has_consumption);
  const optionLabels = orderTariffOptionLabels(
    data.options ?? [],
    (option) => subscriptionKindLabel(option, lang),
    (amount, currency) => formatMoneyAmount(amount, currency),
  );

  async function save() {
    setBusy(true);
    setFeedback(null);
    await runWithFinally(
      async () => {
        try {
          const next = await setOrderSubscription(orderId, { package_id: choice || null });
          setSubState({ key: loadKey, data: next, unavailable: false });
          setChoiceState({ key: loadKey, value: next.current?.package_id ?? "" });
          setFeedback({
            key: loadKey,
            error: "",
            notice: next.current
              ? de
                ? "Tarif gespeichert: Er ist jetzt der Kontotyp des Patienten."
                : "Тариф сохранён: теперь это тип аккаунта пациента."
              : de
                ? "Tarif entfernt."
                : "Тариф снят.",
          });
        } catch {
          setFeedback({
            key: loadKey,
            error: de ? "Der Tarif konnte nicht gespeichert werden." : "Не удалось сохранить тариф.",
            notice: "",
          });
        }
      },
      () => {
        setBusy(false);
      },
    );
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
              onChange={(event) => setChoiceState({ key: loadKey, value: event.target.value })}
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
