import { buildApiUrl } from "@/lib/api";

export type PayLinkBookingProblem =
  | "invoice_closed"
  | "currency_mismatch"
  | "test_on_production"
  | "authorized_capture_required";

export type PayLinkState =
  | "payable"
  | "processing"
  | "paid"
  | "closed"
  | "unavailable"
  | "booking_problem";

export type PayLinkInfo = {
  invoice_number: string | null;
  amount_to_pay: string | null;
  currency: string;
  state: PayLinkState;
  booking_problem?: PayLinkBookingProblem | string | null;
};

export type PayLang = "de" | "en" | "ru" | "uk";

export function payLangFrom(languages: readonly string[]): PayLang {
  for (const language of languages) {
    const code = language.toLowerCase().slice(0, 2);
    if (code === "de" || code === "en" || code === "ru") return code;
  }
  return "de";
}

export const PAY_LANGS: readonly { value: PayLang; label: string; name: string }[] = [
  { value: "de", label: "DE", name: "Deutsch" },
  { value: "en", label: "EN", name: "English" },
  { value: "ru", label: "RU", name: "Русский" },
];

const PAY_LANG_STORAGE_KEY = "gmed_pay_link_lang";

type LangStorage = Pick<Storage, "getItem" | "setItem">;

export function initialPayLang(storage: LangStorage | null, languages: readonly string[]): PayLang {
  try {
    const stored = storage?.getItem(PAY_LANG_STORAGE_KEY);
    if (PAY_LANGS.some((option) => option.value === stored)) return stored as PayLang;
  } catch {
    void 0;
  }
  return payLangFrom(languages);
}

export function storePayLang(storage: LangStorage | null, lang: PayLang): void {
  try {
    storage?.setItem(PAY_LANG_STORAGE_KEY, lang);
  } catch {
    void 0;
  }
}

