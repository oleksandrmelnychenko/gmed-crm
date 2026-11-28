import { buildApiUrl } from "@/lib/api";

/**
 * The pay link behind the QR code on an issued invoice (owner 2026-11-28):
 * a public page without an account that shows only the invoice number and
 * the amount to pay, and leaves for Mollie's checkout. Plain `fetch`:
 * `apiFetch` would add a staff token and send a 401 to the login page.
 */
/** `processing`: back from Mollie, the payment is still being confirmed. */
export type PayLinkState = "payable" | "processing" | "paid" | "closed" | "unavailable";

export type PayLinkInfo = {
  invoice_number: string | null;
  amount_to_pay: string | null;
  currency: string;
  state: PayLinkState;
};

export type PayLang = "de" | "en" | "ru" | "uk";

export function payLangFrom(languages: readonly string[]): PayLang {
  for (const language of languages) {
    const code = language.toLowerCase().slice(0, 2);
    if (code === "de" || code === "en" || code === "ru" || code === "uk") return code;
  }
  return "de";
}

export class PayLinkError extends Error {
  readonly status: number;
  constructor(status: number) {
    super(`pay link ${status}`);
    this.status = status;
  }
}

async function call<T>(token: string, method: "GET" | "POST", query = ""): Promise<T> {
  const response = await fetch(buildApiUrl(`/public/pay/${encodeURIComponent(token)}${query}`), {
    method,
    credentials: "omit",
    cache: "no-store",
    referrerPolicy: "no-referrer",
  }).catch(() => {
    throw new PayLinkError(0);
  });
  if (!response.ok) throw new PayLinkError(response.status);
  return (await response.json()) as T;
}

export const fetchPayLink = (token: string, returned = false) =>
  call<PayLinkInfo>(token, "GET", returned ? "?done=1" : "");
export const startPayLinkPayment = (token: string) => call<{ checkout_url: string }>(token, "POST");

export function formatPayAmount(amount: string | null, currency: string, lang: PayLang): string {
  const value = Number(amount ?? "0");
  const locale = lang === "en" ? "en-GB" : lang === "de" ? "de-DE" : lang === "uk" ? "uk-UA" : "ru-RU";
  return new Intl.NumberFormat(locale, { style: "currency", currency: currency || "EUR" }).format(value);
}

type PayText = {
  title: string;
  invoice: string;
  amount: string;
  pay: string;
  paid: string;
  closed: string;
  unavailable: string;
  notFound: string;
  failed: string;
  processing: string;
  toCabinet: string;
  toWebsite: string;
};

export const PAY_TEXT: Record<PayLang, PayText> = {
  de: {
    title: "Rechnung online bezahlen",
    invoice: "Rechnung",
    amount: "Zu zahlen",
    pay: "Jetzt bezahlen",
    paid: "Diese Rechnung ist bezahlt. Vielen Dank!",
    closed: "Für diese Rechnung ist keine Zahlung offen.",
    unavailable: "Die Online-Zahlung ist derzeit nicht verfügbar. Bitte überweisen Sie den Betrag auf das Konto auf der Rechnung.",
    notFound: "Dieser Link ist ungültig.",
    failed: "Die Zahlung konnte nicht gestartet werden. Bitte später erneut versuchen.",
    processing: "Ihre Zahlung wird bearbeitet. Bitte laden Sie die Seite in einigen Minuten neu.",
    toCabinet: "Zum Kundenkonto",
    toWebsite: "Zur GMED-Website",
  },
  en: {
    title: "Pay your invoice online",
    invoice: "Invoice",
    amount: "Amount due",
    pay: "Pay now",
    paid: "This invoice is paid. Thank you!",
    closed: "Nothing is due on this invoice.",
    unavailable: "Online payment is not available right now. Please transfer the amount to the account on the invoice.",
    notFound: "This link is not valid.",
    failed: "The payment could not be started. Please try again later.",
    processing: "Your payment is being processed. Please reload this page in a few minutes.",
    toCabinet: "Go to my account",
    toWebsite: "GMED website",
  },
  ru: {
    title: "Оплата счёта онлайн",
    invoice: "Счёт",
    amount: "К оплате",
    pay: "Оплатить",
    paid: "Счёт оплачен. Спасибо!",
    closed: "По этому счёту нечего оплачивать.",
    unavailable: "Онлайн-оплата сейчас недоступна. Переведите сумму на счёт, указанный в счёте.",
    notFound: "Ссылка недействительна.",
    failed: "Не удалось начать оплату. Повторите попытку позже.",
    processing: "Оплата обрабатывается. Обновите страницу через несколько минут.",
    toCabinet: "Перейти в кабинет",
    toWebsite: "На сайт GMED",
  },
  uk: {
    title: "Оплата рахунку онлайн",
    invoice: "Рахунок",
    amount: "До сплати",
    pay: "Оплатити",
    paid: "Рахунок оплачено. Дякуємо!",
    closed: "За цим рахунком нічого сплачувати.",
    unavailable: "Онлайн-оплата зараз недоступна. Перекажіть суму на рахунок, указаний у рахунку.",
    notFound: "Посилання недійсне.",
    failed: "Не вдалося почати оплату. Спробуйте пізніше.",
    processing: "Оплата обробляється. Оновіть сторінку за кілька хвилин.",
    toCabinet: "Перейти в кабінет",
    toWebsite: "На сайт GMED",
  },
};

/** The message under the amount, or `null` when the pay button shows. */
export function payLinkMessage(info: PayLinkInfo, lang: PayLang): string | null {
  const text = PAY_TEXT[lang];
  if (info.state === "paid") return text.paid;
  if (info.state === "closed") return text.closed;
  if (info.state === "unavailable") return text.unavailable;
  if (info.state === "processing") return text.processing;
  return null;
}
