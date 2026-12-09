/**
 * Texts of internal notes and re-billing waivers (owner 2026-10-12).
 * Merged into `uiText`; every key exists in German and Russian.
 */
export const billingUiDe = {
  // Server refusals (lib/billing-api-errors.ts)
  "api_billing_internal_note_too_long": "Die interne Notiz darf höchstens 4000 Zeichen haben.",
  "api_billing_rebilling_waiver_reason_required": "Bitte einen Grund mit 3 bis 1000 Zeichen angeben.",
  "api_billing_rebilling_waiver_nothing_to_waive":
    "Für diese Lieferantenrechnung ist nichts mehr offen, das weiterberechnet werden könnte.",
  "api_billing_rebilling_waiver_not_possible":
    "Nur eine aktive Lieferantenrechnung eines Patienten kann von der Weiterberechnung ausgenommen werden.",
  "api_billing_rebilling_waiver_already_reversed": "Diese Ausnahme wurde bereits zurückgenommen.",
  "api_billing_rebilling_waiver_settlement_closed":
    "Die Abrechnung des Auftrags ist abgeschlossen; die Ausnahme bleibt bestehen.",
  "api_billing_credit_note_rebilled":
    "Eine spätere Rechnung berechnet diese Positionen erneut. Bitte zuerst diese Rechnung stornieren oder korrigieren.",
  // Invoices and correction documents name GMED's tax registration (QA D2-09).
  "api_billing_issuer_tax_registration_missing":
    "Ausstellung nicht möglich: Steuernummer und USt-IdNr. der GMED fehlen. Bitte in den Systemeinstellungen eintragen lassen; es wurde nichts gebucht.",
  "api_billing_invoice_bills_cancelled_service":
    "Der Entwurf enthält stornierte Leistungen ({cancelled_services_label}). Bitte den Entwurf stornieren und eine neue Rechnung erstellen.",
  "api_billing_invoice_total_negative":
    "Die Positionen ergeben einen negativen Betrag, und eine Rechnung unter null wird nicht erstellt. Entfernen Sie die Minusposition; wurde früher mehr abgerechnet als erbracht, erstatten Sie die Differenz per Gutschrift.",
  "api_billing_company_payment_exists":
    "GMED hat diese Lieferantenrechnung bereits ganz oder teilweise bezahlt. Stornieren Sie zuerst die gebuchten GMED-Zahlungen.",
  "api_billing_invoice_bills_above_actual_services":
    "Der Entwurf berechnet mehr, als tatsächlich erbracht wurde ({services_label}). Bitte den Entwurf stornieren und eine neue Rechnung erstellen.",
  "api_billing_advance_beside_final_invoice":
    "Dieses Angebot ist bereits mit einer Schlussrechnung abgerechnet. Bitte diesen Entwurf der Vorauszahlungsrechnung stornieren.",
  "api_billing_advance_over_billed_quote":
    "Die Vorauszahlung übersteigt den noch nicht abgerechneten Betrag des Angebots. Bitte die offenen Positionen wählen oder diesen Entwurf stornieren.",
  "api_billing_interim_over_open_advance":
    "Eine unbezahlte Vorauszahlungsrechnung fordert diesen Betrag bereits. Bitte weniger Positionen wählen oder die Vorauszahlung zuerst verbuchen.",
  "api_billing_quote_behind_actual_services":
    "Die erbrachten Leistungen übersteigen dieses Angebot ({services_label}). Bitte ein neues Angebot mit den tatsächlichen Mengen erstellen.",
  "api_billing_final_order_service_not_billable":
    "Eine Leistung außerhalb des Angebots ist bereits abgerechnet oder nicht mehr erbracht. Bitte die Daten aktualisieren.",
  "api_billing_interim_order_service_whole":
    "Eine Leistung außerhalb des Kostenvoranschlags wird in der Zwischenrechnung mit der ganzen erbrachten Menge berechnet.",
  "api_billing_order_service_quantity_above_delivered": "Die berechnete Menge übersteigt die erbrachte Menge.",
  "api_billing_order_service_not_patient_billable":
    "Die Leistung ist als „Erfasst, nicht berechnen“ vermerkt und wird nicht berechnet.",
  "api_billing_basket_outlay_cancel_in_basket":
    "Eine Kostenübernahme wird im Leistungskorb entfernt, zusammen mit ihrer Lieferantenrechnung.",
  "api_billing_concierge_service_not_ready":
    "Die Concierge-Leistung „{service_label}“ ist nicht (mehr) abrechnungsbereit. Bitte die Daten aktualisieren.",
  "api_billing_concierge_service_without_price":
    "Die Concierge-Leistung „{service_label}“ hat keinen Verkaufspreis. Bitte den Preis in der Leistung erfassen.",
  "api_billing_concierge_service_already_invoiced":
    "Die Concierge-Leistung „{service_label}“ wird bereits von einer anderen Rechnung berechnet.",
  "api_billing_concierge_service_other_order":
    "Die Concierge-Leistung „{service_label}“ gehört zu einem anderen Auftrag. Bitte ihren Auftrag wählen.",
  "api_billing_concierge_service_other_currency":
    "Die Concierge-Leistung „{service_label}“ ist in einer anderen Währung bepreist.",
  "api_billing_concierge_service_no_tax_profile":
    "Kein aktives Standard-Steuerprofil: die MwSt. der Concierge-Leistung ist unbekannt. Bitte in den Steuerprofilen festlegen.",
  "api_billing_invoice_bills_changed_concierge_service":
    "Eine Concierge-Leistung des Entwurfs hat sich seit dem Entwurf geändert ({services_label}). Bitte den Entwurf stornieren und eine neue Rechnung erstellen.",
  "api_billing_concierge_service_billed_by_receipt":
    "Die Concierge-Leistung „{service_label}“ ist bereits als Beleg berechnet.",
  "api_billing_concierge_service_with_its_receipt":
    "Bitte die Concierge-Leistung „{service_label}“ oder ihren Beleg wählen, nicht beides.",
  "api_billing_concierge_receipt_service_billed":
    "Die Concierge-Leistung dieses Belegs ist bereits zum Verkaufspreis berechnet.",
  "api_billing_invoice_bills_concierge_service_twice":
    "Eine Concierge-Leistung ist bereits auf dem anderen Weg berechnet (Verkaufspreis oder Beleg).",
  "api_billing_advance_rest_already_closed": "Die Anzahlungsrechnung hat keinen offenen Rest mehr.",
  "api_billing_advance_not_settled_by_final_invoice":
    "Noch keine ausgestellte Schlussrechnung rechnet diese Anzahlung ab.",
} as const satisfies Record<string, string>;

