import { existingParentPatientFromError } from "./parent-profile-reuse";
import type { Lead, LeadDetail } from "@/lib/api/types";
import { isLocalizedApiError } from "@/lib/api";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import {
  formatEnumLabelFromKeys,
  getLang,
  t as translateCatalog,
  type TranslationKey,
  type Translations,
  useLanguageBound,
} from "@/lib/i18n";
import { actorRole, hasCapability, type Actor } from "@/lib/permissions";
import { nameNeedsLatinSpelling } from "@/pages/patient-lead/name-transliteration";

import type {
  FailedLeadResolutionForm,
  LeadConversionGate,
  LeadFilters,
  LeadForm,
  LeadGateForm,
  LeadPermissions,
} from "./types";
import { portalEmailOwnerFromError, portalEmailOwnerLabel } from "./lead-portal-access";

type LeadErrorTranslator = (ru: string, de: string) => string;
type LeadErrorTranslation = readonly [ru: string, de: string];

const LEAD_ERROR_MESSAGES: Record<string, LeadErrorTranslation> = {
  // Issuing or revoking a parent's access after the conversion (H6).
  "the lead is converted; manage the access on the patient record": [
    "Обращение уже переведено в пациента: доступ родителей настраивается в карточке пациента",
    "Die Anfrage ist bereits in einen Patienten übernommen: Den Zugang der Eltern verwalten Sie in der Patientenakte",
  ],
  "a valid email is required": [
    "Укажите корректную электронную почту — это логин пациента в портале",
    "Gültige E-Mail-Adresse angeben – sie ist der Login des Patienten im Portal",
  ],
  "a valid email is required: it is the patient's login": [
    "Укажите корректную электронную почту — это логин пациента в портале",
    "Gültige E-Mail-Adresse angeben – sie ist der Login des Patienten im Portal",
  ],
  "the lead needs a valid email before patient access can be issued": [
    "Сначала укажите у лида корректную электронную почту",
    "Zuerst eine gültige E-Mail-Adresse beim Lead hinterlegen",
  ],
  "a minor gets no own login; the parents use their account": [
    "У несовершеннолетнего нет собственного доступа — данные вносят родители через свой аккаунт",
    "Minderjährige erhalten keinen eigenen Zugang – die Eltern nutzen ihr Konto",
  ],
  "only the ceo or a patient manager can issue patient access": [
    "Доступ пациенту выдают только CEO или менеджер пациентов",
    "Den Patientenzugang vergeben nur CEO oder Patientenmanager",
  ],
  "the patient account is deactivated": [
    "Доступ пациента отключён",
    "Der Patientenzugang ist deaktiviert",
  ],
  "lead is not selected": ["Обращение не выбрано", "Kein Lead ausgewählt"],
  "lead could not be saved": ["Не удалось сохранить обращение", "Lead konnte nicht gespeichert werden"],
  "lead not found": ["Лид больше не найден", "Der Lead wurde nicht gefunden"],
  "referrer patient not found": [
    "Рекомендовавший клиент больше не существует. Выберите другого клиента",
    "Der empfehlende Kunde existiert nicht mehr. Bitte einen anderen Kunden wählen",
  ],
  // The quick "Convert" action cannot create a patient-first lead's patient; the
  // intake wizard does that on its last step. A generic 409 ("data changed")
  // sent staff into a reload loop.
  "patient-first lead requires a prospect patient before conversion": [
    "Этого лида нужно оформить через «Обработать»: пациент создаётся на последнем шаге мастера",
    "Diesen Lead über „Bearbeiten“ abschließen: der Patient wird im letzten Schritt des Assistenten angelegt",
  ],
  // A converted lead is closed for intake work; reloading the page cannot help.
  "converted lead must use its patient context": [
    "Лид уже конвертирован в пациента. Создавайте и меняйте документы в карточке пациента или заказа",
    "Der Lead wurde bereits in einen Patienten umgewandelt. Dokumente bitte in der Patienten- oder Auftragskarte erstellen und ändern",
  ],
  "case not found": ["Медицинское дело больше не найдено", "Der medizinische Fall wurde nicht gefunden"],
  "document not found": ["Документ больше не найден", "Das Dokument wurde nicht gefunden"],
  "attachment not found": ["Файл больше не найден", "Die Datei wurde nicht gefunden"],
  "order not found": ["Заказ больше не найден", "Der Auftrag wurde nicht gefunden"],
  "quote not found": ["Смета больше не найдена", "Der Kostenvoranschlag wurde nicht gefunden"],
  "framework contract not found": ["Договор больше не найден", "Der Vertrag wurde nicht gefunden"],
  "name required": ["Укажите имя и фамилию", "Vor- und Nachname angeben"],
  "failure reason is required": ["Укажите причину архивации", "Grund für die Archivierung angeben"],
  // Closing a lead withdraws its order; an order with invoices needs a decision first.
  "the lead's order already has invoices; settle or cancel the order in the order card before closing the lead": [
    "По заказу лида уже есть счета. Сначала урегулируйте или отмените заказ в его карточке, затем закройте лид",
    "Zum Auftrag des Leads gibt es bereits Rechnungen. Klären oder stornieren Sie zuerst den Auftrag in der Auftragskarte und schließen Sie dann den Lead",
  ],
  "medical lead fields require medical access": [
    "Медицинские данные обращения может менять только сотрудник с медицинским доступом",
    "Medizinische Angaben der Anfrage darf nur ändern, wer medizinischen Zugriff hat",
  ],
  "audit reason is required": ["Укажите причину удаления", "Grund für die Löschung angeben"],
  "insufficient permissions": ["Недостаточно прав для этого действия", "Keine Berechtigung für diese Aktion"],
  "lead already converted": ["Пациент по этому лиду уже создан", "Für diesen Lead wurde bereits ein Patient angelegt"],
  "lead is already converted": ["Пациент по этому лиду уже создан", "Für diesen Lead wurde bereits ein Patient angelegt"],
  "no order services available for quote": ["Добавьте хотя бы одну услугу", "Mindestens eine Leistung hinzufügen"],
  "select medical work types before creating the preliminary cost calculation": [
    "Сначала выберите медицинские виды работ на этапе «Оформление заказа». Услуги агентства в предварительный расчёт не входят",
    "Wählen Sie zuerst im Schritt „Auftragserfassung“ die medizinischen Leistungsarten aus. Agenturleistungen gehören nicht in die vorläufige Kostenkalkulation",
  ],
  "failed to create quote": ["Не удалось создать смету", "Kostenvoranschlag konnte nicht erstellt werden"],
  "case intake is incomplete": ["Заполните причину обращения и анамнез", "Anliegen und Anamnese vollständig ausfüllen"],
  "failed to import attachments": ["Не удалось импортировать файлы лида", "Lead-Dateien konnten nicht importiert werden"],
  "compliance becomes signed only through a signed dsgvo document": [
    "«Подписано» ставится только после подписания документа DSGVO",
    "„Unterzeichnet“ wird nur durch ein unterschriebenes DSGVO-Dokument gesetzt",
  ],
  "invalid compliance_status": ["Выберите корректный статус согласий", "Gültigen Einwilligungsstatus auswählen"],
  "invalid legal_sex": ["Выберите пол по документам", "Geschlecht laut Ausweisdokument auswählen"],
  "invalid date_of_birth (yyyy-mm-dd)": ["Укажите корректную дату рождения", "Gültiges Geburtsdatum angeben"],
  "date_of_birth cannot be in the future": ["Дата рождения не может быть в будущем", "Das Geburtsdatum darf nicht in der Zukunft liegen"],
  "date_of_birth is too early": ["Дата рождения не может быть раньше 01.01.1900", "Das Geburtsdatum darf nicht vor dem 01.01.1900 liegen"],
  "invalid email": ["Введите корректный адрес электронной почты", "Gültige E-Mail-Adresse eingeben"],
  "invalid phone": ["Введите корректный номер телефона (не менее 6 цифр)", "Gültige Telefonnummer eingeben (mindestens 6 Ziffern)"],
  "invalid trusted contact email": ["Проверьте электронную почту контакта", "E-Mail-Adresse des Kontakts prüfen"],
  "trusted contact birth_date is not plausible": [
    "Дата рождения контакта не может быть в будущем или раньше 01.01.1900",
    "Das Geburtsdatum des Kontakts darf nicht in der Zukunft oder vor dem 01.01.1900 liegen",
  ],
  "email is already used by another person": ["Этот адрес электронной почты уже используется другим человеком: найдите его заявку или карточку через поиск по этому адресу", "Diese E-Mail-Adresse wird bereits von einer anderen Person verwendet: Anfrage oder Patientenakte über die Suche nach dieser Adresse finden"],
  "phone is already used by another person": ["Этот номер телефона уже используется другим человеком: найдите его заявку или карточку через поиск по этому номеру", "Diese Telefonnummer wird bereits von einer anderen Person verwendet: Anfrage oder Patientenakte über die Suche nach dieser Nummer finden"],
  "invalid primary_language": ["Выберите язык из списка", "Sprache aus der Liste auswählen"],
  "first_name cannot be empty": ["Укажите имя", "Vorname angeben"],
  "last_name cannot be empty": ["Укажите фамилию", "Nachname angeben"],
  "requested_specialties must be a json array": ["Не удалось сохранить специализации", "Fachrichtungen konnten nicht gespeichert werden"],
  "wizard_state must be a json object": ["Не удалось сохранить данные мастера", "Wizard-Daten konnten nicht gespeichert werden"],
  "date_to cannot be earlier than date_from": ["Дата окончания программы не может быть раньше даты начала", "Das Programmende darf nicht vor dem Programmbeginn liegen"],
  "prepayment_due_at must be an ISO date and time with timezone": ["Укажите корректную дату и время предоплаты", "Gültiges Datum und Uhrzeit für die Vorauszahlung angeben"],
};

