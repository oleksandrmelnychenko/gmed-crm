import { apiFetch } from "@/lib/api";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { notifyChatRead } from "@/lib/chat-read-events";
import { formatMoneyAmount } from "@/lib/money";
import { paymentStatusLabel } from "@/lib/payment-status";
import { formatUiText, t as translationsFor, uiText, useLanguageBound } from "@/lib/i18n";
import { notificationCopyFromFacts } from "@/lib/notification-copy";
import { patientEventHref, patientEventNotificationCopy } from "@/lib/patient-event-notifications";
import { localizeTaskTitle } from "@/lib/task-labels";
import { fillVideoCallText, videoCallTexts } from "@/lib/video-call/texts";

export interface Notification {
  id: string;
  /** Stable code of the notification; the UI words it from `kind` + `params`. */
  kind: string;
  /** English fallback for rows written before `params` existed. */
  title: string;
  body: string | null;
  /** Facts of the notification (names, dates, counts, status codes). */
  params?: Record<string, unknown> | null;
  entity_type?: string | null;
  entity_id?: string | null;
  is_read: boolean;
  created_at: string;
}

export function localizedNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
  /** The viewer's role: the patient's portal words visit, service and money notices itself. */
  viewerRole?: string,
): Pick<Notification, "title" | "body"> {
  if (item.kind === "video_call_invite" || item.kind === "video_call_missed") {
    // The caller's name is a fact of the notice; without one (as in the
    // server's e-mail) the call came from GMED. The portal's EN/ES come from
    // its screen translation of the German wording.
    const caller = typeof item.params?.caller_name === "string" && item.params.caller_name.trim()
      ? item.params.caller_name.trim()
      : "GMED";
    const texts = videoCallTexts(lang);
    const template = item.kind === "video_call_invite" ? texts.notif_invite : texts.notif_missed;
    return { title: fillVideoCallText(template, { caller }), body: null };
  }
  if (item.kind === "mollie_payment_attention") {
    const params = item.params ?? {};
    const number = typeof params.invoice_number === "string" && params.invoice_number ? params.invoice_number : "";
    const mollieId = typeof params.mollie_id === "string" ? params.mollie_id : "";
    const problem = typeof params.problem === "string" ? params.problem : "";
    const amount = params.amount_gross ? formatMoneyAmount(params.amount_gross, typeof params.currency === "string" ? params.currency : "EUR") : "";
    const reasonMap: Record<string, [string, string]> = {
      invoice_closed: [
        "Zahlung für stornierte Rechnung eingegangen",
        "Оплата поступила по отменённому счёту",
      ],
      currency_mismatch: [
        "Abweichende Währung bei Mollie-Zahlung",
        "Несовпадение валюты платежа Mollie",
      ],
      test_on_production: [
        "Test-Zahlung auf PROD nicht verbucht",
        "Тестовый платёж на PROD не зачислен",
      ],
      unverified: [
        "Mollie-Zahlung konnte nicht geprüft werden (API-Schlüssel prüfen)",
        "Не удалось проверить платёж Mollie (проверьте API-ключ)",
      ],
      authorized_capture_required: [
        "Autorisierte Mollie-Zahlung erfordert manuellen Einzug (Capture)",
        "Авторизованный платёж Mollie требует списания (Capture)",
      ],
      chargeback_received: [
        "Rückbuchung (Chargeback) bei Mollie eingegangen",
        "Получен чарджбек (Chargeback) в Mollie",
      ],
      refunded_in_mollie: [
        "Erstattung im Mollie-Dashboard erfasst — bitte in GMED abgleichen",
        "Возврат проведён в Mollie — сверьте с GMED",
      ],
    };
    const pair = reasonMap[problem];
    const reason = pair ? (lang === "de" ? pair[0] : pair[1]) : (item.body ?? "");
    const title = number
      ? (lang === "de" ? `Mollie · Rechnung ${number}` : `Mollie · Счёт ${number}`)
      : (lang === "de" ? "Mollie-Zahlung prüfen" : "Проверить платёж Mollie");
    const details = [reason, [mollieId, amount].filter(Boolean).join(" · ")].filter(Boolean).join(" — ");
    return { title, body: details || null };
  }
  if (item.kind === "order_payment_status") {
    try {
      const data = JSON.parse(item.body ?? "{}");
      const due = data.due_at ? formatAppDateTime(data.due_at) : "";
      const deadline = due ? ` · ${lang === "de" ? "Frist" : "Срок"}: ${due}` : "";
      const title = `${data.order_number ?? ""} · ${paymentStatusLabel(data.payment_status ?? "awaiting_payment", lang)}`;
      const received = `${lang === "de" ? "Erhalten" : "Получено"}: ${formatMoneyAmount(data.received_amount, data.currency)}`;
      // "Offen" is what is left of the required prepayment, not of the
      // invoices; without a required prepayment there is none (QA D2-11).
      if (data.payment_status === "not_required") {
        return { title, body: received };
      }
      return {
        title,
        body: `${lang === "de" ? "Vorauszahlung" : "Предоплата"}: ${formatMoneyAmount(data.required_amount, data.currency)} · ${received} · ${lang === "de" ? "Offene Vorauszahlung" : "Остаток предоплаты"}: ${formatMoneyAmount(data.remaining_amount, data.currency)}${deadline}`,
      };
    } catch {
      return { title: lang === "de" ? "Zahlungsstatus aktualisiert" : "Статус оплаты обновлён", body: null };
    }
  }
  if (item.kind === "medication_ai_ready") {
    return lang === "de"
      ? {
          title: "KI-Entwurf bereit",
          body: "Der de-identifizierte Entwurf kann anhand der Quellen geprüft werden.",
        }
      : {
          title: "AI-черновик готов",
          body: "Обезличенный черновик доступен для проверки по источникам.",
        };
  }
  if (item.kind === "medication_ai_failed") {
    return lang === "de"
      ? {
          title: "KI-Entwurf fehlgeschlagen",
          body: "Die sichere Verarbeitung ist fehlgeschlagen; das lokale Paket blieb unverändert.",
        }
      : {
          title: "AI-черновик не сформирован",
          body: "Безопасная обработка завершилась ошибкой; локальный пакет не изменён.",
        };
  }
  const reminderCopy = appointmentReminderNotificationCopy(item, lang);
  if (reminderCopy) return reminderCopy;
  if (item.kind === "appointment_request_withdrawn") {
    const data = parseNotificationBody<{ patient_pid?: string | null; patient_name?: string | null; reason?: string | null }>(item.body);
    const patient = [data?.patient_pid, data?.patient_name].filter(Boolean).join(" · ");
    return {
      title: lang === "de" ? "Terminanfrage vom Patienten zurückgezogen" : "Пациент отозвал запрос на приём",
      body: [patient, data?.reason ? `${lang === "de" ? "Grund" : "Причина"}: ${data.reason}` : null]
        .filter(Boolean)
        .join(" — ") || null,
    };
  }
  const leadRetentionCopy = leadRetentionNotificationCopy(item, lang);
  if (leadRetentionCopy) return leadRetentionCopy;
  const personnelCopy = personnelNotificationCopy(item, lang);
  if (personnelCopy) return personnelCopy;
  if (item.kind === "sanctions_possible_match") {
    const tr = translationsFor(lang);
    return { title: tr.sanctions_notification_title, body: tr.sanctions_notification_body };
  }
  const digestCopy = complianceDigestNotificationCopy(item, lang);
  if (digestCopy) return digestCopy;
  const overdueSupplierCopy = externalInvoiceOverdueNotificationCopy(item, lang);
  if (overdueSupplierCopy) return overdueSupplierCopy;
  const interpreterCopy = interpreterWorkNotificationCopy(item, lang);
  if (interpreterCopy) return interpreterCopy;
  const expenseCopy = conciergeExpenseNotificationCopy(item, lang);
  if (expenseCopy) return expenseCopy;
  const serviceRequestCopy = conciergeServiceRequestNotificationCopy(item, lang);
  if (serviceRequestCopy) return serviceRequestCopy;
  const bookingDecisionCopy = conciergeBookingDecisionNotificationCopy(item, lang);
  if (bookingDecisionCopy) return bookingDecisionCopy;
  const taskTitle = taskNotificationTitle(item, lang);
  if (taskTitle) {
    const body = item.body ? localizeTaskTitle(item.body, lang) : null;
    const move = taskStatusMove(item, lang);
    return { title: taskTitle, body: move ? [body, move].filter(Boolean).join(" · ") : body };
  }
  // Every other server notification (leads, risk review, incidents, DSGVO,
  // appointments, signatures, documents, chat, SOP, ...): code + facts.
  const factsCopy = notificationCopyFromFacts(item, lang);
  if (factsCopy) return factsCopy;
  // The patient's notices about a visit, a service, a payment or an invoice
  // (owner decision 2026-11-10): placed by the words of their code, so a new
  // code of these families reads in the portal's language too.
  if (viewerRole === "patient") {
    const patientCopy = patientEventNotificationCopy(item, lang);
    if (patientCopy) return patientCopy;
  }
  // An unknown kind (or a text that matches no known template): as stored.
  return { title: item.title, body: item.body };
}

