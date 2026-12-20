import { describe, expect, it } from "vitest";

import {
  bannerAnnouncements,
  groupNotificationEntries,
  isAnnouncementDismissible,
  unseenAnnouncementCount,
  localizedNotificationCopy,
  notificationHrefForRole,
  oldestNewLead,
  sortNewLeadQueue,
  type Notification,
} from "./topbar-data";

const queueLead = (id: string, createdAt: string) => ({
  id,
  first_name: id,
  last_name: "Lead",
  country: null,
  created_at: createdAt,
});

it("localizes Mollie attention notifications for billing and CEO in German and Russian", () => {
  const notice = {
    kind: "mollie_payment_attention",
    title: "Mollie payment requires attention",
    body: "chargeback_received: tr_123 (119.00 EUR)",
    entity_type: "invoice",
    entity_id: "inv-1",
    params: {
      invoice_number: "RE-2026-0042",
      mollie_id: "tr_123",
      problem: "chargeback_received",
      amount_gross: "119.00",
      currency: "EUR",
    },
  } as Notification;
  const de = localizedNotificationCopy(notice, "de");
  expect(de.title).toBe("Mollie · Rechnung RE-2026-0042");
  expect(de.body).toContain("Chargeback");
  expect(de.body).toContain("tr_123");
  const ru = localizedNotificationCopy(notice, "ru");
  expect(ru.title).toBe("Mollie · Счёт RE-2026-0042");
  expect(ru.body).toContain("чарджбек");
  expect(notificationHrefForRole(notice, "billing")).toBe("/invoices?invoice=inv-1");
});

it("renders payment deadlines as localized follow-up notices with the correct currency", () => {
  const notice = { kind: "order_payment_status", body: JSON.stringify({order_number:"A-1",payment_status:"overdue",received_amount:"40",remaining_amount:"60",currency:"USD"}) } as Notification;
  const copy = localizedNotificationCopy(notice,"de");
  expect(copy.title).toContain("Zahlungsfrist überschritten");
  expect(copy.body).toContain("60,00 $");
  expect(localizedNotificationCopy(notice,"ru").title).toContain("Срок оплаты истёк");
  const due = { ...notice, body: JSON.stringify({ order_number: "A-1", payment_status: "overdue", received_amount: "40", remaining_amount: "60", currency: "EUR", due_at: "2026-09-27T22:30:00Z" }) };
  expect(localizedNotificationCopy(due, "de").body).toContain("Frist: 28.09.2026 00:30");
});

it("names the open prepayment, never an open rest of an order without a required prepayment (QA D2-11)", () => {
  const required = { kind: "order_payment_status", body: JSON.stringify({ order_number: "A-2", payment_status: "partially_paid", required_amount: "300", received_amount: "100", remaining_amount: "200", currency: "EUR" }) } as Notification;
  const ru = localizedNotificationCopy(required, "ru").body ?? "";
  expect(ru).toMatch(/Предоплата: 300,00\s€/);
  expect(ru).toMatch(/Остаток предоплаты: 200,00\s€/);
  expect(localizedNotificationCopy(required, "de").body).toMatch(/Offene Vorauszahlung: 200,00\s€/);
  const legacy = { kind: "order_payment_status", body: JSON.stringify({ order_number: "A-3", payment_status: "not_required", required_amount: "0", received_amount: "600", remaining_amount: "0", currency: "EUR" }) } as Notification;
  const copy = localizedNotificationCopy(legacy, "ru");
  expect(copy.body).toMatch(/^Получено: 600,00\s€$/);
  expect(copy.body).not.toContain("Остаток");
});

it("words the daily compliance deadline digest in German and Russian", () => {
  const digest = {
    kind: "compliance_deadline_digest",
    title: "Compliance deadlines 04.03.2030",
    entity_type: "compliance_digest",
    entity_id: null,
    body: JSON.stringify({
      digest_date: "2030-03-04",
      privacy: { overdue: 2, due_soon: 1, due_soon_days: 7 },
      incidents: { within_deadline: 0, deadline_missed: 1 },
      consents: { expiring: 3, within_days: 30 },
    }),
  } as Notification;
  const de = localizedNotificationCopy(digest, "de");
  expect(de.title).toBe("Datenschutz-Fristen · 04.03.2030");
  expect(de.body).toContain("2 überfällig");
  expect(de.body).toContain("1 nach der 72-h-Frist");
  expect(de.body).toContain("in 30 Tagen ab: 3");
  const ru = localizedNotificationCopy(digest, "ru");
  expect(ru.title).toBe("Сроки по защите данных · 04.03.2030");
  expect(ru.body).toContain("просрочено 2");
  expect(notificationHrefForRole(digest, "it_admin")).toBe("/admin/compliance");
  expect(notificationHrefForRole(digest, "patient_manager")).toBeNull();
});

