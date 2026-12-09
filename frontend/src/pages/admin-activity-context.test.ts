import { describe, expect, it } from "vitest";

import { de } from "@/lib/i18n/de";
import { ru } from "@/lib/i18n/ru";

import {
  activityActorLabel,
  activityChangeEntries,
  activityContextEntries,
  activityContextSummary,
} from "./admin-activity-context";

const CYRILLIC_OR_MARK = /^[^A-Za-z]*$|[А-Яа-яЁё]/;

describe("activity log: what an account change changed (QA 2026-11-10, E F-7)", () => {
  const before = { name: "QA-E Manager Eins", role: "patient_manager", email: "qa-e-pm1@gmx.de" };

  it("names the changed field with its old and new value", () => {
    const after = { ...before, name: "QA-E Manager Eins edited", revoked_profile_assignments: 0 };
    expect(activityChangeEntries(before, after, ru)).toEqual([
      { key: "change:name", label: "Имя", value: "QA-E Manager Eins → QA-E Manager Eins edited" },
    ]);
    // The table line starts with the change; "—" was all it showed before.
    expect(activityContextSummary({}, ru, activityChangeEntries(before, after, ru))).toBe(
      "Имя: QA-E Manager Eins → QA-E Manager Eins edited",
    );
  });

  it("shows a role change in words and an e-mail change as typed", () => {
    const after = { ...before, role: "billing", email: "qa-e-billing@gmx.de" };
    expect(activityChangeEntries(before, after, de).map((entry) => `${entry.label}: ${entry.value}`)).toEqual([
      "Rolle: Patientenmanager → Abrechnung",
      "E-Mail: qa-e-pm1@gmx.de → qa-e-billing@gmx.de",
    ]);
  });

  it("stays empty without both sides, without a difference and for a redacted row", () => {
    expect(activityChangeEntries(null, before, ru)).toEqual([]);
    expect(activityChangeEntries(before, undefined, ru)).toEqual([]);
    expect(activityChangeEntries(before, { ...before }, ru)).toEqual([]);
    expect(activityChangeEntries({ redacted: true }, { redacted: true }, ru)).toEqual([]);
    expect(activityContextSummary({}, ru, [])).toBe("—");
  });
});

describe("activity log details (QA E2-03)", () => {
  it("drops empty values instead of printing null", () => {
    expect(
      activityContextSummary(
        { device: null, ip: null, sessions_ended_by_limit: [] },
        ru,
      ),
    ).toBe("—");
  });

  it("translates sign-in reasons and leaves out empty keys", () => {
    expect(activityContextSummary({ reason: "unknown_email" }, ru)).toBe(
      "Причина: Неизвестный e-mail",
    );
    expect(activityContextSummary({ locked_until: null, reason: "throttled" }, de)).toBe(
      "Grund: Zu viele Versuche – vorübergehend ausgesetzt",
    );
  });

  it("formats instants as DD.MM.YYYY HH:MM in Berlin time, nanoseconds included", () => {
    const entries = activityContextEntries(
      {
        executed_at: "2026-10-12T08:49:42.241514687+00:00",
        execution: { anonymized_at: "2026-10-12T08:49:42Z" },
      },
      ru,
    );
    expect(entries).toEqual([
      { key: "executed_at", label: "Исполнено", value: "12.10.2026 10:49" },
    ]);
  });

  it("names roles, counts field lists and skips record ids", () => {
    const summary = activityContextSummary(
      {
        role: "ceo",
        visible_fields: ["birth_date", "country", "insurance"],
        patient_id: "84504b42-1111-4222-8333-944445555666",
      },
      ru,
    );
    expect(summary).toBe("Роль: Генеральный директор · Видимые поля: 3");
    expect(activityContextSummary({ access_kind: "self", fields: ["country"] }, de)).toBe(
      "Zugriff: Eigene Angaben · Geänderte Felder: 1",
    );
  });

  it("never prints a raw English key in Russian", () => {
    const summary = activityContextSummary(
      {
        reason: "wrong_password",
        failed_attempts: 2,
        password_change_required: false,
        unknown_internal_flag: "x",
        method: "POST",
        route: "/api/v1/auth/login",
        status: 401,
      },
      ru,
    );
    expect(summary).toBe("Причина: Неверный пароль · Неудачных попыток: 2 · Нужна смена пароля: Нет");
    for (const part of summary.split(" · ")) {
      expect(part.split(":")[0]).toMatch(CYRILLIC_OR_MARK);
    }
  });

  it("labels the payer's token link neutrally, system jobs as the system", () => {
    expect(activityActorLabel({ user_name: "", actor_role: null, action: "payer_link_verified" }, ru)).toBe(
      "Запрос по ссылке плательщика",
    );
    expect(
      activityActorLabel({ user_name: "", action: "payer_questionnaire_submitted", entity_type: "lead" }, de),
    ).toBe("Anfrage über den Zahler-Link");
    expect(activityActorLabel({ user_name: "", action: "sessions_expired", entity_type: "session" }, ru)).toBe(
      "Система",
    );
    expect(activityActorLabel({ user_name: "", action: "login_failure", entity_type: "auth" }, ru)).toBe(
      ru.activity_anonymous_actor,
    );
    expect(activityActorLabel({ user_name: "", actor_role: "patient", action: "payer_assigned" }, ru)).toBe(
      ru.activity_portal_actor,
    );
    expect(activityActorLabel({ user_name: "Mia Muster", action: "payer_link_sent" }, ru)).toBe("Mia Muster");
  });
});