// Unqualified-lead deletion notices (crates/server/src/routes/leads.rs) are
// stored in English; the deletion date is read back from the stored text.
export function leadRetentionNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
): Pick<Notification, "title" | "body"> | null {
  if (item.kind === "lead_retention_warning") {
    const isoDate = /(\d{4}-\d{2}-\d{2})/.exec(item.body ?? "")?.[1];
    const date = isoDate ? formatAppDate(`${isoDate}T12:00:00Z`) : "";
    return lang === "de"
      ? {
          title: "Lead wird automatisch gelöscht",
          body: `Nicht qualifiziert und ohne unterschriebene Einwilligung${date ? `; Löschung am ${date}` : ""}. Alle Dokumente werden mitgelöscht.`,
        }
      : {
          title: "Лид будет удалён автоматически",
          body: `Не квалифицирован и нет подписанного согласия${date ? `; удаление ${date}` : ""}. Все документы удаляются вместе с ним.`,
        };
  }
  if (item.kind === "lead_contact_known") {
    return lang === "de"
      ? {
          title: "Website-Lead mit bekannter E-Mail oder Telefonnummer",
          body: "E-Mail oder Telefonnummer gehören zu einem vorhandenen Lead oder Patienten: Person prüfen.",
        }
      : {
          title: "Лид с сайта с известным e-mail или телефоном",
          body: "E-mail или телефон принадлежат существующему лиду или пациенту: проверьте человека.",
        };
  }
  if (item.kind === "lead_retention_archived_warning") {
    const isoDate = /(\d{4}-\d{2}-\d{2})/.exec(item.body ?? "")?.[1];
    const date = isoDate ? formatAppDate(`${isoDate}T12:00:00Z`) : "";
    return lang === "de"
      ? {
          title: "Archivierter Lead wird automatisch gelöscht",
          body: `Aufbewahrungsfrist abgelaufen${date ? `; Löschung am ${date}` : ""}. Alle Dokumente werden mitgelöscht.`,
        }
      : {
          title: "Архивный лид будет удалён автоматически",
          body: `Срок хранения истёк${date ? `; удаление ${date}` : ""}. Все документы удаляются вместе с ним.`,
        };
  }
  // Lead portal (crates/server/src/routes/lead_portal_intake.rs, 2026-10-03).
  if (item.kind === "lead_portal_submitted") {
    const params = item.params ?? {};
    const [legacyFilled, legacyTotal, legacyDocuments] = (item.body ?? "").match(/\d+/g) ?? [];
    const filled = params.filled ?? legacyFilled;
    const total = params.total ?? legacyTotal;
    const documents = params.documents ?? legacyDocuments ?? 0;
    const payerLinkReady = typeof params.payer_link_ready === "boolean"
      ? params.payer_link_ready
      : /payer link can be sent now/i.test(item.body ?? "");
    const counts = filled !== undefined && filled !== null
      ? lang === "de"
        ? `Persönliche Daten: ${filled} von ${total} Angaben, Unterlagen: ${documents}.`
        : `Личные данные: заполнено ${filled} из ${total}, документов: ${documents}.`
      : null;
    const payerLink = payerLinkReady
      ? lang === "de"
        ? "Der Link für den Zahler kann jetzt gesendet werden."
        : "Ссылку для плательщика уже можно отправить."
      : null;
    return {
      title: lang === "de" ? "Patient hat die Anfrage gesendet" : "Пациент отправил данные заявки",
      body: [counts, payerLink].filter(Boolean).join(" ") || null,
    };
  }
  if (item.kind === "lead_portal_minor") {
    return lang === "de"
      ? {
          title: "Patient ist unter 18: Zugang für die Eltern anlegen",
          body: "Im Portal wurde ein Geburtsdatum unter 18 eingegeben. Minderjährige haben keinen eigenen Zugang.",
        }
      : {
          title: "Пациенту меньше 18: выдайте доступ родителю",
          body: "В портале указана дата рождения младше 18 лет. У несовершеннолетних нет своего входа.",
        };
  }
  // A minor patient turned 18 (crates/server/src/services/coming_of_age.rs, 2026-10-20).
  if (item.kind === "patient_came_of_age") {
    return lang === "de"
      ? {
          title: "Patient ist 18: eigenen Zugang anlegen",
          body: "Der Zugang der Eltern zur Patientenakte endete mit dem 18. Geburtstag. Bitte den eigenen Zugang des Patienten in der Patiententabelle anlegen.",
        }
      : {
          title: "Пациенту исполнилось 18: выдайте собственный вход",
          body: "Доступ родителей к карте пациента закрыт в день 18-летия. Выдайте пациенту собственный вход в таблице пациентов.",
        };
  }
  // A minor's request not converted yet turned 18 (crates/server/src/services/coming_of_age.rs, 2026-10-23).
  if (item.kind === "lead_came_of_age") {
    return lang === "de"
      ? {
          title: "Lead ist 18: eigenen Zugang anlegen",
          body: "Der Zugang der Eltern zur Anfrage endete mit dem 18. Geburtstag. Bitte den eigenen Zugang des Leads in der Lead-Tabelle anlegen.",
        }
      : {
          title: "Лиду исполнилось 18: выдайте собственный вход",
          body: "Доступ родителей к заявке закрыт в день 18-летия. Выдайте лиду собственный вход в таблице лидов.",
        };
  }
  if (item.kind === "lead_portal_consent_revoked") {
    const health = item.params?.consent
      ? item.params.consent === "health_data"
      : /health data/i.test(item.body ?? "");
    // The server names the lead (`params.lead_name`) since 2026-11-10.
    const leadName =
      typeof item.params?.lead_name === "string" ? item.params.lead_name.trim() : "";
    return lang === "de"
      ? {
          title: health
            ? "Einwilligung zu Gesundheitsdaten widerrufen"
            : "Einwilligung zur Bearbeitung der Anfrage widerrufen",
          body: leadName
            ? `${leadName}: Die Einwilligung wurde im Portal widerrufen. Bitte über das weitere Vorgehen entscheiden.`
            : "Der Patient hat die Einwilligung im Portal widerrufen. Bitte über das weitere Vorgehen entscheiden.",
        }
      : {
          title: health
            ? "Отозвано согласие на обработку данных о здоровье"
            : "Отозвано согласие на обработку запроса",
          body: leadName
            ? `${leadName}: согласие отозвано в портале. Решите, как действовать дальше.`
            : "Пациент отозвал согласие в портале. Решите, как действовать дальше.",
        };
  }
  if (item.kind === "lead_retention_blocked") {
    return lang === "de"
      ? {
          title: "Lead ist zur Löschung fällig – Entscheidung nötig",
          body: "Es gibt einen Auftrag mit Rechnung oder einen Auftrag, der nicht zurückgezogen werden konnte.",
        }
      : {
          title: "Срок хранения лида истёк — нужно решение",
          body: "У лида есть заказ со счётом или заказ, который не удалось отозвать.",
        };
  }
  return null;
}

