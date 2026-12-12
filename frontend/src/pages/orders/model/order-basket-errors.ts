/**
 * RU/DE localization for Order Basket («Корзина» / «Leistungskorb») API errors.
 *
 * Covers every machine-readable error code and English server message returned
 * by the basket endpoints (`crates/server/src/routes/orders/basket.rs`),
 * estimate creation (`POST /orders/{id}/quotes`), patient invoice creation and
 * release (`POST /patients/{id}/billing-invoices`, `POST /invoices/{id}/status`),
 * outlay receipt upload (`POST /invoices/import-document`), and company
 * settlement recording (`POST /company-provider-liabilities/{id}/settlements`).
 *
 * Reuses `localizeInvoiceError` for invoice/payer/release/cash-box errors and
 * guarantees raw unrecognized English backend text never leaks into the UI.
 */

import { isLocalizedApiError } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { localizeInvoiceError } from "@/pages/invoices/model/invoice-errors";

type Pair = readonly [de: string, ru: string];

const UNMATCHED = "\u0000__basket_unmatched__";

/** Machine-readable error codes returned across basket workflows. */
const BASKET_ERROR_CODES: Record<string, Pair> = {
  // Order basket & order write gates (orders/basket.rs, orders.rs)
  order_closed_for_new_services: [
    "Ein abgeschlossener oder stornierter Auftrag nimmt keine neuen Leistungen mehr auf.",
    "В завершённый или отменённый заказ нельзя добавлять новые услуги.",
  ],
  order_paused: [
    "Der Auftrag ist pausiert: Neue Termine und Leistungen sind erst nach der Wiederaufnahme möglich.",
    "Заказ на паузе: новые приёмы и услуги можно добавить после возобновления.",
  ],
  basket_item_invoiced: [
    "Die Position steht bereits in einer Rechnung und wird nicht mehr geändert.",
    "Позиция уже в счёте и больше не меняется.",
  ],
  basket_quantity_above_delivered: [
    "Die abzurechnende Menge übersteigt die erbrachte Menge.",
    "Количество в счёт больше выполненного.",
  ],
  estimate_discount_below_quote: [
    "Die Leistung gehört zum Kostenvoranschlag: Der Rabatt kann nur erhöht werden.",
    "Услуга входит в смету: скидку можно только увеличить.",
  ],
  estimate_discount_whole_line: [
    "Ein höherer Rabatt als im Kostenvoranschlag gilt nur, wenn die ganze Position auf einmal abgerechnet wird.",
    "Скидка больше сметной — только если позиция сметы выставляется целиком.",
  ],
  basket_item_quoted_terms: [
    "Die Leistung gehört zum Kostenvoranschlag: Der Rabatt wird in den Auftragsleistungen geändert.",
    "Услуга входит в смету: скидка меняется в услугах заказа.",
  ],
  outlay_kind_required: [
    "Bitte die Art der Rechnung wählen: Rechnung des Patienten oder eines Subunternehmers.",
    "Выберите вид счёта: счёт пациента или счёт субподрядчика.",
  ],
  basket_outlay_supplier_invoice_settled: [
    "Die Lieferantenrechnung dieser Kostenübernahme ist bereits freigegeben oder bezahlt: bitte zuerst in den Eingangsrechnungen ändern.",
    "Счёт поставщика по этому возмещению уже утверждён или оплачен: сначала измените его во входящих счетах.",
  ],
  basket_amount_out_of_range: [
    "Der Betrag ist zu groß: Er liegt über dem zulässigen Höchstwert.",
    "Сумма слишком велика: она выходит за допустимый предел.",
  ],
  order_service_whole_quantity: [
    "Für diese Einheit bitte eine ganze Zahl angeben.",
    "Для этой единицы измерения укажите целое число.",
  ],
  basket_outlay_supplier_invoice_billed: [
    "Die Kostenübernahme zu dieser Lieferantenrechnung steht bereits in einer Patientenrechnung. Bitte zuerst aus dem Entwurf entfernen oder die Rechnung stornieren.",
    "Возмещение расходов по этому счёту поставщика уже в счёте пациенту. Сначала уберите его из черновика или сторнируйте счёт.",
  ],
  basket_outlay_cancel_in_basket: [
    "Eine Kostenübernahme wird im Leistungskorb zusammen mit ihrer Lieferantenrechnung entfernt.",
    "Возмещение расходов удаляется в корзине заказа вместе со счётом поставщика.",
  ],
  agency_service_no_active_price: [
    "Die gewählte Katalogleistung ist nicht aktiv oder hat zu diesem Datum keinen gültigen Preis.",
    "Выбранная услуга каталога неактивна или не имеет действующей цены на эту дату.",
  ],
  agency_service_currency_mismatch: [
    "Die Währung der Katalogleistung passt nicht zur Währung des Auftrags.",
    "Валюта услуги каталога не совпадает с валютой заказа.",
  ],
  agency_service_price_version_mismatch: [
    "Die gewählte Preisversion gehört nicht zu dieser Katalogleistung.",
    "Выбранная версия цены не относится к этой услуге каталога.",
  ],
  service_date_after_period: [
    "Das Datum liegt nach dem letzten Tag des Leistungszeitraums.",
    "Дата позже последнего дня периода услуги.",
  ],
  // Estimate creation (contracts.rs)
  quote_valid_until_past: [
    "Das Gültigkeitsdatum des Kostenvoranschlags darf nicht in der Vergangenheit liegen.",
    "Срок действия сметы не может быть в прошлом.",
  ],
  quote_outdated: [
    "Der Kostenvoranschlag passt nicht mehr zu den aktuellen Leistungen des Auftrags. Bitte Seite neu laden und erneut versuchen.",
    "Смета больше не совпадает с текущими услугами заказа. Обновите страницу и повторите попытку.",
  ],
  quote_superseded: [
    "Dieser Kostenvoranschlag wurde ersetzt und ist geschlossen. Bitte Seite neu laden.",
    "Эта смета заменена новой и закрыта. Обновите страницу.",
  ],
  quote_expired: [
    "Die Gültigkeit des Kostenvoranschlags ist abgelaufen.",
    "Срок действия сметы истёк.",
  ],
  quote_rejected: [
    "Der Kostenvoranschlag wurde abgelehnt und ist geschlossen.",
    "Смета отклонена и закрыта.",
  ],
  quote_without_services: [
    "Für diesen Auftrag gibt es keine abrechenbaren Leistungen für einen Kostenvoranschlag.",
    "В заказе нет услуг, по которым можно сформировать смету.",
  ],
  // Patient billing invoice creation from basket (invoices.rs, final_delivery.rs, concierge_lines.rs)
  final_order_service_not_billable: [
    "Mindestens eine Position ist nicht mehr offen oder wurde bereits in einer anderen Rechnung abgerechnet. Bitte Seite neu laden.",
    "Как минимум одна позиция больше не открыта или уже включена в другой счёт. Обновите страницу.",
  ],
  order_service_not_patient_billable: [
    "Eine ausgewählte Position ist als „Nicht an Patient berechnen“ markiert.",
    "Одна из выбранных позиций отмечена как «Не выставлять пациенту».",
  ],
  order_service_quantity_above_delivered: [
    "Die abzurechnende Menge übersteigt die erbrachte Menge.",
    "Количество в счёт больше выполненного.",
  ],
  interim_order_service_whole: [
    "Eine Zwischenrechnung rechnet Leistungen außerhalb des Kostenvoranschlags nur mit der vollen erbrachten Menge ab.",
    "Промежуточный счёт выставляет услуги вне сметы только целиком на выполненное количество.",
  ],
  interim_over_open_advance: [
    "Eine unbezahlte Anzahlungsrechnung deckt diesen Betrag bereits ab.",
    "Неоплаченный авансовый счёт уже покрывает эту сумму.",
  ],
  invoice_line_tax_profile_mismatch: [
    "MwSt.-Satz oder Kategorie einer Position passen nicht zum Steuerprofil. Bitte zuerst den Kostenvoranschlag aktualisieren.",
    "Ставка или категория НДС позиции не совпадает с налоговым профилем. Сначала обновите смету.",
  ],
  concierge_service_not_ready: [
    "Eine ausgewählte Concierge-Leistung ist noch nicht zur Abrechnung freigegeben.",
    "Выбранная услуга консьержа ещё не готова к выставлению счёта.",
  ],
  concierge_service_without_price: [
    "Für eine ausgewählte Concierge-Leistung fehlt noch der Verkaufspreis.",
    "Для выбранной услуги консьержа ещё не указана цена продажи.",
  ],
  concierge_service_already_invoiced: [
    "Eine ausgewählte Concierge-Leistung steht bereits in einer Patientenrechnung.",
    "Выбранная услуга консьержа уже включена в счёт пациенту.",
  ],
  concierge_service_other_order: [
    "Eine ausgewählte Concierge-Leistung gehört zu einem anderen Auftrag.",
    "Выбранная услуга консьержа относится к другому заказу.",
  ],
  concierge_service_other_currency: [
    "Die Währung einer ausgewählten Concierge-Leistung passt nicht zur Auftragswährung.",
    "Валюта выбранной услуги консьержа не совпадает с валютой заказа.",
  ],
  concierge_service_no_tax_profile: [
    "Es ist kein aktives Standard-Steuerprofil für Concierge-Leistungen hinterlegt.",
    "Не настроен активный налоговый профиль по умолчанию для услуг консьержа.",
  ],
  invoice_bills_changed_concierge_service: [
    "Eine ausgewählte Concierge-Leistung wurde inzwischen geändert. Bitte Seite neu laden.",
    "Выбранная услуга консьержа уже изменилась. Обновите страницу.",
  ],
  concierge_service_billed_by_receipt: [
    "Die Kosten dieser Concierge-Leistung wurden bereits über den Beleg weiterberechnet.",
    "Расходы по этой услуге консьержа уже перевыставлены по чеку.",
  ],
  concierge_service_with_its_receipt: [
    "Eine Concierge-Leistung und ihr Beleg können nicht gleichzeitig auf derselben Rechnung stehen.",
    "Услугу консьержа и её чек нельзя включить в один счёт одновременно.",
  ],
  concierge_receipt_service_billed: [
    "Der Beleg kann nicht weiterberechnet werden: Die zugehörige Concierge-Leistung wird bereits abgerechnet.",
    "Чек нельзя перевыставить: связанная услуга консьержа уже выставлена в счёте.",
  ],
  invoice_bills_concierge_service_twice: [
    "Eine Concierge-Leistung wurde bereits von einem anderen Entwurf oder doppelt ausgewählt. Bitte Seite neu laden.",
    "Услуга консьержа уже выбрана в другом черновике или указана дважды. Обновите страницу.",
  ],
  internal_note_too_long: [
    "Die interne Notiz ist zu lang.",
    "Внутреннее примечание слишком длинное.",
  ],
  // Upload validation codes (file_sniff.rs, documents.rs)
  upload_empty: [
    "Keine Datei hochgeladen.",
    "Файл не загружен.",
  ],
  upload_read_failed: [
    "Die hochgeladene Datei konnte nicht gelesen werden.",
    "Не удалось прочитать загруженный файл.",
  ],
  upload_type_not_allowed: [
    "Dieses Dateiformat wird nicht unterstützt.",
    "Этот формат файла не поддерживается.",
  ],
  upload_content_mismatch: [
    "Der Dateiinhalt entspricht nicht dem Dateiformat.",
    "Содержимое файла не соответствует его формату.",
  ],
  upload_malware_detected: [
    "Die Datei hat die Sicherheitsprüfung nicht bestanden.",
    "Файл не прошёл проверку безопасности.",
  ],
  invoice_file_type_not_allowed: [
    "Der Beleg muss eine PDF-, PNG- oder JPEG-Datei sein.",
    "Документ должен быть в формате PDF, PNG или JPEG.",
  ],
  // Request parsing & client transport codes
  invalid_request: [
    "Ungültige Eingaben — bitte prüfen Sie die Felder und versuchen Sie es erneut.",
    "Некорректные данные запроса — проверьте заполненные поля и повторите попытку.",
  ],
  rate_limited: [
    "Zu viele Anfragen. Bitte kurz warten und erneut versuchen.",
    "Слишком много запросов. Подождите немного и повторите попытку.",
  ],
  network: [
    "Netzwerkfehler. Bitte Verbindung prüfen und erneut versuchen.",
    "Ошибка сети. Проверьте подключение и повторите попытку.",
  ],
  timeout: [
    "Zeitüberschreitung bei der Anfrage. Bitte erneut versuchen.",
    "Превышено время ожидания ответа сервера. Повторите попытку.",
  ],
  aborted: [
    "Anfrage abgebrochen.",
    "Запрос отменён.",
  ],
  session_ended: [
    "Sitzung beendet. Bitte erneut anmelden.",
    "Сессия завершена. Войдите в систему снова.",
  ],
};