it("shows the overdue supplier invoice notice in German and Russian", () => {
  const notice = {
    kind: "external_invoice_overdue",
    title: "External invoice overdue for A-20260901-0007",
    body: "External invoice RE-4711 became overdue on 2026-09-20 (480.00 EUR).",
  } as Notification;
  const de = localizedNotificationCopy(notice, "de");
  expect(de.title).toBe("Eingangsrechnung überfällig: A-20260901-0007");
  expect(de.body).toContain("RE-4711");
  expect(de.body).toContain("20.09.2026");
  expect(de.body).not.toContain("External");
  const ru = localizedNotificationCopy(notice, "ru");
  expect(ru.title).toBe("Входящий счёт просрочен: A-20260901-0007");
  expect(ru.body).toContain("20.09.2026");
});

describe("task notifications", () => {
  const taskNotice = (kind: string, title: string, body: string | null) =>
    ({ id: "n-1", kind, title, body, entity_type: "concierge_task", entity_id: "task-1", is_read: false, created_at: "2026-09-26T10:00:00Z" }) as Notification;

  it("localizes the stored English task titles for staff", () => {
    expect(localizedNotificationCopy(taskNotice("operational_task_assigned", "New task", "Flowers"), "ru"))
      .toEqual({ title: "Новая задача", body: "Flowers" });
    expect(localizedNotificationCopy(taskNotice("operational_task_updated", "Task status changed", "Flowers"), "de").title)
      .toBe("Aufgabenstatus geändert");
    expect(localizedNotificationCopy(taskNotice("operational_task_comment_added", "New task comment", "Flowers"), "ru").title)
      .toBe("Новый комментарий к задаче");
    expect(localizedNotificationCopy(taskNotice("concierge_task_reminder", "Task reminder", "Flowers"), "de").title)
      .toBe("Aufgabenerinnerung");
  });

  it("localizes generated checklist task titles in the body", () => {
    const copy = localizedNotificationCopy(
      taskNotice("operational_task_assigned", "New task", "Order checklist: Review order scope and convert needs into service blocks"),
      "ru",
    );
    expect(copy.body).not.toContain("Order checklist");
  });

  it("words the author's review decision for the assignee", () => {
    expect(localizedNotificationCopy(taskNotice("operational_task_review_decision", "Task returned for rework", "Flowers"), "ru").title)
      .toBe("Задача возвращена на доработку");
    expect(localizedNotificationCopy(taskNotice("operational_task_review_decision", "Task accepted", "Flowers"), "de").title)
      .toBe("Aufgabe angenommen");
  });

  it("tells the assignee its task was cancelled (QA C-25)", () => {
    expect(localizedNotificationCopy(taskNotice("operational_task_cancelled", "Task cancelled", "Arztbrief"), "ru").title)
      .toBe("Задача отменена");
    expect(localizedNotificationCopy(taskNotice("operational_task_cancelled", "Task cancelled", "Arztbrief"), "de").title)
      .toBe("Aufgabe storniert");
  });

  it("says the old and new status and tells the assignee of a reopen or pause", () => {
    const moved = { ...taskNotice("operational_task_updated", "Task status changed", "Flowers"), params: { previous_status: "on_hold", status: "in_progress" } } as Notification;
    expect(localizedNotificationCopy(moved, "ru")).toEqual({ title: "Статус задачи изменён", body: "Flowers · На паузе → В работе" });
    expect(localizedNotificationCopy(taskNotice("operational_task_reopened", "Task reopened", "Flowers"), "de").title)
      .toBe("Aufgabe wieder geöffnet");
    expect(localizedNotificationCopy(taskNotice("operational_task_paused", "Task paused", "Flowers"), "ru").title)
      .toBe("Задача поставлена на паузу");
  });

  it("keeps unknown titles and other notification kinds unchanged", () => {
    expect(localizedNotificationCopy(taskNotice("operational_task_updated", "Something new", "Flowers"), "ru").title)
      .toBe("Something new");
    expect(localizedNotificationCopy(taskNotice("update", "New task", "Body"), "ru"))
      .toEqual({ title: "New task", body: "Body" });
  });
});

