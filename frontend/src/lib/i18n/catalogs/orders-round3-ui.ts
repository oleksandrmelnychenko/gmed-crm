/**
 * Texts of the QA round-3 fixes for orders, appointments and concierge
 * services (group C, 2026-10-12). Merged into `uiText`; every key exists in
 * German and Russian.
 */
export const ordersRound3UiDe = {
  // The client's signature covers the signed terms (QA C3-01, lib/order-api-errors.ts)
  "api_orders_signed_terms_change": "Der Kunde hat den Auftrag über {signed_total_label} unterschrieben. Mit dieser Änderung beträgt der Auftrag {new_total_label}. Die Unterschrift des Kunden und die Bestätigung durch GMED werden zurückgesetzt: Der Kunde muss eine neue Fassung des Einzelauftrags unterschreiben (QES oder Scan). Änderung speichern?",
  // Equal totals: the confirmation says what changes (QA 2026-11-01, R3-4)
  "api_orders_signed_terms_change_same_total": "Der Kunde hat den Auftrag über {signed_total_label} unterschrieben; die Auftragssumme bleibt gleich. Geändert wird: {changes}. Die Unterschrift des Kunden und die Bestätigung durch GMED werden zurückgesetzt: Der Kunde muss eine neue Fassung des Einzelauftrags unterschreiben (QES oder Scan). Änderung speichern?",
  "orders_signed_terms_changes_line": "Geändert wird: {changes}.",
  // A kept signature is refused before execution (QA 2026-12-08, T1-06)
  "api_orders_keep_signature_phase": "Ohne Zurücksetzen der Unterschrift kann eine Leistung erst in der Phase Durchführung oder Abschluss hinzugefügt werden. Setzen Sie die Unterschrift zurück oder brechen Sie ab.",
  "orders_signed_terms_changed_prepayment": "Vorauszahlung {from} → {to}",
  "orders_signed_terms_changed_services": "Leistungen",
  "orders_signed_terms_changed_period": "Programmzeitraum",
  "orders_signed_terms_changed_purpose": "Auftragszweck",
  "orders_signed_terms_changed_contract": "Rahmenvertrag",
  "api_orders_document_outdated": "Der Auftrag wurde nach dem Erstellen dieses Dokuments geändert: Es zeigt alte Leistungen oder einen alten Zeitraum. Erstellen Sie eine neue Fassung des Einzelauftrags und lassen Sie diese unterschreiben.",
  // The estimate PDF predates the last change of the amounts or of the prepayment terms (QA 2026-10-25)
  "api_translation_aml_paper_not_assignable": "Ein AML-Dokument wird keinem Dolmetscher zugewiesen. Es kann nur ausdrücklich freigegeben werden.",
  "api_orders_estimate_outdated": "Der Kostenvoranschlag ist veraltet: Beträge oder Vorauszahlung wurden nach dem Erstellen geändert. Erstellen Sie eine neue Fassung des Kostenvoranschlags.",
  "api_orders_framework_outdated": "Der Rahmenvertrag nennt einen anderen Auftraggeber: Der Auftraggeber wurde nach dem Erstellen geändert. Erstellen Sie eine neue Fassung und lassen Sie diese unterschreiben.",
  "orders_signed_terms_change_cancelled": "Änderung nicht gespeichert: Die Unterschrift des Kunden bleibt bestehen.",
  "orders_client_signature_changes_await": "Änderungen warten auf die Unterschrift des Kunden: Unterschrieben ist die Fassung über {signed_total} vom {signed_at}. Erstellen Sie eine neue Fassung des Einzelauftrags und lassen Sie sie unterschreiben (QES oder Scan).",
  "orders_client_signature_signed_total_actuals": "Vom Kunden unterschrieben: {signed_total} · Auftrag aktuell: {current_total} · davon erbracht: {delivered_total}",
  // Appointment → Koordination → package follow-up counter (QA C3-08)
  "appointments_package_items_count_one": "{count} Paketelement",
  "appointments_package_items_count_few": "{count} Paketelemente",
  "appointments_package_items_count_many": "{count} Paketelemente",
  "appointments_package_items_count_other": "{count} Paketelemente",
  // A checklist change refused for the role (QA F-C10): never the raw server text
  "orders_checklist_action_forbidden": "Für Ihre Rolle ist diese Aktion nicht freigegeben.",
} as const satisfies Record<string, string>;

export const ordersRound3UiRu = {
  "api_orders_signed_terms_change": "Клиент подписал заказ на {signed_total_label}. С этим изменением сумма заказа — {new_total_label}. Подпись клиента и подтверждение GMED будут сброшены: клиенту нужно подписать новую версию документа заказа (QES или скан). Сохранить изменение?",
  "api_orders_signed_terms_change_same_total": "Клиент подписал заказ на {signed_total_label}; сумма заказа не меняется. Изменится: {changes}. Подпись клиента и подтверждение GMED будут сброшены: клиенту нужно подписать новую версию документа заказа (QES или скан). Сохранить изменение?",
  "orders_signed_terms_changes_line": "Изменится: {changes}.",
  "api_orders_keep_signature_phase": "Без сброса подписи услугу можно добавить только на этапе «Исполнение» или «Закрытие». Сбросьте подпись или отмените.",
  "orders_signed_terms_changed_prepayment": "предоплата {from} → {to}",
  "orders_signed_terms_changed_services": "услуги",
  "orders_signed_terms_changed_period": "период программы",
  "orders_signed_terms_changed_purpose": "цель заказа",
  "orders_signed_terms_changed_contract": "рамочный договор",
  "api_orders_document_outdated": "Заказ изменён после создания этого документа: в нём старые услуги или период. Создайте новую версию документа заказа и подпишите её.",
  "api_translation_aml_paper_not_assignable": "AML-документ не назначается переводчику. Его можно только явно открыть ему.",
  "api_orders_estimate_outdated": "Смета устарела: суммы или предоплата изменились после её создания. Создайте новую версию сметы.",
  "api_orders_framework_outdated": "Рамочный договор называет другого заказчика: заказчик изменился после его создания. Создайте новую версию и подпишите её.",
  "orders_signed_terms_change_cancelled": "Изменение не сохранено: подпись клиента сохранена.",
  "orders_client_signature_changes_await": "Изменения ждут подписи клиента: подписана версия на {signed_total} от {signed_at}. Создайте новую версию документа заказа и получите подпись (QES или скан).",
  "orders_client_signature_signed_total_actuals": "Подписано клиентом: {signed_total} · сейчас по заказу: {current_total} · из них оказано: {delivered_total}",
  "appointments_package_items_count_one": "{count} пункт пакета",
  "appointments_package_items_count_few": "{count} пункта пакета",
  "appointments_package_items_count_many": "{count} пунктов пакета",
  "appointments_package_items_count_other": "{count} пункта пакета",
  "orders_checklist_action_forbidden": "Для вашей роли это действие недоступно.",
} as const satisfies Record<keyof typeof ordersRound3UiDe, string>;
