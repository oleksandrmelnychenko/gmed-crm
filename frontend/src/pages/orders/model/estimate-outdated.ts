export type EstimateOutdatedReason = "lines" | "vat" | "prepayment" | "contracting_party";

export type EstimateOutdatedGate = {
  quote_number: string;
  quote_total_gross: string;
  order_total_gross: string | null;
  reasons?: EstimateOutdatedReason[] | null;
};

const REASON_TEXT: Record<EstimateOutdatedReason, { ru: string; de: string }> = {
  lines: {
    ru: "изменились позиции заказа, их количество или цены",
    de: "Positionen, Mengen oder Preise des Auftrags wurden geändert",
  },
  vat: {
    ru: "изменилась ставка НДС позиции",
    de: "der MwSt.-Satz einer Position wurde geändert",
  },
  prepayment: {
    ru: "изменились условия предоплаты",
    de: "die Vorauszahlungsbedingungen wurden geändert",
  },
  contracting_party: {
    ru: "сменилась сторона договора",
    de: "die Vertragspartei wurde geändert",
  },
};

function sameAmount(left: string, right: string | null): boolean {
  if (right === null) return true;
  const a = Number(left);
  const b = Number(right);
  return Number.isFinite(a) && Number.isFinite(b) ? Math.abs(a - b) < 0.005 : left === right;
}

function outdatedParts(
  gate: EstimateOutdatedGate,
  lang: "de" | "ru",
  formatMoney: (value: string) => string,
) {
  const reasons = (gate.reasons ?? []).filter((reason) => reason in REASON_TEXT);
  return {
    what: reasons.map((reason) => REASON_TEXT[reason][lang]).join("; "),
    orderTotal:
      gate.order_total_gross && !sameAmount(gate.quote_total_gross, gate.order_total_gross)
        ? formatMoney(gate.order_total_gross)
        : null,
    quote: `${gate.quote_number} (${formatMoney(gate.quote_total_gross)})`,
  };
}

export function openEstimateOutdatedQuestion(
  gate: EstimateOutdatedGate,
  lang: "de" | "ru",
  formatMoney: (value: string) => string,
): string {
  const { what, orderTotal, quote } = outdatedParts(gate, lang, formatMoney);
  if (lang === "de") {
    return `Der Kostenvoranschlag ${quote} entspricht nicht mehr dem Auftrag${what ? `: ${what}` : ""}${orderTotal ? ` (Auftragssumme jetzt ${orderTotal})` : ""}. Trotzdem als gesendet markieren?`;
  }
  return `Смета ${quote} не совпадает с заказом: ${what || "заказ изменился после её создания"}${orderTotal ? ` (сумма заказа сейчас ${orderTotal})` : ""}. Всё равно отметить как отправленную?`;
}

export function estimateOutdatedMessage(
  gate: EstimateOutdatedGate,
  lang: "de" | "ru",
  formatMoney: (value: string) => string,
): string {
  const { what, orderTotal, quote } = outdatedParts(gate, lang, formatMoney);
  if (lang === "de") {
    return `Der angenommene Kostenvoranschlag ${quote} entspricht nicht mehr dem Auftrag${what ? `: ${what}` : ""}${orderTotal ? ` (Auftragssumme jetzt ${orderTotal})` : ""}. Bitte ein neues Angebot erstellen und den neuen Kostenvoranschlag unterschreiben lassen.`;
  }
  return `Принятая смета ${quote} устарела: ${what || "она не совпадает с заказом"}${orderTotal ? ` (сумма заказа сейчас ${orderTotal})` : ""}. Создайте новое предложение и получите подпись новой сметы.`;
}