const PERSONNEL_NOTIFICATION_TABS: Record<string, string> = {
  personnel_intake: "intake",
  personnel_missing_documents: "completeness",
  personnel_integrity_failed: "integrity",
};

// Personnel file notices (crates/server/src/routes/personnel/) are stored in
// English; the counts and the month are read back from the stored text.
export function personnelNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
): Pick<Notification, "title" | "body"> | null {
  const tr = translationsFor(lang);
  const numbers = (item.body ?? "").match(/\d+/g) ?? [];
  if (item.kind === "personnel_intake") {
    return {
      title: tr.personnel_notification_intake_title,
      body: tr.personnel_notification_intake_body,
    };
  }
  if (item.kind === "personnel_missing_documents") {
    const month = /(\d{2}\.\d{4})/.exec(item.title)?.[1] ?? "";
    return {
      title: formatUiText(tr.personnel_notification_missing_title, { month }),
      body:
        numbers.length >= 2
          ? formatUiText(tr.personnel_notification_missing_body, {
              documents: numbers[0],
              employees: numbers[1],
            })
          : item.body,
    };
  }
  if (item.kind === "personnel_integrity_failed") {
    return {
      title: tr.personnel_notification_integrity_title,
      body:
        numbers.length >= 1
          ? formatUiText(tr.personnel_notification_integrity_body, { count: numbers[0] })
          : item.body,
    };
  }
  return null;
}

type ComplianceDigestBody = {
  digest_date?: string;
  privacy?: { overdue?: number; due_soon?: number; due_soon_days?: number };
  incidents?: { within_deadline?: number; deadline_missed?: number };
  consents?: { expiring?: number; within_days?: number };
};

// The daily compliance deadline digest (crates/server/src/services/
// compliance_digest.rs) stores its counts as JSON; the wording follows the
// staff language and the date is the German calendar day.
export function complianceDigestNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
): Pick<Notification, "title" | "body"> | null {
  if (item.kind !== "compliance_deadline_digest") return null;
  const data = parseNotificationBody<ComplianceDigestBody>(item.body) ?? {};
  const title = `${uiText("digest_title", lang)}${data.digest_date ? ` · ${formatAppDate(data.digest_date)}` : ""}`;
  const lines: string[] = [];
  const privacyOverdue = data.privacy?.overdue ?? 0;
  const privacySoon = data.privacy?.due_soon ?? 0;
  if (privacyOverdue + privacySoon > 0) {
    lines.push(
      uiText("digest_privacy", lang, {
        overdue: privacyOverdue,
        soon: privacySoon,
        days: data.privacy?.due_soon_days ?? 7,
      }),
    );
  }
  const within = data.incidents?.within_deadline ?? 0;
  const missed = data.incidents?.deadline_missed ?? 0;
  if (within + missed > 0) {
    lines.push(uiText("digest_incidents", lang, { within, missed }));
  }
  const expiring = data.consents?.expiring ?? 0;
  if (expiring > 0) {
    lines.push(
      uiText("digest_consents", lang, {
        count: expiring,
        days: data.consents?.within_days ?? 30,
      }),
    );
  }
  return { title, body: lines.join(" · ") || null };
}

