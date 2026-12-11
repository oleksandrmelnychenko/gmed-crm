/**
 * Invoice actions answer with English server messages. Billing staff work in
 * Russian or German, so the messages they meet in daily work are translated;
 * anything unknown is shown as sent, which still names the reason.
 */

import { formatMoneyAmount } from "@/lib/money";

type Pair = [de: string, ru: string];

const EXACT: Record<string, Pair> = {
  // A supplier invoice saved from «Проверка входящего инвойса» (QA 2026-12-08, T5-05).
  // An incoming invoice due before its own date (QA 2026-12-08, T5-36).
  "due date cannot be before the invoice date": [
    "Das Fälligkeitsdatum darf nicht vor dem Rechnungsdatum liegen.",
    "Срок оплаты не может быть раньше даты инвойса.",
  ],
  "invoice date cannot be in the future": [
    "Das Rechnungsdatum darf nicht in der Zukunft liegen.",
    "Дата инвойса не может быть в будущем.",
  ],
  "invalid date (yyyy-mm-dd)": [
    "Bitte ein gültiges Datum angeben.",
    "Укажите корректную дату.",
  ],
  "linked order was not found": [
    "Der Auftrag wurde nicht gefunden.",
    "Заказ не найден.",
  ],
  "only a counterparty invoice can be linked to an order this way": [
    "So lässt sich nur eine Rechnung an einen Geschäftspartner einem Auftrag zuordnen.",
    "Так привязать к заказу можно только счёт контрагенту.",
  ],
  "credit note was already reversed": [
    "Diese Gutschrift wurde bereits storniert.",
    "Эта кредит-нота уже сторнирована.",
  ],
  "credit transfer was already reversed": [
    "Diese Guthabenumbuchung wurde bereits storniert.",
    "Этот перенос переплаты уже сторнирован.",
  ],
  "the payer of a released invoice cannot change; cancel the invoice and issue a new one": [
    "Der Zahler einer ausgestellten Rechnung kann nicht geändert werden. Rechnung stornieren und neu ausstellen.",
    "Плательщика выпущенного счёта изменить нельзя. Отмените счёт и выпустите новый.",
  ],
  "the positions of a released invoice cannot change; cancel the invoice and issue a new one": [
    "Die Positionen einer ausgestellten Rechnung können nicht geändert werden. Rechnung stornieren und neu ausstellen.",
    "Позиции выпущенного счёта изменить нельзя. Отмените счёт и выпустите новый.",
  ],
  "the shares must add up to the advance amount": [
    "Die Anteile müssen zusammen den Betrag der Anzahlung ergeben.",
    "Сумма долей должна равняться сумме аванса.",
  ],
  "the split must add up to the payment amount": [
    "Die Anteile ergeben nicht den Zahlungsbetrag.",
    "Сумма долей не равна сумме платежа.",
  ],
  "a split part exceeds what its vat category has open": [
    "Ein Anteil ist größer als der offene Betrag seiner Kategorie.",
    "Доля больше открытого остатка категории.",
  ],
  "a split payment cannot exceed the open amount": [
    "Eine aufgeteilte Zahlung darf den offenen Betrag nicht übersteigen.",
    "Распределённый платёж не может быть больше остатка.",
  ],
  "a share exceeds what its vat group has left to bill": [
    "Ein Anteil ist größer als der offene Betrag seiner Gruppe.",
    "Доля больше открытого остатка своей группы.",
  ],
  "the due date must be on or after the invoice date": [
    "Die Fälligkeit darf nicht vor dem Rechnungsdatum (heute) liegen.",
    "Срок оплаты не может быть раньше даты счёта (сегодня).",
  ],
  "an unreleased draft invoice of this order reserves these quantities; release or delete the draft first": [
    "Ein nicht ausgestellter Rechnungsentwurf dieses Auftrags reserviert diese Mengen. Entwurf zuerst ausstellen oder löschen.",
    "Эти количества заняты невыпущенным черновиком счёта по этому заказу. Сначала выпустите или удалите черновик.",
  ],
  "the estimate is outdated: the terms of a position changed. create a new version of the cost estimate and the single order first": [
    "Kostenvoranschlag veraltet: Konditionen einer Position wurden geändert. Zuerst eine neue Version von KV und Einzelauftrag erstellen.",
    "Смета устарела: условия позиции изменены. Сначала создайте новую версию КВ и Einzelauftrag.",
  ],
  "an invoice line's vat rate or category contradicts its tax profile; create a new version of the cost estimate": [
    "MwSt.-Satz oder Kategorie einer Rechnungsposition passen nicht zu ihrem Steuerprofil. Erstellen Sie eine neue Version des Kostenvoranschlags.",
    "Ставка или категория НДС позиции счёта не совпадает с её налоговым профилем. Создайте новую версию сметы.",
  ],
  "estimated outlays are not billed on an interim invoice; the advance covers them": [
    "Voraussichtliche Auslagen kommen nicht auf eine Zwischenrechnung; die Anzahlung deckt sie.",
    "Ожидаемые расходы не выставляются промежуточным счётом — их покрывает аванс.",
  ],
  "a pass-through cost is billed on an interim invoice only once it is incurred": [
    "Ein durchlaufender Posten kommt erst auf eine Zwischenrechnung, wenn er angefallen ist.",
    "Транзитный расход выставляется промежуточным счётом только после его возникновения.",
  ],
  "a cancelled service cannot be invoiced": [
    "Eine Leistung wurde storniert und kann nicht abgerechnet werden. Entfernen Sie sie aus der Auswahl.",
    "Услуга отменена, по ней нельзя выставить счёт. Уберите её из выбора.",
  ],
  "selected quantity exceeds the remaining quote line quantity": [
    "Die Menge ist größer als der offene Rest der Angebotsposition.",
    "Количество больше открытого остатка позиции сметы.",
  ],
  "the draft changed meanwhile; reload it and try again": [
    "Der Entwurf wurde inzwischen geändert. Bitte neu laden und erneut versuchen.",
    "Черновик уже изменился. Обновите страницу и повторите.",
  ],
  "invoice line comment is too long": [
    "Die Anmerkung zur Position ist zu lang (max. 300 Zeichen).",
    "Примечание к позиции слишком длинное (не более 300 символов).",
  ],
  "the due date of a released invoice cannot change; a payment reminder sets a new deadline": [
    "Das Fälligkeitsdatum einer ausgestellten Rechnung ist fest. Eine neue Frist setzt die Zahlungserinnerung.",
    "Срок оплаты выпущенного счёта изменить нельзя. Новый срок задаёт напоминание об оплате.",
  ],
  "the remark of a released invoice cannot change; cancel the invoice and issue a new one": [
    "Die Bemerkung einer ausgestellten Rechnung kann nicht geändert werden. Rechnung stornieren und neu ausstellen.",
    "Примечание выпущенного счёта изменить нельзя. Отмените счёт и выпустите новый.",
  ],
  "a released invoice cannot return to draft; cancel it and issue a new invoice": [
    "Eine ausgestellte Rechnung kann kein Entwurf mehr werden. Rechnung stornieren und neu ausstellen.",
    "Выпущенный счёт нельзя вернуть в черновик. Отмените его и выпустите новый.",
  ],
  "payments, prepayments and credit notes must be reversed or released before cancellation": [
    "Vor der Stornierung Zahlungen, Vorauszahlungen und Gutschriften stornieren bzw. freigeben.",
    "Перед отменой сторнируйте платежи и кредит-ноты и снимите зачтённые предоплаты.",
  ],
  "applied advance payment must be released before cancellation": [
    "Vor der Stornierung die angerechnete Vorauszahlung freigeben.",
    "Перед отменой снимите зачтённую предоплату.",
  ],
  "a draft invoice must be released before it can be settled": [
    "Ein Entwurf muss erst ausgestellt werden, bevor Zahlungen erfasst werden.",
    "Сначала выпустите черновик счёта, затем записывайте оплату.",
  ],
  "payments require an active released invoice": [
    "Zahlungen nur für eine ausgestellte, nicht stornierte Rechnung.",
    "Оплаты записываются только по выпущенному неотменённому счёту.",
  ],
  "credit notes require an active released invoice": [
    "Gutschriften nur zu einer ausgestellten, nicht stornierten Rechnung.",
    "Кредит-ноты оформляются только к выпущенному неотменённому счёту.",
  ],
  "credit-note date cannot precede the invoice date": [
    "Das Datum der Gutschrift darf nicht vor dem Rechnungsdatum liegen.",
    "Дата кредит-ноты не может быть раньше даты счёта.",
  ],
  "credit note violates invoice balance rules": [
    "Die Gutschrift übersteigt den korrigierbaren Betrag der Rechnung.",
    "Кредит-нота превышает сумму, которую можно скорректировать по счёту.",
  ],
  "recorded payments can only be reduced through reversals": [
    "Erfasste Zahlungen werden nur per Storno verringert.",
    "Записанные оплаты уменьшаются только сторнированием.",
  ],
  "prepayment exceeds the available advance or invoice balance": [
    "Die Vorauszahlung übersteigt das verfügbare Guthaben oder den offenen Betrag.",
    "Сумма предоплаты больше доступного аванса или остатка по счёту.",
  ],
  "transfer exceeds the credit balance of the invoice": [
    "Der Betrag übersteigt das Guthaben dieser Rechnung.",
    "Сумма больше переплаты по этому счёту.",
  ],
  "transfer exceeds the open balance of the target invoice": [
    "Der Betrag übersteigt den offenen Betrag der Zielrechnung.",
    "Сумма больше остатка к оплате по выбранному счёту.",
  ],
  "credit transfers require released invoices": [
    "Umbuchungen nur zwischen ausgestellten Rechnungen.",
    "Переносить переплату можно только между выпущенными счетами.",
  ],
  "invoice is not past its due date": [
    "Die Rechnung ist noch nicht fällig.",
    "Срок оплаты счёта ещё не истёк.",
  ],
  "invoice is not overdue yet": [
    "Die Rechnung ist noch nicht überfällig.",
    "Счёт ещё не просрочен.",
  ],
  "invoice status cannot move from the current status to the requested one": [
    "Dieser Statuswechsel ist für die Rechnung nicht möglich.",
    "Такой переход статуса для счёта невозможен.",
  ],
  "the invoice is already cancelled": [
    "Die Rechnung ist bereits storniert; das Stornodokument bleibt unverändert.",
    "Счёт уже отменён; документ сторно не меняется.",
  ],
  "cancelled invoices cannot be reactivated": [
    "Stornierte Rechnungen können nicht reaktiviert werden.",
    "Отменённый счёт нельзя вернуть в работу.",
  ],
  "payer name is too long (max 200)": [
    "Der Name des Zahlers ist zu lang (max. 200 Zeichen).",
    "Имя плательщика слишком длинное (не более 200 символов).",
  ],
  "insufficient permissions": [
    "Keine Berechtigung für diese Aktion.",
    "Недостаточно прав для этого действия.",
  ],
  // Payments, refunds, corrections (QA 2026-10-11: no raw English 409/422).
  "payment exceeds invoice balance": [
    "Der Betrag übersteigt den offenen Betrag der Rechnung. Den Überschuss als Guthaben bestätigen.",
    "Сумма больше остатка по счёту. Подтвердите излишек как переплату пациента.",
  ],
  "payment was already reversed": [
    "Diese Zahlung wurde bereits storniert.",
    "Этот платёж уже сторнирован.",
  ],
  "refund was already reversed": [
    "Diese Erstattung wurde bereits storniert.",
    "Этот возврат уже сторнирован.",
  ],
  "only a payment can be corrected": [
    "Nur ein Zahlungseingang kann korrigiert werden.",
    "Исправить можно только поступление оплаты.",
  ],
  "only a payment can be reversed": [
    "Nur ein Zahlungseingang kann storniert werden.",
    "Сторнировать можно только поступление оплаты.",
  ],
  "only a refund can be reversed": [
    "Nur eine Erstattung kann storniert werden.",
    "Сторнировать можно только возврат.",
  ],
  "only a credit note can be reversed": [
    "Nur eine Gutschrift kann storniert werden.",
    "Сторнировать можно только кредит-ноту.",
  ],
  "correction does not change the payment": [
    "Die Korrektur ändert nichts an der Zahlung.",
    "Исправление ничего не меняет в платеже.",
  ],
  "correction reason is required": [
    "Bitte den Grund der Korrektur angeben.",
    "Укажите причину исправления.",
  ],
  "imported opening balances cannot be corrected; reverse them instead": [
    "Importierte Anfangsbestände werden nicht korrigiert, sondern storniert.",
    "Импортированный начальный остаток не исправляется — сторнируйте его.",
  ],
  "a credit transfer is corrected by reversing the transfer": [
    "Eine Guthabenumbuchung wird durch Storno der Umbuchung korrigiert.",
    "Перенос переплаты исправляется сторнированием переноса.",
  ],
  "this receipt is a credit transfer; reverse the transfer instead": [
    "Dieser Eingang ist eine Guthabenumbuchung – bitte die Umbuchung stornieren.",
    "Это поступление — перенос переплаты: сторнируйте перенос.",
  ],
  "this refund is a credit transfer; reverse the transfer instead": [
    "Diese Erstattung ist eine Guthabenumbuchung – bitte die Umbuchung stornieren.",
    "Этот возврат — перенос переплаты: сторнируйте перенос.",
  ],
  "applied advances must be released before this payment can be corrected": [
    "Vor der Korrektur die Schlussrechnung stornieren, in die diese Anzahlung angerechnet ist.",
    "Перед исправлением сторнируйте финальный счёт, в который зачтён этот аванс.",
  ],
  "refunds and applied advances must be reversed or released before this payment can be reduced": [
    "Vor dem Verringern Erstattungen und die Schlussrechnung mit der Anrechnung stornieren.",
    "Перед уменьшением платежа сторнируйте возвраты и финальный счёт, в который зачтён аванс.",
  ],
  "refunds and applied advances must be reversed or released before this payment can be reversed": [
    "Vor dem Storno Erstattungen und die Schlussrechnung mit der Anrechnung stornieren.",
    "Перед сторно платежа сторнируйте возвраты и финальный счёт, в который зачтён аванс.",
  ],
  "refunds and applied advances of the target invoice must be reversed first": [
    "Zuerst Erstattungen und angerechnete Vorauszahlungen der Zielrechnung zurücknehmen.",
    "Сначала сторнируйте возвраты и снимите зачёт аванса по целевому счёту.",
  ],
  "refund exceeds the refundable cash credit": [
    "Die Erstattung übersteigt das erstattbare Guthaben.",
    "Сумма возврата больше доступной к возврату переплаты.",
  ],
  "refunds require an active released invoice": [
    "Erstattungen nur für eine ausgestellte, nicht stornierte Rechnung.",
    "Возвраты записываются только по выпущенному неотменённому счёту.",
  ],
  "refund reason is required": ["Bitte den Grund der Erstattung angeben.", "Укажите причину возврата."],
  "refund reversal reason is required": [
    "Bitte den Grund für das Storno der Erstattung angeben.",
    "Укажите причину сторно возврата.",
  ],
  "reversal reason is required": ["Bitte den Grund für das Storno angeben.", "Укажите причину сторно."],
  "reversal date cannot precede the original payment": [
    "Das Storno darf nicht vor dem Zahlungseingang liegen.",
    "Дата сторно не может быть раньше даты платежа.",
  ],
  "reversal date cannot precede the refund date": [
    "Das Storno darf nicht vor der Erstattung liegen.",
    "Дата сторно не может быть раньше даты возврата.",
  ],
  "reversal date cannot precede the credit-note date": [
    "Das Storno darf nicht vor der Gutschrift liegen.",
    "Дата сторно не может быть раньше даты кредит-ноты.",
  ],
  "reversal date cannot precede the transfer": [
    "Das Storno darf nicht vor der Umbuchung liegen.",
    "Дата сторно не может быть раньше даты переноса.",
  ],
  "invalid payment amount": ["Ungültiger Betrag.", "Некорректная сумма."],
  "payment amount must be greater than zero": [
    "Der Betrag muss größer als null sein.",
    "Сумма должна быть больше нуля.",
  ],
  "invalid payment date": [
    "Ungültiges Eingangsdatum (nicht in der Zukunft).",
    "Некорректная дата поступления (не может быть в будущем).",
  ],
  "invalid payment method": ["Ungültige Zahlungsart.", "Недопустимый способ оплаты."],
  "invalid refund amount": ["Ungültiger Erstattungsbetrag.", "Некорректная сумма возврата."],
  "refund amount must be greater than zero": [
    "Der Erstattungsbetrag muss größer als null sein.",
    "Сумма возврата должна быть больше нуля.",
  ],
  "invalid refund date": [
    "Ungültiges Erstattungsdatum (nicht in der Zukunft).",
    "Некорректная дата возврата (не может быть в будущем).",
  ],
  "invalid refund method": ["Ungültige Erstattungsart.", "Недопустимый способ возврата."],
  "invalid reversal date": ["Ungültiges Stornodatum.", "Некорректная дата сторно."],
  "invalid transfer amount": ["Ungültiger Umbuchungsbetrag.", "Некорректная сумма переноса."],
  "transfer amount must be greater than zero": [
    "Der Umbuchungsbetrag muss größer als null sein.",
    "Сумма переноса должна быть больше нуля.",
  ],
  "credit can only be moved to another invoice": [
    "Guthaben kann nur auf eine andere Rechnung umgebucht werden.",
    "Переплату можно перенести только на другой счёт.",
  ],
  "credit can only be moved between invoices of the same patient and currency": [
    "Guthaben nur zwischen Rechnungen desselben Patienten und derselben Währung umbuchen.",
    "Переплату можно переносить только между счетами одного пациента в одной валюте.",
  ],
  "the moved credit is no longer on the target invoice": [
    "Das umgebuchte Guthaben ist auf der Zielrechnung nicht mehr vorhanden.",
    "Перенесённой переплаты на целевом счёте уже нет.",
  ],
  // Credit notes.
  "credit note exceeds invoice total": [
    "Die Gutschrift übersteigt den Rechnungsbetrag.",
    "Кредит-нота больше суммы счёта.",
  ],
  "credit-note reason is required": [
    "Bitte den Grund der Gutschrift angeben.",
    "Укажите причину кредит-ноты.",
  ],
  "invalid credit-note date": [
    "Ungültiges Datum der Gutschrift (nicht in der Zukunft).",
    "Некорректная дата кредит-ноты (не может быть в будущем).",
  ],
  "invalid credit-note amount": ["Ungültiger Betrag der Gutschrift.", "Некорректная сумма кредит-ноты."],
  "credit-note amount must be greater than zero": [
    "Der Betrag der Gutschrift muss größer als null sein.",
    "Сумма кредит-ноты должна быть больше нуля.",
  ],
  "select at least one invoice line to credit": [
    "Bitte mindestens eine Rechnungsposition auswählen.",
    "Выберите хотя бы одну позицию счёта.",
  ],
  "credit note exceeds the remaining amount of an invoice line": [
    "Die Gutschrift übersteigt den Restbetrag einer Position.",
    "Кредит-нота больше остатка позиции.",
  ],
  "credit note exceeds the remaining amount of this vat rate": [
    "Die Gutschrift übersteigt den Restbetrag dieses Steuersatzes.",
    "Кредит-нота больше остатка по этой ставке НДС.",
  ],
  "the invoice has several vat rates: select the credited lines or a vat rate": [
    "Die Rechnung hat mehrere Steuersätze: Positionen oder einen Steuersatz wählen.",
    "В счёте несколько ставок НДС: выберите позиции или ставку.",
  ],
  "the invoice is already fully credited": [
    "Die Rechnung ist bereits vollständig gutgeschrieben.",
    "Счёт уже полностью скорректирован кредит-нотами.",
  ],
  "credit-note request id was already used with different data": [
    "Diese Gutschrift wurde bereits mit anderen Angaben gesendet. Seite neu laden.",
    "Эта кредит-нота уже отправлена с другими данными. Обновите страницу.",
  ],
  // Prepayments.
  "prepayments can only be applied between released invoices": [
    "Vorauszahlungen nur zwischen ausgestellten Rechnungen anrechnen.",
    "Зачитывать предоплату можно только между выпущенными счетами.",
  ],
  "prepayments require an invoice linked to an order": [
    "Vorauszahlungen nur für Rechnungen mit Auftrag.",
    "Предоплата зачитывается только в счёт, привязанный к заказу.",
  ],
  "prepayment amount must be greater than zero": [
    "Der Betrag muss größer als null sein.",
    "Сумма должна быть больше нуля.",
  ],
  "invalid prepayment amount": ["Ungültiger Betrag.", "Некорректная сумма."],
  // Dunning and status.
  "dunning is already blocked": ["Die Mahnsperre ist bereits aktiv.", "Блокировка напоминаний уже установлена."],
  "dunning is not blocked": ["Es gibt keine aktive Mahnsperre.", "Активной блокировки напоминаний нет."],
  "dunning is blocked for this invoice; clear the dunning block first": [
    "Für diese Rechnung gilt eine Mahnsperre. Zuerst die Sperre aufheben.",
    "Напоминания по счёту заблокированы. Сначала снимите блокировку.",
  ],
  "this dunning level already exists for this invoice": [
    "Diese Mahnstufe gibt es für die Rechnung bereits.",
    "Это напоминание по счёту уже есть.",
  ],
  "invoice is not eligible for dunning": [
    "Für diese Rechnung ist keine Mahnung möglich.",
    "По этому счёту напоминание невозможно.",
  ],
  "invoice must be sent before dunning starts": [
    "Die Rechnung muss vor der ersten Mahnung ausgestellt sein.",
    "Сначала выпустите счёт, затем отправляйте напоминание.",
  ],
  "invoice due date is required for dunning": [
    "Für eine Mahnung braucht die Rechnung ein Fälligkeitsdatum.",
    "Для напоминания у счёта должен быть срок оплаты.",
  ],
  "a reason of 3 to 1000 characters is required": [
    "Bitte einen Grund mit 3 bis 1000 Zeichen angeben.",
    "Укажите причину (от 3 до 1000 символов).",
  ],
  "payment status is derived from payment transactions and prepayments": [
    "Der Zahlungsstatus ergibt sich aus Zahlungen und Vorauszahlungen und wird nicht manuell gesetzt.",
    "Статус оплаты определяется по платежам и предоплатам и вручную не ставится.",
  ],
  "recorded payments must be reversed before cancellation": [
    "Vor der Stornierung die erfassten Zahlungen stornieren.",
    "Перед отменой сторнируйте записанные оплаты.",
  ],
};