describe("interpreter work notifications", () => {
  const notice = (kind: string, body: Record<string, unknown>) =>
    ({ id: "n-2", kind, title: "English fallback", body: JSON.stringify(body), entity_type: "appointment", entity_id: "apt-1", is_read: false, created_at: "2026-09-26T10:00:00Z" }) as Notification;

  it("tells approvers which report waits and interpreters how it was decided", () => {
    const submitted = localizedNotificationCopy(notice("interpreter_report_submitted", {
      appointment_title: "Kardiologie", appointment_date: "2026-09-26", time_start: "09:30", interpreter_name: "Iwan", hours: "2.50",
    }), "ru");
    expect(submitted.title).toBe("Отчёт переводчика ждёт проверки");
    expect(submitted.body).toContain("Kardiologie · 26.09.2026 09:30");
    expect(submitted.body).toContain("Iwan · 2,5 ч");

    const rejected = localizedNotificationCopy(notice("interpreter_report_rejected", {
      appointment_title: "Kardiologie", appointment_date: "2026-09-26", notes: "Stunden prüfen",
    }), "de");
    expect(rejected.title).toBe("Dolmetscherbericht zur Überarbeitung zurückgegeben");
    expect(rejected.body).toContain("Hinweis: Stunden prüfen");

    expect(localizedNotificationCopy(notice("interpreter_report_approved", { reviewer_name: "Anna" }), "ru").body)
      .toBe("Подтвердил(а): Anna");
    expect(localizedNotificationCopy(notice("interpreter_clarification_requested", { interpreter_name: "Iwan", comment: "Adresse?" }), "de").body)
      .toBe("Iwan: Adresse?");
    const declined = localizedNotificationCopy(notice("interpreter_booking_declined", {
      appointment_title: "Kardiologie", appointment_date: "2026-09-26", interpreter_name: "Iwan", comment: "Krank",
    }), "ru");
    expect(declined.title).toBe("Переводчик отказался от назначения");
    expect(declined.body).toBe("Kardiologie · 26.09.2026 — Iwan: Krank");
  });

  it("tells the interpreter about changes of the own booking in RU and DE", () => {
    const booked = localizedNotificationCopy(notice("interpreter_booking_assigned", {
      appointment_title: "Kardiologie", appointment_date: "2026-10-02", time_start: "09:30", occurrence_count: 3,
    }), "de");
    expect(booked.title).toBe("Sie wurden als Dolmetscher gebucht");
    expect(booked.body).toBe("Kardiologie · 02.10.2026 09:30 — Bitte den Einsatz bestätigen oder ablehnen — Serie: 3 Termine");

    const batch = localizedNotificationCopy(notice("interpreter_booking_assigned", {
      appointment_title: "Kardiologie", appointment_date: "2026-10-02", time_start: "09:30",
      batch_count: 4, batch_last_date: "2026-10-05",
    }), "ru");
    expect(batch.body).toBe("Kardiologie · 02.10.2026 09:30 — Подтвердите или отклоните участие — Приёмов: 4, до 05.10.2026");

    expect(localizedNotificationCopy(notice("interpreter_booking_removed", { appointment_title: "Kardiologie" }), "ru").title)
      .toBe("Вас сняли с назначения");

    const moved = localizedNotificationCopy(notice("interpreter_appointment_rescheduled", {
      appointment_title: "Kardiologie", appointment_date: "2026-10-03", time_start: "11:00",
      previous_date: "2026-10-02", previous_time_start: "09:30", response_reset: true,
    }), "ru");
    expect(moved.title).toBe("Приём, на который вы назначены, изменён");
    expect(moved.body).toBe("Kardiologie · 03.10.2026 11:00 — Было: 02.10.2026 09:30 — Подтвердите участие ещё раз");

    const deleted = localizedNotificationCopy(notice("interpreter_appointment_cancelled", {
      appointment_title: "Kardiologie", appointment_date: "2026-10-02", deleted: true,
    }), "de");
    expect(deleted.title).toBe("Gebuchter Termin abgesagt");
    expect(deleted.body).toBe("Kardiologie · 02.10.2026 — Termin gelöscht");

    expect(localizedNotificationCopy(notice("interpreter_report_auto_rejected", {
      appointment_title: "Kardiologie", reason: "interpreter_changed",
    }), "ru").body).toBe("Kardiologie — Причина: назначен другой переводчик");
  });

  it("shows a delivered appointment reminder with its visit", () => {
    const reminder = localizedNotificationCopy(notice("appointment_reminder", {
      reminder_title: "Unterlagen mitnehmen", appointment_title: "Kardiologie", appointment_date: "2026-10-02", time_start: "09:30",
    }), "ru");
    expect(reminder.title).toBe("Напоминание по приёму");
    expect(reminder.body).toBe("Unterlagen mitnehmen — Kardiologie · 02.10.2026 09:30");
    expect(localizedNotificationCopy(notice("appointment_reminder", {}), "de").title).toBe("Terminerinnerung");
  });

  it("survives a body that is not JSON", () => {
    const broken = { ...notice("interpreter_report_approved", {}), body: "plain text" };
    expect(localizedNotificationCopy(broken, "ru")).toEqual({ title: "Отчёт переводчика подтверждён", body: null });
  });
});