// The supplier-invoice overdue scheduler (crates/server/src/routes/orders.rs)
// writes an English title and body; their facts are shown in RU/DE.
function externalInvoiceOverdueNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
): Pick<Notification, "title" | "body"> | null {
  if (item.kind !== "external_invoice_overdue") return null;
  const subject = item.title.match(/^External invoice overdue for (.+)$/)?.[1]?.trim() ?? "";
  const facts = (item.body ?? "").match(
    /^External invoice (.+) became overdue on (\d{4}-\d{2}-\d{2}) \((-?[\d.]+) ([A-Z]{3})\)\.$/,
  );
  const title = lang === "de" ? "Eingangsrechnung überfällig" : "Входящий счёт просрочен";
  if (!facts) {
    return { title: subject ? `${title}: ${subject}` : title, body: item.body };
  }
  const [, number, dueDate, amount, currency] = facts;
  const due = formatAppDate(dueDate);
  const money = formatMoneyAmount(amount, currency);
  return {
    title: subject ? `${title}: ${subject}` : title,
    body:
      lang === "de"
        ? `Rechnung ${number}, fällig am ${due}: ${money}`
        : `Счёт ${number}, срок оплаты ${due}: ${money}`,
  };
}

// A due appointment reminder, delivered by the server scheduler at its German
// time; the reminder title (and possibly a generated follow-up template) is
// shown with the visit it belongs to.
function appointmentReminderNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
): Pick<Notification, "title" | "body"> | null {
  if (item.kind !== "appointment_reminder") return null;
  const title = lang === "de" ? "Terminerinnerung" : "Напоминание по приёму";
  const data = parseNotificationBody<{
    reminder_title?: string | null;
    description?: string | null;
    appointment_title?: string | null;
    appointment_date?: string | null;
    time_start?: string | null;
  }>(item.body);
  if (!data) return { title, body: item.body };
  const when = [data.appointment_date ? formatAppDate(data.appointment_date) : null, data.time_start]
    .filter(Boolean)
    .join(" ");
  const visit = [data.appointment_title, when].filter(Boolean).join(" · ");
  const reminder = data.reminder_title ? localizeTaskTitle(data.reminder_title, lang) : null;
  return { title, body: [reminder, visit].filter(Boolean).join(" — ") || null };
}

function parseNotificationBody<T extends object>(body: string | null): T | null {
  try {
    const value = JSON.parse(body ?? "");
    return value && typeof value === "object" ? (value as T) : null;
  } catch {
    return null;
  }
}

const CONCIERGE_EXPENSE_TITLES: Record<string, { de: string; ru: string }> = {
  concierge_expense_submitted: {
    de: "Concierge-Beleg wartet auf Prüfung",
    ru: "Чек консьержа ждёт проверки",
  },
  concierge_expense_posted: {
    de: "Concierge-Beleg bestätigt",
    ru: "Чек консьержа подтверждён",
  },
  concierge_expense_rejected: {
    de: "Concierge-Beleg abgelehnt",
    ru: "Чек консьержа отклонён",
  },
  concierge_expense_reversed: {
    de: "Concierge-Ausgabe storniert",
    ru: "Расход консьержа сторнирован",
  },
};

// Receipt notifications carry vendor, amount and reason as JSON. Rows written
// before that carry an English sentence; its facts are recovered for display.
function conciergeExpenseNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
): Pick<Notification, "title" | "body"> | null {
  const titles = CONCIERGE_EXPENSE_TITLES[item.kind];
  if (!titles) return null;
  const data = parseNotificationBody<{
    vendor?: string;
    amount_gross?: string;
    currency?: string;
    reason?: string;
  }>(item.body) ?? legacyExpenseNotificationFacts(item.body ?? "");
  const reasonLabel = lang === "de" ? "Grund" : "Причина";
  if (data.reason) return { title: titles[lang], body: `${reasonLabel}: ${data.reason}` };
  if (data.vendor || data.amount_gross) {
    const amount = data.amount_gross
      ? formatMoneyAmount(data.amount_gross, data.currency ?? "EUR")
      : null;
    return { title: titles[lang], body: [data.vendor, amount].filter(Boolean).join(" · ") };
  }
  return { title: titles[lang], body: item.body };
}

function legacyExpenseNotificationFacts(body: string) {
  const reason = body.match(/Reason: (.*)$/s)?.[1]?.trim();
  if (reason) return { reason };
  const receipt = body.match(/receipt from (.+) for (-?[\d.]+) ([A-Z]{3})/);
  return receipt
    ? { vendor: receipt[1], amount_gross: receipt[2], currency: receipt[3] }
    : {};
}

const SERVICE_KIND_LABELS: Record<string, { de: string; ru: string }> = {
  hotel: { de: "Hotel", ru: "Отель" },
  transfer: { de: "Transfer", ru: "Трансфер" },
  vip_terminal: { de: "VIP-Terminal", ru: "VIP-терминал" },
  flight: { de: "Flug", ru: "Перелёт" },
  chauffeur: { de: "Chauffeur", ru: "Водитель" },
  translation_support: { de: "Übersetzungsunterstützung", ru: "Поддержка перевода" },
  other: { de: "Sonstiges", ru: "Другое" },
};

function conciergeServiceRequestNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
): Pick<Notification, "title" | "body"> | null {
  const withdrawn = item.kind === "concierge_service_request_withdrawn";
  if (item.kind !== "concierge_service_request" && !withdrawn) return null;
  const data = parseNotificationBody<{
    patient_label?: string;
    service_kind?: string;
    taxonomy_name_de?: string | null;
    taxonomy_name_ru?: string | null;
    title?: string;
    starts_at?: string | null;
  }>(item.body);
  const patient = data?.patient_label
    ?? item.title.replace(/^Patient (?:service request|withdrew a service request):\s*/, "");
  // The patient withdrew the request in the portal (concierge QA 2026-11-12 B S3-4).
  const requestHeading = lang === "de" ? "Serviceanfrage des Patienten" : "Запрос услуги от пациента";
  const withdrawnHeading = lang === "de"
    ? "Serviceanfrage vom Patienten zurückgezogen"
    : "Пациент отозвал запрос услуги";
  const title = `${withdrawn ? withdrawnHeading : requestHeading}: ${patient}`;
  if (!data) return { title, body: item.body };
  const slot = (data.starts_at ? formatAppDateTime(data.starts_at) : "")
    || (lang === "de" ? "ohne Wunschtermin" : "без желаемого времени");
  // A restaurant or ticket request is the kind «other» with a category: the
  // category says what is requested (release QA 2026-11-13, A6).
  const category = (lang === "de"
    ? data.taxonomy_name_de || data.taxonomy_name_ru
    : data.taxonomy_name_ru || data.taxonomy_name_de)?.trim();
  const knownKind = data.service_kind && data.service_kind !== "other"
    ? SERVICE_KIND_LABELS[data.service_kind]?.[lang]
    : undefined;
  const kind = knownKind || category || SERVICE_KIND_LABELS[data.service_kind ?? ""]?.[lang];
  return { title, body: [kind, data.title, slot].filter(Boolean).join(" · ") };
}