/** Machine-readable error codes of the payer and release checks. */
const CODES: Record<string, Pair> = {
  // Owner 2026-11-29: hours paid ahead and fewer worked, nothing else to bill.
  invoice_total_negative: [
    "Die Positionen ergeben einen negativen Betrag: Es wurde mehr abgerechnet als erbracht. Die Differenz per Gutschrift zur früheren Rechnung erstatten.",
    "Сумма позиций отрицательная: выставлено больше, чем оказано. Верните разницу кредит-нотой к ранее выставленному счёту.",
  ],
  // QA 2026-11-19 (S1-1, S2-2, D S2-3).
  invoice_passthrough_line_with_vat: [
    "Eine Durchlaufkostenposition ist mit Mehrwertsteuer berechnet. Entwurf stornieren und eine neue Rechnung erstellen.",
    "Транзитная позиция посчитана с НДС. Отмените черновик и создайте новый счёт.",
  ],
  invoice_status_unchanged: [
    "Die Rechnung hat diesen Status bereits; es wurde nichts geändert.",
    "У счёта уже этот статус — ничего не изменено.",
  ],
  // QA T4-14: the Storno document prints why the invoice is cancelled.
  storno_reason_required: [
    "Bitte den Stornogrund angeben (3 bis 1000 Zeichen); er steht auf dem Stornobeleg.",
    "Укажите причину сторно (от 3 до 1000 символов) — она печатается в документе сторно.",
  ],
  final_line_counts_separate_service: [
    "Die Angebotsposition enthält Stunden, die eine eigene Position dieser Rechnung bereits abrechnet. Menge der Angebotsposition auf die eigene Leistung senken.",
    "Позиция сметы включает часы, которые уже выставлены отдельной строкой этого счёта. Уменьшите количество в позиции сметы до её собственной услуги.",
  ],
  // Draft editor and «Удалить черновик» (owner 2026-11-14).
  invoice_not_a_draft: [
    "Nur ein Entwurf kann geändert oder gelöscht werden. Eine ausgestellte Rechnung wird storniert.",
    "Изменить или удалить можно только черновик. Выпущенный счёт отменяется документом сторно.",
  ],
  invoice_draft_lines_locked: [
    "Die Positionen dieses Entwurfs lassen sich hier nicht ändern. Entwurf löschen und eine neue Rechnung erstellen.",
    "Позиции этого черновика здесь не меняются. Удалите черновик и создайте новый счёт.",
  ],
  // § 14 Abs. 4 Nr. 2 UStG: GMED's Steuernummer or USt-IdNr. must be on the invoice.
  // Also for credit notes, their reversals and cancellation documents (QA D2-09).
  issuer_tax_registration_missing: [
    // Billing has no settings menu: the hint names who fills them, like the
    // banner of the page (QA 2026-11-10, D-09).
    "Die Rechnung oder Rechnungskorrektur kann nicht ausgestellt werden: Steuernummer und USt-IdNr. der GMED fehlen. Eintragen kann sie nur der CEO (Systemeinstellungen → „Agenturprofil für Dokumente“); Entwürfe bleiben erhalten, es wurde nichts gebucht.",
    "Счёт или документ корректировки нельзя выпустить: не указаны Steuernummer и USt-IdNr. GMED. Заполнить их может только CEO («Системные настройки» → «Профиль агентства для документов»); черновики сохранены, ничего не проведено.",
  ],
  recipient_address_incomplete: [
    "Für die Ausstellung fehlen Name oder vollständige Anschrift des Rechnungsempfängers (Straße, PLZ, Ort, Land). Die Anschrift des Patienten ergänzen der CEO oder der Patient Manager in der Patientenkarte; einen Zahler mit eigener Anschrift hinterlegt Billing im Rechnungsempfänger.",
    "Для выпуска счёта нужны имя и полный адрес получателя счёта: улица, индекс, город и страна. Адрес пациента дополняют CEO или менеджер пациента в карточке пациента; плательщика со своим адресом Billing указывает в получателе счёта.",
  ],
  minor_patient_recipient: [
    "Die Rechnung ist an einen minderjährigen Patienten adressiert. Bitte einen Zahler (z. B. einen Elternteil) hinterlegen oder die Ausstellung bestätigen.",
    "Счёт адресован несовершеннолетнему пациенту. Укажите плательщика (например, родителя) или подтвердите выпуск.",
  ],
  payer_not_identified: [
    "Ein Dritter zahlt: Vor der Ausstellung braucht es die unterschriebene Kostenübernahmeerklärung und den Ausweis des Zahlers (bei einer Organisation den Registerauszug) in den Dokumenten des Patienten.",
    "Платит третье лицо: для выпуска счёта нужны подписанная Kostenübernahmeerklärung и удостоверение личности плательщика (для организации — выписка из реестра) в документах пациента.",
  ],
  recipient_not_contracting: [
    "Für das minderjährige Kind schließt ein Elternteil den Vertrag und erhält die Rechnung. Die Rechnung an diesen Elternteil adressieren oder einen anderen Zahler erfassen.",
    "Договор за несовершеннолетнего заключает родитель, и счёт получает он. Адресуйте счёт этому родителю или укажите другого плательщика.",
  ],
  recipient_not_contracting_party: [
    "Der Rechnungsempfänger ist nicht der Vertragspartner. Zahler als abweichenden Rechnungsempfänger kennzeichnen oder die Ausstellung bestätigen.",
    "Получатель счёта не является стороной договора. Отметьте плательщика как стороннего получателя счёта или подтвердите выпуск.",
  ],
  advance_recipient_mismatch: [
    "Anzahlungsrechnungen dieses Auftrags gingen an einen anderen Rechnungsempfänger. Mit der Bestätigung rechnet diese Schlussrechnung genau diese Anzahlungen ab: Gezahltes wird abgezogen, der offene Rest mit einer Gutschrift geschlossen. Spätere Anzahlungen anderer Empfänger bleiben unberührt.",
    "Авансовые счета по этому заказу выставлены другому получателю. При подтверждении этот финальный счёт закрывает именно эти авансы: оплаченное зачитывается, неоплаченный остаток закрывается кредит-нотой. Последующие авансы других получателей не затрагиваются.",
  ],
  // Owner decision 2026-11-12 (QA L12): no confirmation any more.
  credit_transfer_other_person: [
    "Guthaben gehört dem, der es gezahlt hat: Es kann nur auf eine Rechnung desselben Patienten und desselben Rechnungsempfängers umgebucht werden, auch aus einem stornierten Auftrag. Für eine andere Person das Guthaben erstatten.",
    "Переплата принадлежит тому, кто её внёс: её можно перенести только на счёт того же пациента и того же получателя счёта, в том числе из отменённого заказа. Другому лицу переплату нужно вернуть (возврат).",
  ],
  // Owner decision 2026-11-12: no confirmation any more, as for credit transfers.
  prepayment_other_person: [
    "Die Anzahlung gehört dem, der sie gezahlt hat: Sie wird nur auf eine Rechnung desselben Patienten und desselben Rechnungsempfängers angerechnet. Für eine andere Person die Anzahlung erstatten.",
    "Аванс принадлежит тому, кто его внёс: его можно зачесть только в счёт того же пациента и того же получателя счёта. Другому лицу аванс нужно вернуть (возврат).",
  ],
  services_not_delivered: [
    "Die Rechnung enthält noch nicht erbrachte Leistungen. Auf der Rechnung steht dann „Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)“.",
    "В счёте есть ещё не оказанные услуги. В счёте будет указано «Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)» — услуги ещё не оказаны.",
  ],
  payment_exceeds_balance: [
    "Der Betrag übersteigt den offenen Betrag der Rechnung. Den Überschuss als Guthaben des Patienten bestätigen.",
    "Сумма больше остатка по счёту. Подтвердите излишек как переплату пациента.",
  ],
  credit_note_balance_rules: [
    "Die Gutschrift übersteigt den korrigierbaren Betrag der Rechnung.",
    "Кредит-нота превышает сумму, которую можно скорректировать по счёту.",
  ],
  credit_note_below_applied_advance: [
    "Diese Anzahlung ist in eine Schlussrechnung eingerechnet. Zuerst die Schlussrechnung stornieren oder per Gutschrift korrigieren.",
    "Этот аванс зачтён в финальный счёт. Сначала сторнируйте финальный счёт или скорректируйте его кредит-нотой.",
  ],
  credit_note_external_invoice_rebilled: [
    "Die Gutschrift kann nicht storniert werden: Die freigegebene Eingangsrechnung wurde bereits auf einer anderen Patientenrechnung erneut weiterberechnet.",
    "Кредит-ноту нельзя сторнировать: освобождённый входящий счёт уже повторно перевыставлен в другом счёте пациента.",
  ],
  // Money QA 2026-11-15.
  prepayment_locked_by_issued_final: [
    "Die Vorauszahlung ist in der ausgestellten Schlussrechnung angerechnet. Zuerst die Schlussrechnung stornieren.",
    "Предоплата зачтена в выставленном финальном счёте. Сначала сторнируйте финальный счёт.",
  ],
  prepayment_exceeds_vat_category: [
    "Der Betrag übersteigt, was die Rechnung in den USt.-Kategorien der Anzahlung enthält.",
    "Сумма больше, чем счёт содержит в категориях НДС этого аванса.",
  ],
  advance_prepayment_already_billed: [
    "Die erforderliche Vorauszahlung ist bereits vollständig in Rechnung gestellt.",
    "Требуемая предоплата уже полностью выставлена.",
  ],
  advance_share_over_open_group: [
    "Ein Anteil ist größer als der offene Betrag seiner Gruppe.",
    "Доля больше открытого остатка своей группы.",
  ],
  advance_split_frozen: [
    "Die Anzahlung ist bereits in einer Schlussrechnung angerechnet; die Aufteilung ist fest.",
    "Аванс уже зачтён в финальный счёт; распределение изменить нельзя.",
  ],
  advance_not_settled_by_final_invoice: [
    "Noch keine ausgestellte Schlussrechnung rechnet diese Anzahlung ab.",
    "Этот аванс ещё не закрыт выпущенным финальным счётом.",
  ],
  advance_rest_already_closed: [
    "Die Anzahlungsrechnung hat keinen offenen Rest mehr.",
    "У авансового счёта больше нет открытого остатка.",
  ],
  payer_email_invalid: [
    "Die E-Mail-Adresse des Zahlers ist ungültig.",
    "Некорректный e-mail плательщика.",
  ],
  payer_single_record: [
    "Zahler ist entweder ein Angehöriger oder ein anderer Patient, nicht beides.",
    "Плательщик — либо родственник, либо другой пациент, но не оба сразу.",
  ],
  payer_is_patient: [
    "Der Patient kann nicht sein eigener Zahler sein. Zahler leeren, dann erhält der Patient die Rechnung.",
    "Пациент не может быть собственным плательщиком. Очистите плательщика — тогда счёт получит пациент.",
  ],
  payer_relation_mismatch: [
    "Dieser Angehörige gehört nicht zum Patienten.",
    "Этот родственник не относится к пациенту.",
  ],
  payer_patient_not_found: [
    "Kein Patient mit dieser Patientennummer.",
    "Пациент с таким номером не найден.",
  ],
  payer_role_invalid: ["Ungültige Zahlerrolle.", "Недопустимая роль плательщика."],
  payer_field_too_long: [
    "Ein Feld des Zahlers ist zu lang.",
    "Одно из полей плательщика слишком длинное.",
  ],
};

