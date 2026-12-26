import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";

import type { CompanyCard, ConciergeExpensePayerChoice } from "./expense-receipt-model";

export const payerCopy = {
  de: {
    label: "Bezahlt von",
    card: "GMED-Karte",
    advance: "Aus GMED-Vorschuss",
    agency: "GMED (Karte / Konto)",
    account: "GMED (Konto)",
    patient: "Patient",
    unpaid: "Noch nicht bezahlt",
  },
  ru: {
    label: "Кто оплатил",
    card: "Карта GMED",
    advance: "Из выданных GMED",
    agency: "GMED (карта / счёт)",
    account: "GMED (счёт)",
    patient: "Пациент",
    unpaid: "Ещё не оплачено",
  },
} as const;

/** What a new receipt starts with: his card, else the cash he holds, else GMED. */
export function usualPayer(cards: readonly CompanyCard[], advanceLeft: number): ConciergeExpensePayerChoice {
  if (cards.length > 0) return `card:${cards[0].id}`;
  return advanceLeft > 0 ? "advance" : "agency";
}

/** Who paid: only money of GMED or of the patient. */
export function PayerChoice({ value, cards, advanceLeft, lang, disabled, buttonClassName, activeClassName, onChange }: {
  value: ConciergeExpensePayerChoice;
  cards: readonly CompanyCard[];
  advanceLeft: number;
  lang: Lang;
  disabled: boolean;
  buttonClassName: string;
  activeClassName: string;
  onChange: (value: ConciergeExpensePayerChoice) => void;
}) {
  const labels = payerCopy[lang];
  const options: { value: ConciergeExpensePayerChoice; text: string; sum?: string }[] = [
    ...cards.map((card) => ({ value: `card:${card.id}` as const, text: `${labels.card}: ${card.name}` })),
    ...(advanceLeft > 0 ? [{ value: "advance" as const, text: labels.advance, sum: formatMoneyAmount(advanceLeft, "EUR") }] : []),
    { value: "agency", text: cards.length > 0 ? labels.account : labels.agency },
    { value: "patient", text: labels.patient },
    { value: "unpaid", text: labels.unpaid },
  ];
  return (
    <div className="grid gap-1 text-xs text-muted-foreground" role="group" aria-label={labels.label} data-testid="receipt-payer">
      <span className="font-mono font-medium">{labels.label}</span>
      <div className="grid grid-cols-2 gap-2">
        {options.map((option, index) => (
          <button
            key={option.value}
            type="button"
            aria-pressed={value === option.value}
            disabled={disabled}
            className={cn(buttonClassName, "flex-wrap gap-x-2 break-words", options.length % 2 === 1 && index === 0 && "col-span-2", value === option.value && activeClassName)}
            onClick={() => onChange(option.value)}
          >
            {option.text}{option.sum ? <span className="money">{option.sum}</span> : null}
          </button>
        ))}
      </div>
    </div>
  );
}