// A partner booking whose appointment was cancelled is not cancelled
// automatically; its concierge decides (keep the booking or cancel the service).
function conciergeBookingDecisionNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
): Pick<Notification, "title" | "body"> | null {
  if (item.kind !== "concierge_booking_decision") return null;
  const data = parseNotificationBody<{
    title?: string;
    vendor_name?: string | null;
    starts_at?: string | null;
    reason?: string;
  }>(item.body);
  const changed = data?.reason === "appointment_type_changed";
  const orderCancelled = data?.reason === "order_cancelled";
  const title = lang === "de"
    ? orderCancelled
      ? "Auftrag storniert – Concierge-Buchung prüfen"
      : changed
        ? "Termin geändert – Concierge-Buchung prüfen"
        : "Termin abgesagt – Concierge-Buchung prüfen"
    : orderCancelled
      ? "Заказ отменён — проверьте бронирование консьержа"
      : changed
        ? "Приём изменён — проверьте бронирование консьержа"
        : "Приём отменён — проверьте бронирование консьержа";
  if (!data) return { title, body: item.body };
  const slot = data.starts_at ? formatAppDateTime(data.starts_at) : "";
  const hint = lang === "de"
    ? "Buchung behalten oder Service stornieren"
    : "Сохраните бронирование или отмените услугу";
  return {
    title,
    body: [[data.title, data.vendor_name, slot].filter(Boolean).join(" · "), hint]
      .filter(Boolean)
      .join(". "),
  };
}

const INTERPRETER_WORK_TITLES: Record<string, { de: string; ru: string }> = {
  interpreter_report_submitted: {
    de: "Dolmetscherbericht wartet auf Prüfung",
    ru: "Отчёт переводчика ждёт проверки",
  },
  interpreter_report_approved: {
    de: "Dolmetscherbericht bestätigt",
    ru: "Отчёт переводчика подтверждён",
  },
  interpreter_report_rejected: {
    de: "Dolmetscherbericht zur Überarbeitung zurückgegeben",
    ru: "Отчёт переводчика возвращён на доработку",
  },
  interpreter_clarification_requested: {
    de: "Dolmetscher benötigt eine Klärung",
    ru: "Переводчику нужно уточнение",
  },
  interpreter_booking_declined: {
    de: "Dolmetscher hat den Einsatz abgelehnt",
    ru: "Переводчик отказался от назначения",
  },
  // Changes of the interpreter's own booking (sent to the interpreter).
  interpreter_booking_assigned: {
    de: "Sie wurden als Dolmetscher gebucht",
    ru: "Вас назначили переводчиком",
  },
  interpreter_booking_removed: {
    de: "Ihre Dolmetscherbuchung wurde aufgehoben",
    ru: "Вас сняли с назначения",
  },
  // The CEO answered in the interpreter's place.
  interpreter_booking_accepted_by_staff: {
    de: "Ihr Einsatz wurde für Sie zugesagt",
    ru: "Назначение подтвердили за вас",
  },
  interpreter_booking_declined_by_staff: {
    de: "Ihr Einsatz wurde für Sie abgelehnt",
    ru: "Назначение отклонили за вас",
  },
  interpreter_appointment_cancelled: {
    de: "Gebuchter Termin abgesagt",
    ru: "Приём, на который вы назначены, отменён",
  },
  interpreter_appointment_rescheduled: {
    de: "Gebuchter Termin geändert",
    ru: "Приём, на который вы назначены, изменён",
  },
  interpreter_report_auto_rejected: {
    de: "Dolmetscherbericht automatisch zurückgewiesen",
    ru: "Отчёт переводчика отклонён автоматически",
  },
};

type InterpreterWorkNotificationBody = {
  appointment_title?: string | null;
  appointment_date?: string | null;
  time_start?: string | null;
  interpreter_name?: string | null;
  hours?: string | null;
  reviewer_name?: string | null;
  notes?: string | null;
  comment?: string | null;
  location?: string | null;
  previous_date?: string | null;
  previous_time_start?: string | null;
  previous_location?: string | null;
  response_reset?: boolean | null;
  reason?: string | null;
  occurrence_count?: number | null;
  batch_count?: number | null;
  batch_last_date?: string | null;
  deleted?: boolean | null;
};

const AUTO_REJECTION_REASONS: Record<string, { de: string; ru: string }> = {
  appointment_cancelled: { de: "Termin abgesagt", ru: "приём отменён" },
  interpreter_changed: { de: "anderer Dolmetscher gebucht", ru: "назначен другой переводчик" },
};

/** The booking-change lines of a notification sent to the interpreter. */
function interpreterBookingNoticeParts(
  kind: string,
  data: InterpreterWorkNotificationBody,
  lang: "ru" | "de",
): string[] {
  const parts: string[] = [];
  if (kind === "interpreter_appointment_rescheduled") {
    const previous = [
      data.previous_date ? formatAppDate(data.previous_date) : null,
      data.previous_time_start,
    ].filter(Boolean).join(" ");
    if (previous) parts.push(`${lang === "de" ? "Vorher" : "Было"}: ${previous}`);
    if (data.previous_location && data.previous_location !== data.location) {
      parts.push(`${lang === "de" ? "Ort vorher" : "Место было"}: ${data.previous_location}`);
    }
    if (data.response_reset) {
      parts.push(lang === "de" ? "Bitte den Einsatz erneut bestätigen" : "Подтвердите участие ещё раз");
    }
  }
  if (kind === "interpreter_booking_assigned") {
    parts.push(lang === "de" ? "Bitte den Einsatz bestätigen oder ablehnen" : "Подтвердите или отклоните участие");
  }
  if (kind === "interpreter_appointment_cancelled" && data.deleted) {
    parts.push(lang === "de" ? "Termin gelöscht" : "Приём удалён");
  }
  if (kind === "interpreter_report_auto_rejected" && data.reason) {
    const reason = AUTO_REJECTION_REASONS[data.reason]?.[lang] ?? data.reason;
    parts.push(`${lang === "de" ? "Grund" : "Причина"}: ${reason}`);
  }
  const count = Number(data.occurrence_count);
  if (Number.isFinite(count) && count > 1) {
    parts.push(lang === "de" ? `Serie: ${count} Termine` : `Серия: ${count} приёмов`);
  }
  // Several appointments of an order booked or released at once (one notice).
  const batchCount = Number(data.batch_count);
  if (Number.isFinite(batchCount) && batchCount > 1) {
    const until = data.batch_last_date ? formatAppDate(data.batch_last_date) : "";
    parts.push(
      lang === "de"
        ? `${batchCount} Termine${until ? ` bis ${until}` : ""}`
        : `Приёмов: ${batchCount}${until ? `, до ${until}` : ""}`,
    );
  }
  return parts;
}