/**
 * Counterparty invoices (clinic, doctor, contact) have no patient card: the
 * address is completed in the invoice's own recipient block (QA T5-07).
 */
const COUNTERPARTY_CODES: Record<string, Pair> = {
  recipient_address_incomplete: [
    "Für die Ausstellung fehlen Name oder vollständige Anschrift des Rechnungsempfängers (Straße, PLZ, Ort, Land). Ergänzen Sie sie unter „Rechnungsempfänger“.",
    "Для выпуска счёта нужны имя и полный адрес получателя счёта: улица, индекс, город и страна. Дополните их в блоке «Получатель счёта».",
  ],
  // QA 2026-12-08 T5-27: a 0,00 invoice took a number and read «Оплачен».
  counterparty_invoice_zero_total: [
    "Eine Rechnung über 0,00 kann nicht ausgestellt werden. Eine Position mit Betrag ergänzen oder den Entwurf löschen.",
    "Счёт на 0,00 выпустить нельзя. Добавьте позицию с суммой или удалите черновик.",
  ],
};

/** Address parts named in `recipient_address_incomplete.missing`. */
const ADDRESS_PARTS: Record<string, Pair> = {
  name: ["Name", "имя"],
  street: ["Straße", "улица"],
  zip: ["PLZ", "индекс"],
  city: ["Ort", "город"],
  country: ["Land", "страна"],
};