const VALIDATION_FIELD_LABELS: Record<string, LeadErrorTranslation> = {
  prepayment_amount: ["Сумма необходимой предоплаты", "Erforderlicher Vorauszahlungsbetrag"],
  prepayment_due_at: ["Срок предоплаты", "Vorauszahlungsfrist"],
  paid_amount: ["Полученная предоплата", "Erhaltener Vorauszahlungsbetrag"],
  total_estimated: ["Итоговая сумма заказа", "Geschätzter Gesamtbetrag des Auftrags"],
  unit_price: ["Цена за единицу", "Einzelpreis"],
  line_item_unit_price: ["Цена позиции", "Positionspreis"],
  service_unit_price: ["Цена услуги", "Leistungspreis"],
  quantity: ["Количество", "Menge"],
  line_item_quantity: ["Количество позиции", "Positionsmenge"],
  service_quantity: ["Количество услуги", "Leistungsmenge"],
  vat_rate: ["Ставка НДС", "Mehrwertsteuersatz"],
  service_vat_rate: ["Ставка НДС услуги", "Mehrwertsteuersatz der Leistung"],
  delta_amount: ["Сумма изменения", "Änderungsbetrag"],
  allocation_amount: ["Сумма распределения", "Zuordnungsbetrag"],
  service_key: ["Код услуги", "Leistungsschlüssel"],
  service_name: ["Название услуги", "Leistungsname"],
  service_description: ["Описание услуги", "Leistungsbeschreibung"],
  line_item_description: ["Описание позиции", "Positionsbeschreibung"],
  valid_from: ["Дата начала действия", "Gültig ab"],
  valid_to: ["Дата окончания действия", "Gültig bis"],
  date_from: ["Дата начала", "Startdatum"],
  date_to: ["Дата окончания", "Enddatum"],
};

function validationFieldLabel(subject: string, tx: LeadErrorTranslator) {
  const normalized = subject
    .trim()
    .toLocaleLowerCase("en-US")
    .replace(/[-\s]+/g, "_")
    .replace(/^the_/, "");
  const translation = VALIDATION_FIELD_LABELS[normalized];
  return translation ? tx(translation[0], translation[1]) : "";
}

function localizedFieldValidationMessage(
  message: string,
  tx: LeadErrorTranslator,
) {
  const rules: Array<readonly [pattern: RegExp, instruction: LeadErrorTranslation]> = [
    [/^(.+?) must be (?:a )?(?:valid )?non-negative (?:decimal|number)$/i, ["укажите число не меньше нуля", "eine Zahl größer oder gleich null eingeben"]],
    [/^(.+?) (?:must be non-negative|cannot be negative|amounts cannot be negative)$/i, ["укажите число не меньше нуля", "eine Zahl größer oder gleich null eingeben"]],
    [/^(.+?) (?:must be (?:a )?positive (?:decimal|number)|must be greater than zero)$/i, ["укажите число больше нуля", "eine Zahl größer als null eingeben"]],
    [/^(.+?) must be (?:a )?(?:valid )?(?:decimal|number|amount|finite amount)$/i, ["укажите корректное число", "eine gültige Zahl eingeben"]],
    [/^(.+?) must be between 0 and 100$/i, ["укажите значение от 0 до 100", "einen Wert zwischen 0 und 100 eingeben"]],
    [/^(.+?) (?:is required|cannot be empty|is missing)$/i, ["заполните обязательное поле", "Pflichtfeld ausfüllen"]],
  ];

  for (const [pattern, instruction] of rules) {
    const match = message.match(pattern);
    if (!match) continue;
    const label = validationFieldLabel(match[1] ?? "", tx);
    const localizedInstruction = tx(instruction[0], instruction[1]);
    return label ? `${label}: ${localizedInstruction}` : localizedInstruction;
  }
  return null;
}

const LEAD_ERROR_PATTERNS: Array<readonly [pattern: RegExp, translation: LeadErrorTranslation]> = [
  [/(?:payload|file|request body).*(?:too large|exceeds)|413\b/i, ["Файл слишком большой. Максимальный размер — 25 МБ", "Die Datei ist zu groß. Maximal sind 25 MB erlaubt"]],
  [/(?:networkerror|failed to fetch|network request|connection (?:failed|refused))/i, ["Нет соединения с сервером. Проверьте интернет и повторите попытку", "Keine Verbindung zum Server. Internetverbindung prüfen und erneut versuchen"]],
  [/(?:timed? out|timeout|aborterror)/i, ["Сервер не ответил вовремя. Повторите попытку", "Der Server hat nicht rechtzeitig geantwortet. Bitte erneut versuchen"]],
  [/(?:insufficient permissions|forbidden|not authorized|unauthori[sz]ed)/i, ["Недостаточно прав для этого действия", "Keine Berechtigung für diese Aktion"]],
  [/(?:lead|case|document|attachment|file|order|quote|contract|patient).*not found/i, ["Запись больше не найдена. Обновите данные", "Der Eintrag wurde nicht gefunden. Daten aktualisieren"]],
  [/already converted/i, ["Пациент по этому лиду уже создан", "Für diesen Lead wurde bereits ein Patient angelegt"]],
  [/(?:case|intake).*(?:incomplete|missing)/i, ["Укажите причину обращения", "Anliegen angeben"]],
  [/(?:anamn(?:esis|ese)).*(?:incomplete|missing)/i, ["Заполните анамнез", "Anamnese ausfüllen"]],
  [/(?:required|cannot be empty|is missing|must be (?:provided|set))/i, ["Заполните обязательные данные", "Pflichtangaben vervollständigen"]],
  [/(?:invalid|must be a json|must be between|out of range)/i, ["Проверьте введённые данные", "Eingegebene Daten prüfen"]],
  [/failed to (?:load|fetch|download|read)/i, ["Не удалось загрузить данные", "Daten konnten nicht geladen werden"]],
  [/failed to (?:save|update|store|create|complete|resolve|upload|delete|import)/i, ["Не удалось выполнить действие. Повторите попытку", "Aktion konnte nicht abgeschlossen werden. Bitte erneut versuchen"]],
];

const LIKELY_ENGLISH_ERROR = /\b(?:failed|failure|invalid|missing|required|not found|cannot|could not|already|insufficient|unauthori[sz]ed|forbidden|request|network|timeout|error|must be|too large|unable)\b/i;

function leadErrorStatus(error: unknown) {
  if (!error || typeof error !== "object" || !("status" in error)) return null;
  const status = (error as { status?: unknown }).status;
  return typeof status === "number" ? status : null;
}

function leadErrorBody(error: unknown): Record<string, unknown> | null {
  if (!error || typeof error !== "object" || !("body" in error)) return null;
  const body = (error as { body?: unknown }).body;
  return body && typeof body === "object" && !Array.isArray(body)
    ? body as Record<string, unknown>
    : null;
}

export function leadErrorBlockingReasons(error: unknown) {
  const body = leadErrorBody(error);
  if (!body) return [];

  const readiness = body.readiness && typeof body.readiness === "object" && !Array.isArray(body.readiness)
    ? body.readiness as Record<string, unknown>
    : null;
  const candidates = [
    body.blocking_reasons,
    readiness?.blocking_reasons,
    readiness?.qualification_reasons,
    Array.isArray(body.blocking_fields)
      ? body.blocking_fields
      : null,
  ];

  for (const candidate of candidates) {
    if (!Array.isArray(candidate)) continue;
    return Array.from(new Set(candidate.flatMap((reason) => (
      typeof reason === "string" && reason.trim() ? [reason.trim()] : []
    ))));
  }
  return [];
}

/**
 * The field a 422 of the lead create/update names (`field` in the body,
 * `crates/server/src/routes/leads.rs` `field_err`), so the wizard shows the
 * refusal at that field and not only in the footer (QA 2026-10-22).
 */
export function leadServerFieldError(error: unknown): string | null {
  if (leadErrorStatus(error) !== 422) return null;
  const field = leadErrorBody(error)?.field;
  return typeof field === "string" && field.trim() ? field.trim() : null;
}

/**
 * The trusted contact a 422 refuses (`field: "trusted_contacts"` with the
 * `contact_id` and the `contact_field` of the entry, leads.rs), so the wizard
 * shows the message at that contact.
 */
export function leadServerContactError(error: unknown): { contactId: string; field: string } | null {
  if (leadErrorStatus(error) !== 422) return null;
  const body = leadErrorBody(error);
  const contactId = typeof body?.contact_id === "string" ? body.contact_id.trim() : "";
  if (!contactId) return null;
  return { contactId, field: typeof body?.contact_field === "string" ? body.contact_field : "" };
}

/** The server's code of an error body (`error` or `code`), or the ApiRequestError code. */
export function leadErrorCode(error: unknown): string | null {
  const body = leadErrorBody(error);
  const candidates = [body?.error, body?.code, (error as { code?: unknown } | null)?.code];
  const code = candidates.find((value): value is string => typeof value === "string" && value.trim() !== "");
  return code ?? null;
}