/** Exact English server messages (normalized lowercase, without trailing period). */
const BASKET_EXACT_MESSAGES: Record<string, Pair> = {
  // Basket CRUD & split (crates/server/src/routes/orders/basket.rs)
  "insufficient permissions": [
    "Keine Berechtigung für diese Aktion.",
    "Недостаточно прав для этого действия.",
  ],
  "order not found": [
    "Der Auftrag wurde nicht gefunden.",
    "Заказ не найден.",
  ],
  "order service not found": [
    "Die Position im Leistungskorb wurde nicht gefunden.",
    "Позиция в корзине не найдена.",
  ],
  patient_required: [
    "Dem Auftrag ist kein Patient zugeordnet.",
    "К заказу не привязан пациент.",
  ],
  "the performer must be an active staff member": [
    "Die ausführende Person muss ein aktiver Mitarbeiter sein.",
    "Исполнитель должен быть активным сотрудником.",
  ],
  "the invoice document must belong to the same patient and order": [
    "Der hochgeladene Beleg muss zum selben Patienten und Auftrag gehören.",
    "Загруженный документ должен относиться к этому же пациенту и заказу.",
  ],
  "kind must be service or kostenuebernahme": [
    "Ungültiger Positionstyp.",
    "Недопустимый тип позиции.",
  ],
  "this invoice number or source document has already been imported": [
    "Diese Rechnungsnummer oder dieser Beleg wurde bereits erfasst.",
    "Этот номер счёта или документ уже добавлен в систему.",
  ],
  "choose the catalogue service": [
    "Bitte eine Leistung aus dem Katalog wählen.",
    "Выберите услугу из каталога.",
  ],
  "a service takes quantity and unit price, not an outlay amount or provider": [
    "Eine Leistung benötigt Menge und Einzelpreis, keinen Auslagenbetrag oder Anbieter.",
    "Для услуги указываются количество и цена за единицу, а не сумма возмещения или провайдер.",
  ],
  "the service date cannot lie in the future": [
    "Das Leistungsdatum darf nicht in der Zukunft liegen.",
    "Дата оказания услуги не может быть в будущем.",
  ],
  "the end of the period lies before its first day": [
    "Das Enddatum des Zeitraums liegt vor dem Beginn.",
    "Конец периода не может быть раньше его начала.",
  ],
  "invalid quantity": [
    "Ungültige Menge.",
    "Некорректное количество.",
  ],
  "invalid unit price": [
    "Ungültiger Einzelpreis.",
    "Некорректная цена за единицу.",
  ],
  "invalid amount": [
    "Ungültiger Betrag.",
    "Некорректная сумма.",
  ],
  "service quantity must be greater than zero": [
    "Die Menge muss größer als null sein.",
    "Количество должно быть больше нуля.",
  ],
  "quantity must be greater than zero": [
    "Die Menge muss größer als null sein.",
    "Количество должно быть больше нуля.",
  ],
  "quantity must be a whole number": [
    "Für diese Einheit bitte eine ganze Zahl angeben.",
    "Для этой единицы измерения укажите целое число.",
  ],
  "the catalogue service is not active": [
    "Die gewählte Katalogleistung ist nicht aktiv.",
    "Выбранная услуга каталога неактивна.",
  ],
  "agency service currency must match order currency": [
    "Die Währung der Katalogleistung passt nicht zur Währung des Auftrags.",
    "Валюта услуги каталога не совпадает с валютой заказа.",
  ],
  "service quantity or price is outside the supported amount range": [
    "Menge oder Preis überschreiten den zulässigen Betrag.",
    "Количество или цена выходят за допустимый диапазон суммы.",
  ],
  "service description is required": [
    "Bitte eine Leistungsbeschreibung angeben.",
    "Укажите описание услуги.",
  ],
  "selected provider does not exist": [
    "Der gewählte Anbieter wurde nicht gefunden.",
    "Выбранный провайдер не найден.",
  ],
  "the provider is inactive or archived and cannot be used for new records": [
    "Der gewählte Anbieter ist inaktiv oder archiviert und kann nicht für neue Einträge verwendet werden.",
    "Выбранный провайдер неактивен или в архиве и не может использоваться для новых записей.",
  ],
  "a kostenübernahme has an individual amount, no catalogue price": [
    "Eine Kostenübernahme hat einen individuellen Betrag und keinen Katalogpreis.",
    "Для возмещения расходов указывается индивидуальная сумма, а не цена из каталога.",
  ],
  "describe the paid invoice": [
    "Bitte die bezahlte Rechnung beschreiben.",
    "Укажите описание оплаченного счёта.",
  ],
  "the description is too long": [
    "Die Beschreibung ist zu lang (max. 400 Zeichen).",
    "Описание слишком длинное (не более 400 символов).",
  ],
  "outlay_kind must be patient_invoice or subcontractor": [
    "Bitte die Art der Rechnung wählen: Rechnung des Patienten oder eines Subunternehmers.",
    "Выберите вид счёта: счёт пациента или счёт субподрядчика.",
  ],
  "choose whether the patient's invoice or a subcontractor's invoice was paid": [
    "Bitte wählen, ob eine Rechnung des Patienten oder eines Subunternehmers bezahlt wurde.",
    "Укажите, оплачен ли счёт пациента или счёт субподрядчика.",
  ],
  "the amount must be greater than zero": [
    "Der Betrag muss größer als null sein.",
    "Сумма должна быть больше нуля.",
  ],
  "amount must be greater than zero": [
    "Der Betrag muss größer als null sein.",
    "Сумма должна быть больше нуля.",
  ],
  "the amount is outside the supported range": [
    "Der Betrag liegt außerhalb des zulässigen Bereichs.",
    "Сумма выходит за допустимый диапазон.",
  ],
  "the payment date cannot lie in the future": [
    "Das Zahlungsdatum darf nicht in der Zukunft liegen.",
    "Дата оплаты не может быть в будущем.",
  ],
  "payment date cannot be in the future": [
    "Das Zahlungsdatum darf nicht in der Zukunft liegen.",
    "Дата оплаты не может быть в будущем.",
  ],
  "the invoice date cannot lie in the future": [
    "Das Rechnungsdatum darf nicht in der Zukunft liegen.",
    "Дата счёта не может быть в будущем.",
  ],
  "a text field is too long": [
    "Ein Textfeld ist zu lang.",
    "Одно из текстовых полей слишком длинное.",
  ],
  "value is too long": [
    "Ein eingegebener Wert ist zu lang.",
    "Введённое значение слишком длинное.",
  ],
  "an invoice already bills this item: it stays as billed": [
    "Die Position steht bereits in einer Rechnung und wird nicht mehr geändert.",
    "Позиция уже в счёте и больше не меняется.",
  ],
  "only a delivered or approved service is in the basket": [
    "Nur eine erbrachte oder bestätigte Leistung befindet sich im Leistungskorb.",
    "В корзине может изменяться только оказанная или подтверждённая услуга.",
  ],
  "day, quantity and amount change only on items added through the basket": [
    "Datum, Menge und Betrag lassen sich nur bei Positionen ändern, die direkt im Leistungskorb erfasst wurden.",
    "Дату, количество и сумму можно изменить только у позиций, добавленных через корзину.",
  ],
  "a kostenübernahme changes its amount, not quantity or price": [
    "Bei einer Kostenübernahme wird der Betrag geändert, nicht Menge oder Einzelpreis.",
    "У возмещения расходов меняется сумма, а не количество или цена за единицу.",
  ],
  "a service changes quantity and price, not an outlay amount": [
    "Bei einer Leistung werden Menge und Einzelpreis geändert, kein Auslagenbetrag.",
    "У услуги меняются количество и цена за единицу, а не сумма возмещения.",
  ],
  "the unit price is outside the supported range": [
    "Der Einzelpreis liegt außerhalb des zulässigen Bereichs.",
    "Цена за единицу выходит за допустимый диапазон.",
  ],
  "discount must be between 0 and 100 % with at most two decimals": [
    "Der Rabatt muss zwischen 0 und 100 % liegen (höchstens zwei Nachkommastellen).",
    "Скидка должна быть от 0 до 100 % (не более двух знаков после запятой).",
  ],
  "a pass-through cost cannot have a discount": [
    "Auf eine Kostenübernahme kann kein Rabatt gewährt werden.",
    "На возмещение расходов нельзя назначить скидку.",
  ],
  "an estimate line bills this service: change its discount in the order services": [
    "Die Leistung gehört zum Kostenvoranschlag: Der Rabatt wird in den Auftragsleistungen geändert.",
    "Услуга входит в смету: скидка меняется в услугах заказа.",
  ],
  "only a kostenübernahme links to a provider": [
    "Ein Anbieter lässt sich nur mit einer Kostenübernahme verknüpfen.",
    "Привязать провайдера можно только к возмещению расходов.",
  ],
  "the supplier invoice of this outlay is already approved or paid: change its provider there first": [
    "Die Lieferantenrechnung dieser Kostenübernahme ist bereits freigegeben oder bezahlt. Ändern Sie den Anbieter zuerst dort.",
    "Счёт поставщика по этому возмещению уже утверждён или оплачен. Сначала измените провайдера во входящих счетах.",
  ],
  "the supplier invoice of this outlay is already approved or paid: change its amount there first": [
    "Die Lieferantenrechnung dieser Kostenübernahme ist bereits freigegeben oder bezahlt. Ändern Sie den Betrag zuerst dort.",
    "Счёт поставщика по этому возмещению уже утверждён или оплачен. Сначала измените сумму во входящих счетах.",
  ],
  "a cancellation reason of 3 to 1000 characters is required": [
    "Bitte einen Grund mit 3 bis 1000 Zeichen angeben.",
    "Укажите причину удаления длиной от 3 до 1000 символов.",
  ],
  "only an item added through the basket is removed here; cancel other services in the order services": [
    "Hier werden nur direkt im Leistungskorb erfasste Positionen entfernt; andere Leistungen stornieren Sie in den Auftragsleistungen.",
    "Здесь удаляются только позиции, добавленные через корзину; остальные услуги отменяются в разделе услуг заказа.",
  ],
  "the supplier invoice of this outlay is paid: reverse the payment first": [
    "Die Lieferantenrechnung dieser Kostenübernahme ist bezahlt. Bitte zuerst die Zahlung stornieren.",
    "Счёт поставщика по этому возмещению уже оплачен. Сначала сторнируйте оплату.",
  ],
  "reverse the patient-invoice allocations of this supplier invoice before cancelling it": [
    "Bitte zuerst die Zuordnungen dieser Lieferantenrechnung zu Patientenrechnungen zurücknehmen.",
    "Сначала снимите привязку этого счёта поставщика к счетам пациента.",
  ],
  "the supplier invoice of this outlay has payments: reverse them first": [
    "Für die Lieferantenrechnung dieser Kostenübernahme existieren Zahlungen. Bitte diese zuerst stornieren.",
    "По счёту поставщика этого возмещения есть оплаты. Сначала сторнируйте их.",
  ],
  "the billed quantity must be greater than zero": [
    "Die abzurechnende Menge muss größer als null sein.",
    "Количество для выставления счёта должно быть больше нуля.",
  ],
  "remainder must be open or not_billable": [
    "Ungültige Auswahl für den Rest.",
    "Недопустимый вариант обработки остатка.",
  ],
  "the item is recorded as not billed to the patient": [
    "Die Position ist als „Nicht an Patient berechnen“ markiert.",
    "Позиция отмечена как «Не выставлять пациенту».",
  ],
  "a kostenübernahme is billed at its amount, not in parts": [
    "Eine Kostenübernahme wird nur im vollen Betrag abgerechnet, nicht in Teilen.",
    "Возмещение расходов выставляется на всю сумму целиком, без разделения.",
  ],
  "the billed quantity is above the delivered quantity": [
    "Die abzurechnende Menge übersteigt die erbrachte Menge.",
    "Количество в счёт больше выполненного.",
  ],
  "a completed or cancelled order cannot receive new services": [
    "Ein abgeschlossener oder stornierter Auftrag nimmt keine neuen Leistungen mehr auf.",
    "В завершённый или отменённый заказ нельзя добавлять новые услуги.",
  ],
  // Tax profile resolution (orders/line_tax.rs)
  "the tax profile is not active": [
    "Das Steuerprofil ist nicht aktiv.",
    "Налоговый профиль неактивен.",
  ],
  "a pass-through cost needs the tax profile «durchlaufender posten 0 %»": [
    "Eine Kostenübernahme benötigt das Steuerprofil „Durchlaufender Posten 0 %“.",
    "Для возмещения расходов требуется налоговый профиль «Durchlaufender Posten 0 %».",
  ],
  "the tax profile «durchlaufender posten 0 %» is only for pass-through costs": [
    "Das Steuerprofil „Durchlaufender Posten 0 %“ gilt nur für durchlaufende Posten.",
    "Налоговый профиль «Durchlaufender Posten 0 %» применяется только для возмещения расходов.",
  ],
  // Estimate & invoice creation from basket (contracts.rs, invoices.rs, final_delivery.rs)
  "no order services available for quote": [
    "Für diesen Auftrag gibt es keine Leistungen für einen Kostenvoranschlag.",
    "В заказе нет услуг для создания сметы.",
  ],
  "quote lines do not match the current order services": [
    "Der Kostenvoranschlag passt nicht mehr zu den aktuellen Leistungen des Auftrags.",
    "Позиции сметы больше не совпадают с текущими услугами заказа.",
  ],
  "quote not found": [
    "Der Kostenvoranschlag wurde nicht gefunden.",
    "Смета не найдена.",
  ],
  "quote does not belong to the selected patient order": [
    "Der Kostenvoranschlag gehört nicht zum ausgewählten Auftrag.",
    "Смета не относится к выбранному заказу пациента.",
  ],
  "cannot invoice a rejected or expired quote": [
    "Ein abgelehnter oder abgelaufener Kostenvoranschlag kann nicht abgerechnet werden.",
    "По отклонённой или просроченной смете нельзя выставить счёт.",
  ],
  "cannot invoice a superseded quote; invoice the quote that replaced it": [
    "Dieser Kostenvoranschlag wurde ersetzt. Bitte die neue Version abrechnen.",
    "Эта смета заменена новой. Выставьте счёт по актуальной смете.",
  ],
  "an active invoice already exists for this quote scope": [
    "Für diesen Kostenvoranschlag existiert bereits eine aktive Rechnung.",
    "По этой смете уже есть активный счёт.",
  ],
  "select at least one invoice item": [
    "Bitte mindestens eine Position für die Rechnung auswählen.",
    "Выберите хотя бы одну позицию для счёта.",
  ],
  "at least one invoice line must be selected": [
    "Bitte mindestens eine Rechnungsposition auswählen.",
    "Выберите хотя бы одну позицию счёта.",
  ],
  "cancelled orders cannot anchor a patient invoice": [
    "Zu einem stornierten Auftrag kann keine Patientenrechnung erstellt werden.",
    "По отменённому заказу нельзя создать счёт пациенту.",
  ],
  "selected order does not belong to the patient": [
    "Der gewählte Auftrag gehört nicht zu diesem Patienten.",
    "Выбранный заказ не относится к этому пациенту.",
  ],
  "a cancelled service cannot be invoiced": [
    "Eine stornierte Leistung kann nicht abgerechnet werden.",
    "Отменённую услугу нельзя включить в счёт.",
  ],
  "quote has no invoiceable line items": [
    "Der Kostenvoranschlag enthält keine abrechenbaren Positionen.",
    "В смете нет позиций, доступных для выставления счёта.",
  ],
  "selected invoice line does not exist": [
    "Eine ausgewählte Position existiert im Kostenvoranschlag nicht mehr. Bitte Seite neu laden.",
    "Выбранная позиция больше не существует в смете. Обновите страницу.",
  ],
  "invalid invoice line quantity": [
    "Ungültige Menge in einer Rechnungsposition.",
    "Некорректное количество в позиции счёта.",
  ],
  "invoice line quantity must be greater than zero": [
    "Die Menge einer Rechnungsposition muss größer als null sein.",
    "Количество в позиции счёта должно быть больше нуля.",
  ],
  "invoice line was selected more than once": [
    "Eine Rechnungsposition wurde doppelt ausgewählt.",
    "Одна из позиций счёта выбрана дважды.",
  ],
  "only a final or an interim invoice bills services outside the quote": [
    "Leistungen außerhalb des Kostenvoranschlags können nur auf einer Zwischen- oder Schlussrechnung abgerechnet werden.",
    "Услуги вне сметы можно выставлять только в промежуточном или итоговом счёте.",
  ],
  "this billing request was already processed": [
    "Diese Abrechnung wurde bereits verarbeitet. Bitte Seite neu laden.",
    "Этот запрос на выставление счёта уже обработан. Обновите страницу.",
  ],
  "selected concierge service not found": [
    "Die ausgewählte Concierge-Leistung wurde nicht gefunden.",
    "Выбранная услуга консьержа не найдена.",
  ],
  "invalid patient billing invoice type": [
    "Ungültiger Rechnungstyp.",
    "Недопустимый тип счёта.",
  ],
  "invalid invoice currency": [
    "Ungültige Rechnungswährung.",
    "Недопустимая валюта счёта.",
  ],
  "select a currency for the patient invoice": [
    "Bitte eine Währung für die Patientenrechnung angeben.",
    "Укажите валюту счёта пациенту.",
  ],
  "quote contains invalid price or vat data": [
    "Der Kostenvoranschlag enthält ungültige Preis- oder USt.-Daten.",
    "Смета содержит некорректные данные по цене или НДС.",
  ],
  "quote contains an invalid line quantity": [
    "Der Kostenvoranschlag enthält eine ungültige Positionsmenge.",
    "Смета содержит некорректное количество в позиции.",
  ],
  // Outlay receipt upload (documents.rs, file_sniff.rs, file_scan.rs)
  "file too large (max 25mb)": [
    "Die Datei ist zu groß (maximal 25 MB).",
    "Файл слишком большой (максимум 25 МБ).",
  ],
  "no file uploaded": [
    "Keine Datei hochgeladen.",
    "Файл не загружен.",
  ],
  "failed to read uploaded file": [
    "Die hochgeladene Datei konnte nicht gelesen werden.",
    "Не удалось прочитать загруженный файл.",
  ],
  "invoice must be a pdf, png, jpeg or supported invoice xml": [
    "Der Beleg muss eine PDF-, PNG- oder JPEG-Datei sein.",
    "Документ должен быть в формате PDF, PNG или JPEG.",
  ],
  "active html, svg, and xml document formats are not accepted": [
    "Aktive HTML-, SVG- und XML-Dateien werden nicht akzeptiert.",
    "Файлы в форматах HTML, SVG и активный XML не принимаются.",
  ],
  "executable, script, installer, and macro-enabled file formats are not accepted": [
    "Ausführbare Dateien, Skripte und Dateien mit Makros werden nicht akzeptiert.",
    "Исполняемые файлы, скрипты и файлы с макросами не принимаются.",
  ],
  "uploaded file content does not match the declared mime type or filename extension": [
    "Der Dateiinhalt entspricht nicht dem Dateiformat.",
    "Содержимое файла не соответствует его формату.",
  ],
  "file failed malware scan": [
    "Die Datei hat die Sicherheitsprüfung nicht bestanden.",
    "Файл не прошёл проверку безопасности.",
  ],
  // Outlay GMED payment recording (company_provider_settlements.rs)
  "financial account not found": [
    "Das Finanzkonto wurde nicht gefunden.",
    "Финансовый счёт не найден.",
  ],
  "financial account currency does not match": [
    "Die Währung des Finanzkontos stimmt nicht überein.",
    "Валюта финансового счёта не совпадает.",
  ],
  "financial account is inactive": [
    "Das ausgewählte Finanzkonto ist inaktiv.",
    "Выбранный финансовый счёт неактивен.",
  ],
  "payment date precedes the account opening balance": [
    "Das Zahlungsdatum liegt vor dem Anfangssaldo des Kontos.",
    "Дата оплаты раньше даты начального остатка по счёту.",
  ],
  "provider payment exceeds the outstanding amount": [
    "Die Zahlung übersteigt den offenen Betrag der Lieferantenrechnung.",
    "Сумма оплаты превышает открытый остаток по счёту поставщика.",
  ],
  "external invoice is not approved for payment": [
    "Die Lieferantenrechnung ist noch nicht zur Zahlung freigegeben.",
    "Счёт поставщика ещё не утверждён к оплате.",
  ],
  "external invoice is not payable by the company": [
    "Diese Lieferantenrechnung ist nicht von GMED zu bezahlen.",
    "Этот счёт поставщика не подлежит оплате со стороны GMED.",
  ],
  "external invoice not found": [
    "Die Lieferantenrechnung wurde nicht gefunden.",
    "Счёт поставщика не найден.",
  ],
  "provider payment was rejected": [
    "Die Zahlung an den Anbieter wurde abgelehnt.",
    "Оплата провайдеру отклонена.",
  ],
  "request_id was already used with different data": [
    "Diese Anfrage wurde bereits mit anderen Daten gesendet. Bitte Seite neu laden.",
    "Этот запрос уже был отправлен с другими данными. Обновите страницу.",
  ],
  "invalid payment method": [
    "Ungültige Zahlungsart.",
    "Недопустимый способ оплаты.",
  ],
};

