/**
 * The company finance endpoints answer with English messages (`error`) or
 * machine codes; the page shows them in the user's language. Unknown texts
 * are shown as sent.
 */

import { formatMoneyAmount } from "@/lib/money";

type Pair = [de: string, ru: string];

const MESSAGES: Record<string, Pair> = {
  "insufficient permissions": [
    "Keine Berechtigung: Ihre Rolle kann den Unternehmenssaldo nur ansehen.",
    "Недостаточно прав: ваша роль может только просматривать «Баланс компании».",
  ],
  "account name is required": ["Bitte eine Bezeichnung angeben.", "Укажите название счёта."],
  "account adjustment cannot be reversed": [
    "Diese Abstimmungsbuchung kann nicht storniert werden.",
    "Эту операцию сверки нельзя сторнировать.",
  ],
  "account adjustment is invalid": [
    "Die Abstimmungsbuchung ist ungültig. Bitte Datum und Betrag prüfen.",
    "Операция сверки некорректна. Проверьте дату и сумму.",
  ],
  "account adjustment not found": [
    "Die Abstimmungsbuchung wurde nicht gefunden. Seite neu laden.",
    "Операция сверки не найдена. Обновите страницу.",
  ],
  "accounting entry not found": [
    "Die Geldbewegung wurde nicht gefunden. Seite neu laden.",
    "Денежная операция не найдена. Обновите страницу.",
  ],
  "adjustment date cannot be in the future": [
    "Das Datum darf nicht in der Zukunft liegen.",
    "Дата не может быть в будущем.",
  ],
  "adjustment reason is required": ["Bitte eine Begründung angeben.", "Укажите основание."],
  "amount must be greater than zero": [
    "Der Betrag muss größer als null sein.",
    "Сумма должна быть больше нуля.",
  ],
  "invalid amount": ["Bitte einen gültigen Betrag eingeben.", "Введите корректную сумму."],
  "choose another default account instead of removing the current default": [
    "Bitte zuerst ein anderes Konto als Standard festlegen.",
    "Сначала сделайте основным другой счёт.",
  ],
  "default account must remain active": [
    "Das Standardkonto muss aktiv bleiben.",
    "Счёт по умолчанию должен оставаться активным.",
  ],
  "financial account already exists or is invalid": [
    "Ein Konto mit diesen Daten existiert bereits oder die Angaben sind ungültig.",
    "Такой счёт уже есть или данные некорректны.",
  ],
  "financial account must be active and use the movement currency": [
    "Das Konto muss aktiv sein und die Währung der Bewegung haben.",
    "Счёт должен быть активным и в валюте операции.",
  ],
  "financial account not found": [
    "Das Konto wurde nicht gefunden. Seite neu laden.",
    "Счёт не найден. Обновите страницу.",
  ],
  "financial account update conflicts with existing data": [
    "Die Änderung widerspricht vorhandenen Buchungen.",
    "Изменение противоречит уже записанным операциям.",
  ],
  "internal transfer accounts must be active": [
    "Beide Konten müssen aktiv sein.",
    "Оба счёта должны быть активными.",
  ],
  "internal transfer cannot be reversed": [
    "Diese Umbuchung kann nicht (mehr) storniert werden.",
    "Этот перевод нельзя сторнировать (возможно, он уже сторнирован).",
  ],
  "internal transfer is invalid": [
    "Die Umbuchung ist ungültig. Bitte Konten, Datum und Betrag prüfen.",
    "Перевод некорректен. Проверьте счета, дату и сумму.",
  ],
  "internal transfer not found": [
    "Die Umbuchung wurde nicht gefunden. Seite neu laden.",
    "Перевод не найден. Обновите страницу.",
  ],
  "internal transfer reversal reason is required": [
    "Bitte einen Stornogrund angeben.",
    "Укажите причину сторно.",
  ],
  "internal transfers require matching currencies": [
    "Umbuchungen nur zwischen Konten derselben Währung.",
    "Переводить можно только между счетами в одной валюте.",
  ],
  "invalid account type": ["Ungültiger Kontotyp.", "Недопустимый тип счёта."],
  "unknown account type": ["Ungültiger Kontotyp.", "Недопустимый тип счёта."],
  "opening balance date cannot be in the future": [
    "Das Datum des Anfangsbestands darf nicht in der Zukunft liegen.",
    "Дата начального остатка не может быть в будущем.",
  ],
  "reversal cannot precede the transfer date": [
    "Das Storno darf nicht vor dem Datum der Umbuchung liegen.",
    "Сторно не может быть раньше даты перевода.",
  ],
  "reversal date cannot be in the future": [
    "Das Stornodatum darf nicht in der Zukunft liegen.",
    "Дата сторно не может быть в будущем.",
  ],
  "reversal reason is required": ["Bitte einen Stornogrund angeben.", "Укажите причину сторно."],
  "reverse and rebook the payment to correct its financial account": [
    "Das Konto einer stornierten Zahlung ist fest. Zahlung stornieren und neu erfassen.",
    "Счёт сторнированной оплаты изменить нельзя. Сторнируйте оплату и запишите заново.",
  ],
  "source and target accounts must differ": [
    "Quell- und Zielkonto müssen verschieden sein.",
    "Счета списания и зачисления должны различаться.",
  ],
  "this account already has movements; deactivate it instead of deleting": [
    "Das Konto hat bereits Buchungen. Bitte in der Bearbeitung deaktivieren statt löschen.",
    "По счёту уже есть операции. Отключите его в редактировании вместо удаления.",
  ],
  "transfer cannot precede an account opening date": [
    "Die Umbuchung darf nicht vor dem Anfangsdatum eines der Konten liegen.",
    "Перевод не может быть раньше даты начального остатка счёта.",
  ],
  "transfer date cannot be in the future": [
    "Das Datum der Umbuchung darf nicht in der Zukunft liegen.",
    "Дата перевода не может быть в будущем.",
  ],
  "value is too long": ["Ein Eingabewert ist zu lang.", "Одно из значений слишком длинное."],
  // Payouts to partners / providers (QA D3-02: no raw English texts).
  "invalid payment method": ["Ungültige Zahlungsart.", "Недопустимый способ оплаты."],
  "invalid paid_on; expected yyyy-mm-dd": ["Bitte ein gültiges Zahlungsdatum angeben.", "Укажите корректную дату выплаты."],
  "payment date cannot be in the future": [
    "Das Zahlungsdatum darf nicht in der Zukunft liegen.",
    "Дата выплаты не может быть в будущем.",
  ],
  "payment date precedes the account opening balance": [
    "Das Zahlungsdatum liegt vor dem Anfangsbestand des Kontos.",
    "Дата выплаты раньше даты начального остатка счёта.",
  ],
  "external invoice not found": [
    "Die Eingangsrechnung wurde nicht gefunden. Seite neu laden.",
    "Входящий счёт не найден. Обновите страницу.",
  ],
  "external invoice is not payable by the company": [
    "Diese Rechnung zahlt nicht das Unternehmen (storniert oder vom Patienten bezahlt).",
    "Этот счёт не оплачивается компанией (отменён или оплачен пациентом).",
  ],
  "external invoice is not approved for payment": [
    "Die Rechnung ist noch nicht zur Zahlung freigegeben. Zuerst die Rechnung prüfen und freigeben.",
    "Счёт ещё не подтверждён к оплате. Сначала проверьте и подтвердите счёт.",
  ],
  "financial account currency does not match": [
    "Die Währung des Kontos passt nicht zur Rechnung.",
    "Валюта счёта компании не совпадает с валютой счёта партнёра.",
  ],
  "financial account is inactive": [
    "Das Konto ist deaktiviert.",
    "Счёт компании отключён.",
  ],
  "provider payment exceeds the outstanding amount": [
    "Der Betrag übersteigt den noch zu zahlenden Rest der Rechnung.",
    "Сумма больше, чем осталось выплатить по счёту.",
  ],
  "provider payment was rejected": [
    "Die Zahlung wurde nicht gebucht. Seite neu laden und erneut versuchen.",
    "Выплата не записана. Обновите страницу и повторите.",
  ],
  "provider payment not found": [
    "Die Zahlung wurde nicht gefunden. Seite neu laden.",
    "Выплата не найдена. Обновите страницу.",
  ],
  "provider payment was already reversed": [
    "Diese Zahlung wurde bereits storniert.",
    "Эта выплата уже отменена.",
  ],
  "provider payment reversal was rejected": [
    "Die Stornierung wurde nicht gebucht. Seite neu laden und erneut versuchen.",
    "Отмена выплаты не записана. Обновите страницу и повторите.",
  ],
  "reversal cannot precede the original payment": [
    "Das Storno darf nicht vor der Zahlung liegen.",
    "Дата отмены не может быть раньше даты выплаты.",
  ],
  "request_id was already used with different data": [
    "Diese Zahlung wurde bereits mit anderen Angaben gesendet. Seite neu laden.",
    "Эта операция уже отправлена с другими данными. Обновите страницу.",
  ],
  "request_id was already used with different transfer data": [
    "Diese Umbuchung wurde bereits mit anderen Angaben gesendet. Seite neu laden.",
    "Этот перевод уже отправлен с другими данными. Обновите страницу.",
  ],
  // Unassigned supplier invoice correction & cancellation (unassigned_invoices.rs).
  "invoice supplier is required (at most 500 characters)": [
    "Bitte einen Lieferanten angeben (höchstens 500 Zeichen).",
    "Укажите поставщика (не более 500 символов).",
  ],
  "external invoice number is required (at most 250 characters)": [
    "Bitte eine Rechnungsnummer angeben (höchstens 250 Zeichen).",
    "Укажите номер счёта (не более 250 символов).",
  ],
  "invoice notes are too long": [
    "Die Notizen zur Rechnung sind zu lang.",
    "Комментарий к счёту слишком длинный.",
  ],
  "invoice currency must be a three-letter code": [
    "Die Währung muss ein dreistelliger ISO-Code sein (z. B. EUR).",
    "Валюта должна быть трёхбуквенным кодом (например, EUR).",
  ],
  "invalid currency; expected a three-letter iso code": [
    "Ungültige Währung; erwartet wird ein dreistelliger ISO-Code.",
    "Недопустимая валюта; требуется трёхбуквенный ISO-код.",
  ],
  "from cannot be later than to": [
    "Das Startdatum darf nicht nach dem Enddatum liegen.",
    "Дата начала периода не может быть позже даты окончания.",
  ],
  "invalid from; expected yyyy-mm-dd": [
    "Bitte ein gültiges Startdatum angeben.",
    "Укажите корректную дату начала периода.",
  ],
  "invalid to; expected yyyy-mm-dd": [
    "Bitte ein gültiges Enddatum angeben.",
    "Укажите корректную дату окончания периода.",
  ],
  "failed to load provider statement": [
    "Die Zahlungsübersicht konnte nicht geladen werden.",
    "Не удалось загрузить взаиморасчёты с поставщиком.",
  ],
  "provider not found": [
    "Der Leistungserbringer wurde nicht gefunden.",
    "Поставщик не найден.",
  ],
  "doctor does not belong to provider": [
    "Der gewählte Arzt gehört nicht zu diesem Leistungserbringer.",
    "Выбранный врач не относится к этому поставщику.",
  ],
  "doctor_id requires provider_id": [
    "Für die Auswahl eines Arztes muss ein Leistungserbringer angegeben werden.",
    "Для выбора врача необходимо указать поставщика.",
  ],
  // An incoming invoice due before its own date (QA 2026-12-08, T5-36).
  "due date cannot be before the invoice date": [
    "Das Fälligkeitsdatum darf nicht vor dem Rechnungsdatum liegen.",
    "Срок оплаты не может быть раньше даты счёта.",
  ],
  "invoice date cannot be in the future": [
    "Das Rechnungsdatum darf nicht in der Zukunft liegen.",
    "Дата счёта не может быть в будущем.",
  ],
  "invalid date (yyyy-mm-dd)": [
    "Bitte ein gültiges Datum angeben.",
    "Укажите корректную дату.",
  ],
  "invoice net amount must be a finite amount": [
    "Bitte einen gültigen Nettobetrag eingeben.",
    "Введите корректную сумму нетто.",
  ],
  "invoice vat amount must be a finite amount": [
    "Bitte einen gültigen USt.-Betrag eingeben.",
    "Введите корректную сумму НДС.",
  ],
  "invoice gross amount must be a finite amount": [
    "Bitte einen gültigen Bruttobetrag eingeben.",
    "Введите корректную сумму брутто.",
  ],
  "invoice net amount is outside the supported amount range": [
    "Der Nettobetrag liegt außerhalb des zulässigen Bereichs.",
    "Сумма нетто выходит за допустимый диапазон.",
  ],
  "invoice vat amount is outside the supported amount range": [
    "Der USt.-Betrag liegt außerhalb des zulässigen Bereichs.",
    "Сумма НДС выходит за допустимый диапазон.",
  ],
  "invoice gross amount is outside the supported amount range": [
    "Der Bruttobetrag liegt außerhalb des zulässigen Bereichs.",
    "Сумма брутто выходит за допустимый диапазон.",
  ],
  "invoice amounts cannot be negative": [
    "Rechnungsbeträge dürfen nicht negativ sein.",
    "Суммы счёта не могут быть отрицательными.",
  ],
  "invoice is outside the supported amount range": [
    "Der Rechnungsbetrag liegt außerhalb des zulässigen Bereichs.",
    "Сумма счёта выходит за допустимый диапазон.",
  ],
  "invoice gross amount must equal net amount plus vat": [
    "Brutto muss genau der Summe aus Netto und USt. entsprechen.",
    "Сумма брутто должна равняться сумме нетто и НДС.",
  ],
  "invoice not found": [
    "Die Rechnung wurde nicht gefunden. Seite neu laden.",
    "Счёт не найден. Обновите страницу.",
  ],
  "this invoice belongs to an order; edit it on the order": [
    "Diese Rechnung gehört zu einem Auftrag; bitte direkt im Auftrag bearbeiten.",
    "Этот счёт относится к заказу — редактируйте его в заказе.",
  ],
  "this invoice belongs to an order; cancel it on the order": [
    "Diese Rechnung gehört zu einem Auftrag; bitte direkt im Auftrag stornieren.",
    "Этот счёт относится к заказу — отменяйте его в заказе.",
  ],
  "the invoice changed meanwhile; reload it and try again": [
    "Die Rechnung wurde inzwischen geändert. Bitte neu laden und erneut versuchen.",
    "Счёт был изменён в другом окне. Обновите данные и повторите попытку.",
  ],
  "only an unpaid, not cancelled invoice can be edited": [
    "Nur eine unbezahlte, nicht stornierte Rechnung kann korrigiert werden.",
    "Исправлять можно только неоплаченный и неотменённый счёт.",
  ],
  "an invoice with this supplier and number already exists": [
    "Eine Rechnung mit diesem Lieferanten und dieser Rechnungsnummer existiert bereits.",
    "Счёт с таким поставщиком и номером уже существует.",
  ],
  "a cancellation reason of 3 to 1000 characters is required": [
    "Bitte einen Stornogrund mit 3 bis 1000 Zeichen angeben.",
    "Укажите причину отмены длиной от 3 до 1000 символов.",
  ],
  "the invoice is already cancelled": [
    "Diese Rechnung wurde bereits storniert.",
    "Этот счёт уже отменён.",
  ],
  "reverse the company payments of this invoice first": [
    "Stornieren Sie zuerst die Zahlungen des Unternehmens zu dieser Rechnung.",
    "Сначала отмените выплаты компании по этому счёту.",
  ],
  "a paid invoice cannot be cancelled; reopen the payment first": [
    "Eine bezahlte Rechnung kann nicht storniert werden; bitte zuerst die Zahlung zurücknehmen.",
    "Оплаченный счёт нельзя отменить — сначала отмените оплату.",
  ],
  "reverse the patient-invoice allocations of this supplier invoice before cancelling it": [
    "Stornieren Sie zuerst die Zuordnungen dieser Rechnung zu Patientenrechnungen.",
    "Сначала сторнируйте распределения этого счёта на счета пациентов.",
  ],
  "reverse or reassign active patient-invoice allocations first": [
    "Stornieren oder ändern Sie zuerst die aktiven Zuordnungen zu Patientenrechnungen.",
    "Сначала сторнируйте или перераспределите активные привязки к счетам пациентов.",
  ],
  "this invoice comes from a posted concierge receipt; reverse the receipt review first": [
    "Diese Rechnung stammt aus einem verbuchten Concierge-Beleg; bitte zuerst die Belegprüfung stornieren.",
    "Этот счёт создан из проведённого расхода Concierge — сначала отмените проведение расхода.",
  ],
  "external invoice economics data is inconsistent with the selected order service": [
    "Die Rechnungsdaten passen nicht zur gewählten Auftragsposition.",
    "Данные входящего счёта не соответствуют выбранной позиции заказа.",
  ],
  "failed to update invoice": [
    "Die Korrektur konnte nicht gespeichert werden.",
    "Не удалось сохранить исправление счёта.",
  ],
  "failed to cancel invoice": [
    "Die Rechnung konnte nicht storniert werden.",
    "Не удалось отменить счёт.",
  ],
  // Concierge receipt review and storno (QA 2026-11-12 C-5).
  "reverse the patient invoice allocation before reversing this expense": [
    "Der Beleg ist bereits in einer Patientenrechnung weiterberechnet. Zuerst diese Rechnung stornieren oder gutschreiben, dann die Auslage stornieren.",
    "Расход уже перевыставлен пациенту в счёте. Сначала отмените этот счёт или оформите по нему кредит-ноту, затем сторнируйте расход.",
  ],
  "cancel or credit the patient invoice for the allocated amount before reversing this expense": [
    "Die Patientenrechnung mit diesem Beleg ist noch nicht storniert oder gutgeschrieben. Zuerst die Rechnung korrigieren.",
    "Счёт пациента с этим расходом ещё не отменён и не закрыт кредит-нотой. Сначала исправьте счёт.",
  ],
  "reverse all provider payments before reversing this expense": [
    "Zuerst alle Zahlungen an den Anbieter für diesen Beleg stornieren.",
    "Сначала отмените все выплаты поставщику по этому расходу.",
  ],
  "provider settlement changed; reverse it through the provider payment journal first": [
    "Die Anbieterabrechnung wurde geändert. Zuerst die Zahlung im Zahlungsjournal des Anbieters stornieren.",
    "Расчёт с поставщиком изменился. Сначала отмените выплату в журнале выплат поставщику.",
  ],
  "provider settlement must be reversed through the canonical journal first": [
    "Zuerst die Zahlung an den Anbieter im Zahlungsjournal stornieren.",
    "Сначала отмените выплату поставщику в журнале выплат.",
  ],
  "only a posted expense can be reversed": [
    "Nur eine verbuchte Auslage kann storniert werden. Seite neu laden.",
    "Сторнировать можно только проведённый расход. Обновите страницу.",
  ],
  "expense was already reversed": [
    "Die Auslage wurde bereits storniert. Seite neu laden.",
    "Расход уже сторнирован. Обновите страницу.",
  ],
  "expense was already reviewed": [
    "Die Auslage wurde bereits bearbeitet. Seite neu laden.",
    "Расход уже обработан. Обновите страницу.",
  ],
  "reversed_on cannot be in the future": [
    "Das Stornodatum darf nicht in der Zukunft liegen.",
    "Дата сторно не может быть в будущем.",
  ],
  "reversed_on cannot precede the expense date": [
    "Das Stornodatum darf nicht vor dem Belegdatum liegen.",
    "Дата сторно не может быть раньше даты расхода.",
  ],
  "reversed_on cannot precede the provider payment": [
    "Das Stornodatum darf nicht vor der Zahlung an den Anbieter liegen.",
    "Дата сторно не может быть раньше выплаты поставщику.",
  ],
  "reason must contain between 1 and 2000 characters": [
    "Bitte einen Grund mit höchstens 2000 Zeichen angeben.",
    "Укажите причину (не более 2000 символов).",
  ],
  "order must be active, belong to the same patient, and match the expense currency": [
    "Der Auftrag muss aktiv sein, zum selben Patienten gehören und die Währung der Auslage haben.",
    "Заказ должен быть активным, принадлежать тому же пациенту и быть в валюте расхода.",
  ],
  "order service must belong to the selected order and currency": [
    "Die Leistung muss zum gewählten Auftrag und zur Währung gehören.",
    "Услуга должна относиться к выбранному заказу и валюте.",
  ],
  "a non-medical partner or service provider is required before posting": [
    "Vor dem Verbuchen einen nicht-medizinischen Partner oder Leistungserbringer wählen.",
    "Перед проводкой укажите немедицинского партнёра или поставщика услуги.",
  ],
  "the unpaid receipt names another vendor than the partner of this service: register that vendor as a partner first": [
    "Der unbezahlte Beleg nennt einen anderen Anbieter als den Partner dieser Leistung. Legen Sie diesen Anbieter zuerst als Partner an oder lehnen Sie die Auslage ab.",
    "Неоплаченный чек выписан не партнёром этого сервиса. Сначала заведите этого исполнителя как партнёра или отклоните расход.",
  ],
  "concierge partner and order service provider must match": [
    "Der Concierge-Partner und der Anbieter der Auftragsleistung müssen übereinstimmen.",
    "Партнёр консьержа и поставщик услуги заказа должны совпадать.",
  ],
};

