import { describe, expect, it } from "vitest";

import { localizedNotificationCopy, notificationHrefForRole, type Notification } from "@/components/topbar-data";

import { notificationCopyFromFacts, type NotificationFacts } from "./notification-copy";

function notice(
  kind: string,
  title: string,
  body: string | null,
  params: Record<string, unknown> | null = null,
): NotificationFacts {
  return { kind, title, body, params };
}

const CYRILLIC = /[А-Яа-яЁё]/;
const ENGLISH_TEMPLATE = /\b(New lead|Risk review|Risk decision|Security incident|Assess the risk|Patient sent|manual)\b/;

describe("notifications in the viewer's language (QA A-23, E-16, E-33)", () => {
  it("words a new lead from its code and facts, with the source translated", () => {
    const item = notice("new_lead", "New lead: Anna Muster", "manual", {
      lead_name: "Anna Muster",
      source: "manual",
    });
    // The lead's channel, not the referral source (QA 2026-10-12).
    expect(notificationCopyFromFacts(item, "ru")).toEqual({
      title: "Новый лид: Anna Muster",
      body: "Канал: Вручную",
    });
    expect(notificationCopyFromFacts(item, "de")).toEqual({
      title: "Neuer Lead: Anna Muster",
      body: "Kanal: Manuell",
    });
  });

  it("reads the facts of rows written before params existed", () => {
    const legacy = notice("new_lead", "New lead: Ben Muster", "website");
    expect(notificationCopyFromFacts(legacy, "ru")).toEqual({
      title: "Новый лид: Ben Muster",
      body: "Канал: Сайт",
    });
    // An unknown source code is shown readable, never as "unknown value".
    expect(notificationCopyFromFacts(notice("new_lead", "New lead: Mia", "trade_fair"), "de")?.body)
      .toBe("Kanal: Trade fair");
    expect(notificationCopyFromFacts(notice("new_lead", "New lead: Mia", ""), "de")?.body).toBeNull();
  });

  it("translates the risk review notices without any reason", () => {
    const review = notice("risk_review_required", "Risk review required", null);
    const proposed = notice("risk_decision_proposed", "Risk decision waits for a second reviewer", null);
    expect(notificationCopyFromFacts(review, "ru")?.title).toBe("Требуется проверка риска");
    expect(notificationCopyFromFacts(review, "de")?.title).toBe("Risikoprüfung erforderlich");
    expect(notificationCopyFromFacts(proposed, "ru")?.title).toBe("Решение по риску ждёт второго проверяющего");
    expect(notificationCopyFromFacts(proposed, "de")?.body).toContain("Vier-Augen-Prinzip");
  });

  it("names the lead of a risk review when the server sends the name (QA 2026-11-10, E F-6)", () => {
    const named = notice("risk_review_required", "Risk review required", null, { lead_name: "Darius Testiran-QAA" });
    expect(notificationCopyFromFacts(named, "ru")).toEqual({
      title: "Требуется проверка риска: Darius Testiran-QAA",
      body: "Откройте лид и проверьте оценку риска.",
    });
    expect(notificationCopyFromFacts(named, "de")?.title).toBe("Risikoprüfung erforderlich: Darius Testiran-QAA");
    // A purged lead has no name any more: the notice keeps its plain title.
    const purged = notice("risk_review_required", "Risk review required", null, { lead_name: null });
    expect(notificationCopyFromFacts(purged, "ru")?.title).toBe("Требуется проверка риска");
  });

  it("translates the documents a lead added to the sent request", () => {
    const item = notice("lead_portal_documents_added", "Lead added documents", "The lead added documents to the sent request.");
    expect(notificationCopyFromFacts(item, "ru")?.title).toBe("Лид доложил документы");
    expect(notificationCopyFromFacts(item, "de")?.title).toBe("Lead hat Dokumente nachgereicht");
  });

  it("translates a client's request for new access from the sign-in page", () => {
    const item = notice("portal_access_requested", "Client asks for new access", "A client cannot sign in and asks for a new password.");
    expect(notificationCopyFromFacts(item, "ru")?.title).toBe("Клиент просит новый доступ");
    expect(notificationCopyFromFacts(item, "de")?.title).toBe("Kunde bittet um neuen Zugang");
  });

  it("translates the follow-up submission of the lead cabinet", () => {
    const item = notice(
      "lead_portal_follow_up_submitted",
      "Patient sent the additional information",
      "The additional information of the request was sent.",
    );
    expect(notificationCopyFromFacts(item, "ru")).toEqual({
      title: "Пациент отправил дополнительные сведения",
      body: "Дополнительные сведения по заявке получены.",
    });
  });

  it("translates the custody and consent-choice notices of a lead", () => {
    for (const item of [
      notice(
        "lead_guardian_access_custody_ended",
        "Parent's access ended",
        "A custody change ended a parent's access to this request.",
      ),
      notice(
        "retention_reminder_email_undelivered",
        "Deletion reminder not delivered",
        "The reminder before the automatic deletion did not reach the patient.",
      ),
      notice(
        "lead_consent_choice_changed",
        "Consent choice changed",
        "The patient changed the consent choice. Create a new consent document and signature invitation.",
      ),
      notice(
        "lead_cost_estimate_consent_withdrawn",
        "Cost estimate consent withdrawn",
        "The patient withdrew the consent to pass the cost estimate on to the payer. The open signature invitation was stopped.",
      ),
    ]) {
      const ru = notificationCopyFromFacts(item, "ru");
      const de = notificationCopyFromFacts(item, "de");
      expect(ru?.title).toMatch(CYRILLIC);
      expect(ru?.body).toMatch(CYRILLIC);
      expect(de?.title).not.toBe(item.title);
      expect(de?.body).not.toBe(item.body);
    }
  });

  it("words an undelivered sign-in or payer e-mail without the address", () => {
    const login = notice("login_email_undelivered", "Sign-in e-mail not delivered", "x", {
      email: "login",
      delivery_status: "bounced",
    });
    expect(notificationCopyFromFacts(login, "ru")).toEqual({
      title: "Письмо с доступом не доставлено",
      body: "Адрес не принял письмо. Проверьте адрес или передайте доступ другим способом.",
    });
    const code = notice("payer_link_email_undelivered", "E-mail to the payer not delivered", "x", {
      email: "code",
      delivery_status: "complained",
    });
    expect(notificationCopyFromFacts(code, "de")?.title).toBe("Bestätigungscode an den Zahler nicht zugestellt");
    expect(notificationCopyFromFacts(code, "de")?.body).toContain("Spam");
    const invitation = notice("payer_link_email_undelivered", "E-mail to the payer not delivered", "x", {
      email: "invitation",
      delivery_status: "unexpected",
    });
    expect(notificationCopyFromFacts(invitation, "ru")?.body).toBe(
      "Проверьте адрес плательщика и отправьте ссылку ещё раз.",
    );
  });

  it("words a security incident with the Berlin deadline", () => {
    const item = notice(
      "security_incident",
      "Security incident INC-2026-0002: Laptop lost",
      "Assess the risk. A report to the supervisory authority is due by 14.10.2026 20:59.",
      { reference: "INC-2026-0002", title: "Laptop lost", authority_deadline: "2026-10-14T18:59:00Z" },
    );
    expect(notificationCopyFromFacts(item, "ru")).toEqual({
      title: "Инцидент с данными INC-2026-0002: Laptop lost",
      body: "Оцените риск. Срок сообщения в надзорный орган — 14.10.2026 20:59.",
    });
    expect(notificationCopyFromFacts(item, "de")?.title).toBe("Datenpanne INC-2026-0002: Laptop lost");
    // The same row without params (written before the change).
    const legacy = { ...item, params: null };
    expect(notificationCopyFromFacts(legacy, "de")).toEqual({
      title: "Datenpanne INC-2026-0002: Laptop lost",
      body: "Risiko bewerten. Meldefrist bei der Aufsichtsbehörde: 14.10.2026 20:59.",
    });
  });

  it("words the patient's appointment request updates for the portal", () => {
    expect(
      notificationCopyFromFacts(
        notice("appointment_request_update", "Appointment request cancelled", "Your appointment request was cancelled. Reason: Doppelt"),
        "ru",
      ),
    ).toEqual({ title: "Запрос на визит отменён", body: "Ваш запрос отменён. Причина: Doppelt" });
    expect(
      notificationCopyFromFacts(
        notice("appointment_request_update", "Appointment request scheduled", "x", { status: "converted" }),
        "de",
      )?.title,
    ).toBe("Termin geplant");
    expect(
      notificationCopyFromFacts(notice("appointment_request_update", "Appointment request approved", "x"), "de")?.title,
    ).toBe("Terminanfrage angenommen");
  });

  it("words a patient's new medical and translation requests with their facts", () => {
    expect(
      notificationCopyFromFacts(
        notice("appointment_request", "New appointment request: P-1 · Ivan", "x", {
          patient_label: "P-1 · Ivan",
          appointment_type: "medical",
          specialty: "Кардиология",
          preferred_date_from: "2026-12-11",
        }),
        "ru",
      ),
    ).toEqual({
      title: "Новый запрос на приём: P-1 · Ivan",
      body: "Медицинский запрос · Кардиология · 11.12.2026",
    });
    expect(
      notificationCopyFromFacts(
        notice("translation_request", "Patient requested document translation", "x", {
          patient_label: "P-1 · Ivan",
          requested_language: "ru",
        }),
        "de",
      ),
    ).toEqual({
      title: "Übersetzungsanfrage des Patienten: P-1 · Ivan",
      body: "Übersetzung eines Dokuments ins Russische.",
    });
    // Rows written before the facts keep the general wording.
    expect(
      notificationCopyFromFacts(notice("translation_request", "Patient requested document translation", "x"), "ru")
        ?.title,
    ).toBe("Пациент запросил перевод документа");
  });

  it("words signature outcomes, also from the English title of old rows", () => {
    const untrackable = notice("signature_request_failed", "Signature request could not be tracked", "… for 1 days …", {
      outcome: "untrackable",
      days: 1,
    });
    expect(notificationCopyFromFacts(untrackable, "de")?.body).toContain("1 Tag beim Signaturdienst");
    expect(notificationCopyFromFacts(notice("signature_request_closed", "Signature declined", "x"), "ru")?.title)
      .toBe("Подпись отклонена");
    expect(notificationCopyFromFacts(notice("signature_completed", "Document signed", "x"), "de")?.title)
      .toBe("Dokument unterschrieben");
  });

  it("localizes partial client signatures and explicitly distinguishes DEMO", () => {
    for (const lang of ["ru", "de"] as const) {
      const result = notificationCopyFromFacts(notice("signature_client_signed", "Client signature received", "fallback", { outcome: "client_signed", signed: 1, total: 2 }), lang);
      expect(result?.title).toBe(lang === "ru" ? "Подпись клиента получена" : "Kundenunterschrift eingegangen");
      expect(result?.body).toContain("1/2");
      const demo = notificationCopyFromFacts(notice("signature_client_signed", "DEMO", "fallback", { outcome: "test_client_signed", signed: 1, total: 2 }), lang);
      expect(demo?.title).toMatch(/^DEMO · /);
      expect(demo?.body).toContain(lang === "ru" ? "не имеет юридической силы" : "keine Rechtswirkung");
    }
  });

  it("tells the requester that an erasure was carried out, naming nobody", () => {
    const item = notice("privacy_erasure_completed", "Erasure completed", "The deletion you requested has been carried out.", {});
    expect(notificationCopyFromFacts(item, "de")?.title).toBe("Löschantrag ausgeführt");
    expect(notificationCopyFromFacts(item, "ru")?.title).toBe("Запрос на удаление выполнен");
  });

  it("uses Russian plural forms for the retention notice", () => {
    const sweep = (count: number) =>
      notificationCopyFromFacts(
        notice("privacy_request", "Retention", "x", { origin: "retention_sweep", count, retention_days: 1095 }),
        "ru",
      )?.title;
    expect(sweep(1)).toBe("Срок хранения истёк: 1 карта пациента к удалению");
    expect(sweep(2)).toBe("Срок хранения истёк: 2 карты пациентов к удалению");
    expect(sweep(5)).toBe("Срок хранения истёк: 5 карт пациентов к удалению");
    const legacy = notice(
      "privacy_request",
      "Retention: 3 patient file(s) due for erasure",
      "Files inactive for more than 1095 days were added to the DSGVO queue. Review holds, then approve and execute.",
    );
    expect(notificationCopyFromFacts(legacy, "de")).toEqual({
      title: "Aufbewahrung abgelaufen: 3 Patientenakten zur Löschung",
      body: "Akten, die länger als 1095 Tage inaktiv sind, stehen in der DSGVO-Warteschlange. Sperren prüfen, dann freigeben und ausführen.",
    });
  });

  it("words a request that is back in the queue after its hold, with its type", () => {
    const item = notice("privacy_request", "Hold ended: erasure request of PT-1 · Anna Muster is due", "x", {
      origin: "retention_hold_ended",
      request_type: "erasure",
      patient_label: "PT-1 · Anna Muster",
      retention_until: "2026-10-12",
      due_date: "2026-11-11",
    });
    expect(notificationCopyFromFacts(item, "ru")).toEqual({
      title: "Отложенный запрос DSGVO снова в очереди: PT-1 · Anna Muster",
      body: "Удаление данных (ст. 17): запрос был отложен до 12.10.2026. Проверьте и исполните его. Срок: 11.11.2026",
    });
    expect(notificationCopyFromFacts(item, "de")?.body).toBe(
      "Löschung (Art. 17): Der Antrag war bis 12.10.2026 zurückgestellt. Prüfen und ausführen. Frist: 11.11.2026",
    );
    const restriction = notice("privacy_request", "Hold ended", "x", {
      origin: "retention_hold_ended",
      request_type: "restriction",
      patient_label: "PT-2",
      retention_until: null,
      due_date: "2026-11-11",
    });
    expect(notificationCopyFromFacts(restriction, "de")).toEqual({
      title: "Zurückgestellter DSGVO-Antrag wieder in der Warteschlange: PT-2",
      body: "Einschränkung der Verarbeitung (Art. 18): Den Antrag prüfen und ausführen. Frist: 11.11.2026",
    });
  });

  it("words a patient's DSGVO request with its type and due day", () => {
    const item = notice("privacy_request", "Patient GDPR request: PT-1 · Anna", "x", {
      origin: "patient_portal",
      request_type: "erasure",
      patient_label: "PT-1 · Anna",
      due_date: "2026-11-10",
    });
    expect(notificationCopyFromFacts(item, "ru")).toEqual({
      title: "Запрос пациента по DSGVO: PT-1 · Anna",
      body: "Удаление данных (ст. 17) · срок: 10.11.2026",
    });
  });

  it("names the chat sender, or the care team when unknown", () => {
    expect(notificationCopyFromFacts(notice("direct_message", "New message from Anna", "Open chat", { sender_name: "Anna" }), "ru"))
      .toEqual({ title: "Новое сообщение: Anna", body: "Откройте чат" });
    expect(notificationCopyFromFacts(notice("direct_message_attachment", "New file from Care team", "Open chat"), "de"))
      .toEqual({ title: "Neue Datei: Betreuungsteam", body: "Chat öffnen" });
  });

  it("words SOP review requests with the submitter's role", () => {
    const item = notice("sop_review_request", "SOP review requested: Hygiene", "x", {
      sop_title: "Hygiene",
      submitter_role: "patient_manager",
      resubmitted: false,
    });
    const ru = notificationCopyFromFacts(item, "ru");
    expect(ru?.title).toBe("SOP на проверку: Hygiene");
    expect(ru?.body).toMatch(/^Отправитель: .+\. SOP ждёт вашей проверки\.$/);
  });

  it("leaves unknown kinds to the caller", () => {
    expect(notificationCopyFromFacts(notice("something_new", "Title", "Body"), "ru")).toBeNull();
  });

  it("renders the bell entries of the QA findings without English text", () => {
    const rows: Notification[] = [
      { id: "1", kind: "new_lead", title: "New lead: Mia MusterA", body: "manual", is_read: false, created_at: "" },
      { id: "2", kind: "risk_review_required", title: "Risk review required", body: null, is_read: false, created_at: "" },
      {
        id: "3",
        kind: "security_incident",
        title: "Security incident INC-2026-0002: Test",
        body: "Assess the risk. A report to the supervisory authority is due by 14.10.2026 20:59.",
        is_read: false,
        created_at: "",
      },
      {
        id: "4",
        kind: "lead_portal_follow_up_submitted",
        title: "Patient sent the additional information",
        body: "The additional information of the request was sent.",
        is_read: false,
        created_at: "",
      },
    ];
    for (const row of rows) {
      const copy = localizedNotificationCopy(row, "ru");
      expect(copy.title).toMatch(CYRILLIC);
      expect(`${copy.title} ${copy.body ?? ""}`).not.toMatch(ENGLISH_TEMPLATE);
    }
  });

  it("adds the payer-link hint of a submitted lead request", () => {
    const row: Notification = {
      id: "5",
      kind: "lead_portal_submitted",
      title: "Patient sent the request data",
      body: "Personal data: 9 of 11 fields, 2 documents. The payer link can be sent now.",
      params: { filled: 9, total: 11, documents: 2, payer_link_ready: true },
      is_read: false,
      created_at: "",
    };
    expect(localizedNotificationCopy(row, "ru").body).toBe(
      "Личные данные: заполнено 9 из 11, документов: 2. Ссылку для плательщика уже можно отправить.",
    );
    expect(localizedNotificationCopy({ ...row, params: null }, "de").body).toBe(
      "Persönliche Daten: 9 von 11 Angaben, Unterlagen: 2. Der Link für den Zahler kann jetzt gesendet werden.",
    );
  });
});