function pick(pair: Pair, lang: Lang): string {
  return lang === "de" ? pair[0] : pair[1];
}

function errorBody(error: unknown): Record<string, unknown> | null {
  if (error && typeof error === "object" && "body" in error) {
    const body = (error as { body?: unknown }).body;
    if (body && typeof body === "object") return body as Record<string, unknown>;
  }
  return null;
}

function errorStatus(error: unknown): number | undefined {
  if (error && typeof error === "object" && "status" in error) {
    const status = (error as { status?: unknown }).status;
    if (typeof status === "number" && Number.isFinite(status)) return status;
  }
  return undefined;
}

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message.trim();
  if (error && typeof error === "object" && "message" in error) {
    const message = (error as { message?: unknown }).message;
    if (typeof message === "string") return message.trim();
  }
  return "";
}

function candidateCodes(error: unknown, body: Record<string, unknown> | null): string[] {
  const candidates: string[] = [];
  const push = (value: unknown) => {
    if (typeof value !== "string") return;
    const normalized = value.trim().toLowerCase();
    if (!normalized || normalized === "http_error") return;
    if (!candidates.includes(normalized)) candidates.push(normalized);
  };
  push(body?.code);
  if (error && typeof error === "object" && "code" in error) {
    push((error as { code?: unknown }).code);
  }
  push(body?.error);
  return candidates;
}