function errorBody(error: unknown): Record<string, unknown> | null {
  if (error && typeof error === "object" && "body" in error) {
    const body = (error as { body?: unknown }).body;
    if (body && typeof body === "object") return body as Record<string, unknown>;
  }
  return null;
}

/** Machine code of an error answer (`error` field), lower case. */
export function companyFinanceErrorCode(error: unknown): string {
  const body = errorBody(error);
  const code = body?.error;
  return typeof code === "string" ? code : "";
}

/** The account balance an error answer names, as a number. */
export function companyFinanceErrorBalance(
  error: unknown,
  field: "available_balance" | "balance_after" = "available_balance",
): number | null {
  const value = errorBody(error)?.[field];
  const parsed = typeof value === "string" || typeof value === "number" ? Number(value) : Number.NaN;
  return Number.isFinite(parsed) ? parsed : null;
}

function companyFinanceErrorCurrency(error: unknown, fallbackCurrency?: string): string {
  const bodyCurrency = errorBody(error)?.currency;
  const candidate = (typeof bodyCurrency === "string" ? bodyCurrency : "") || (fallbackCurrency ?? "");
  const normalized = candidate.trim().toUpperCase();
  return /^[A-Z]{3}$/.test(normalized) ? normalized : "EUR";
}

export function localizeCompanyFinanceError(
  error: unknown,
  lang: string,
  fallback: string,
  currency?: string,
): string {
  const de = lang === "de";
  const resolvedCurrency = companyFinanceErrorCurrency(error, currency);
  const code = companyFinanceErrorCode(error);
  if (code === "cash_account_insufficient_balance") {
    const available = companyFinanceErrorBalance(error);
    const amount = available === null ? "" : ` ${formatMoneyAmount(available, resolvedCurrency)}`;
    return de
      ? `Eine Kasse kann nicht ins Minus gehen. Verfügbar:${amount || " –"}.`
      : `Касса не может уйти в минус. Доступно:${amount || " –"}.`;
  }
  // A Concierge receipt posted onto an order with pass-through lines names
  // the order service it pays (owner 2026-11-30).
  if (code === "external_invoice_service_required") {
    return de
      ? "Bitte die Leistung des Auftrags wählen, die diese Rechnung bezahlt."
      : "Выберите услугу заказа, которую оплачивает этот счёт.";
  }
  if (code === "account_negative_balance_confirmation_required") {
    const after = companyFinanceErrorBalance(error, "balance_after");
    const amount = after === null ? "" : ` (${formatMoneyAmount(after, resolvedCurrency)})`;
    return de
      ? `Das Konto geht damit ins Minus${amount}. Bitte bestätigen.`
      : `После перевода счёт уйдёт в минус${amount}. Подтвердите перевод.`;
  }
  const status = error && typeof error === "object" && "status" in error
    ? (error as { status?: unknown }).status
    : undefined;
  const message = (error instanceof Error ? error.message : code).trim();
  const known = MESSAGES[message.toLowerCase()] ?? (status === 403 ? MESSAGES["insufficient permissions"] : undefined);
  if (known) return de ? known[0] : known[1];
  return message || fallback;
}