describe("timed lead and patient notices (owner request 2026-10-26)", () => {
  it("words the automatic deletion of a lead without naming anybody", () => {
    const item = notice(
      "lead_purged_by_retention",
      "Lead deleted automatically",
      "Not qualified and no signed consent within the retention period.",
      { reason: "unqualified_lead_retention", retention_days: 14 },
    );
    expect(notificationCopyFromFacts(item, "ru")).toEqual({
      title: "Лид удалён автоматически",
      body: "Лид не был квалифицирован и не имел подписанного согласия до конца срока хранения. Он удалён вместе со всеми документами.",
    });
    expect(notificationCopyFromFacts(item, "de")?.title).toBe("Lead automatisch gelöscht");
    // No link: nothing of the lead is left to open.
    const row: Notification = { ...item, id: "p", entity_type: null, entity_id: null, is_read: false, created_at: "" };
    expect(notificationHrefForRole(row, "patient_manager")).toBeNull();
  });

  it("tells staff 30 days ahead that a minor patient turns 18", () => {
    const item = notice(
      "patient_coming_of_age_soon",
      "Patient P-0007 · Mia Muster turns 18 in 30 days",
      "On 2026-11-25 the parents' access ends; the patient needs an own login.",
      { patient_label: "P-0007 · Mia Muster", turns_18_on: "2026-11-25", days_left: 30 },
    );
    expect(notificationCopyFromFacts(item, "ru")).toEqual({
      title: "Пациенту P-0007 · Mia Muster через 30 дней исполнится 18",
      body: "25.11.2026 закончится родительский доступ к карте пациента. Нужен собственный вход пациента — выдайте его в таблице пациентов.",
    });
    expect(notificationCopyFromFacts(item, "de")).toEqual({
      title: "Patient P-0007 · Mia Muster wird in 30 Tagen 18",
      body: "Am 25.11.2026 endet der Zugang der Eltern zur Patientenakte. Der Patient braucht einen eigenen Zugang – bitte in der Patiententabelle anlegen.",
    });
    // A late date of birth: fewer days, the right plural.
    const soon = { ...item, params: { ...item.params, days_left: 1, turns_18_on: "2026-10-27" } };
    expect(notificationCopyFromFacts(soon, "ru")?.title).toBe("Пациенту P-0007 · Mia Muster через 1 день исполнится 18");
    expect(notificationCopyFromFacts(soon, "de")?.title).toBe("Patient P-0007 · Mia Muster wird in 1 Tag 18");
  });

  it("tells staff 30 days ahead that the minor of an open request turns 18", () => {
    const item = notice(
      "lead_coming_of_age_soon",
      "Lead Finn Muster turns 18 in 22 days",
      "On 2026-11-17 the parents' access to the request ends; the lead needs an own login.",
      { lead_name: "Finn Muster", turns_18_on: "2026-11-17", days_left: 22 },
    );
    expect(notificationCopyFromFacts(item, "ru")).toEqual({
      title: "Лиду Finn Muster через 22 дня исполнится 18",
      body: "17.11.2026 закончится доступ родителей к заявке. Нужен собственный вход лида — выдайте его в таблице лидов.",
    });
    expect(notificationCopyFromFacts(item, "de")?.title).toBe("Lead Finn Muster wird in 22 Tagen 18");
    // The bell opens the lead.
    const row: Notification = { ...item, id: "l", entity_type: "lead", entity_id: "lead-1", is_read: false, created_at: "" };
    expect(notificationHrefForRole(row, "patient_manager")).toBe("/leads?lead=lead-1");
    expect(localizedNotificationCopy(row, "ru").title).toMatch(CYRILLIC);
  });

  it("keeps the stored text of an advance notice without facts", () => {
    const item = notice("lead_coming_of_age_soon", "Lead turns 18 soon", null);
    expect(notificationCopyFromFacts(item, "ru")).toBeNull();
  });
});