describe("concierge expense and service request notifications", () => {
  const notice = (kind: string, body: string | null, title = "English fallback") =>
    ({ id: "n-3", kind, title, body, entity_type: "concierge_expense", entity_id: "e-1", is_read: false, created_at: "2026-09-26T10:00:00Z" }) as Notification;

  it("words receipt decisions in the staff language", () => {
    const submitted = localizedNotificationCopy(notice("concierge_expense_submitted", JSON.stringify({ vendor: "Blumen Koch", amount_gross: "45.50", currency: "EUR" })), "de");
    expect(submitted.title).toBe("Concierge-Beleg wartet auf Prüfung");
    expect(submitted.body).toContain("Blumen Koch");
    expect(submitted.body).toContain("45,50");
    expect(localizedNotificationCopy(notice("concierge_expense_rejected", JSON.stringify({ reason: "Unleserlich" })), "ru"))
      .toEqual({ title: "Чек консьержа отклонён", body: "Причина: Unleserlich" });
  });

  it("recovers the facts of receipts notified before the change", () => {
    const legacy = localizedNotificationCopy(notice("concierge_expense_submitted", "A new receipt from Blumen Koch for 45.50 EUR is waiting for financial review."), "ru");
    expect(legacy.title).toBe("Чек консьержа ждёт проверки");
    expect(legacy.body).toContain("Blumen Koch");
    expect(localizedNotificationCopy(notice("concierge_expense_reversed", "The posted expense was reversed. Reason: Doppelt"), "de").body)
      .toBe("Grund: Doppelt");
  });

  it("names the requested service kind and slot", () => {
    const copy = localizedNotificationCopy(
      notice("concierge_service_request", JSON.stringify({ patient_label: "PT-1 · Anna", service_kind: "transfer", title: "Airport pickup", starts_at: null }), "Patient service request: PT-1 · Anna"),
      "ru",
    );
    expect(copy.title).toBe("Запрос услуги от пациента: PT-1 · Anna");
    expect(copy.body).toBe("Трансфер · Airport pickup · без желаемого времени");
  });

  it("names a restaurant or ticket request by its category, not «Другое»", () => {
    const body = JSON.stringify({ patient_label: "PT-1 · Anna", service_kind: "other", taxonomy_name_de: "Restaurants", taxonomy_name_ru: "Рестораны", title: "Dinner", starts_at: null });
    expect(localizedNotificationCopy(notice("concierge_service_request", body), "ru").body)
      .toBe("Рестораны · Dinner · без желаемого времени");
    expect(localizedNotificationCopy(notice("concierge_service_request_withdrawn", body), "de").body)
      .toBe("Restaurants · Dinner · ohne Wunschtermin");
    const plain = JSON.stringify({ patient_label: "PT-1 · Anna", service_kind: "other", title: "Gift", starts_at: null });
    expect(localizedNotificationCopy(notice("concierge_service_request", plain), "ru").body)
      .toBe("Другое · Gift · без желаемого времени");
  });

  it("names a request the patient withdrew", () => {
    const body = JSON.stringify({ patient_label: "PT-1 · Anna", service_kind: "translation_support", title: "Opera", starts_at: null });
    expect(localizedNotificationCopy(notice("concierge_service_request_withdrawn", body), "ru")).toEqual({
      title: "Пациент отозвал запрос услуги: PT-1 · Anna",
      body: "Поддержка перевода · Opera · без желаемого времени",
    });
    expect(localizedNotificationCopy(notice("concierge_service_request_withdrawn", body), "de").title)
      .toBe("Serviceanfrage vom Patienten zurückgezogen: PT-1 · Anna");
  });

  it("asks for a decision on a concierge booking whose appointment was cancelled", () => {
    const body = JSON.stringify({ title: "Hotel Adlon", vendor_name: "Adlon", starts_at: null, reason: "appointment_cancelled" });
    expect(localizedNotificationCopy(notice("concierge_booking_decision", body), "de")).toEqual({
      title: "Termin abgesagt – Concierge-Buchung prüfen",
      body: "Hotel Adlon · Adlon. Buchung behalten oder Service stornieren",
    });
    expect(localizedNotificationCopy(notice("concierge_booking_decision", body), "ru").title)
      .toBe("Приём отменён — проверьте бронирование консьержа");
  });
});

describe("oldestNewLead", () => {
  it("selects the earliest unprocessed lead for FIFO handling", () => {
    expect(
      oldestNewLead([
        queueLead("lead-newest", "2026-09-04T10:00:00Z"),
        queueLead("lead-oldest", "2026-08-30T10:00:00Z"),
        queueLead("lead-middle", "2026-09-01T10:00:00Z"),
      ])?.id,
    ).toBe("lead-oldest");
  });

  it("returns null for an empty queue", () => {
    expect(oldestNewLead([])).toBeNull();
  });
});