function normalizeMessageKey(raw: string): string {
  return raw.trim().replace(/\.$/u, "").toLowerCase();
}

function matchDynamicMessage(raw: string, lang: Lang): string | null {
  const text = normalizeMessageKey(raw);
  if (!text) return null;

  const invalidDate = /^invalid (service_date|service_date_to|paid_on|invoice_date|date)(?:\s*\(yyyy-mm-dd\)|;\s*expected yyyy-mm-dd)?$/u.exec(
    text,
  );
  if (invalidDate) {
    switch (invalidDate[1]) {
      case "paid_on":
        return pick(["Ungültiges Zahlungsdatum.", "Некорректная дата оплаты."], lang);
      case "invoice_date":
        return pick(["Ungültiges Rechnungsdatum.", "Некорректная дата счёта."], lang);
      case "service_date_to":
        return pick(["Ungültiges Enddatum des Zeitraums.", "Некорректная дата окончания периода."], lang);
      case "service_date":
        return pick(["Ungültiges Leistungsdatum.", "Некорректная дата оказания услуги."], lang);
      default:
        return pick(["Ungültiges Datum.", "Некорректная дата."], lang);
    }
  }

  const tooLong = /^([a-z_]+) is longer than (\d+) characters$/u.exec(text);
  if (tooLong) {
    const [, field, limit] = tooLong;
    if (field === "invoice_note") {
      return lang === "de"
        ? `Der Hinweis auf der Rechnung ist zu lang (max. ${limit} Zeichen).`
        : `Примечание в счёте слишком длинное (не более ${limit} символов).`;
    }
    if (field === "not_billable_reason") {
      return lang === "de"
        ? `Der Grund ist zu lang (max. ${limit} Zeichen).`
        : `Причина слишком длинная (не более ${limit} символов).`;
    }
    return lang === "de"
      ? `Der eingegebene Text ist zu lang (max. ${limit} Zeichen).`
      : `Введённый текст слишком длинный (не более ${limit} символов).`;
  }

  if (/^failed to (?:deserialize|parse) the (?:json|request) body/u.test(text)) {
    return pick(BASKET_ERROR_CODES.invalid_request, lang);
  }

  return null;
}