describe("document validity notices (owner 2026-11-15)", () => {
  const params = {
    stage: "expiring",
    patient_label: "P-0042 · Erika Muster",
    document_name: "Reisepass",
    valid_until: "2026-12-15",
    days_left: 30,
  };

  it("words the advance notice with DD.MM.YYYY", () => {
    const copy = notificationCopyFromFacts(notice("document_validity", "Document expires", null, params), "ru");
    expect(copy?.title).toBe("Документ пациента P-0042 · Erika Muster истекает через 30 дн.");
    expect(copy?.body).toContain("Reisepass: Действует до 15.12.2026.");
    const de = notificationCopyFromFacts(notice("document_validity", "Document expires", null, params), "de");
    expect(de?.title).toBe("Dokument von P-0042 · Erika Muster läuft in 30 Tagen ab");
  });

  it("words the notice on the last day and after", () => {
    const today = notificationCopyFromFacts(notice("document_validity", "x", null, { ...params, stage: "expired", days_left: 0 }), "ru");
    expect(today?.title).toBe("Документ пациента P-0042 · Erika Muster истекает сегодня");
    const late = notificationCopyFromFacts(notice("document_validity", "x", null, { ...params, stage: "expired", days_left: -2 }), "de");
    expect(late?.title).toBe("Dokument von P-0042 · Erika Muster ist abgelaufen");
  });
});