const RELOAD_HINT = /reload( the [a-z ]+)? and try again\.?$/i;

/** `payer_not_identified` of an invoice that belongs to an order. */
const PAYER_NOT_IDENTIFIED_FOR_ORDER: Pair = [
  "Ein Dritter zahlt: Vor der Ausstellung braucht es die unterschriebene Kostenübernahmeerklärung zum Auftrag und den Ausweis des Zahlers (bei einer Organisation den Registerauszug) in den Dokumenten des Patienten.",
  "Платит третье лицо: для выпуска счёта нужны подписанная Kostenübernahmeerklärung к заказу и удостоверение личности плательщика (для организации — выписка из реестра) в документах пациента.",
];

function errorBody(error: unknown): Record<string, unknown> | null {
  if (error && typeof error === "object" && "body" in error) {
    const body = (error as { body?: unknown }).body;
    if (body && typeof body === "object") return body as Record<string, unknown>;
  }
  return null;
}

function errorCode(error: unknown) {
  if (error && typeof error === "object" && "code" in error) {
    const code = (error as { code?: unknown }).code;
    if (typeof code === "string") return code;
  }
  const code = errorBody(error)?.error;
  return typeof code === "string" ? code : "";
}

/** Text of a release check shown on a draft (`release_checks.warnings`). */
export function invoiceReleaseWarningText(
  warning: {
    code: string;
    missing?: string[];
    advances?: unknown;
    scope?: string;
    invoice_address_not_party?: boolean;
    contracting_party_name?: string | null;
    currency?: string | null;
  },
  lang: string,
  currency?: string | null,
  options: { orderBound?: boolean } = {},
) {
  return localizeInvoiceError(
    {
      code: warning.code,
      body: {
        error: warning.code,
        missing: warning.missing,
        advances: warning.advances,
        scope: warning.scope,
        invoice_address_not_party: warning.invoice_address_not_party,
        contracting_party_name: warning.contracting_party_name,
        currency: warning.currency,
      },
    },
    lang,
    warning.code,
    currency ?? warning.currency,
    { orderBound: options.orderBound },
  );
}