/** 409 `lead_converted`: the lead has its patient; its data are edited in the patient card. */
export function isLeadConvertedError(error: unknown): boolean {
  return leadErrorStatus(error) === 409 && leadErrorCode(error) === "lead_converted";
}

/** 422 `trusted_contact_name_invalid` (contact_field "name"): the cabinet's passport-name rule. */
export function isTrustedContactNameInvalidError(error: unknown): boolean {
  return leadErrorStatus(error) === 422 && leadErrorCode(error) === "trusted_contact_name_invalid";
}

/** The passport-name rule of the lead cabinet, in the wizard's words. */
export function passportNameRuleText(tx: LeadErrorTranslator): string {
  return tx("Только латинские буквы, как в загранпаспорте.", "Nur lateinische Buchstaben wie im Reisepass.");
}

/**
 * The lead's own name under the cabinet's rule (QA T9-13, T6-19): Latin
 * letters as in the passport, as for a parent. Only a new or changed value is
 * checked, so a stored name does not hold the rest of the step.
 */
export function leadPassportNameError(
  value: string,
  stored: string | null | undefined,
  tx: LeadErrorTranslator,
): string | null {
  const oneLine = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
  const next = oneLine(value);
  if (!next || next === oneLine(stored)) return null;
  return nameNeedsLatinSpelling(next) ? passportNameRuleText(tx) : null;
}

/**
 * 409 `use_patient_access` (lead_portal_guardians.rs): the parent's login is
 * also the parent's own patient login, so its password is reset in the
 * parent's own request (QA 2026-10-25, M F-3). The body names that request
 * (`own_lead_id`) or the parent's patient record (`patient_id`), either
 * nullable: `target` says which one `href` opens — the request in the
 * wizard («Открыть его заявку») before the patient card («Открыть пациента»);
 * with neither, only the message.
 */
export function guardianOwnLoginError(
  error: unknown,
): { href: string; target: "lead" | "patient" } | { href: null; target: null } | null {
  const body = leadErrorBody(error);
  // The server sends the code in `code` beside `error: "Conflict"`.
  const isOwnLogin = body?.code === "use_patient_access" || leadErrorCode(error) === "use_patient_access";
  if (leadErrorStatus(error) !== 409 || !isOwnLogin) return null;
  const text = (value: unknown) => (typeof value === "string" && value.trim() ? value.trim() : null);
  const leadId = text(body?.own_lead_id);
  if (leadId) return { href: `/leads?lead=${encodeURIComponent(leadId)}&view=wizard`, target: "lead" };
  const patientId = text(body?.patient_id);
  if (patientId) return { href: `/patients/${encodeURIComponent(patientId)}`, target: "patient" };
  return { href: null, target: null };
}

/**
 * The 422 of a representative key sent with a trusted contact (`contact_field`
 * citizenships / birth_place / birth_country; F-11), in words; null otherwise.
 */
export function representativeDetailErrorText(error: unknown, tx: LeadErrorTranslator): string | null {
  const contact = leadServerContactError(error);
  if (!contact || !["citizenships", "birth_place", "birth_country"].includes(contact.field)) return null;
  if (leadErrorCode(error) === "trusted_contact_not_representative") {
    return tx(
      "Гражданство и данные о рождении указываются только для родителя, опекуна или представителя",
      "Staatsangehörigkeit und Geburtsangaben gibt es nur für Eltern, Vormund oder Vertretung",
    );
  }
  switch (contact.field) {
    case "citizenships":
      return tx("Проверьте гражданство: выберите страны из списка (не больше 5)", "Staatsangehörigkeit prüfen: Länder aus der Liste wählen (höchstens 5)");
    case "birth_place":
      return tx("Проверьте место рождения", "Geburtsort prüfen");
    default:
      return tx("Выберите страну рождения из списка", "Geburtsland aus der Liste wählen");
  }
}

export function leadErrorMessage(
  error: unknown,
  tx: LeadErrorTranslator,
  localizedFallback = "",
) {
  const fallback = localizedFallback.trim() || tx(
    "Не удалось выполнить действие. Повторите попытку",
    "Aktion konnte nicht abgeschlossen werden. Bitte erneut versuchen",
  );
  // The lead has its patient: nothing is edited here any more.
  if (isLeadConvertedError(error)) return tx("Пациент по этому лиду уже создан", "Für diesen Lead wurde bereits ein Patient angelegt");
  // The same rule as the cabinet's, so staff read the same words (QA 2026-10-25).
  if (isTrustedContactNameInvalidError(error)) return passportNameRuleText(tx);
  // A representative's citizenships / birth data sent with a contact (F-11):
  // the 422 names the contact and the key, shown at that contact.
  const representativeDetail = representativeDetailErrorText(error, tx);
  if (representativeDetail) return representativeDetail;
    // 422 `payer_not_identified` of the conversion (readiness check `payer_identified`).
  // The gate answers `error` "Unprocessable Entity" with the reason in `code`.
  if (leadErrorBody(error)?.code === "payer_not_identified" || leadErrorCode(error) === "payer_not_identified") {
    return tx(
      "Заполните анкету плательщика по ссылке или загрузите подписанную на бумаге Selbstauskunft и документ плательщика",
      "Fragebogen des Zahlers über den Link ausfüllen lassen oder die auf Papier unterschriebene Selbstauskunft und den Ausweis des Zahlers hochladen",
    );
  }
  // 422 of the conversion (readiness check `payer_document_data_entered`, qa-fix-117).
  const payerDocumentCode = leadErrorBody(error)?.code ?? leadErrorCode(error);
  if (payerDocumentCode === "payer_document_data_missing") {
    return tx(
      "Данные документа плательщика не внесены — внесите их в карточке «Документ плательщика»",
      "Ausweisdaten des Zahlers fehlen – im Feld „Ausweis des Zahlers“ erfassen",
    );
  }
  if (payerDocumentCode === "payer_document_expired") {
    return tx(
      "Документ плательщика просрочен — нужен действующий документ («Документ плательщика»)",
      "Ausweis des Zahlers abgelaufen – ein gültiger Ausweis ist nötig („Ausweis des Zahlers“)",
    );
  }
  if (guardianOwnLoginError(error)) {
    return tx(
      "У этого человека своя заявка — выдайте пароль в его заявке.",
      "Diese Person hat eine eigene Anfrage – das Passwort wird in ihrer Anfrage vergeben.",
    );
  }
  // Custody and parents' access (QA 2026-11-30, B-1/B-3).
  const custodyCode = leadErrorBody(error)?.code ?? leadErrorCode(error);
  if (custodyCode === "guardian_not_representing") {
    return tx("Этот родитель не представляет ребёнка — доступ не выдаётся.", "Dieser Elternteil vertritt das Kind nicht – kein Zugang.");
  }
  if (custodyCode === "custodian_not_a_parent") {
    return tx("Выберите одного из родителей ребёнка.", "Bitte einen Elternteil des Kindes wählen.");
  }
  // Owner 2026-11-30: «Один родитель» only once the parent who loses the
  // custody neither pays nor receives the invoices.
  if (custodyCode === "custody_change_payer_role") {
    const body = leadErrorBody(error);
    const name = typeof body?.contact_name === "string" ? body.contact_name.trim() : "";
    const pays = body?.role === "payer";
    const who = name ? ` (${name})` : "";
    return pays
      ? tx(
        `Родитель, который теряет опеку${who}, указан плательщиком — сначала укажите другого плательщика.`,
        `Der Elternteil, der das Sorgerecht verliert${who}, ist als Zahler angegeben – bitte zuerst einen anderen Zahler angeben.`,
      )
      : tx(
        `Родитель, который теряет опеку${who}, получает счета — сначала укажите другого получателя счёта.`,
        `Der Elternteil, der das Sorgerecht verliert${who}, erhält die Rechnungen – bitte zuerst einen anderen Rechnungsempfänger angeben.`,
      );
  }
  // A server code with its own translation (e.g. a prepayment above the order
  // total) says more than the generic "check your input".
  if (isLocalizedApiError(error) && error.message.trim()) return error.message.trim();
  // A staff upload of a file already on record (409 `duplicate_document`,
  // lead_portal_intake.rs): the server's English text reached the wizard
  // (QA 2026-10-24, B-5).
  if (leadErrorBody(error)?.error === "duplicate_document") {
    return tx("Этот файл уже загружен.", "Diese Datei ist bereits hochgeladen.");
  }
  // A new or changed address whose domain accepts no mail (422
  // `email_domain_no_mail`, field `email`; email_address.rs): the same words
  // as the client-side domain warning (B-1a).
  if (leadErrorBody(error)?.error === "email_domain_no_mail") {
    const body = leadErrorBody(error);
    const named = [body?.domain, body?.email]
      .find((value): value is string => typeof value === "string" && value.trim() !== "");
    const domain = named ? named.trim().slice(named.trim().lastIndexOf("@") + 1).toLowerCase() : "";
    return domain
      ? tx(`Домен «${domain}» не принимает почту — проверьте адрес`, `Die Domain „${domain}“ empfängt keine E-Mails – bitte Adresse prüfen`)
      : tx(
          "Домен этого адреса электронной почты не принимает почту — проверьте адрес",
          "Die Domain dieser E-Mail-Adresse empfängt keine E-Mails – bitte Adresse prüfen",
        );
  }
  const message = error instanceof Error
    ? error.message.trim()
    : error && typeof error === "object" && "message" in error && typeof (error as { message?: unknown }).message === "string"
      ? ((error as { message: string }).message).trim()
      : "";
  if (existingParentPatientFromError(error)) return tx(
    "У родителя уже есть карточка пациента. Откройте её, чтобы подключить существующий вход или создать повторное обращение. Если карточка недоступна, обратитесь к ответственному менеджеру.",
    "Für diesen Elternteil besteht bereits eine Patientenakte. Öffnen Sie diese, um den vorhandenen Zugang zu verknüpfen oder eine erneute Anfrage zu starten. Falls die Akte nicht verfügbar ist, wenden Sie sich an die zuständige Patientenbetreuung.",
  );
  const emailOwner = portalEmailOwnerFromError(error);
  if (emailOwner) {
    const lang = tx("ru", "de") === "de" ? "de" : "ru";
    return tx(
      `Этот адрес уже используется: ${portalEmailOwnerLabel(emailOwner, lang)}. Укажите другую электронную почту`,
      `Diese Adresse wird bereits verwendet: ${portalEmailOwnerLabel(emailOwner, lang)}. Bitte eine andere E-Mail-Adresse angeben`,
    );
  }
  const normalized = message.toLocaleLowerCase("en-US");
  if (normalized === "lead master data is incomplete for a prospect patient") {
    const labels: Record<string, string> = {
      first_name: tx("имя", "Vorname"),
      last_name: tx("фамилию", "Nachname"),
      date_of_birth: tx("дату рождения", "Geburtsdatum"),
      legal_sex: tx("пол согласно документам", "Geschlecht laut Ausweisdokument"),
    };
    const missing = leadErrorBody(error)?.missing;
    const fields = Array.isArray(missing) ? Array.from(new Set(missing))
      .flatMap((key) => typeof key === "string" && labels[key] ? [labels[key]] : []) : [];
    return fields.length ? tx(
      `На шаге «Данные клиента» заполните: ${fields.join(", ")}. После этого можно продолжить медицинскую часть.`,
      `Im Schritt „Personendaten“ ergänzen: ${fields.join(", ")}. Danach kann der medizinische Teil fortgesetzt werden.`,
    ) : tx(
      "Чтобы продолжить медицинскую часть, заполните имя, фамилию, дату рождения и пол согласно документам на шаге «Данные клиента».",
      "Um den medizinischen Teil fortzusetzen, Vorname, Nachname, Geburtsdatum und Geschlecht laut Ausweisdokument im Schritt „Personendaten“ ergänzen.",
    );
  }
  const exact = LEAD_ERROR_MESSAGES[normalized];
  if (exact) return tx(exact[0], exact[1]);

  const localizedValidation = localizedFieldValidationMessage(message, tx);
  if (localizedValidation) return localizedValidation;

  const status = leadErrorStatus(error);
  if (status === 401) return tx("Сессия завершена. Войдите снова", "Sitzung abgelaufen. Bitte erneut anmelden");
  if (status === 403) return tx("Недостаточно прав для этого действия", "Keine Berechtigung für diese Aktion");
  if (status === 404) return tx("Запись больше не найдена. Обновите данные", "Der Eintrag wurde nicht gefunden. Daten aktualisieren");
  if (status === 408) return tx("Сервер не ответил вовремя. Повторите попытку", "Der Server hat nicht rechtzeitig geantwortet. Bitte erneut versuchen");
  if (status === 409) return tx("Данные уже изменились. Обновите страницу и повторите действие", "Die Daten wurden bereits geändert. Seite aktualisieren und Aktion wiederholen");
  if (status === 413) return tx("Файл слишком большой. Максимальный размер — 25 МБ", "Die Datei ist zu groß. Maximal sind 25 MB erlaubt");
  if (status === 429) return tx("Слишком много запросов. Повторите попытку позже", "Zu viele Anfragen. Bitte später erneut versuchen");
  if (status !== null && status >= 500) return tx("Ошибка сервера. Повторите попытку", "Serverfehler. Bitte erneut versuchen");

  for (const [pattern, translation] of LEAD_ERROR_PATTERNS) {
    if (pattern.test(message)) return tx(translation[0], translation[1]);
  }

  if (status === 422) return tx("Проверьте введённые данные", "Eingegebene Daten prüfen");

  if (!message || LIKELY_ENGLISH_ERROR.test(message)) return fallback;
  return message;
}