describe("sortNewLeadQueue", () => {
  it("orders the selectable queue from oldest to newest", () => {
    expect(
      sortNewLeadQueue([
        queueLead("lead-newest", "2026-09-04T10:00:00Z"),
        queueLead("lead-oldest", "2026-08-30T10:00:00Z"),
        queueLead("lead-middle", "2026-09-01T10:00:00Z"),
      ]).map((lead) => lead.id),
    ).toEqual(["lead-oldest", "lead-middle", "lead-newest"]);
  });
});

function notification(entityType: string, entityId = "entity-1"): Notification {
  return {
    id: "notification-1",
    kind: "update",
    title: "Update",
    body: null,
    entity_type: entityType,
    entity_id: entityId,
    is_read: false,
    created_at: "2026-08-19T12:00:00Z",
  };
}

describe("notificationHrefForRole", () => {
  it("routes patient notifications only to portal-safe destinations", () => {
    expect(notificationHrefForRole(notification("document"), "patient")).toBe("/documents");
    expect(notificationHrefForRole(notification("recommendation"), "patient")).toBe("/recommendations");
    expect(notificationHrefForRole(notification("invoice"), "patient")).toBe("/invoices");
    expect(notificationHrefForRole(notification("privacy_request"), "patient")).toBe("/privacy");
  });

  it("opens the SOP of a review or acknowledgement notice (QA 2026-11-12 B-04)", () => {
    expect(notificationHrefForRole(notification("sop", "sop-1"), "concierge")).toBe("/sops?sop=sop-1");
    expect(notificationHrefForRole(notification("sop", "sop-1"), "ceo")).toBe("/sops?sop=sop-1");
  });

  it("opens an overdue company invoice in company finance", () => {
    expect(notificationHrefForRole(notification("external_invoice", "invoice-1"), "billing")).toBe(
      "/company-finance?provider_invoice=invoice-1",
    );
    expect(notificationHrefForRole(notification("external_invoice", "invoice-1"), "patient")).toBeNull();
  });

  it("opens Medication AI notifications on the patient's clinical workspace", () => {
    const item = notification("patient", "patient-1");
    item.kind = "medication_ai_ready";

    expect(notificationHrefForRole(item, "ceo")).toBe(
      "/patients/patient-1?tab=clinical",
    );
    expect(notificationHrefForRole(item, "patient")).toBeNull();
  });

  it("does not expose staff-only entities to patients", () => {
    expect(notificationHrefForRole(notification("patient"), "patient")).toBeNull();
    expect(notificationHrefForRole(notification("order"), "patient")).toBeNull();
    expect(notificationHrefForRole(notification("provider"), "patient")).toBeNull();
  });

  it("keeps entity-specific staff destinations", () => {
    expect(notificationHrefForRole(notification("order"), "ceo")).toBe("/orders?order=entity-1");
    expect(notificationHrefForRole(notification("concierge_service"), "concierge")).toBe("/services?service=entity-1");
    expect(notificationHrefForRole(notification("concierge_service"), "patient_manager")).toBe("/services?service=entity-1");
    expect(notificationHrefForRole(notification("concierge_task"), "concierge")).toBe("/task-manager?task=entity-1");
    expect(notificationHrefForRole(notification("concierge_task"), "billing")).toBe("/task-manager?task=entity-1");
    expect(notificationHrefForRole(notification("concierge_task"), "patient_manager")).toBe("/task-manager?task=entity-1");
    expect(notificationHrefForRole(notification("concierge_task"), "teamlead_interpreter")).toBe("/task-manager?task=entity-1");
    expect(notificationHrefForRole(notification("concierge_task"), "interpreter")).toBe("/task-manager?task=entity-1");
    expect(notificationHrefForRole(notification("concierge_expense"), "billing")).toBe(
      "/company-finance?tab=concierge-expenses&expense=entity-1",
    );
    expect(notificationHrefForRole(notification("concierge_expense"), "ceo")).toBe(
      "/company-finance?tab=concierge-expenses&expense=entity-1",
    );
    expect(notificationHrefForRole(notification("concierge_expense"), "concierge")).toBe("/task-manager");
    expect(notificationHrefForRole(
      { ...notification("concierge_expense"), body: JSON.stringify({ reason: "x", task_id: "t-7" }) },
      "concierge",
    )).toBe("/task-manager?task=t-7");
    expect(notificationHrefForRole(notification("concierge_expense"), "patient_manager")).toBeNull();
    expect(notificationHrefForRole(notification("user"), "ceo")).toBe("/admin/users");
    expect(notificationHrefForRole(notification("user"), "it_admin")).toBe("/admin/users");
    expect(notificationHrefForRole(notification("user"), "patient_manager")).toBeNull();
  });

  it("opens compliance notifications where the recipient decides them", () => {
    const retention = notification("patient", "patient-1");
    retention.kind = "privacy_request";
    expect(notificationHrefForRole(retention, "it_admin")).toBe("/admin/compliance");
    expect(notificationHrefForRole(retention, "ceo")).toBe("/admin/compliance");
    expect(notificationHrefForRole(retention, "patient_manager")).toBe("/patients?patient=patient-1");

    const incident = notification("security_incident", "incident-1");
    incident.kind = "security_incident";
    expect(notificationHrefForRole(incident, "it_admin")).toBe("/incidents");
  });

  it("opens a new patient feedback on the feedback page, not the patient (QA 2026-11-12 system-A S3-4)", () => {
    const feedback = notification("patient", "patient-1");
    feedback.kind = "feedback";
    expect(notificationHrefForRole(feedback, "ceo")).toBe("/feedback");
    expect(notificationHrefForRole(feedback, "patient_manager")).toBe("/feedback");
  });

  it("deep-links staff recommendation notices to patient clinical tab or recommendations", () => {
    const withPatient = {
      ...notification("recommendation", "rec-1"),
      params: { patient_id: "pat-42" },
    };
    expect(notificationHrefForRole(withPatient, "patient_manager")).toBe(
      "/patients/pat-42?tab=clinical",
    );
    expect(notificationHrefForRole(notification("recommendation", "rec-1"), "ceo")).toBe(
      "/recommendations",
    );
  });
});