/**
 * Why an "invoice address" is refused like a third-party payer (owner
 * 2026-11-10, QA D-02): the role means the contracting party at another
 * address, and the recipient carries another name.
 */
function invoiceAddressNotPartyText(body: Record<string, unknown> | null, lang: string) {
  if (body?.invoice_address_not_party !== true) return "";
  const party =
    typeof body.contracting_party_name === "string" ? body.contracting_party_name.trim() : "";
  if (lang === "de") {
    return ` „Rechnungsanschrift (keine Kostenübernahme)“ gilt nur für den Vertragspartner selbst${party ? ` (${party})` : ""} unter einer anderen Anschrift. Ein anderer Name ist ein Dritter: Namen korrigieren oder die Unterlagen wie für eine zahlende dritte Person hinterlegen.`;
  }
  return ` «Адрес для счёта (без принятия расходов)» — это сама сторона договора${party ? ` (${party})` : ""} по другому адресу. Другое имя считается третьим лицом: исправьте имя или приложите документы, как для стороннего плательщика.`;
}

/**
 * What the invoice will print about services billed ahead of their delivery
 * (the same condition as the document, QA 2026-11-10, D-01).
 */
function servicesNotDeliveredText(body: Record<string, unknown> | null, lang: string) {
  if (body?.scope === "some") {
    return lang === "de"
      ? "Die Rechnung enthält erbrachte und noch nicht erbrachte Leistungen. Auf der Rechnung steht das Datum der erbrachten Leistungen und zusätzlich „Übrige Leistungen: Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)“."
      : "В счёте есть оказанные и ещё не оказанные услуги. В счёте будет указана дата оказанных услуг и дополнительно «Übrige Leistungen: Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)» — остальные услуги ещё не оказаны.";
  }
  if (body?.scope === "all") {
    return lang === "de"
      ? "Keine Leistung dieser Rechnung ist erbracht. Auf der Rechnung steht statt eines Leistungsdatums „Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)“."
      : "Ни одна услуга этого счёта ещё не оказана. Вместо даты оказания услуг в счёте будет указано «Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)» — услуги ещё не оказаны.";
  }
  return "";
}