// Interpreter report and clarification notifications store their facts as
// JSON; the wording follows the staff language.
function interpreterWorkNotificationCopy(
  item: Notification,
  lang: "ru" | "de",
): Pick<Notification, "title" | "body"> | null {
  const titles = INTERPRETER_WORK_TITLES[item.kind];
  if (!titles) return null;
  let data: InterpreterWorkNotificationBody;
  try {
    data = JSON.parse(item.body ?? "{}") ?? {};
  } catch {
    data = {};
  }
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const date = data.appointment_date ? formatAppDate(data.appointment_date) : "";
  const when = [
    date || null,
    data.time_start,
  ].filter(Boolean).join(" ");
  const parts = [[data.appointment_title, when].filter(Boolean).join(" · ")];
  const hours = Number(data.hours);
  if (item.kind === "interpreter_report_submitted") {
    parts.push([
      data.interpreter_name,
      Number.isFinite(hours) && hours > 0
        ? `${hours.toLocaleString(locale)} ${lang === "de" ? "Std." : "ч"}`
        : null,
    ].filter(Boolean).join(" · "));
  }
  if (item.kind === "interpreter_report_approved" && data.reviewer_name) {
    parts.push(`${lang === "de" ? "Bestätigt von" : "Подтвердил(а)"}: ${data.reviewer_name}`);
  }
  if (item.kind === "interpreter_report_rejected" && data.notes) {
    parts.push(`${lang === "de" ? "Hinweis" : "Замечание"}: ${data.notes}`);
  }
  if (
    item.kind === "interpreter_clarification_requested" ||
    item.kind === "interpreter_booking_declined"
  ) {
    parts.push([data.interpreter_name, data.comment].filter(Boolean).join(": "));
  }
  parts.push(...interpreterBookingNoticeParts(item.kind, data, lang));
  const body = parts.filter(Boolean).join(" — ");
  return { title: titles[lang], body: body || null };
}

// The server stores task notification titles as English templates; the body
// carries the task title, which may itself be a generated checklist template.
const TASK_NOTIFICATION_TITLES: Record<string, { de: string; ru: string }> = {
  "New task": { de: "Neue Aufgabe", ru: "Новая задача" },
  "Task updated": { de: "Aufgabe aktualisiert", ru: "Задача обновлена" },
  "Task status changed": { de: "Aufgabenstatus geändert", ru: "Статус задачи изменён" },
  "Task attachment added": { de: "Anhang zur Aufgabe hinzugefügt", ru: "К задаче добавлен файл" },
  "Task attachment deleted": { de: "Anhang der Aufgabe gelöscht", ru: "Файл задачи удалён" },
  "Task archived": { de: "Aufgabe archiviert", ru: "Задача перенесена в архив" },
  "Task restored from archive": { de: "Aufgabe aus dem Archiv wiederhergestellt", ru: "Задача восстановлена из архива" },
  "Task deleted": { de: "Aufgabe gelöscht", ru: "Задача удалена" },
  "New task comment": { de: "Neuer Kommentar zur Aufgabe", ru: "Новый комментарий к задаче" },
  "Task reminder": { de: "Aufgabenerinnerung", ru: "Напоминание о задаче" },
  // Review decisions of the author, sent to the assignee.
  "Task accepted": { de: "Aufgabe angenommen", ru: "Задача принята" },
  "Task returned for rework": { de: "Aufgabe zur Nacharbeit zurückgegeben", ru: "Задача возвращена на доработку" },
  "Task cancelled after review": { de: "Aufgabe nach Prüfung storniert", ru: "Задача отменена после проверки" },
  // Any cancellation by someone else, sent to the assignee (QA C-25).
  "Task cancelled": { de: "Aufgabe storniert", ru: "Задача отменена" },
  // The creator or a higher role reopened or paused the assignee's task.
  "Task reopened": { de: "Aufgabe wieder geöffnet", ru: "Задача снова в работе" },
  "Task paused": { de: "Aufgabe pausiert", ru: "Задача поставлена на паузу" },
};

const TASK_STATUS_NAMES: Record<string, { de: string; ru: string }> = {
  open: { de: "Offen", ru: "Открыто" },
  in_progress: { de: "In Arbeit", ru: "В работе" },
  on_hold: { de: "Pausiert", ru: "На паузе" },
  review: { de: "Zur Prüfung", ru: "На проверке" },
  completed: { de: "Erledigt", ru: "Выполнено" },
  cancelled: { de: "Storniert", ru: "Отменено" },
};

/** "Открыто → В работе" from the facts of a task status notice, or null. */
function taskStatusMove(item: Notification, lang: "ru" | "de"): string | null {
  const previous = item.params?.previous_status;
  const current = item.params?.status;
  if (typeof previous !== "string" || typeof current !== "string" || previous === current) return null;
  const name = (status: string) => TASK_STATUS_NAMES[status]?.[lang] ?? status;
  return `${name(previous)} → ${name(current)}`;
}

function taskNotificationTitle(item: Notification, lang: "ru" | "de"): string | null {
  if (!item.kind.startsWith("operational_task_") && item.kind !== "concierge_task_reminder") {
    return null;
  }
  return TASK_NOTIFICATION_TITLES[item.title]?.[lang] ?? null;
}

export interface ActiveSession {
  user_id: string;
  user_name: string;
  user_email: string;
  role: string;
}

export interface ActiveAnnouncement {
  id: string;
  title: string;
  message: string;
  variant: string;
  /** False for an error announcement: it stays visible while it is active. */
  dismissible?: boolean;
}

/**
 * Whether the user may hide an announcement. An error announcement cannot be
 * dismissed while it is active (announcements.rs `is_dismissible`, owner
 * decision 2026-09-28); older servers do not send the flag.
 */
export function isAnnouncementDismissible(
  announcement: Pick<ActiveAnnouncement, "variant" | "dismissible">,
): boolean {
  return announcement.dismissible ?? announcement.variant !== "error";
}

/**
 * Announcements that must not be missed: a warning (e.g. maintenance) or an
 * error stays in a banner under the top bar while it is active, not only in
 * the bell (QA 2026-11-12 system-A S3-3).
 */
export function bannerAnnouncements(announcements: ActiveAnnouncement[]): ActiveAnnouncement[] {
  return announcements.filter(
    (announcement) => announcement.variant === "warning" || announcement.variant === "error",
  );
}