function localizeViaInvoiceErrors(
  codes: readonly string[],
  body: Record<string, unknown> | null,
  rawMessages: readonly string[],
  lang: Lang,
  currency?: string | null,
): string | null {
  for (const code of codes) {
    const byCode = localizeInvoiceError(
      { code, body: body ?? { error: code } },
      lang,
      UNMATCHED,
      currency,
    );
    if (byCode && byCode !== UNMATCHED) return byCode;
  }
  for (const raw of rawMessages) {
    if (!raw) continue;
    const byMessage = localizeInvoiceError({ message: raw }, lang, UNMATCHED, currency);
    if (byMessage && byMessage !== UNMATCHED && byMessage !== raw) {
      return byMessage;
    }
  }
  return null;
}

function localizeHttpStatus(status: number | undefined, lang: Lang): string | null {
  switch (status) {
    case 401:
      return pick(
        ["Sitzung abgelaufen. Bitte erneut anmelden.", "Сессия истекла. Войдите в систему снова."],
        lang,
      );
    case 403:
      return pick(["Keine Berechtigung für diese Aktion.", "Недостаточно прав для этого действия."], lang);
    case 404:
      return pick(
        ["Der Eintrag wurde nicht gefunden. Bitte Seite neu laden.", "Запись не найдена. Обновите страницу."],
        lang,
      );
    case 413:
      return pick(["Die Datei ist zu groß (maximal 25 MB).", "Файл слишком большой (максимум 25 МБ)."], lang);
    case 415:
      return pick(["Dieses Dateiformat wird nicht unterstützt.", "Этот формат файла не поддерживается."], lang);
    case 429:
      return pick(BASKET_ERROR_CODES.rate_limited, lang);
    default:
      return null;
  }
}