export class PayLinkError extends Error {
  readonly status: number;
  readonly code: string | null;
  constructor(status: number, code: string | null = null) {
    super(code ? `pay link ${status} (${code})` : `pay link ${status}`);
    this.status = status;
    this.code = code;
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
  if (!response.ok) {
    let code: string | null = null;
    try {
      const body = (await response.json()) as { code?: unknown };
      if (typeof body?.code === "string" && body.code.length > 0) code = body.code;
    } catch {
      void 0;
    }
    throw new PayLinkError(response.status, code);
  }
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
  language: string;
  title: string;
  invoice: string;
  amount: string;
  pay: string;
  paid: string;
  closed: string;
  unavailable: string;
  bookingProblem: string;
  notFound: string;
  failed: string;
  paymentInProgress: string;
  nothingDue: string;
  processing: string;
  checkStatus: string;
  toCabinet: string;
  toWebsite: string;
};

export const PAY_TEXT: Record<PayLang, PayText> = {
  de: {
    language: "Sprache",
    title: "Rechnung online bezahlen",
    invoice: "Rechnung",
    amount: "Zu zahlen",
    pay: "Jetzt bezahlen",
    paid: "Diese Rechnung ist bezahlt. Vielen Dank!",
    closed: "Für diese Rechnung ist keine Zahlung offen.",
    unavailable: "Die Online-Zahlung ist derzeit nicht verfügbar. Bitte überweisen Sie den Betrag auf das Konto auf der Rechnung.",
    bookingProblem: "Ihre Zahlung wurde über Mollie entgegengenommen bzw. autorisiert, konnte jedoch nicht automatisch verbucht werden. Die GMED-Abrechnung wurde informiert — bitte zahlen Sie nicht erneut.",
    notFound: "Dieser Link ist ungültig.",
    failed: "Die Zahlung konnte nicht gestartet werden. Bitte später erneut versuchen.",
    paymentInProgress: "Für diese Rechnung wird bereits eine Zahlung bearbeitet. Bitte warten Sie auf die Bestätigung und zahlen Sie nicht erneut.",
    nothingDue: "Für diese Rechnung ist kein Betrag mehr offen. Der Status wurde aktualisiert.",
    processing: "Ihre Zahlung wird bearbeitet. Bitte laden Sie die Seite in einigen Minuten neu.",
    checkStatus: "Status prüfen",
    toCabinet: "Zum Kundenkonto",
    toWebsite: "Zur GMED-Website",
  },
  en: {
    language: "Language",
    title: "Pay your invoice online",
    invoice: "Invoice",
    amount: "Amount due",
    pay: "Pay now",
    paid: "This invoice is paid. Thank you!",
    closed: "Nothing is due on this invoice.",
    unavailable: "Online payment is not available right now. Please transfer the amount to the account on the invoice.",
    bookingProblem: "Your payment was received or authorized via Mollie, but automatic booking did not complete. GMED billing has been notified — please do not pay again.",
    notFound: "This link is not valid.",
    failed: "The payment could not be started. Please try again later.",
    paymentInProgress: "A payment for this invoice is already in progress. Please wait for confirmation and do not pay again.",
    nothingDue: "There is nothing left to pay on this invoice. The status has been updated.",
    processing: "Your payment is being processed. Please reload this page in a few minutes.",
    checkStatus: "Check status",
    toCabinet: "Go to my account",
    toWebsite: "GMED website",
  },
  ru: {
    language: "Язык",
    title: "Оплата счёта онлайн",
    invoice: "Счёт",
    amount: "К оплате",
    pay: "Оплатить",
    paid: "Счёт оплачен. Спасибо!",
    closed: "По этому счёту нечего оплачивать.",
    unavailable: "Онлайн-оплата сейчас недоступна. Переведите сумму на счёт, указанный в счёте.",
    bookingProblem: "Ваш платёж получен или авторизован через Mollie, но автоматическое зачисление не завершилось. Отдел расчётов GMED уведомлён — пожалуйста, не оплачивайте повторно.",
    notFound: "Ссылка недействительна.",
    failed: "Не удалось начать оплату. Повторите попытку позже.",
    paymentInProgress: "Оплата по этому счёту уже выполняется. Пожалуйста, дождитесь подтверждения и не оплачивайте повторно.",
    nothingDue: "По этому счёту больше нет суммы к оплате. Статус обновлён.",
    processing: "Оплата обрабатывается. Обновите страницу через несколько минут.",
    checkStatus: "Проверить статус",
    toCabinet: "Перейти в кабинет",
    toWebsite: "На сайт GMED",
  },
  uk: {
    language: "Мова",
    title: "Оплата рахунку онлайн",
    invoice: "Рахунок",
    amount: "До сплати",
    pay: "Оплатити",
    paid: "Рахунок оплачено. Дякуємо!",
    closed: "За цим рахунком нічого сплачувати.",
    unavailable: "Онлайн-оплата зараз недоступна. Перекажіть суму на рахунок, указаний у рахунку.",
    bookingProblem: "Ваш платіж отримано або авторизовано через Mollie, але автоматичне зарахування не завершилося. Відділ розрахунків GMED повідомлено — будь ласка, не сплачуйте повторно.",
    notFound: "Посилання недійсне.",
    failed: "Не вдалося почати оплату. Спробуйте пізніше.",
    paymentInProgress: "Оплата за цим рахунком уже виконується. Будь ласка, дочекайтеся підтвердження та не сплачуйте повторно.",
    nothingDue: "За цим рахунком більше немає суми до сплати. Статус оновлено.",
    processing: "Оплата обробляється. Оновіть сторінку за кілька хвилин.",
    checkStatus: "Перевірити статус",
    toCabinet: "Перейти в кабінет",
    toWebsite: "На сайт GMED",
  },
};

export function payLinkMessage(info: PayLinkInfo, lang: PayLang): string | null {
  const text = PAY_TEXT[lang];
  if (info.state === "paid") return text.paid;
  if (info.state === "closed") return text.closed;
  if (info.state === "unavailable") return text.unavailable;
  if (info.state === "processing") return text.processing;
  if (info.state === "booking_problem") return text.bookingProblem;
  return null;
}

export function payLinkStartErrorMessage(error: unknown, lang: PayLang): string {
  const text = PAY_TEXT[lang];
  if (error instanceof PayLinkError) {
    if (error.status === 404) return text.notFound;
    if (error.status === 409) {
      if (error.code === "mollie_payment_in_progress") return text.paymentInProgress;
      if (error.code === "mollie_nothing_due" || error.code === "invoice_not_payable") return text.nothingDue;
    }
  }
  return text.failed;
}