export const DEFAULT_FILTERS: LeadFilters = {
  search: "",
  status: "",
  leadType: "",
  email: "",
  phone: "",
  source: "",
  country: "",
  includeArchived: "false",
};

export const STATUS_OPTIONS = [
  "new",
  "in_progress",
  "qualified",
  "not_qualified",
  // Converted leads are listed on request only (the filter, «С архивом» or a search).
  "converted",
  "archived",
  "deleted",
] as const;

/** Whether the list shows converted leads for these filters (the server returns them then). */
export function leadListShowsConverted(filters: Pick<LeadFilters, "status" | "search" | "includeArchived">): boolean {
  return filters.status === "converted" || filters.includeArchived === "true" || filters.search.trim() !== "";
}

export type PersistedLeadFilters = Pick<
  LeadFilters,
  "status" | "leadType" | "source" | "country" | "includeArchived"
>;

/**
 * Resolves initial lead list filters from URL deep-links and remembered filters.
 * A «Passwort vergessen?» deep-link (`?access=<id>`) clears conflicting filters
 * and includes archived/converted leads so parents of converted children are also listed.
 */
export function resolveInitialLeadFilters(
  searchParams: URLSearchParams,
  persisted: PersistedLeadFilters,
): LeadFilters {
  if (searchParams.get("access")) {
    return {
      ...DEFAULT_FILTERS,
      includeArchived: "true",
    };
  }
  const linkedStatus = STATUS_OPTIONS.find((status) => status === searchParams.get("status"));
  if (linkedStatus || searchParams.get("archived") === "true" || leadListPeriodFromSearchParams(searchParams)) {
    return {
      ...DEFAULT_FILTERS,
      status: linkedStatus ?? "",
      includeArchived: searchParams.get("archived") === "true" ? "true" : "false",
    };
  }
  return {
    ...DEFAULT_FILTERS,
    status: persisted.status,
    leadType: persisted.leadType,
    source: persisted.source,
    country: persisted.country,
    includeArchived: persisted.includeArchived,
  };
}

/** Removes the one-shot `?access=` flag and conflicting URL list filters. */
export function buildLeadAccessSearchParams(searchParams: URLSearchParams): URLSearchParams {
  const next = new URLSearchParams(searchParams);
  next.delete("access");
  next.delete("status");
  next.delete("archived");
  next.delete("created_within_days");
  next.delete("status_within_days");
  return next;
}

/** Moves the deep-linked lead to index 0 so it always opens expanded on page 1. */
export function prioritizeLeadById<T extends { id: string }>(
  rows: readonly T[],
  targetId: string | null,
): T[] {
  if (!targetId) return rows as T[];
  const index = rows.findIndex((row) => row.id === targetId);
  if (index <= 0) return rows as T[];
  return [rows[index], ...rows.slice(0, index), ...rows.slice(index + 1)];
}

export const COMPLIANCE_OPTIONS = [
  "pending",
  "documents_sent",
  "signed",
  "rejected",
] as const;

/**
 * `signed` comes only from the DSGVO signature (a document marked as signed
 * DSGVO evidence); staff choose it only to keep a lead that already has it.
 */
export function complianceOptionSelectable(option: string, current: string | null | undefined) {
  return option !== "signed" || current === "signed";
}

/**
 * A lead marked `signed` by hand before the rule existed has no signed DSGVO
 * document behind it; the form says so instead of hiding it.
 */
export function complianceSignedWithoutDocument(detail: {
  compliance_status?: string | null;
  readiness?: { checks?: Array<{ key?: string; passed?: boolean }> } | null;
}) {
  if (detail.compliance_status !== "signed") return false;
  const check = detail.readiness?.checks?.find((item) => item.key === "dsgvo_document_signed");
  return check ? check.passed === false : false;
}

export const LEGAL_SEX_OPTIONS = [
  "female",
  "male",
  "diverse",
  "no_entry",
] as const;

export const LEAD_TYPE_OPTIONS = [
  "form",
  "questionnaire",
  "console",
] as const;