/** Active announcements the user has not yet seen in the bell. */
export function unseenAnnouncementCount(
  announcements: Pick<ActiveAnnouncement, "id">[],
  seenIds: readonly string[],
): number {
  const seen = new Set(seenIds);
  return announcements.filter((announcement) => !seen.has(announcement.id)).length;
}

const SEEN_ANNOUNCEMENTS_KEY = "gmed.topbar.seen-announcements";

/**
 * Which announcements this browser already showed the user in the bell. A
 * per-viewer convenience only: without storage every active announcement
 * counts as new until the bell is opened in this page session.
 */
export function readSeenAnnouncementIds(userId: string | undefined): string[] {
  if (!userId) return [];
  try {
    const raw = window.localStorage.getItem(`${SEEN_ANNOUNCEMENTS_KEY}.${userId}`);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === "string") : [];
  } catch {
    return [];
  }
}

export function writeSeenAnnouncementIds(userId: string | undefined, ids: readonly string[]) {
  if (!userId) return;
  try {
    window.localStorage.setItem(`${SEEN_ANNOUNCEMENTS_KEY}.${userId}`, JSON.stringify(ids.slice(0, 100)));
  } catch {
    // Storage may be blocked; the badge then resets with the page.
  }
}

/** One bell entry per chat: the newest notice of a conversation and how many it stands for. */
export interface NotificationEntry {
  item: Notification;
  /** Ids of all notices the entry stands for (unread first, for marking). */
  ids: string[];
  unreadIds: string[];
  count: number;
}

/**
 * Groups the chat notices (new message, new file) of one conversation into one
 * bell entry with a count; every other notice keeps its own entry. The list
 * arrives newest first, so the first notice of a peer is the representative
 * and the entry keeps its place (QA 2026-11-12 system-A S3-8).
 */
export function groupNotificationEntries(notifications: Notification[]): NotificationEntry[] {
  const entries: NotificationEntry[] = [];
  const byPeer = new Map<string, NotificationEntry>();
  for (const item of notifications) {
    const peer = item.entity_type === "message_peer" && item.entity_id ? item.entity_id : null;
    const existing = peer ? byPeer.get(peer) : undefined;
    if (existing) {
      existing.ids.push(item.id);
      if (!item.is_read) existing.unreadIds.push(item.id);
      existing.count += 1;
      if (!item.is_read && existing.item.is_read) existing.item = { ...existing.item, is_read: false };
      continue;
    }
    const entry: NotificationEntry = {
      item,
      ids: [item.id],
      unreadIds: item.is_read ? [] : [item.id],
      count: 1,
    };
    entries.push(entry);
    if (peer) byPeer.set(peer, entry);
  }
  return entries;
}

export interface ChatMessage {
  from_user: string;
  message: string;
  created_at: string;
}

export interface NewLeadQueueItem {
  id: string;
  first_name: string;
  last_name: string;
  country: string | null;
  created_at: string;
}

export function oldestNewLead(items: NewLeadQueueItem[]) {
  return items.reduce<NewLeadQueueItem | null>((oldest, item) => {
    if (!oldest) return item;
    const oldestTime = Date.parse(oldest.created_at);
    const itemTime = Date.parse(item.created_at);
    if (!Number.isFinite(itemTime)) return oldest;
    if (!Number.isFinite(oldestTime) || itemTime < oldestTime) return item;
    return oldest;
  }, null);
}

export function sortNewLeadQueue(items: NewLeadQueueItem[]) {
  return [...items].sort((left, right) => {
    const leftTime = Date.parse(left.created_at);
    const rightTime = Date.parse(right.created_at);
    if (!Number.isFinite(leftTime)) return 1;
    if (!Number.isFinite(rightTime)) return -1;
    return leftTime - rightTime;
  });
}

export async function fetchNewLeadQueue() {
  const items = await apiFetch<NewLeadQueueItem[]>("/leads?status=new", {
    forceFresh: true,
  });
  return sortNewLeadQueue(items);
}

export async function fetchOldestNewLead() {
  const items = await fetchNewLeadQueue();
  return oldestNewLead(items);
}