/** `DD.MM.YYYY` of an ISO date (`YYYY-MM-DD`), else the value. */
function germanDate(value: unknown) {
  if (typeof value !== "string") return "–";
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(value);
  return match ? `${match[3]}.${match[2]}.${match[1]}` : value;
}

/**
 * The next dunning level waits for the deadline of the previous letter
 * (QA D2-06): when it ends and who may send it earlier.
 */
function dunningDeadlineText(body: Record<string, unknown> | null, lang: string) {
  const deadline = germanDate(body?.payment_due_date);
  const level = body?.previous_level === "second"
    ? lang === "de" ? "der 1. Mahnung" : "первого требования"
    : lang === "de" ? "der Zahlungserinnerung" : "напоминания об оплате";
  const override = body?.override_allowed === true;
  if (lang === "de") {
    return `Die Zahlungsfrist ${level} läuft bis ${deadline}; die nächste Stufe ist erst danach möglich.${override ? " Als CEO können Sie sie mit Begründung vorher senden." : ""}`;
  }
  return `Срок оплаты из ${level} действует до ${deadline}; следующий уровень можно отправить только после него.${override ? " CEO может отправить раньше, указав причину." : ""}`;
}

function optionalCurrency(...candidates: unknown[]): string {
  for (const candidate of candidates) {
    if (typeof candidate === "string" && candidate.trim()) return candidate.trim();
  }
  return "EUR";
}

