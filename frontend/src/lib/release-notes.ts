import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";

type LocalizedText = Record<Lang, string>;

export type CustomerReleaseNote = {
  commit: string;
  title: LocalizedText;
  description: LocalizedText;
};

export type CustomerRelease = {
  channel: "development" | "production";
  build: string;
  builtAt: string;
  title: LocalizedText;
  notes: CustomerReleaseNote[];
};

type ReleaseEnvironment = {
  mode: "development" | "production";
  buildNumber?: string;
  buildTimestamp?: string;
};

const RELEASE_NOTES: CustomerReleaseNote[] = [
  {
    commit: "ae7618c",
    title: { ru: "Видеозвонки и конференции", de: "Videoanrufe und Konferenzen" },
    description: {
      ru: "Звонок запускается из чата или со страницы «Видеозвонки», в разговор можно добавить участников. В окне звонка есть чат, заметки и фильтр шума микрофона; выделенный текст заметок переносится в карту пациента.",
      de: "Ein Anruf startet aus dem Chat oder über die Seite „Videoanrufe“, weitere Teilnehmer lassen sich hinzufügen. Das Anruffenster bietet Chat, Notizen und einen Geräuschfilter für das Mikrofon; markierter Notiztext wird in die Patientenakte übernommen.",
    },
  },
  {
    commit: "607f4d2",
    title: { ru: "Снимки КТ, МРТ и рентгена в карте пациента", de: "CT-, MRT- und Röntgenbilder in der Patientenakte" },
    description: {
      ru: "В разделе «Снимки» диск загружается папкой, файлами или архивом ZIP и открывается прямо в браузере. Пациент видит исследование после отметки «Показать пациенту». Просмотр не предназначен для диагностики.",
      de: "Im Bereich „Bilder“ wird ein Datenträger als Ordner, in Einzeldateien oder als ZIP-Archiv hochgeladen und direkt im Browser geöffnet. Der Patient sieht eine Untersuchung nach der Freigabe „Dem Patienten zeigen“. Die Ansicht ist nicht für die Diagnostik bestimmt.",
    },
  },
  {
    commit: "ed871db",
    title: { ru: "Консьерж: быстрый расход с телефона", de: "Concierge: schnelle Auslage vom Smartphone" },
    description: {
      ru: "Пациент, тип, сумма и фото чека вносятся на одном экране. Список «Мои расходы» показывает, что уже возмещено. В задаче указываются выполненная работа, затраченное время и километраж.",
      de: "Patient, Art, Betrag und Belegfoto werden auf einem Bildschirm erfasst. Die Liste „Meine Auslagen“ zeigt, was bereits erstattet ist. In der Aufgabe werden die erbrachte Leistung, die aufgewendete Zeit und die Kilometer angegeben.",
    },
  },
  {
    commit: "e78c752",
    title: { ru: "Консьерж: заказ пациента, календарь и отчёт", de: "Concierge: Patientenauftrag, Kalender und Bericht" },
    description: {
      ru: "На странице заказа консьерж видит свои встречи, задачи и чеки пациента. Его задачи и события показаны в календаре, время и километраж собраны в отчёт по месяцам.",
      de: "Auf der Auftragsseite sieht der Concierge seine Termine, Aufgaben und Belege des Patienten. Seine Aufgaben und Ereignisse erscheinen im Kalender; Zeit und Kilometer werden in einem Monatsbericht zusammengefasst.",
    },
  },
  {
    commit: "bacca07",
    title: { ru: "Более простая доска задач", de: "Einfachere Aufgabenübersicht" },
    description: {
      ru: "Задачи по сотрудникам отбираются одним фильтром, карточки задач стали спокойнее и короче.",
      de: "Aufgaben werden mit einem einzigen Personenfilter ausgewählt; die Aufgabenkarten sind ruhiger und kürzer.",
    },
  },
  {
    commit: "a5defb7",
    title: { ru: "Анализы: график под своим показателем", de: "Laborwerte: Verlauf direkt unter dem Wert" },
    description: {
      ru: "В кабинете пациента график открывается под выбранным показателем. В PDF с анализами печатаются «µ», греческие буквы и надстрочные цифры в единицах измерения.",
      de: "Im Patientenportal öffnet sich der Verlauf unter dem gewählten Laborwert. Im Labor-PDF werden „µ“, griechische Buchstaben und hochgestellte Ziffern in den Einheiten gedruckt.",
    },
  },
  {
    commit: "10817f9",
    title: { ru: "Категории и специализации документов", de: "Dokumentkategorien und Fachrichtungen" },
    description: {
      ru: "Категории документов ведутся на странице «Специализации». Медицинская специализация документа выбирается из общего справочника отдельно от категории.",
      de: "Dokumentkategorien werden auf der Seite „Fachrichtungen“ gepflegt. Die medizinische Fachrichtung eines Dokuments wird getrennt von der Kategorie aus dem gemeinsamen Verzeichnis gewählt.",
    },
  },
  {
    commit: "df41afb",
    title: { ru: "Оплаченный счёт в корзине заказа", de: "Bezahlte Rechnung im Auftragskorb" },
    description: {
      ru: "Оплаченный счёт клиники добавляется в корзину заказа из документов или со сканера. В счёте пациенту позиции идут по дням, начиная с самого раннего.",
      de: "Eine bezahlte Klinikrechnung wird aus den Dokumenten oder vom Scanner in den Auftragskorb übernommen. In der Patientenrechnung stehen die Positionen nach Tagen, beginnend mit dem frühesten.",
    },
  },
];

export function resolveCustomerRelease(environment: ReleaseEnvironment): CustomerRelease {
  const isDevelopment = environment.mode === "development";
  const timestamp = environment.buildTimestamp?.trim() || "";
  const buildDate = formatAppDate(timestamp);
  const builtAt = buildDate ? timestamp : "";
  const title: LocalizedText = isDevelopment
    ? { ru: "Обновления", de: "Aktualisierungen" }
    : { ru: "Релиз", de: "Release" };
  if (buildDate) {
    title.ru += `${isDevelopment ? " за" : " от"} ${buildDate}`;
    title.de += ` vom ${buildDate}`;
  }

  return {
    channel: environment.mode,
    build: environment.buildNumber?.trim() || (isDevelopment ? "local" : "unversioned"),
    builtAt,
    title,
    notes: RELEASE_NOTES,
  };
}

const requestedChannel = import.meta.env.VITE_RELEASE_CHANNEL?.trim().toLowerCase();
const currentMode = requestedChannel === "production" || requestedChannel === "prod"
  ? "production"
  : requestedChannel === "development" || requestedChannel === "dev"
    ? "development"
    : import.meta.env.PROD
      ? "production"
      : "development";

export const CURRENT_CUSTOMER_RELEASE = resolveCustomerRelease({
  mode: currentMode,
  buildNumber: import.meta.env.VITE_BUILD_NUMBER,
  buildTimestamp: import.meta.env.VITE_BUILD_TIMESTAMP,
});

export function localizeReleaseText(text: LocalizedText, lang: Lang): string {
  return text[lang];
}