describe("announcements in the bell", () => {
  const announcement = (id: string, variant: string) => ({ id, title: id, message: id, variant });

  it("keeps warnings and errors in the banner", () => {
    expect(
      bannerAnnouncements([
        announcement("a", "info"),
        announcement("b", "warning"),
        announcement("c", "error"),
        announcement("d", "success"),
      ]).map((item) => item.id),
    ).toEqual(["b", "c"]);
  });

  it("counts the announcements not yet seen in the bell", () => {
    const active = [announcement("a", "info"), announcement("b", "warning")];
    expect(unseenAnnouncementCount(active, [])).toBe(2);
    expect(unseenAnnouncementCount(active, ["a", "old"])).toBe(1);
    expect(unseenAnnouncementCount(active, ["a", "b"])).toBe(0);
  });
});

describe("groupNotificationEntries", () => {
  const chatNotice = (id: string, peer: string, isRead = false): Notification => ({
    ...notification("message_peer", peer),
    id,
    kind: id.startsWith("file") ? "new_file" : "new_message",
    is_read: isRead,
  });

  it("shows one entry per conversation with the number of notices", () => {
    const entries = groupNotificationEntries([
      chatNotice("file-3", "peer-a"),
      notification("order"),
      chatNotice("msg-2", "peer-a", true),
      chatNotice("msg-1", "peer-b"),
      chatNotice("msg-0", "peer-a"),
    ]);
    expect(entries.map((entry) => [entry.item.id, entry.count])).toEqual([
      ["file-3", 3],
      ["notification-1", 1],
      ["msg-1", 1],
    ]);
    expect(entries[0].unreadIds).toEqual(["file-3", "msg-0"]);
    expect(entries[0].item.is_read).toBe(false);
  });
});

describe("localizedNotificationCopy", () => {
  it("localizes successful Medication AI notifications without bilingual text", () => {
    const item = notification("patient");
    item.kind = "medication_ai_ready";
    item.title = "server fallback";
    item.body = "server fallback body";

    expect(localizedNotificationCopy(item, "ru")).toEqual({
      title: "AI-черновик готов",
      body: "Обезличенный черновик доступен для проверки по источникам.",
    });
    expect(localizedNotificationCopy(item, "de")).toEqual({
      title: "KI-Entwurf bereit",
      body: "Der de-identifizierte Entwurf kann anhand der Quellen geprüft werden.",
    });
  });

  it("localizes failed Medication AI notifications and preserves unrelated notifications", () => {
    const failed = notification("patient");
    failed.kind = "medication_ai_failed";
    expect(localizedNotificationCopy(failed, "de").title).toBe("KI-Entwurf fehlgeschlagen");

    const regular = notification("document");
    expect(localizedNotificationCopy(regular, "ru")).toEqual({
      title: regular.title,
      body: regular.body,
    });
  });
});

it("keeps an error announcement on screen while it is active", () => {
  expect(isAnnouncementDismissible({ variant: "error", dismissible: false })).toBe(false);
  expect(isAnnouncementDismissible({ variant: "warning", dismissible: true })).toBe(true);
  expect(isAnnouncementDismissible({ variant: "error" })).toBe(false);
  expect(isAnnouncementDismissible({ variant: "info" })).toBe(true);
});