const LEAD_STATUS_LABEL_KEYS = {
  new: "lead_status_new",
  in_progress: "lead_status_in_progress",
  qualified: "lead_status_qualified",
  not_qualified: "lead_status_not_qualified",
  converted: "lead_status_converted",
  archived: "lead_status_archived",
  deleted: "lead_status_deleted",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_COMPLIANCE_LABEL_KEYS = {
  pending: "lead_compliance_pending",
  documents_sent: "lead_compliance_documents_sent",
  signed: "lead_compliance_signed",
  rejected: "lead_compliance_rejected",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_FAILED_OUTCOME_LABEL_KEYS = {
  none: "lead_failed_outcome_none",
  archived: "lead_failed_outcome_archived",
  delete_anonymized: "lead_failed_outcome_delete_anonymized",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_LEGAL_SEX_LABEL_KEYS = {
  female: "lead_legal_sex_female",
  male: "lead_legal_sex_male",
  diverse: "lead_legal_sex_diverse",
  no_entry: "lead_legal_sex_no_entry",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_SOURCE_LABEL_KEYS = {
  manual: "lead_source_manual",
  existing_patient: "lead_source_existing_patient",
  agent: "lead_source_agent",
  website: "lead_source_website",
  apply: "lead_source_website_wizard",
  website_wizard: "lead_source_website_wizard",
  wizard: "lead_source_website_wizard",
  // The public questionnaire (website_questionnaire; older rows: questionnaire, oprosnik).
  website_questionnaire: "lead_source_website_questionnaire",
  questionnaire: "lead_source_website_questionnaire",
  oprosnik: "lead_source_website_questionnaire",
  website_contact: "lead_source_visitor_facade",
  website_contact_form: "lead_source_visitor_facade",
  website_form: "lead_source_visitor_facade",
  contact_form: "lead_source_visitor_facade",
  visitor_facade: "lead_source_visitor_facade",
  referral: "lead_source_referral",
  phone: "lead_source_phone",
  email: "lead_source_email",
  whatsapp: "lead_source_whatsapp",
  partner: "lead_source_partner",
  social_media: "lead_source_social_media",
  google_ads: "lead_source_google_ads",
  facebook: "lead_source_facebook",
  instagram: "lead_source_instagram",
  walk_in: "lead_source_walk_in",
  other: "lead_source_other",
} satisfies Partial<Record<string, TranslationKey>>;

/**
 * The sources staff pick when they create a lead (one key per label; older
 * spellings stay readable only). The server refuses any other value with 422
 * (`KNOWN_LEAD_SOURCES`), so the field is a list, never free text.
 */
export const LEAD_SOURCE_SELECT_OPTIONS = [
  "manual",
  "phone",
  "email",
  "whatsapp",
  "walk_in",
  "referral",
  "partner",
  "agent",
  "existing_patient",
  "website",
  "website_wizard",
  "website_questionnaire",
  "visitor_facade",
  "social_media",
  "google_ads",
  "facebook",
  "instagram",
  "other",
] as const satisfies readonly (keyof typeof LEAD_SOURCE_LABEL_KEYS)[];

const LEAD_TYPE_LABEL_KEYS = {
  form: "lead_type_form",
  questionnaire: "lead_type_questionnaire",
  console: "lead_type_console",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_LANGUAGE_LABEL_KEYS = {
  ar: "lead_language_ar",
  de: "lead_language_de",
  en: "lead_language_en",
  EN: "lead_language_en",
  English: "lead_language_en",
  english: "lead_language_en",
  fa: "lead_language_fa",
  pl: "lead_language_pl",
  ru: "lead_language_ru",
  RU: "lead_language_ru",
  Russian: "lead_language_ru",
  russian: "lead_language_ru",
  uk: "lead_language_uk",
  UK: "lead_language_uk",
  Ukrainian: "lead_language_uk",
  ukrainian: "lead_language_uk",
  es: "lead_language_es",
  ES: "lead_language_es",
  Spanish: "lead_language_es",
  spanish: "lead_language_es",
  zh: "lead_language_zh",
} satisfies Partial<Record<string, TranslationKey>>;

export const LEAD_QUESTIONNAIRE_SERVICE_OPTIONS = [
  "driver",
  "concierge",
  "medical-transport",
  "air-ambulance",
  "business-aviation",
  "none",
  "not-sure",
] as const;

export const LEAD_WIZARD_SERVICE_OPTIONS = [
  "driver",
  "concierge",
  "interpreter_support",
  "document_translation",
  "visa_support",
  "medical-transport",
  "air-ambulance",
  "business-aviation",
  "none",
  "not-sure",
] as const;

const LEAD_SERVICE_VALUE_ALIASES = {
  driver: "driver",
  chauffeur: "driver",
  transfer: "driver",
  "airport-transfer": "driver",
  airport_transfer: "driver",
  concierge: "concierge",
  "concierge-support": "concierge",
  concierge_support: "concierge",
  "medical-transport": "medical-transport",
  medical_transport: "medical-transport",
  "air-ambulance": "air-ambulance",
  air_ambulance: "air-ambulance",
  "business-aviation": "business-aviation",
  business_aviation: "business-aviation",
  none: "none",
  "not-sure": "not-sure",
  not_sure: "not-sure",
  interpreter: "interpreter_support",
  translator: "interpreter_support",
  dolmetscher: "interpreter_support",
  "interpreter-support": "interpreter_support",
  interpreter_support: "interpreter_support",
  document_translation: "document_translation",
  "document-translation": "document_translation",
  visa_support: "visa_support",
  "visa-support": "visa_support",
} satisfies Record<string, string>;

const LEAD_EXCLUSIVE_SERVICE_OPTIONS = new Set(["none", "not-sure"]);

const LEAD_PROGRAM_SERVICE_LABEL_KEYS = {
  standard: "lead_option_program_standard",
  care: "lead_option_program_care",
  reserve: "lead_option_program_reserve",
  driver: "lead_option_service_driver",
  concierge: "lead_option_service_concierge",
  "medical-transport": "lead_option_service_medical_transport",
  medical_transport: "lead_option_service_medical_transport",
  "air-ambulance": "lead_option_service_air_ambulance",
  air_ambulance: "lead_option_service_air_ambulance",
  "business-aviation": "lead_option_service_business_aviation",
  business_aviation: "lead_option_service_business_aviation",
  none: "lead_option_service_none",
  "not-sure": "lead_option_service_not_sure",
  not_sure: "lead_option_service_not_sure",
  cardiology_fast_track: "lead_option_cardiology_fast_track",
  concierge_support: "lead_option_concierge_support",
  dental_reconstruction: "lead_option_dental_reconstruction",
  document_translation: "lead_option_document_translation",
  executive_checkup: "lead_option_executive_checkup",
  executive_screening: "lead_option_executive_screening",
  fertility_support: "lead_option_fertility_support",
  interpreter_support: "lead_option_interpreter_support",
  medical_second_opinion: "lead_option_medical_second_opinion",
  medical_treatment: "lead_option_medical_treatment",
  oncology_second_opinion: "lead_option_oncology_second_opinion",
  orthopedics: "lead_option_orthopedics",
  rehabilitation: "lead_option_rehabilitation",
  spine_program: "lead_option_spine_program",
  urology_second_opinion: "lead_option_urology_second_opinion",
  visa_support: "lead_option_visa_support",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_LOCATION_DETAIL_LABEL_KEYS = {
  germany: "lead_option_location_germany",
  eu_not_germany: "lead_option_location_eu_not_germany",
  outside_eu: "lead_option_location_outside_eu",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_LOCATION_LABEL_KEYS = {
  eu: "lead_option_location_eu",
  outside_eu: "lead_option_location_outside_eu",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_PREFERRED_LOCATION_LABEL_KEYS = {
  no_preference: "lead_option_preferred_no_preference",
  munich: "lead_option_preferred_munich",
  berlin: "lead_option_preferred_berlin",
  hamburg: "lead_option_preferred_hamburg",
  cologne: "lead_option_preferred_cologne",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_MEDICAL_RECORDS_LABEL_KEYS = {
  yes: "lead_option_medical_records_yes",
  no: "lead_option_medical_records_no",
  none: "lead_option_medical_records_none",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_INSURANCE_COVERAGE_LABEL_KEYS = {
  yes: "lead_option_insurance_yes",
  no: "lead_option_insurance_no",
  not_sure: "lead_option_insurance_not_sure",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_VISIT_TIMING_LABEL_KEYS = {
  asap: "lead_option_visit_asap",
  next_few_months: "lead_option_visit_next_few_months",
  not_sure: "lead_option_visit_not_sure",
  within_4_weeks: "lead_option_visit_within_4_weeks",
  within_6_weeks: "lead_option_visit_within_6_weeks",
  within_8_weeks: "lead_option_visit_within_8_weeks",
  spring: "lead_option_visit_spring",
  summer: "lead_option_visit_summer",
  autumn: "lead_option_visit_autumn",
  flexible: "lead_option_visit_flexible",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_STAGE_LABEL_KEYS = {
  ...LEAD_STATUS_LABEL_KEYS,
  qualification: "lead_stage_qualification",
  conversion: "lead_stage_conversion",
  failed: "lead_stage_failed",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_TRANSITION_LABEL_KEYS = {
  created: "lead_transition_created",
  status_change: "lead_transition_status_change",
  status_changed: "lead_transition_status_change",
  failed_resolved: "lead_transition_failed_resolved",
  converted: "lead_transition_converted",
  gate_updated: "lead_transition_gate_updated",
  archived: "lead_transition_archived",
  deleted: "lead_transition_deleted",
  promoted_to_console: "lead_transition_promoted_to_console",
} satisfies Partial<Record<string, TranslationKey>>;

const LEAD_READINESS_CHECK_LABEL_KEYS: Partial<Record<string, TranslationKey>> = {
  lead_qualified: "lead_readiness_check_lead_qualified",
  compliance_completed: "lead_readiness_check_compliance_completed",
  birth_date_present: "lead_readiness_check_birth_date_present",
  legal_sex_present: "lead_readiness_check_legal_sex_present",
  primary_contact_present: "lead_readiness_check_primary_contact_present",
  privacy_consent: "lead_readiness_check_privacy_consent",
  healthcare_consent: "lead_readiness_check_healthcare_consent",
  address_present: "lead_readiness_check_address_present",
  address_country_present: "lead_readiness_check_address_country_present",
  specialties_present: "lead_readiness_check_specialties_present",
  identity_document_verified: "lead_readiness_check_identity_document_verified",
  dsgvo_document_signed: "lead_readiness_check_dsgvo_document_signed",
  confidentiality_release_signed:
    "lead_readiness_check_confidentiality_release_signed",
  self_disclosure_signed: "lead_readiness_check_self_disclosure_signed",
  enhanced_due_diligence_document_generated:
    "lead_readiness_check_enhanced_due_diligence_document_generated",
  enhanced_due_diligence_document_signed:
    "lead_readiness_check_enhanced_due_diligence_document_signed",
  contract_signed: "lead_readiness_check_contract_signed",
  framework_document_generated: "lead_readiness_check_framework_document_generated",
  order_exists: "lead_readiness_check_order_exists",
  order_service_ready: "lead_readiness_check_order_service_ready",
  order_document_generated: "lead_readiness_check_order_document_generated",
  order_cost_estimate_document_generated:
    "lead_readiness_check_order_cost_estimate_document_generated",
  order_signed_patient: "lead_readiness_check_order_signed_patient",
  order_signed_agency: "lead_readiness_check_order_signed_agency",
  quote_accepted: "lead_readiness_check_quote_accepted",
  cost_estimate_document_generated:
    "lead_readiness_check_cost_estimate_document_generated",
  debt_clear: "lead_readiness_check_debt_clear",
  prepayment_ready: "lead_readiness_check_prepayment_ready",
  risk_assessment_released: "lead_readiness_check_risk_assessment_released",
  payer_declaration_complete: "lead_readiness_check_payer_declaration_complete",
  cost_assumption_signed: "lead_readiness_check_cost_assumption_signed",
  payer_identified: "lead_readiness_check_payer_identified",
  payer_document_data_entered: "lead_readiness_check_payer_document_data_entered",
};

/** Server readiness blocking reasons (crates/server/src/routes/leads.rs). */
const LEAD_READINESS_REASON_LABEL_KEYS: Partial<Record<string, TranslationKey>> = {
  "Compliance is not signed yet": "lead_readiness_reason_compliance_not_signed",
  "Birth date is missing": "lead_readiness_reason_birth_date_missing",
  "Legal sex is missing": "lead_readiness_reason_legal_sex_missing",
  "Email or phone is required": "lead_readiness_reason_primary_contact_missing",
  "Privacy practices consent is missing": "lead_readiness_reason_privacy_missing",
  "Healthcare consent is missing": "lead_readiness_reason_healthcare_missing",
  "Lead must be qualified before conversion":
    "lead_readiness_reason_lead_must_be_qualified",
  "Lead is already converted": "lead_readiness_reason_already_converted",
  "Complete street, city and postal code": "lead_readiness_reason_address_incomplete",
  "Address country is missing": "lead_readiness_reason_address_country_missing",
  "Complete city and postal code": "lead_readiness_reason_city_zip_incomplete",
  "Requested specialty is missing": "lead_readiness_reason_specialty_missing",
  "Anamnesis intake is incomplete": "lead_readiness_reason_anamnesis_incomplete",
  "Identity document is not verified": "lead_readiness_reason_identity_not_verified",
  "Signed DSGVO document is missing": "lead_readiness_reason_dsgvo_document_missing",
  "Signed confidentiality release is missing":
    "lead_readiness_reason_confidentiality_release_missing",
  "Patient form is not signed": "lead_readiness_reason_self_disclosure_unsigned",
  "Enhanced due diligence document is missing":
    "lead_readiness_reason_edd_document_missing",
  "Enhanced due diligence document is not signed":
    "lead_readiness_reason_edd_document_unsigned",
  "Framework contract was terminated; create a new contract":
    "lead_readiness_reason_framework_contract_terminated",
  "Framework contract is not signed":
    "lead_readiness_reason_framework_contract_unsigned",
  "Framework contract document is missing":
    "lead_readiness_reason_framework_document_missing",
  "Onboarding order is missing": "lead_readiness_reason_order_missing",
  "Order needs at least one valid service":
    "lead_readiness_reason_order_service_missing",
  "Order document is missing": "lead_readiness_reason_order_document_missing",
  "Order cost estimate document is missing":
    "lead_readiness_reason_order_cost_estimate_missing",
  "Customer order signature is missing":
    "lead_readiness_reason_customer_order_signature_missing",
  "Agency order signature is missing":
    "lead_readiness_reason_agency_order_signature_missing",
  "Quote is not accepted": "lead_readiness_reason_quote_not_accepted",
  "Cost estimate document is missing": "lead_readiness_reason_cost_calculation_missing",
  "Preliminary cost calculation document is missing":
    "lead_readiness_reason_cost_calculation_missing",
  "Medical work types are not selected":
    "lead_readiness_reason_cost_calculation_work_types_missing",
  "Required prepayment is not complete": "lead_readiness_reason_prepayment_incomplete",
  "Risk assessment waits for a staff decision": "lead_readiness_reason_risk_review_required",
  "Payer declaration is missing": "lead_readiness_reason_payer_declaration_missing",
  "Beneficial owner is not named": "lead_readiness_reason_payer_beneficial_owner_missing",
  "Source of funds is missing": "lead_readiness_reason_payer_source_of_funds_missing",
  "Third-party payer details are incomplete": "lead_readiness_reason_payer_identity_incomplete",
  "Paying parent or legal representative is not named": "lead_readiness_reason_payer_representative_missing",
  "Payer is not informed about the processing of their data": "lead_readiness_reason_payer_not_informed",
  "Third-party payer is not identified": "lead_readiness_reason_payer_not_identified",
  "Payer identity document data are not entered": "lead_readiness_reason_payer_document_data_missing",
  "Payer identity document has expired": "lead_readiness_reason_payer_document_expired",
  "Cost assumption declaration is missing": "lead_readiness_reason_cost_assumption_missing",
  "Cost assumption declaration names another payer": "lead_readiness_reason_cost_assumption_outdated",
  "Cost assumption declaration is out of date": "lead_readiness_reason_cost_assumption_terms_outdated",
  "Cost assumption declaration is not signed": "lead_readiness_reason_cost_assumption_unsigned",
};

function runtimeTranslations(translations?: Translations) {
  return translations ?? translateCatalog(getLang());
}

function runtimeLocale() {
  return getLang() === "de" ? "de-DE" : "ru-RU";
}

/**
 * Lead screen permissions from the capability registry. `leads.view` alone
 * (the concierge) gets the read-only service grid: no detail sheet, wizard or
 * mutation control until the role also holds `leads.edit`. The CEO Assistant
 * reads everything and changes nothing (owner 2026-10-11): the server answers
 * this role the whole lead (`lead_payer::may_view`, leads.rs
 * `lead_service_grid_only`), so the lead card opens for it, read-only
 * (QA 2026-11-10, E F-2).
 */
export function leadPermissions(actor?: Actor): LeadPermissions {
  const canEdit = hasCapability(actor, "leads.edit");
  const canViewPage = hasCapability(actor, "leads.view");
  return {
    canViewPage,
    canOpen: canEdit || (canViewPage && actorRole(actor) === "ceo_assistant"),
    canEdit,
    canCreate: canEdit,
    canConvert: hasCapability(actor, "leads.convert"),
  };
}

export function blankLeadForm(): LeadForm {
  return {
    firstName: "",
    lastName: "",
    email: "",
    phone: "",
    source: "",
    country: "",
    notes: "",
  };
}

export function blankFailedLeadResolutionForm(): FailedLeadResolutionForm {
  return {
    resolution: "archive",
    reason: "",
    note: "",
  };
}

export function leadToGateForm(detail: LeadDetail): LeadGateForm {
  return {
    email: detail.email ?? "",
    phone: detail.phone ?? "",
    country: detail.country ?? "",
    primaryLanguage: detail.primary_language ?? "",
    dateOfBirth: detail.date_of_birth ?? "",
    legalSex: detail.legal_sex ?? "",
    complianceStatus: detail.compliance_status ?? "pending",
    consentHealthcare: detail.consent_healthcare,
    consentPrivacyPractices: detail.consent_privacy_practices,
    // The staff-only comment. `detail.notes` is the client's own text of the
    // cabinet («Индивидуальные пожелания») and is not edited here (QA 2026-11-10, C-F1).
    internalNote: detail.services_internal_note ?? "",
  };
}

export function nonempty(value: string): string | null {
  const trimmed = value.trim();
  return trimmed || null;
}

export function yesNo(
  value: boolean | null | undefined,
  translations?: Translations,
): string {
  const tr = runtimeTranslations(translations);
  if (value === true) return tr.common_yes;
  if (value === false) return tr.common_no;
  return tr.common_not_set;
}

export function dashOrValue(
  value?: string | null,
  translations?: Translations,
): string {
  const trimmed = value?.trim();
  return trimmed ? trimmed : runtimeTranslations(translations).common_not_set;
}

/** A file size with the unit in the language of the UI ("Б/КБ/МБ" in Russian, "B/KB/MB" in German). */
export function formatSize(bytes: number, lang: "ru" | "de" = "ru") {
  const [b, kb, mb] = lang === "de" ? ["B", "KB", "MB"] : ["Б", "КБ", "МБ"];
  if (bytes < 1024) return `${bytes} ${b}`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} ${kb}`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} ${mb}`;
}

export function buildLeadsPath(filters: LeadFilters) {
  const params = new URLSearchParams();
  if (filters.search.trim()) params.set("search", filters.search.trim());
  if (filters.status) params.set("status", filters.status);
  if (filters.leadType) params.set("lead_type", filters.leadType);
  if (filters.source.trim()) params.set("source", filters.source.trim());
  if (filters.country.trim()) params.set("country", filters.country.trim());
  if (filters.includeArchived) params.set("include_archived", filters.includeArchived);
  const query = params.toString();
  return query ? `/leads?${query}` : "/leads";
}

export function statusLabel(status: string, translations?: Translations) {
  return formatEnumLabelFromKeys(
    status,
    LEAD_STATUS_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function complianceStatusLabel(
  status: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    status,
    LEAD_COMPLIANCE_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function failedOutcomeLabel(
  outcome: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    outcome,
    LEAD_FAILED_OUTCOME_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function legalSexLabel(
  sex: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    sex,
    LEAD_LEGAL_SEX_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadSourceLabel(
  source: string | null | undefined,
  translations?: Translations,
) {
  const normalizedSource = normalizeLeadOrigin(source);
  // An anonymised lead keeps the placeholder source "Deleted" (QA 2026-10-11 N-17): no source to name.
  if (normalizedSource === "deleted") return runtimeTranslations(translations).common_not_set;
  return formatEnumLabelFromKeys(
    normalizedSource,
    LEAD_SOURCE_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

function normalizeLeadOrigin(value: string | null | undefined) {
  return value?.trim().toLowerCase().replace(/[-\s]+/g, "_") ?? "";
}

export function leadIntakeTypeFromLead(
  lead: Pick<Lead, "lead_type" | "intake_source" | "source" | "flow">,
) {
  const intakeSource = normalizeLeadOrigin(lead.intake_source);
  const source = normalizeLeadOrigin(lead.source);
  const flow = normalizeLeadOrigin(lead.flow);
  const explicitType = normalizeLeadOrigin(lead.lead_type);

  if (
    ["visitor_facade", "website_wizard", "wizard", "questionnaire", "oprosnik"].includes(intakeSource) ||
    ["website_wizard", "website_questionnaire", "visitor_facade", "questionnaire", "oprosnik"].includes(source)
  ) {
    return "questionnaire";
  }
  if (
    ["website_contact", "website_form", "contact_form"].includes(intakeSource) ||
    ["website_contact_form", "contact_form"].includes(source) ||
    flow === "contact"
  ) {
    return "form";
  }
  if (explicitType === "questionnaire" || explicitType === "form") {
    return explicitType;
  }
  return "console";
}

export function leadTypeFromLead(
  lead: Pick<Lead, "lead_type" | "console_promoted_at" | "intake_source" | "source" | "flow">,
) {
  if (lead.console_promoted_at) {
    return "console";
  }

  const explicitType = normalizeLeadOrigin(lead.lead_type);
  if (LEAD_TYPE_OPTIONS.includes(explicitType as (typeof LEAD_TYPE_OPTIONS)[number])) {
    return explicitType;
  }

  const intakeSource = normalizeLeadOrigin(lead.intake_source);
  const source = normalizeLeadOrigin(lead.source);
  const flow = normalizeLeadOrigin(lead.flow);

  if (["manual", "crm_manual", "console"].includes(intakeSource)) {
    return "console";
  }
  if (
    ["website_contact", "website_form", "contact_form"].includes(intakeSource) ||
    ["website_contact_form", "contact_form"].includes(source) ||
    flow === "contact"
  ) {
    return "form";
  }
  if (
    ["visitor_facade", "website_wizard", "wizard", "questionnaire", "oprosnik"].includes(intakeSource) ||
    ["website_wizard", "website_questionnaire", "visitor_facade"].includes(source)
  ) {
    return "questionnaire";
  }
  return "console";
}

export function leadTypeLabel(
  leadOrType:
    | Pick<Lead, "lead_type" | "console_promoted_at" | "intake_source" | "source" | "flow">
    | string
    | null
    | undefined,
  translations?: Translations,
) {
  const type =
    typeof leadOrType === "string" || leadOrType == null
      ? normalizeLeadOrigin(leadOrType)
      : leadTypeFromLead(leadOrType);
  return formatEnumLabelFromKeys(
    type,
    LEAD_TYPE_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadLanguageLabel(
  value: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    value,
    LEAD_LANGUAGE_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadProgramServiceLabel(
  value: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    value,
    LEAD_PROGRAM_SERVICE_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function normalizeLeadServiceValue(value: string) {
  const trimmed = value.trim();
  const normalized = trimmed.toLowerCase();
  return (LEAD_SERVICE_VALUE_ALIASES as Partial<Record<string, string>>)[normalized]
    ?? trimmed;
}

export function normalizeLeadServiceSelection(values: readonly string[]) {
  const normalized = Array.from(new Set(
    values.map(normalizeLeadServiceValue).filter(Boolean),
  ));
  const actualServices = normalized.filter(
    (value) => !LEAD_EXCLUSIVE_SERVICE_OPTIONS.has(value),
  );
  if (actualServices.length > 0) return actualServices;
  return normalized.length > 0 ? [normalized[0]] : [];
}

export function updateLeadServiceSelection(
  current: readonly string[],
  value: string,
  checked: boolean,
) {
  const normalizedValue = normalizeLeadServiceValue(value);
  const normalizedCurrent = normalizeLeadServiceSelection(current);
  if (!checked) {
    return normalizedCurrent.filter((item) => item !== normalizedValue);
  }
  if (LEAD_EXCLUSIVE_SERVICE_OPTIONS.has(normalizedValue)) {
    return [normalizedValue];
  }
  return Array.from(new Set([
    ...normalizedCurrent.filter((item) => !LEAD_EXCLUSIVE_SERVICE_OPTIONS.has(item)),
    normalizedValue,
  ]));
}

/**
 * A requested service of an order is stored as its label in the language of
 * the staff member who saved it ("Поддержка переводчика"). Shown in another
 * language, a known label becomes the label of that language (QA 2026-10-11
 * C-23: Russian services in the German UI). Unknown text stays as typed.
 */
export function localizeStoredLeadServiceLabel(
  label: string,
  translations: Translations,
  storedIn: Translations[],
) {
  const normalized = label.trim().toLocaleLowerCase("de-DE");
  if (!normalized) return label;
  for (const labelKey of Object.values(LEAD_PROGRAM_SERVICE_LABEL_KEYS) as TranslationKey[]) {
    const matches = storedIn.some((catalog) => {
      const stored = catalog[labelKey];
      return typeof stored === "string" && stored.trim().toLocaleLowerCase("de-DE") === normalized;
    });
    if (matches) return translations[labelKey];
  }
  return label;
}

export function knownLeadProgramServiceLabel(
  value: string | null | undefined,
  translations?: Translations,
) {
  const normalized = value?.trim().toLowerCase();
  if (!normalized) return null;
  const labelKey = (LEAD_PROGRAM_SERVICE_LABEL_KEYS as Partial<Record<string, TranslationKey>>)[normalized];
  return labelKey ? runtimeTranslations(translations)[labelKey] : null;
}

export function leadLocationDetailedLabel(
  value: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    value,
    LEAD_LOCATION_DETAIL_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadLocationLabel(
  value: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    value,
    LEAD_LOCATION_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadPreferredLocationLabel(
  value: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    value,
    LEAD_PREFERRED_LOCATION_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadMedicalRecordsLabel(
  value: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    value,
    LEAD_MEDICAL_RECORDS_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadInsuranceCoverageLabel(
  value: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    value,
    LEAD_INSURANCE_COVERAGE_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadVisitTimingLabel(
  value: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    value,
    LEAD_VISIT_TIMING_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadStageLabel(
  stage: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    stage,
    LEAD_STAGE_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

export function leadTransitionKindLabel(
  kind: string | null | undefined,
  translations?: Translations,
) {
  return formatEnumLabelFromKeys(
    kind,
    LEAD_TRANSITION_LABEL_KEYS,
    runtimeTranslations(translations),
  );
}

/**
 * Server checks added after the catalogue (2026-11-10), worded here until a
 * catalogue key exists: the list never shows the English label.
 */
const LEAD_READINESS_CHECK_INLINE_LABELS: Partial<Record<string, { ru: string; de: string }>> = {
  sanctions_clear: {
    ru: "Нет подтверждённого совпадения с санкционным списком",
    de: "Kein bestätigter Sanktionstreffer",
  },
  uncounted_parents_acknowledged: {
    ru: "Родитель из страны списка риска (не платит, счетов не получает): принято к сведению CEO или Sales",
    de: "Elternteil aus einem Land der Risikoliste (zahlt nicht, erhält keine Rechnungen): von CEO oder Sales zur Kenntnis genommen",
  },
};

export function leadReadinessCheckLabel(
  check: { key?: string | null; label?: string | null },
  translations?: Translations,
) {
  const tr = runtimeTranslations(translations);
  const labelKey = check.key ? LEAD_READINESS_CHECK_LABEL_KEYS[check.key] : undefined;
  if (labelKey) return tr[labelKey];
  const inline = check.key ? LEAD_READINESS_CHECK_INLINE_LABELS[check.key] : undefined;
  return inline ? (tr === translateCatalog("de") ? inline.de : inline.ru) : dashOrValue(check.label, tr);
}

/** The server's reason of a confirmed sanctions match (leads.rs `SANCTIONS_CONFIRMED`), first on its lists. */
export const SANCTIONS_CONFIRMED_REASON = "Confirmed sanctions match: work with this person is stopped";

/** The server's conversion reason of a parent who waits for «Принято к сведению» (leads.rs `UNCOUNTED_PARENT_UNACKNOWLEDGED`). */
export const UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON =
  "A parent who is not counted waits for the acknowledgement of the CEO or Sales";

/** The two reasons in words, for the lead card and the wizard alike. */
export function sanctionsConfirmedReasonText(tx: (ru: string, de: string) => string): string {
  return tx(
    "Подтверждённое совпадение с санкционным списком ЕС: работа с этим лицом прекращена окончательно, блокировку снять нельзя",
    "Bestätigter Treffer auf der EU-Sanktionsliste: die Arbeit mit dieser Person ist endgültig beendet, die Sperre kann nicht aufgehoben werden",
  );
}

export function uncountedParentUnacknowledgedReasonText(tx: (ru: string, de: string) => string): string {
  return tx(
    "Родитель из страны списка риска не платит и не получает счета: CEO или Sales должны нажать «Принято к сведению» (CEO — «Документы» → «Оценка риска», Sales — карточка лида, «Обзор»)",
    "Ein Elternteil aus einem Land der Risikoliste zahlt nicht und erhält keine Rechnungen: CEO oder Sales bestätigen mit „Zur Kenntnis genommen“ (CEO: „Unterlagen“ → „Risikobewertung“, Sales: Lead-Karte, „Überblick“)",
  );
}

/**
 * Server reasons added after the catalogue (2026-10-24), worded here until a
 * catalogue key exists: the lists never show the English sentence.
 */
const LEAD_READINESS_REASON_INLINE_LABELS: Partial<Record<string, { ru: string; de: string }>> = {
  "Contract details of the representatives are missing": {
    ru: "Данные представителей для договора неполные",
    de: "Angaben der Vertreter für den Vertrag unvollständig",
  },
  [SANCTIONS_CONFIRMED_REASON]: {
    ru: sanctionsConfirmedReasonText((ru) => ru),
    de: sanctionsConfirmedReasonText((_ru, de) => de),
  },
  [UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON]: {
    ru: uncountedParentUnacknowledgedReasonText((ru) => ru),
    de: uncountedParentUnacknowledgedReasonText((_ru, de) => de),
  },
  // The payer's open GwG sheet keeps the compliance open (owner 2026-10-30).
  "Payer GwG sheet is not signed": {
    ru: "Подпишите лист идентификации GwG плательщика",
    de: "GwG-Identifizierungsbogen des Zahlers unterschreiben",
  },
};

export function leadReadinessReasonLabel(
  reason: string,
  translations?: Translations,
) {
  const tr = runtimeTranslations(translations);
  const labelKey = LEAD_READINESS_REASON_LABEL_KEYS[reason];
  if (labelKey) return tr[labelKey];
  const inline = LEAD_READINESS_REASON_INLINE_LABELS[reason];
  // `t("de")` is one object per language: the catalogue tells its language.
  return inline ? (tr === translateCatalog("de") ? inline.de : inline.ru) : reason;
}

/** "DD.MM.YYYY" in every language; calendar dates are never shifted. */
export function formatDate(
  value?: string | null,
  _locale = runtimeLocale(),
  fallback = runtimeTranslations().common_not_set,
) {
  void _locale;
  if (!value) return fallback;
  return formatAppDate(value) || value;
}

/** "DD.MM.YYYY HH:mm" Berlin time in every language. */
export function formatDateTime(
  value?: string | null,
  _locale = runtimeLocale(),
  fallback = runtimeTranslations().common_not_set,
) {
  void _locale;
  if (!value) return fallback;
  return formatAppDateTime(value) || value;
}

export function computeLeadConversionGate(
  lead: Pick<Lead, "qualification_status" | "conversion_ready">,
  permissions: { canConvert: boolean },
): LeadConversionGate {
  const canConvertRole =
    permissions.canConvert && lead.qualification_status === "qualified";
  const conversionReady = lead.conversion_ready ?? true;
  const canConvert = canConvertRole && conversionReady;
  const disabledReason =
    canConvertRole && !conversionReady
      ? translateCatalog(getLang()).lead_process_readiness_description
      : null;
  return { canConvertRole, canConvert, disabledReason };
}

/**
 * A period a dashboard counter opens the list with (QA 2026-11-12, B S3-4):
 * leads created (`created_within_days`) or put into their status
 * (`status_within_days`) in the last N days, as the sales KPIs count them.
 */
export type LeadListPeriod = { field: "created" | "status"; days: number };

export function leadListPeriodFromSearchParams(params: URLSearchParams): LeadListPeriod | null {
  for (const [key, field] of [["created_within_days", "created"], ["status_within_days", "status"]] as const) {
    const value = params.get(key);
    if (value && /^\d{1,4}$/.test(value) && Number(value) >= 1) {
      return { field, days: Number(value) };
    }
  }
  return null;
}

export function filterLeadsByPeriod<T extends Pick<Lead, "created_at" | "status_changed_at">>(
  leads: readonly T[],
  period: LeadListPeriod | null,
  now: Date = new Date(),
): T[] {
  if (!period) return [...leads];
  const cutoff = now.getTime() - period.days * 24 * 60 * 60 * 1000;
  return leads.filter((lead) => {
    const stamp = period.field === "created" ? lead.created_at : (lead.status_changed_at ?? lead.created_at);
    const time = Date.parse(stamp ?? "");
    return Number.isFinite(time) && time >= cutoff;
  });
}

export function filterLeadsByContact(
  leads: readonly Lead[],
  filters: { email: string; phone: string },
): Lead[] {
  const emailNeedle = filters.email.trim().toLowerCase();
  const phoneNeedle = filters.phone.trim().toLowerCase();

  if (!emailNeedle && !phoneNeedle) return [...leads];

  return leads.filter((lead) => {
    const leadEmail = (lead.email ?? "").toLowerCase();
    const leadPhone = (lead.phone ?? "").toLowerCase();
    const emailMatches = !emailNeedle || leadEmail.includes(emailNeedle);
    const phoneMatches = !phoneNeedle || leadPhone.includes(phoneNeedle);
    return emailMatches && phoneMatches;
  });
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `useLeadLabels()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const LEAD_LANGUAGE_HELPERS = {
  complianceStatusLabel,
  computeLeadConversionGate,
  dashOrValue,
  failedOutcomeLabel,
  formatDate,
  formatDateTime,
  knownLeadProgramServiceLabel,
  leadInsuranceCoverageLabel,
  leadLanguageLabel,
  leadLocationDetailedLabel,
  leadLocationLabel,
  leadMedicalRecordsLabel,
  leadPreferredLocationLabel,
  leadProgramServiceLabel,
  leadReadinessCheckLabel,
  leadReadinessReasonLabel,
  leadSourceLabel,
  leadStageLabel,
  leadTransitionKindLabel,
  leadTypeLabel,
  leadVisitTimingLabel,
  legalSexLabel,
  statusLabel,
  yesNo,
};

export function useLeadLabels() {
  return useLanguageBound(LEAD_LANGUAGE_HELPERS);
}

/** The server's blocker of an unqualified lead (crates/server/src/routes/leads.rs). */
export const LEAD_QUALIFICATION_REASON = "Lead must be qualified before conversion";

/**
 * Whether the wizard's «Создать пациента» can run (owner decision 2026-10-23):
 * the server says the lead is ready, or the only remaining server blocker is
 * the qualification of a lead still in work — the conversion qualifies it
 * itself (the wizard saves the intake and qualifies before converting).
 * Any other blocker keeps the button disabled, with its list.
 */
export function leadConversionRunnable(
  readiness: { conversion_ready: boolean; blocking_reasons: readonly string[] } | null | undefined,
  qualificationStatus: string | null | undefined,
): boolean {
  if (!readiness) return false;
  if (readiness.conversion_ready) return true;
  return readiness.blocking_reasons.length > 0
    && readiness.blocking_reasons.every((reason) => reason === LEAD_QUALIFICATION_REASON)
    && (qualificationStatus === "new" || qualificationStatus === "in_progress");
}

/**
 * The server blockers the wizard lists as "what is left": without the
 * qualification of a lead still in work, which the conversion does itself
 * (owner decision 2026-10-23). Listing it asked staff for a step that has no
 * control ("Что осталось заполнить: 1 — Подтвердите данные обращения" next to
 * an enabled «Создать пациента»).
 */
export function leadOpenBlockingReasons(
  readiness: { blocking_reasons: readonly string[] } | null | undefined,
  qualificationStatus: string | null | undefined,
): string[] {
  const reasons = [...(readiness?.blocking_reasons ?? [])];
  if (qualificationStatus !== "new" && qualificationStatus !== "in_progress") return reasons;
  return reasons.filter((reason) => reason !== LEAD_QUALIFICATION_REASON);
}