/**
 * Translates any Order Basket error into natural RU or DE so raw English server
 * messages never leak into the basket UI. Unrecognized messages fall back to
 * `fallback` (or an HTTP status message when applicable).
 */
export function localizeBasketError(
  error: unknown,
  lang: Lang,
  fallback: string,
  currency?: string | null,
): string {
  const body = errorBody(error);
  const codes = candidateCodes(error, body);
  const message = errorMessage(error);
  const bodyMessage = typeof body?.message === "string" ? body.message.trim() : "";
  const rawMessages = bodyMessage && bodyMessage !== message ? [bodyMessage, message] : [message];

  // 1. Invoice/payer/release/cash-box coded errors (including formatted amounts & details).
  const byInvoiceCode = localizeViaInvoiceErrors(codes, body, [], lang, currency);
  if (byInvoiceCode) return byInvoiceCode;

  // 2. Specific message variants for `basket_outlay_supplier_invoice_settled` (provider vs amount vs paid).
  if (codes.includes("basket_outlay_supplier_invoice_settled")) {
    for (const raw of rawMessages) {
      const exact = BASKET_EXACT_MESSAGES[normalizeMessageKey(raw)];
      if (exact) return pick(exact, lang);
    }
  }

  // 3. Basket, order, quote, concierge-billing, upload, and transport error codes.
  if (codes.includes("upload_too_large")) {
    const rawMaxMb = body?.max_mb;
    const maxMb = typeof rawMaxMb === "number" && Number.isFinite(rawMaxMb) && rawMaxMb > 0 ? rawMaxMb : 25;
    return lang === "de"
      ? `Die Datei ist zu groß (maximal ${maxMb} MB).`
      : `Файл слишком большой (максимум ${maxMb} МБ).`;
  }
  for (const code of codes) {
    const pair = BASKET_ERROR_CODES[code];
    if (pair) return pick(pair, lang);
  }

  // 4. Exact and patterned English backend messages from basket and related endpoints.
  for (const raw of rawMessages) {
    const exact = BASKET_EXACT_MESSAGES[normalizeMessageKey(raw)];
    if (exact) return pick(exact, lang);
    const dynamic = matchDynamicMessage(raw, lang);
    if (dynamic) return dynamic;
  }

  // 5. Invoice exact English messages & concurrency reload hints.
  const byInvoiceMessage = localizeViaInvoiceErrors([], body, rawMessages, lang, currency);
  if (byInvoiceMessage) return byInvoiceMessage;

  // 6. Other global API codes already localized by `apiFetch` (e.g. sanctions, portal_closed).
  if (isLocalizedApiError(error) && message && message !== bodyMessage) {
    return message;
  }

  // 7. Specific HTTP status fallback (403, 404, 413, 415, 429) or caller's contextual fallback.
  return localizeHttpStatus(errorStatus(error), lang) ?? fallback;
}