describe("personnel file notifications", () => {
  const personnel = (kind: string, title: string, body: string, entityType = "personnel") =>
    ({
      id: kind,
      kind,
      title,
      body,
      entity_type: entityType,
      entity_id: entityType === "personnel" ? null : "run-1",
      is_read: false,
      created_at: "2026-10-01T06:00:00Z",
    }) as Notification;

  it("opens the matching tab of the personnel files page", () => {
    expect(
      notificationHrefForRole(personnel("personnel_intake", "Personnel file: new scan to file", ""), "ceo"),
    ).toBe("/personnel?tab=intake");
    expect(
      notificationHrefForRole(personnel("personnel_missing_documents", "x", ""), "ceo"),
    ).toBe("/personnel?tab=completeness");
    expect(
      notificationHrefForRole(
        personnel("personnel_integrity_failed", "x", "", "personnel_integrity_run"),
        "ceo",
      ),
    ).toBe("/personnel?tab=integrity");
    expect(notificationHrefForRole(personnel("personnel_intake", "x", ""), "patient")).toBeNull();
  });

  it("words the stored English notices in German and Russian", () => {
    const missing = personnel(
      "personnel_missing_documents",
      "Personnel files: documents missing for 09.2026",
      "3 expected monthly documents for 2 employees have not been archived.",
    );
    const de = localizedNotificationCopy(missing, "de");
    expect(de.title).toBe("Personalakten: Dokumente fehlen für 09.2026");
    expect(de.body).toContain("3");
    expect(de.body).toContain("2");
    expect(localizedNotificationCopy(missing, "ru").title).toContain("09.2026");

    const integrity = personnel(
      "personnel_integrity_failed",
      "Personnel files: integrity check failed",
      "4 problems found in the personnel archive. Open Personnel files → Integrity.",
      "personnel_integrity_run",
    );
    expect(localizedNotificationCopy(integrity, "de").body).toContain("Abweichungen im Archiv: 4");
    expect(localizedNotificationCopy(personnel("personnel_intake", "x", "y"), "ru").title).toBe(
      "Личные дела: новый скан",
    );
  });
});

describe("lead retention notifications", () => {
  const retention = (kind: string, title: string, body: string) =>
    ({
      id: kind,
      kind,
      title,
      body,
      entity_type: "lead",
      entity_id: "lead-1",
      is_read: false,
      created_at: "2026-10-01T06:00:00Z",
    }) as Notification;

  it("announces the automatic deletion with the date in the app format", () => {
    const warning = retention(
      "lead_retention_warning",
      "Lead will be deleted automatically",
      "Not qualified and no signed consent; deletion on 2026-10-15.",
    );
    expect(localizedNotificationCopy(warning, "ru")).toEqual({
      title: "Лид будет удалён автоматически",
      body: "Не квалифицирован и нет подписанного согласия; удаление 15.10.2026. Все документы удаляются вместе с ним.",
    });
    expect(localizedNotificationCopy(warning, "de").body).toContain("Löschung am 15.10.2026");
    expect(notificationHrefForRole(warning, "ceo")).toBe("/leads?lead=lead-1");
  });

  it("asks for a decision when a due lead cannot be deleted automatically", () => {
    const blocked = retention(
      "lead_retention_blocked",
      "Lead is due for deletion and needs a decision",
      "It has an order with an invoice or an order that could not be withdrawn.",
    );
    expect(localizedNotificationCopy(blocked, "ru").title).toBe("Срок хранения лида истёк — нужно решение");
    expect(localizedNotificationCopy(blocked, "de").title).toBe("Lead ist zur Löschung fällig – Entscheidung nötig");
  });

  it("tells staff what the patient did in the lead portal", () => {
    const submitted = retention(
      "lead_portal_submitted",
      "Patient sent the request data",
      "Personal data: 9 of 11 fields, 2 documents.",
    );
    expect(localizedNotificationCopy(submitted, "ru")).toEqual({
      title: "Пациент отправил данные заявки",
      body: "Личные данные: заполнено 9 из 11, документов: 2.",
    });
    expect(localizedNotificationCopy(submitted, "de").body).toBe("Persönliche Daten: 9 von 11 Angaben, Unterlagen: 2.");
    expect(notificationHrefForRole(submitted, "patient_manager")).toBe("/leads?lead=lead-1");
    const revoked = retention(
      "lead_portal_consent_revoked",
      "Patient withdrew the consent to process health data",
      "The patient withdrew the consent in the portal (health data). Decide on the documents already uploaded.",
    );
    expect(localizedNotificationCopy(revoked, "de").title).toBe("Einwilligung zu Gesundheitsdaten widerrufen");
    expect(localizedNotificationCopy(revoked, "ru").body).toBe(
      "Пациент отозвал согласие в портале. Решите, как действовать дальше.",
    );
    const named = { ...revoked, params: { consent: "health_data", lead_name: "Testverif-Sales Alma" } } as Notification;
    expect(localizedNotificationCopy(named, "ru").body).toBe(
      "Testverif-Sales Alma: согласие отозвано в портале. Решите, как действовать дальше.",
    );
    expect(localizedNotificationCopy(named, "de").body).toContain("Testverif-Sales Alma: Die Einwilligung");
    const minor = retention("lead_portal_minor", "Patient is under 18: issue the parents' access", "");
    expect(localizedNotificationCopy(minor, "ru").title).toBe("Пациенту меньше 18: выдайте доступ родителю");
  });

  it("asks staff to issue the patient's own login once the patient is 18", () => {
    const cameOfAge = {
      ...retention("patient_came_of_age", "Patient is 18: issue the patient's own login", "The parents' access ended."),
      entity_type: "patient",
      entity_id: "patient-1",
    } as Notification;
    expect(localizedNotificationCopy(cameOfAge, "ru").title).toBe("Пациенту исполнилось 18: выдайте собственный вход");
    expect(localizedNotificationCopy(cameOfAge, "de").title).toBe("Patient ist 18: eigenen Zugang anlegen");
    expect(notificationHrefForRole(cameOfAge, "patient_manager")).toBe("/patients?patient=patient-1");
  });

  it("asks staff to issue the lead's own login once a minor's request is 18", () => {
    const cameOfAge = {
      ...retention("lead_came_of_age", "Lead is 18: issue the lead's own login", "The parents' access ended."),
      entity_type: "lead",
      entity_id: "lead-1",
    } as Notification;
    expect(localizedNotificationCopy(cameOfAge, "ru").title).toBe("Лиду исполнилось 18: выдайте собственный вход");
    expect(localizedNotificationCopy(cameOfAge, "de").title).toBe("Lead ist 18: eigenen Zugang anlegen");
    expect(notificationHrefForRole(cameOfAge, "patient_manager")).toBe("/leads?lead=lead-1");
  });
});