export const billingUiRu = {
  "api_billing_internal_note_too_long": "Внутренняя заметка — не более 4000 символов.",
  "api_billing_rebilling_waiver_reason_required": "Укажите причину от 3 до 1000 символов.",
  "api_billing_rebilling_waiver_nothing_to_waive":
    "По этому счёту поставщика не осталось суммы для перевыставления.",
  "api_billing_rebilling_waiver_not_possible":
    "Не перевыставлять можно только действующий счёт поставщика пациента.",
  "api_billing_rebilling_waiver_already_reversed": "Это решение уже отменено.",
  "api_billing_rebilling_waiver_settlement_closed":
    "Расчёт по заказу закрыт, решение остаётся в силе.",
  "api_billing_credit_note_rebilled":
    "Эти позиции уже выставлены более поздним счётом. Сначала отмените или исправьте его.",
  "api_billing_issuer_tax_registration_missing":
    "Выпуск невозможен: не указаны Steuernummer и USt-IdNr. GMED. Их нужно заполнить в «Системных настройках»; ничего не проведено.",
  "api_billing_invoice_bills_cancelled_service":
    "В черновике есть отменённые услуги ({cancelled_services_label}). Отмените черновик и создайте новый счёт.",
  "api_billing_invoice_total_negative":
    "Сумма позиций отрицательная, а счёт с суммой ниже нуля не создаётся. Уберите позицию с минусом; если раньше выставлено больше, чем оказано, верните разницу кредит-нотой.",
  "api_billing_company_payment_exists":
    "GMED уже оплатил этот счёт поставщика полностью или частично. Сначала отмените проведённые оплаты GMED.",
  "api_billing_invoice_bills_above_actual_services":
    "Черновик выставляет больше, чем фактически оказано ({services_label}). Отмените черновик и создайте новый счёт.",
  "api_billing_advance_beside_final_invoice":
    "По этому предложению уже есть финальный счёт. Отмените этот черновик счёта на предоплату.",
  "api_billing_advance_over_billed_quote":
    "Предоплата больше суммы, ещё не выставленной по предложению. Выберите открытые позиции или отмените этот черновик.",
  "api_billing_interim_over_open_advance":
    "Неоплаченный счёт на предоплату уже требует эту сумму. Выберите меньше позиций или сначала проведите оплату предоплаты.",
  "api_billing_quote_behind_actual_services":
    "Оказанные услуги превышают это предложение ({services_label}). Создайте новое предложение с фактическими количествами.",
  "api_billing_final_order_service_not_billable":
    "Услуга вне сметы уже выставлена или больше не оказана. Обновите данные.",
  "api_billing_interim_order_service_whole":
    "Услуга вне сметы идёт в промежуточный счёт целиком, всем выполненным количеством.",
  "api_billing_order_service_quantity_above_delivered": "Количество в счёте больше выполненного.",
  "api_billing_order_service_not_patient_billable":
    "Услуга отмечена «Учтено, не выставлять» и в счёт не идёт.",
  "api_billing_basket_outlay_cancel_in_basket":
    "Возмещение расходов удаляется в корзине заказа, вместе со счётом поставщика.",
  "api_billing_concierge_service_not_ready":
    "Услуга Concierge «{service_label}» не готова (уже не готова) к выставлению счёта. Обновите данные.",
  "api_billing_concierge_service_without_price":
    "У услуги Concierge «{service_label}» нет цены продажи. Укажите цену в услуге.",
  "api_billing_concierge_service_already_invoiced":
    "Услуга Concierge «{service_label}» уже выставлена другим счётом.",
  "api_billing_concierge_service_other_order":
    "Услуга Concierge «{service_label}» относится к другому заказу. Выберите её заказ.",
  "api_billing_concierge_service_other_currency":
    "Цена услуги Concierge «{service_label}» указана в другой валюте.",
  "api_billing_concierge_service_no_tax_profile":
    "Нет активного налогового профиля по умолчанию: НДС услуги Concierge неизвестен. Задайте его в налоговых профилях.",
  "api_billing_invoice_bills_changed_concierge_service":
    "Услуга Concierge в черновике изменилась после его создания ({services_label}). Отмените черновик и создайте новый счёт.",
  "api_billing_concierge_service_billed_by_receipt":
    "Услуга Concierge «{service_label}» уже выставлена как расход по чеку.",
  "api_billing_concierge_service_with_its_receipt":
    "Выберите услугу Concierge «{service_label}» или её чек, не оба.",
  "api_billing_concierge_receipt_service_billed":
    "Услуга Concierge этого чека уже выставлена по цене продажи.",
  "api_billing_invoice_bills_concierge_service_twice":
    "Услуга Concierge уже выставлена другим способом (по цене продажи или по чеку).",
  "api_billing_advance_rest_already_closed": "У авансового счёта больше нет открытого остатка.",
  "api_billing_advance_not_settled_by_final_invoice": "Этот аванс ещё не закрыт выпущенным финальным счётом.",
} as const satisfies Record<keyof typeof billingUiDe, string>;