describe("due reminders of a dated recommendation (owner 2026-11-28)", () => {
  const params = { title: "Гипс снять", due_date: "2027-02-12" };

  it("words the reminder ahead of the due day with DD.MM.YYYY", () => {
    const item = notice("recommendation_due_soon", "Empfehlung bald fällig", "12.02.2027 · Гипс снять", params);
    expect(notificationCopyFromFacts(item, "ru")).toEqual({
      title: "Скоро срок рекомендации",
      body: "Гипс снять — срок 12.02.2027",
    });
    expect(notificationCopyFromFacts(item, "de")).toEqual({
      title: "Empfehlung bald fällig",
      body: "Гипс снять – fällig am 12.02.2027",
    });
  });

  it("words the reminder on the due day", () => {
    const item = notice("recommendation_due_today", "Empfehlung heute fällig", "Гипс снять", params);
    expect(notificationCopyFromFacts(item, "ru")).toEqual({ title: "Срок рекомендации сегодня", body: "Гипс снять" });
    expect(notificationCopyFromFacts(item, "de")).toEqual({ title: "Empfehlung heute fällig", body: "Гипс снять" });
  });

  it("opens the patient's recommendations page", () => {
    for (const kind of ["recommendation_due_soon", "recommendation_due_today"]) {
      const notification: Notification = {
        id: "n-1",
        kind,
        title: "x",
        body: null,
        entity_type: "recommendation",
        entity_id: "rec-1",
        is_read: false,
        created_at: "2027-02-09T08:00:00Z",
      };
      expect(notificationHrefForRole(notification, "patient")).toBe("/recommendations");
      // The bell words it in the viewer's language, for the patient and the staff.
      const row = { ...notification, params: { title: "Гипс снять", due_date: "2027-02-12" } };
      expect(localizedNotificationCopy(row, "ru", "patient").title).toMatch(CYRILLIC);
      expect(localizedNotificationCopy(row, "de", "patient_manager").title).toMatch(/^Empfehlung /);
    }
  });
});

describe("a patient's consent change in the portal (owner 2026-11-16)", () => {
  it("asks for the signature once the server renewed the consent form", () => {
    const renewed = notice("patient_consent_choice_changed", "Consent choice changed", "x", {
      renewed: true,
      released_to_portal: true,
    });
    expect(notificationCopyFromFacts(renewed, "ru")?.body).toBe(
      "Новая версия согласия на передачу данных создана и передана в кабинет пациента. Отправьте её на подпись.",
    );
    expect(notificationCopyFromFacts(renewed, "de")?.body).toContain("zur Unterschrift senden");
  });

  it("asks for the new version when nothing was renewed (or an older row)", () => {
    const old = notice("patient_consent_choice_changed", "Consent choice changed", "x");
    expect(notificationCopyFromFacts(old, "ru")).toEqual({
      title: "Пациент изменил согласия",
      body: "Создайте новую версию согласия на передачу данных.",
    });
  });
});