describe("video call notices", () => {
  const notice = (kind: string, params: Record<string, unknown> | null) =>
    ({
      id: "n-video",
      kind,
      title: "Video call",
      body: null,
      params,
      entity_type: "video_call",
      entity_id: "call-7",
      is_read: false,
      created_at: "2026-12-13T10:00:00Z",
    }) as Notification;

  it("a_video_call_notice_opens_the_call_link_for_staff_and_patient", () => {
    const invite = notice("video_call_invite", { caller_name: "Testa Muster" });
    expect(notificationHrefForRole(invite, "patient")).toBe("/call/call-7");
    expect(notificationHrefForRole(invite, "patient_manager")).toBe("/call/call-7");
    expect(notificationHrefForRole(invite, "ceo")).toBe("/call/call-7");
    expect(notificationHrefForRole(notice("video_call_missed", null), "patient")).toBe("/call/call-7");
  });

  it("video_call_notices_are_worded_from_the_caller_name", () => {
    const invite = notice("video_call_invite", { caller_name: "Testa Muster" });
    expect(localizedNotificationCopy(invite, "ru")).toEqual({ title: "Приглашение на видеозвонок: Testa Muster", body: null });
    expect(localizedNotificationCopy(invite, "de", "patient")).toEqual({ title: "Einladung zum Videoanruf: Testa Muster", body: null });
    const missed = notice("video_call_missed", { caller_name: "Testa Muster" });
    expect(localizedNotificationCopy(missed, "ru").title).toBe("Пропущенный видеозвонок от Testa Muster");
    expect(localizedNotificationCopy(missed, "de").title).toBe("Verpasster Videoanruf von Testa Muster");
    // A caller without a name (as in the server's e-mail) is GMED.
    expect(localizedNotificationCopy(notice("video_call_missed", { caller_name: null }), "de").title).toBe(
      "Verpasster Videoanruf von GMED",
    );
    // Lead cabinet English override for video call notices.
    expect(localizedNotificationCopy(invite, "ru", "patient", "en")).toEqual({
      title: "Video call invitation: Testa Muster",
      body: null,
    });
  });

  it("renders video_call_patient_waiting and links to /call/:id", () => {
    const waiting = notice("video_call_patient_waiting", null);
    expect(localizedNotificationCopy(waiting, "ru")).toEqual({
      title: "Пациент ожидает видеозвонок",
      body: null,
    });
    expect(localizedNotificationCopy(waiting, "de")).toEqual({
      title: "Patient wartet auf den Videoanruf",
      body: null,
    });
    expect(notificationHrefForRole(waiting, "patient_manager")).toBe("/call/call-7");
    expect(notificationHrefForRole(waiting, "interpreter")).toBe("/call/call-7");
  });
});