export function notificationHrefForRole(item: Notification, role: string) {
  // An invitation or a missed call opens the call link for every role.
  if (item.entity_type === "video_call") {
    return item.entity_id ? `/call/${encodeURIComponent(item.entity_id)}` : null;
  }
  if (role === "patient") {
    switch (item.entity_type ?? "") {
      case "message_peer":
        return item.entity_id ? `/chat?peer=${item.entity_id}` : "/chat";
      case "appointment":
      case "appointment_request":
        return "/appointments";
      case "concierge_service":
        return "/services";
      case "document":
      case "translation_request":
        return "/documents";
      case "invoice":
        return "/invoices";
      case "recommendation":
        return "/recommendations";
      case "service_package":
      case "patient_service_package":
        return "/subscriptions";
      case "privacy_request":
        return "/privacy";
      case "feedback":
        return "/feedback";
      default:
        // A notice of a new entity type or without one opens the page of its
        // family: visit → visits, service → services, payment → invoices.
        return patientEventHref(item);
    }
  }
  if (item.kind.startsWith("interpreter_report_")) {
    if (
      item.kind === "interpreter_report_auto_rejected" ||
      !item.entity_id
    ) {
      return "/appointments?focus=reports";
    }
    return `/appointments?appointment=${item.entity_id}&detailTab=clinical`;
  }
  if (!item.entity_type) return null;

  // The daily deadline digest opens the DSGVO register (requests, consents,
  // incidents are all reachable from there).
  if (item.entity_type === "compliance_digest") {
    return role === "ceo" || role === "it_admin" ? "/admin/compliance" : null;
  }
  // Personnel file notices open the matching tab of the personnel files page.
  if (item.entity_type === "personnel" || item.entity_type === "personnel_integrity_run") {
    const tab = PERSONNEL_NOTIFICATION_TABS[item.kind];
    return tab ? `/personnel?tab=${tab}` : "/personnel";
  }
  // A possible EU sanctions list match is reviewed by the CEO.
  if (item.entity_type === "sanctions_hit") return role === "ceo" ? "/sanctions" : null;
  // A new patient feedback is stored against the patient, but the notice is
  // about the answer: it opens the feedback list, not the patient preview
  // (QA 2026-11-12 system-A S3-4).
  if (item.kind === "feedback") return "/feedback";
  if (!item.entity_id) return null;
  if (item.entity_type === "message_peer") return `/chat?peer=${item.entity_id}`;
  // «Passwort vergessen?»: the row with the login and «Новый пароль», not the card.
  if (item.kind === "portal_access_requested" && item.entity_type === "lead") {
    return `/leads?access=${item.entity_id}`;
  }
  if (item.kind === "portal_access_requested" && item.entity_type === "patient") {
    const number = typeof item.params?.patient_number === "string" ? item.params.patient_number : "";
    return `/patients?access=${item.entity_id}${number ? `&q=${encodeURIComponent(number)}` : ""}`;
  }
  if (item.entity_type === "lead") return `/leads?lead=${item.entity_id}`;
  if (item.entity_type === "patient" && item.kind.startsWith("medication_ai_")) {
    return `/patients/${item.entity_id}?tab=clinical`;
  }
  // Privacy requests (also the ones the retention sweep raises) are decided
  // in the DSGVO register; IT admin cannot open patient files.
  if (item.kind === "privacy_request" && (role === "ceo" || role === "it_admin")) {
    return "/admin/compliance";
  }
  if (item.entity_type === "security_incident") return "/incidents";
  if (item.entity_type === "patient") return `/patients?patient=${item.entity_id}`;
  if (item.entity_type === "provider") return `/providers/${item.entity_id}`;
  if (item.entity_type === "order") return `/orders?order=${item.entity_id}`;
  if (item.entity_type === "appointment") return `/appointments?appointment=${item.entity_id}`;
  // A new request opens the queue with the patients' requests (owner 2026-12-10).
  if (item.kind === "appointment_request") return "/appointments?queue=requests";
  if (item.entity_type === "appointment_request") return "/appointments";
  if (item.entity_type === "recommendation") {
    const patientId =
      typeof item.params?.patient_id === "string" && item.params.patient_id.trim()
        ? item.params.patient_id.trim()
        : null;
    if (patientId) return `/patients/${patientId}?tab=clinical`;
    return "/recommendations";
  }
  // The service itself, for every staff role: the concierge's /concierge
  // redirects to the task board, where a patient request is not (QA D-2).
  if (item.entity_type === "concierge_service") return `/services?service=${item.entity_id}`;
  if (item.entity_type === "concierge_task") {
    return [
      "ceo",
      "ceo_assistant",
      "billing",
      "patient_manager",
      "sales",
      "concierge",
      "teamlead_interpreter",
      "interpreter",
    ].includes(role)
      ? `/task-manager?task=${item.entity_id}`
      : null;
  }
  if (item.entity_type === "concierge_expense") {
    if (role === "ceo" || role === "billing") {
      return `/company-finance?tab=concierge-expenses&expense=${item.entity_id}`;
    }
    return role === "concierge" ? "/task-manager" : null;
  }
  if (item.entity_type === "document") return `/documents?document=${item.entity_id}`;
  // A translation the patient asked for in the portal: the translation queue.
  if (item.entity_type === "translation_request") return "/documents/translation-requests";
  if (item.entity_type === "invoice") return `/invoices?invoice=${item.entity_id}`;
  if (item.entity_type === "external_invoice") {
    return `/company-finance?provider_invoice=${item.entity_id}`;
  }
  if (item.entity_type === "privacy_request") return "/admin/compliance";
  if (item.entity_type === "feedback") return "/feedback";
  // Review requests, review results and acknowledgement requests of a SOP
  // open that SOP in the library (QA 2026-11-12 B-04).
  if (item.entity_type === "sop") return `/sops?sop=${item.entity_id}`;
  if (item.entity_type === "case") return "/patients";
  if (item.entity_type === "user") {
    return role === "ceo" || role === "it_admin" ? "/admin/users" : null;
  }
  return null;
}

const TOPBAR_FAST_CACHE_TTL_MS = 10_000;
const TOPBAR_PANEL_CACHE_TTL_MS = 15_000;
const TOPBAR_STATIC_CACHE_TTL_MS = 60_000;

export async function fetchTopbarPresence() {
  const [countPayload, onlineUsers] = await Promise.all([
    apiFetch<{ count: number }>("/notifications/unread-count", {
      cacheTtlMs: TOPBAR_FAST_CACHE_TTL_MS,
    }).catch(() => null),
    apiFetch<ActiveSession[]>("/users/online", {
      cacheTtlMs: TOPBAR_FAST_CACHE_TTL_MS,
    }).catch(() => []),
  ]);
  return {
    unreadCount: countPayload?.count ?? 0,
    onlineUsers,
  };
}

export async function fetchUnreadNotificationCount() {
  const payload = await apiFetch<{ count: number }>("/notifications/unread-count", {
    cacheTtlMs: TOPBAR_FAST_CACHE_TTL_MS,
  }).catch(() => null);
  return payload?.count ?? 0;
}

export function fetchUserNotifications(options: { forceFresh?: boolean } = {}) {
  return apiFetch<Notification[]>("/notifications", {
    cacheTtlMs: options.forceFresh ? undefined : TOPBAR_PANEL_CACHE_TTL_MS,
    forceFresh: options.forceFresh,
  });
}

export function fetchActiveAnnouncements() {
  return apiFetch<ActiveAnnouncement[]>("/announcements/active", {
    cacheTtlMs: TOPBAR_STATIC_CACHE_TTL_MS,
  });
}

export async function fetchNotificationPanelWorkspace() {
  const [notifications, announcements] = await Promise.all([
    fetchUserNotifications().catch(() => []),
    fetchActiveAnnouncements().catch(() => []),
  ]);
  return { notifications, announcements };
}

export function markAllNotificationsRead() {
  return apiFetch("/notifications/read-all", { method: "POST" });
}

export function markNotificationRead(id: string) {
  return apiFetch(`/notifications/${id}/read`, { method: "POST" });
}

export function dismissActiveAnnouncement(id: string) {
  return apiFetch(`/announcements/${id}/dismiss`, { method: "POST" });
}

export function fetchTopbarChatMessages(userId: string) {
  return apiFetch<ChatMessage[]>(`/messages/${userId}`);
}

export async function markTopbarChatRead(userId: string) {
  const receipt = await apiFetch(`/messages/${userId}/read`, { method: "POST" });
  notifyChatRead();
  return receipt;
}

export function sendTopbarChatMessage(userId: string, message: string) {
  return apiFetch(`/messages/${userId}`, {
    method: "POST",
    body: JSON.stringify({ message }),
  });
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `useTopbarLabels()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const TOPBAR_LANGUAGE_HELPERS = {
  localizedNotificationCopy,
};

export function useTopbarLabels() {
  return useLanguageBound(TOPBAR_LANGUAGE_HELPERS);
}