/**
 * The advances of another recipient a final invoice will settle, named with
 * recipient and amounts so billing sees what it confirms (QA D2-03). From
 * the release warning (`advances`) or the 409 (`details.advances`).
 */
function mismatchedAdvancesText(
  body: Record<string, unknown> | null,
  lang: string,
  currency?: string | null,
) {
  const details = body?.details;
  const detailsObj =
    details && typeof details === "object" ? (details as Record<string, unknown>) : null;
  const raw = body?.advances ?? detailsObj?.advances ?? null;
  if (!Array.isArray(raw) || raw.length === 0) return "";
  const listed = raw
    .filter((item): item is Record<string, unknown> => Boolean(item) && typeof item === "object")
    .map((item) => {
      const number = typeof item.invoice_number === "string" ? item.invoice_number : "—";
      const recipient = typeof item.recipient_name === "string" ? item.recipient_name : "—";
      const itemCurrency = optionalCurrency(item.currency, detailsObj?.currency, body?.currency, currency);
      const money = (value: unknown) =>
        typeof value === "string" || typeof value === "number"
          ? formatMoneyAmount(value, itemCurrency)
          : "–";
      return lang === "de"
        ? `${number} (Empfänger: ${recipient}, bezahlt ${money(item.paid_gross)}, offen ${money(item.open_gross)})`
        : `${number} (получатель: ${recipient}, оплачено ${money(item.paid_gross)}, открыто ${money(item.open_gross)})`;
    });
  if (listed.length === 0) return "";
  return lang === "de"
    ? ` Betroffene Anzahlungen: ${listed.join("; ")}.`
    : ` Затронутые авансы: ${listed.join("; ")}.`;
}