describe("activity log values in words (QA E3-01)", () => {
  it("translates record statuses, document categories and visibility", () => {
    expect(activityContextSummary({ previous_status: "new", status: "in_progress" }, ru)).toBe(
      "Прежний статус: Новый · Статус: В работе",
    );
    expect(activityContextSummary({ category: "medical", status: "active", visibility: "internal" }, ru)).toBe(
      "Категория: Медицинский · Статус: Активен · Видимость: Внутренний",
    );
    expect(activityContextSummary({ category: "identity" }, de)).toBe("Kategorie: Ausweisdokument");
  });

  it("translates sources, kinds and languages", () => {
    expect(activityContextSummary({ source: "upload" }, ru)).toBe("Источник: Загрузка файла");
    expect(activityContextSummary({ kind: "started", status: "clear" }, ru)).toBe(
      "Вид: Оценка начата · Статус: Без замечаний",
    );
    expect(activityContextSummary({ source: "lead_payer_declaration", language: "de" }, ru)).toBe(
      "Источник: Данные о плательщике (лид) · Язык: немецкий",
    );
    expect(activityContextSummary({ language: "ru" }, de)).toBe("Sprache: Russisch");
  });

  it("labels the codes seen raw in the verification of 2026-11-10", () => {
    expect(activityContextSummary({ source: "users_workspace" }, ru)).toBe("Источник: Управление пользователями");
    expect(activityContextSummary({ reason: "parent_billing_role" }, ru)).toBe("Причина: Роль родителя в оплате");
    expect(activityContextSummary({ role: "legal_representative" }, ru)).toBe("Роль: Законный представитель");
    expect(activityContextSummary({ role: "legal_representative" }, de)).toContain("Gesetzliche Vertretung");
  });

  it("keeps an unknown code as stored", () => {
    expect(activityContextSummary({ source: "some_new_source" }, ru)).toBe("Источник: some_new_source");
  });
});

describe("activity log: stored codes in words (screens QA 2026-11-12, E F12)", () => {
  it("names reasons, sources, statuses and kinds in Russian and German", () => {
    expect(activityContextSummary({ reason: "terms_changed", source: "order_service" }, ru)).toBe(
      "Причина: Изменились условия · Источник: Услуга заказа",
    );
    expect(activityContextSummary({ previous_status: "review" }, ru)).toBe("Прежний статус: На проверке");
    expect(activityContextSummary({ kind: "task", status: "review" }, ru)).toBe(
      "Вид: Задача · Статус: На проверке",
    );
    expect(activityContextSummary({ source: "invoice_recipient" }, de)).toBe("Quelle: Rechnungsempfänger");
  });
});

describe("activity log: access matrix changes (QA 2026-11-12 S3-3, E-3)", () => {
  const cell = {
    new_value: {
      role: "sales",
      entity_type: "patient",
      field_name: "diagnosis",
      access_level: "hidden",
      condition_type: null,
    },
    previous_value: { access_level: "full", condition_type: null },
  };

  it("names role, field and the level as old → new", () => {
    expect(activityContextSummary(cell, ru)).toBe(
      "Роль: Отдел продаж · Поле: Диагнозы · Уровень доступа: Полный доступ → Скрыто",
    );
    expect(activityContextSummary(cell, de)).toBe(
      "Rolle: Vertrieb · Feld: Diagnosen · Zugriffsstufe: Vollzugriff → Ausgeblendet",
    );
  });

  it("shows the new level alone for rows written before the old one was stored", () => {
    expect(activityContextSummary({ new_value: cell.new_value }, ru)).toBe(
      "Роль: Отдел продаж · Поле: Диагнозы · Уровень доступа: Скрыто",
    );
  });

  it("counts the rules of a matrix reset", () => {
    expect(activityContextSummary({ entity_type: "patient", restored: 126, changed: 3 }, ru)).toBe(
      "Восстановлено правил: 126 · Изменено правил: 3",
    );
  });

  it("never leaks raw unknown role slugs in role fields (QA T2-26)", () => {
    expect(activityContextSummary({ role: "it_admin" }, ru)).toBe("Роль: IT-администратор");
    expect(activityContextSummary({ role: "ceo_assistant" }, de)).toBe("Rolle: CEO-Assistent");
    expect(activityContextSummary({ role: "unknown_internal_role" }, ru)).toBe(
      "Роль: Неизвестное значение",
    );
  });
});