/**
 * The flag a warning answer asks to be confirmed with (e.g.
 * `confirm_minor_recipient`), or null for errors that cannot be confirmed.
 */
export function invoiceConfirmationField(error: unknown): string | null {
  const field = errorBody(error)?.confirm_field;
  return typeof field === "string" && /^confirm_[a-z_]+$/.test(field) ? field : null;
}

function errorMessage(error: unknown) {
  if (error instanceof Error) return error.message.trim();
  if (error && typeof error === "object" && "message" in error) {
    const message = (error as { message?: unknown }).message;
    if (typeof message === "string") return message.trim();
  }
  return "";
}

/**
 * A refused save in Russian or German: the server's reason when it has a
 * translation, else `fallback`; an untranslated English message is not shown.
 */
export function translatedInvoiceRefusal(error: unknown, lang: string, fallback: string): string {
  const message = errorMessage(error);
  const text = localizeInvoiceError(error, lang, fallback);
  return message && text === message ? fallback : text;
}

export function localizeInvoiceError(
  error: unknown,
  lang: string,
  fallback: string,
  currency?: string | null,
  options: { counterparty?: boolean; orderBound?: boolean } = {},
) {
  // A refund, payment reversal or lower corrected receipt booked on a cash
  // default account (Kasse) never takes it below zero (2026-10-12).
  if (errorCode(error) === "cash_account_insufficient_balance") {
    const body = errorBody(error);
    const raw = body?.available_balance;
    const balanceCurrency = optionalCurrency(body?.currency, currency);
    const available =
      typeof raw === "string" || typeof raw === "number"
        ? formatMoneyAmount(raw, balanceCurrency)
        : "–";
    return lang === "de"
      ? `Die Kasse (Standardkonto für Zahlungen) kann nicht ins Minus gehen. Verfügbar: ${available}.`
      : `Касса (счёт по умолчанию для оплат) не может уйти в минус. Доступно: ${available}.`;
  }
  // The credit note of a service storno goes only with the service: the
  // server sends `error: "Conflict"` with this `code` (QA 2026-12-11; the
  // English message showed in the RU UI).
  if (errorBody(error)?.code === "credit_note_of_cancelled_order_service") {
    return lang === "de"
      ? "Diese Gutschrift gehört zur Stornierung einer Auftragsleistung und wird nicht allein storniert: Die Leistung bleibt storniert."
      : "Эта кредит-нота выставлена при отмене услуги заказа и не сторнируется отдельно: услуга остаётся отменённой.";
  }
  if (errorCode(error) === "dunning_previous_deadline_running") {
    return dunningDeadlineText(errorBody(error), lang);
  }
  // The release check wants the declaration of the invoice's own order; an
  // invoice without an order names none (QA T4-13).
  if (errorCode(error) === "payer_not_identified" && options.orderBound) {
    const text = lang === "de" ? PAYER_NOT_IDENTIFIED_FOR_ORDER[0] : PAYER_NOT_IDENTIFIED_FOR_ORDER[1];
    return `${text}${invoiceAddressNotPartyText(errorBody(error), lang)}`;
  }
  const coded = (options.counterparty ? COUNTERPARTY_CODES[errorCode(error)] : undefined) ?? CODES[errorCode(error)];
  if (coded) {
    const text = lang === "de" ? coded[0] : coded[1];
    if (errorCode(error) === "advance_recipient_mismatch") {
      return `${text}${mismatchedAdvancesText(errorBody(error), lang, currency)}`;
    }
    if (errorCode(error) === "payer_not_identified") {
      return `${text}${invoiceAddressNotPartyText(errorBody(error), lang)}`;
    }
    if (errorCode(error) === "services_not_delivered") {
      return servicesNotDeliveredText(errorBody(error), lang) || text;
    }
    const missing = errorBody(error)?.missing;
    if (Array.isArray(missing) && missing.length > 0) {
      const parts = missing
        .map((part) => ADDRESS_PARTS[String(part)])
        .filter((pair): pair is Pair => Boolean(pair))
        .map((pair) => (lang === "de" ? pair[0] : pair[1]));
      if (parts.length > 0) {
        return `${text} ${lang === "de" ? "Es fehlt" : "Не хватает"}: ${parts.join(", ")}.`;
      }
    }
    return text;
  }
  const message = errorMessage(error);
  if (!message) return fallback;
  const exact = EXACT[message.toLowerCase()];
  if (exact) return lang === "de" ? exact[0] : exact[1];
  if (RELOAD_HINT.test(message)) {
    return lang === "de"
      ? "Die Daten wurden inzwischen geändert. Seite neu laden und erneut versuchen."
      : "Данные уже изменились. Обновите страницу и повторите действие.";
  }
  return message;
}
