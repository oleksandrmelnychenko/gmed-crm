import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { t as translateCatalog } from "@/lib/i18n";

import {
  SANCTIONS_CONFIRMED_REASON,
  UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON,
  LEAD_QUESTIONNAIRE_SERVICE_OPTIONS,
  LEAD_WIZARD_SERVICE_OPTIONS,
  buildLeadAccessSearchParams,
  formatDate,
  formatDateTime,
  LEAD_QUALIFICATION_REASON,
  leadConversionRunnable,
  leadOpenBlockingReasons,
  leadErrorBlockingReasons,
  leadErrorMessage,
  leadPassportNameError,
  leadPermissions,
  leadReadinessCheckLabel,
  leadReadinessReasonLabel,
  leadTransitionKindLabel,
  normalizeLeadServiceSelection,
  prioritizeLeadById,
  resolveInitialLeadFilters,
  STATUS_OPTIONS,
  statusLabel,
  normalizeLeadServiceValue,
  updateLeadServiceSelection,
} from "./leads-model";
import { LEAD_SOURCE_SELECT_OPTIONS, guardianOwnLoginError, leadSourceLabel } from "./leads-model";
import { ApiRequestError } from "@/lib/api";

// Mirrors the readiness payload built in crates/server/src/routes/leads.rs.
const SERVER_READINESS_CHECK_KEYS = [
  "lead_qualified",
  "compliance_completed",
  "birth_date_present",
  "legal_sex_present",
  "primary_contact_present",
  "privacy_consent",
  "healthcare_consent",
  "address_present",
  "specialties_present",
  "identity_document_verified",
  "dsgvo_document_signed",
  "confidentiality_release_signed",
  "self_disclosure_signed",
  "enhanced_due_diligence_document_generated",
  "enhanced_due_diligence_document_signed",
  "contract_signed",
  "framework_document_generated",
  "order_exists",
  "order_service_ready",
  "order_document_generated",
  "order_cost_estimate_document_generated",
  "order_signed_patient",
  "order_signed_agency",
  "quote_accepted",
  "cost_estimate_document_generated",
  "debt_clear",
  "prepayment_ready",
  // QA 2026-11-10: a confirmed sanctions match (E F-5), a parent who waits for «Принято к сведению» (C-F4).
  "sanctions_clear",
  "uncounted_parents_acknowledged",
];

const SERVER_READINESS_REASONS = [
  "Compliance is not signed yet",
  "Birth date is missing",
  "Legal sex is missing",
  "Email or phone is required",
  "Privacy practices consent is missing",
  "Healthcare consent is missing",
  "Lead must be qualified before conversion",
  "Complete street, city and postal code",
  "Requested specialty is missing",
  "Identity document is not verified",
  "Signed DSGVO document is missing",
  "Signed confidentiality release is missing",
  "Patient form is not signed",
  "Enhanced due diligence document is missing",
  "Enhanced due diligence document is not signed",
  "Framework contract was terminated; create a new contract",
  "Framework contract is not signed",
  "Framework contract document is missing",
  "Onboarding order is missing",
  "Order needs at least one valid service",
  "Order document is missing",
  "Order cost estimate document is missing",
  "Customer order signature is missing",
  "Agency order signature is missing",
  "Quote is not accepted",
  "Preliminary cost calculation document is missing",
  "Medical work types are not selected",
  "Lead is already converted",
  "Contract details of the representatives are missing",
  "Payer GwG sheet is not signed",
  "Confirmed sanctions match: work with this person is stopped",
  "A parent who is not counted waits for the acknowledgement of the CEO or Sales",
];

describe("lead readiness labels", () => {
  for (const lang of ["de", "ru"] as const) {
    const tr = translateCatalog(lang);

    it(`translates every server readiness check (${lang})`, () => {
      for (const key of SERVER_READINESS_CHECK_KEYS) {
        const label = leadReadinessCheckLabel({ key, label: `raw ${key}` }, tr);
        expect(label, key).not.toBe(`raw ${key}`);
        expect(label.trim(), key).not.toBe("");
      }
    });

    it(`translates every server blocking reason (${lang})`, () => {
      for (const reason of SERVER_READINESS_REASONS) {
        const label = leadReadinessReasonLabel(reason, tr);
        expect(label, reason).not.toBe(reason);
        expect(label.trim(), reason).not.toBe("");
      }
    });
  }

  it("words the representatives' contract data per language without a catalogue key", () => {
    expect(leadReadinessReasonLabel("Contract details of the representatives are missing", translateCatalog("de")))
      .toBe("Angaben der Vertreter für den Vertrag unvollständig");
    expect(leadReadinessReasonLabel("Contract details of the representatives are missing", translateCatalog("ru")))
      .toBe("Данные представителей для договора неполные");
  });

  it("uses the server's exact words for the reasons added on 2026-11-10", () => {
    const leads = readFileSync(new URL("../../../../../crates/server/src/routes/leads.rs", import.meta.url), "utf8");
    for (const reason of [SANCTIONS_CONFIRMED_REASON, UNCOUNTED_PARENT_UNACKNOWLEDGED_REASON]) {
      // rustfmt may break the constant over two lines: compare without the layout.
      expect(leads.replace(/\s+/g, " "), reason).toContain(`"${reason}"`);
    }
    expect(leadReadinessReasonLabel(SANCTIONS_CONFIRMED_REASON, translateCatalog("ru"))).toContain("санкционным списком");
  });

  it("names the terminated framework contract in German", () => {
    expect(
      leadReadinessReasonLabel(
        "Framework contract was terminated; create a new contract",
        translateCatalog("de"),
      ),
    ).toBe("Rahmenvertrag wurde gekündigt – neuen Vertrag erstellen");
  });
});

// Every transition_kind crates/server/src/routes/leads.rs writes to the lead history.
const SERVER_LEAD_TRANSITION_KINDS = [
  "created",
  "status_change",
  "converted",
  "archived",
  "deleted",
  "promoted_to_console",
];

describe("lead history labels", () => {
  for (const lang of ["de", "ru"] as const) {
    const tr = translateCatalog(lang);

    it(`names every transition the server records (${lang})`, () => {
      for (const kind of SERVER_LEAD_TRANSITION_KINDS) {
        const label = leadTransitionKindLabel(kind, tr);
        expect(label, kind).not.toBe(tr.common_unknown_value);
        expect(label.trim(), kind).not.toBe("");
      }
    });

    it(`names every lead status (${lang})`, () => {
      for (const status of [...STATUS_OPTIONS, "converted"]) {
        expect(statusLabel(status, tr), status).not.toBe(tr.common_unknown_value);
      }
    });
  }
});

describe("lead release permissions", () => {
  it("gives the Concierge the grid without detail or mutation rights", () => {
    expect(leadPermissions("concierge")).toEqual({
      canViewPage: true,
      canOpen: false,
      canEdit: false,
      canCreate: false,
      canConvert: false,
    });
  });

  // Owner 2026-10-11: the CEO Assistant reads everything and changes nothing (QA 2026-11-10, E F-2).
  it("lets the CEO assistant open the lead card without any mutation right", () => {
    expect(leadPermissions("ceo_assistant")).toEqual({
      canViewPage: true,
      canOpen: true,
      canEdit: false,
      canCreate: false,
      canConvert: false,
    });
    // Without the right to see leads at all the card stays closed.
    expect(leadPermissions({ role: "ceo_assistant", capabilities: [] }).canOpen).toBe(false);
  });

  it("keeps full lead operations for CEO", () => {
    expect(leadPermissions("ceo")).toEqual({
      canViewPage: true,
      canOpen: true,
      canEdit: true,
      canCreate: true,
      canConvert: true,
    });
  });

  it("lets Sales edit leads without converting them", () => {
    expect(leadPermissions("sales")).toEqual({
      canViewPage: true,
      canOpen: true,
      canEdit: true,
      canCreate: true,
      canConvert: false,
    });
  });

  it("prefers the capabilities reported by /me over the role mirror", () => {
    expect(leadPermissions({ role: "sales", capabilities: ["leads.view"] }).canEdit).toBe(false);
    expect(
      leadPermissions({ role: "concierge", capabilities: ["leads.view", "leads.edit"] }).canOpen,
    ).toBe(true);
  });
});

describe("lead questionnaire services", () => {
  it("keeps every service option from the questionnaire contract", () => {
    expect(LEAD_QUESTIONNAIRE_SERVICE_OPTIONS).toEqual([
      "driver",
      "concierge",
      "medical-transport",
      "air-ambulance",
      "business-aviation",
      "none",
      "not-sure",
    ]);
  });

  it("normalizes transport aliases without rewriting legacy custom values", () => {
    expect(normalizeLeadServiceValue("medical_transport")).toBe("medical-transport");
    expect(normalizeLeadServiceValue("AIR_AMBULANCE")).toBe("air-ambulance");
    expect(normalizeLeadServiceValue("not_sure")).toBe("not-sure");
    expect(normalizeLeadServiceValue("interpreter")).toBe("interpreter_support");
    expect(normalizeLeadServiceValue("translator")).toBe("interpreter_support");
    expect(normalizeLeadServiceValue("concierge_support")).toBe("concierge");
    expect(normalizeLeadServiceValue("airport_transfer")).toBe("driver");
    expect(normalizeLeadServiceValue("medical_support")).toBe("medical_support");
  });

  it("always offers interpreter support in the staff wizard", () => {
    expect(LEAD_WIZARD_SERVICE_OPTIONS).toContain("interpreter_support");
  });

  it("removes contradictory exclusive choices from imported services", () => {
    expect(normalizeLeadServiceSelection([
      "none",
      "driver",
      "interpreter",
      "not_sure",
    ])).toEqual(["driver", "interpreter_support"]);
  });

  it("deduplicates legacy aliases from imported service payloads", () => {
    expect(normalizeLeadServiceSelection([
      "concierge_support",
      "concierge",
      "airport_transfer",
      "driver",
    ])).toEqual(["concierge", "driver"]);
  });

  it("keeps none and not-sure mutually exclusive with actual services", () => {
    expect(updateLeadServiceSelection(["driver", "concierge"], "none", true)).toEqual([
      "none",
    ]);
    expect(updateLeadServiceSelection(["none"], "translator", true)).toEqual([
      "interpreter_support",
    ]);
    expect(updateLeadServiceSelection(["interpreter_support"], "not-sure", true)).toEqual([
      "not-sure",
    ]);
  });
});

describe("lead received timestamp", () => {
  it("formats both the date and minute-level time", () => {
    // 09:45 in Berlin (CEST, UTC+2).
    expect(formatDateTime("2026-04-02T07:45:00Z", "de-DE", "-")).toBe(
      "02.04.2026 09:45",
    );
  });

  it("shows Berlin time whatever the browser zone", () => {
    // 23:30 in Berlin, already 28 Sep in Kyiv.
    expect(formatDateTime("2026-09-27T21:30:00Z", "de-DE", "-")).toBe("27.09.2026 23:30");
    // 00:30 in Berlin, still 27 Sep in UTC.
    expect(formatDateTime("2026-09-27T22:30:00Z", "de-DE", "-")).toBe("28.09.2026 00:30");
    expect(formatDate("2026-09-27T22:30:00Z", "de-DE", "-")).toBe(formatDate("2026-09-28", "de-DE", "-"));
  });

  it("keeps the configured fallback for a missing value", () => {
    expect(formatDateTime(null, "ru-RU", "-")).toBe("-");
  });
});

describe("lead errors", () => {
  const ru = (ruText: string) => ruText;
  const de = (_ruText: string, deText: string) => deText;

  it("explains exactly which personal data prevent the medical record", () => {
    const error = Object.assign(new Error("Lead master data is incomplete for a prospect patient"), {
      status: 422, body: { missing: ["date_of_birth", "legal_sex", "date_of_birth", "unexpected_server_key"] },
    });
    expect(leadErrorMessage(error, ru)).toBe("На шаге «Данные клиента» заполните: дату рождения, пол согласно документам. После этого можно продолжить медицинскую часть.");
    expect(leadErrorMessage(error, de)).toContain("Geburtsdatum, Geschlecht laut Ausweisdokument");
    expect(leadErrorMessage(error, ru)).not.toContain("unexpected_server_key");
    expect(leadErrorMessage(new Error("Lead master data is incomplete for a prospect patient"), ru)).toContain("имя, фамилию, дату рождения и пол согласно документам");
  });

  it("says in the user's language that the uploaded file is already on record", () => {
    const duplicate = Object.assign(new Error("This file is already uploaded"), {
      status: 409, body: { error: "duplicate_document", message: "This file is already uploaded" },
    });
    expect(leadErrorMessage(duplicate, ru)).toBe("Этот файл уже загружен.");
    expect(leadErrorMessage(duplicate, de)).toBe("Diese Datei ist bereits hochgeladen.");
  });

  it("words a refused dead-domain address like the client-side domain warning", () => {
    const refused = Object.assign(new Error("The domain of this e-mail address accepts no mail"), {
      status: 422, body: { error: "email_domain_no_mail", field: "email" },
    });
    expect(leadErrorMessage(refused, ru)).toBe("Домен этого адреса электронной почты не принимает почту — проверьте адрес");
    expect(leadErrorMessage(refused, de)).toContain("empfängt keine E-Mails");
    const named = Object.assign(new Error("The domain of this e-mail address accepts no mail"), {
      status: 422, body: { error: "email_domain_no_mail", field: "email", email: "Anna@Dead.example" },
    });
    expect(leadErrorMessage(named, ru)).toBe("Домен «dead.example» не принимает почту — проверьте адрес");
  });

  it("says the losing parent first hands over the payer or recipient role (owner 2026-11-30)", () => {
    const refusal = (role: string) => new ApiRequestError("custody_change_payer_role", {
      status: 409,
      code: "custody_change_payer_role",
      body: { code: "custody_change_payer_role", role, contact_name: "Jonas Becker" },
    });
    expect(leadErrorMessage(refusal("payer"), ru)).toBe(
      "Родитель, который теряет опеку (Jonas Becker), указан плательщиком — сначала укажите другого плательщика.",
    );
    expect(leadErrorMessage(refusal("invoice_recipient"), de)).toContain("bitte zuerst einen anderen Rechnungsempfänger angeben");
  });

  it("names the real reason when a converted lead rejects intake work", () => {
    // The backend answers 409, whose generic text ("data changed, reload") would mislead.
    const conflict = Object.assign(new Error("Converted lead must use its patient context"), { status: 409 });
    expect(leadErrorMessage(conflict, ru)).toContain("Лид уже конвертирован в пациента");
    expect(leadErrorMessage(conflict, de)).toContain("bereits in einen Patienten umgewandelt");
  });

  it("explains why a lead with an invoiced order cannot be closed", () => {
    const conflict = Object.assign(
      new Error(
        "The lead's order already has invoices; settle or cancel the order in the order card before closing the lead",
      ),
      { status: 409 },
    );
    expect(leadErrorMessage(conflict, ru)).toContain("По заказу лида уже есть счета");
    expect(leadErrorMessage(conflict, de)).toContain("bereits Rechnungen");
  });

  it("sends a patient-first lead to the intake wizard instead of asking for a reload", () => {
    const conflict = Object.assign(
      new Error("Patient-first lead requires a prospect patient before conversion"),
      { status: 409 },
    );
    expect(leadErrorMessage(conflict, ru)).toContain("«Обработать»");
    expect(leadErrorMessage(conflict, ru)).not.toContain("Обновите страницу");
  });

  it("translates known backend messages in both interface languages", () => {
    expect(leadErrorMessage(new Error("Case intake is incomplete"), ru)).toBe(
      "Заполните причину обращения и анамнез",
    );
    expect(leadErrorMessage(new Error("Case intake is incomplete"), de)).toBe(
      "Anliegen und Anamnese vollständig ausfüllen",
    );
    // A parent's access on a converted lead is managed on the patient record (H6).
    expect(leadErrorMessage(new Error("The lead is converted; manage the access on the patient record"), de))
      .toContain("Patientenakte");
    expect(leadErrorMessage(new Error("Invalid legal_sex"), ru)).toBe(
      "Выберите пол по документам",
    );
    expect(leadErrorMessage(new Error("Invalid legal_sex"), de)).toBe(
      "Geschlecht laut Ausweisdokument auswählen",
    );
    expect(leadErrorMessage(new Error("Email is already used by another person"), ru)).toBe(
      "Этот адрес электронной почты уже используется другим человеком: найдите его заявку или карточку через поиск по этому адресу",
    );
    expect(leadErrorMessage(new Error("Phone is already used by another person"), de)).toBe(
      "Diese Telefonnummer wird bereits von einer anderen Person verwendet: Anfrage oder Patientenakte über die Suche nach dieser Nummer finden",
    );
    const noWorkTypes = new Error("Select medical work types before creating the preliminary cost calculation");
    expect(leadErrorMessage(noWorkTypes, ru)).toContain("медицинские виды работ");
    expect(leadErrorMessage(noWorkTypes, de)).toContain("medizinischen Leistungsarten");
  });

  it("localizes structured backend validation messages without leaking field keys", () => {
    const prepaymentError = Object.assign(
      new Error("prepayment_amount must be a non-negative decimal"),
      { status: 422 },
    );

    expect(leadErrorMessage(prepaymentError, ru)).toBe(
      "Сумма необходимой предоплаты: укажите число не меньше нуля",
    );
    expect(leadErrorMessage(prepaymentError, de)).toBe(
      "Erforderlicher Vorauszahlungsbetrag: eine Zahl größer oder gleich null eingeben",
    );
    expect(leadErrorMessage(new Error("Service quantity must be greater than zero"), ru)).toBe(
      "Количество услуги: укажите число больше нуля",
    );
    expect(leadErrorMessage(new Error("VAT rate must be between 0 and 100"), de)).toBe(
      "Mehrwertsteuersatz: einen Wert zwischen 0 und 100 eingeben",
    );
    expect(leadErrorMessage(new Error("unknown_amount must be a valid number"), ru)).toBe(
      "укажите корректное число",
    );
  });

  it("keeps every structured blocking reason returned by a lead gate", () => {
    const error = Object.assign(new Error("Lead is not qualification-ready"), {
      status: 422,
      body: {
        blocking_reasons: [
          "Birth date is missing",
          "Healthcare consent is missing",
          "Birth date is missing",
        ],
      },
    });

    expect(leadErrorBlockingReasons(error)).toEqual([
      "Birth date is missing",
      "Healthcare consent is missing",
    ]);
  });

  it("uses localized HTTP fallbacks without leaking English", () => {
    const forbidden = Object.assign(new Error("Unexpected policy failure"), { status: 403 });
    const expired = Object.assign(new Error("invalid_token"), { status: 401 });
    const tooLarge = Object.assign(new Error("Payload Too Large"), { status: 413 });

    expect(leadErrorMessage(expired, ru)).toBe("Сессия завершена. Войдите снова");
    expect(leadErrorMessage(expired, de)).toBe("Sitzung abgelaufen. Bitte erneut anmelden");
    expect(leadErrorMessage(forbidden, ru)).toBe("Недостаточно прав для этого действия");
    expect(leadErrorMessage(forbidden, de)).toBe("Keine Berechtigung für diese Aktion");
    expect(leadErrorMessage(tooLarge, ru)).not.toMatch(/payload|large/i);
    expect(leadErrorMessage(tooLarge, de)).not.toMatch(/payload|large/i);
  });

  it("replaces unknown English errors but preserves already localized messages", () => {
    expect(leadErrorMessage(new Error("Unexpected dependency error"), ru)).toBe(
      "Не удалось выполнить действие. Повторите попытку",
    );
    expect(leadErrorMessage(new Error("Unexpected dependency error"), de)).toBe(
      "Aktion konnte nicht abgeschlossen werden. Bitte erneut versuchen",
    );
    expect(leadErrorMessage(new Error("Проверьте данные"), ru)).toBe("Проверьте данные");
    expect(leadErrorMessage(new Error("Bitte Daten prüfen"), de)).toBe("Bitte Daten prüfen");
  });
});

it("explains the existing-parent repeat workflow rather than suggesting a different email", () => {
  const cause = { body: { code: "existing_parent_patient_use_repeat_intake", patient_id: "parent-patient" } };
  expect(leadErrorMessage(cause, (ru) => ru)).toContain("повторное обращение");
  expect(leadErrorMessage(cause, (_ru, de) => de)).toContain("erneute Anfrage");
  expect(leadErrorMessage(cause, (ru) => ru)).not.toContain("другую электронную почту");
});

it("«Создать пациента» runs when only the qualification blocks: the conversion qualifies (owner decision 2026-10-23)", () => {
  const blocked = (...reasons: string[]) => ({ conversion_ready: false, blocking_reasons: reasons });
  expect(leadConversionRunnable({ conversion_ready: true, blocking_reasons: [] }, "qualified")).toBe(true);
  expect(leadConversionRunnable(blocked(LEAD_QUALIFICATION_REASON), "in_progress")).toBe(true);
  expect(leadConversionRunnable(blocked(LEAD_QUALIFICATION_REASON), "new")).toBe(true);
  // Any other blocker keeps it disabled.
  expect(leadConversionRunnable(blocked(LEAD_QUALIFICATION_REASON, "Patient form is not signed"), "in_progress")).toBe(false);
  expect(leadConversionRunnable(blocked("Patient form is not signed"), "qualified")).toBe(false);
  // A lead out of work is not qualified by the conversion.
  expect(leadConversionRunnable(blocked(LEAD_QUALIFICATION_REASON), "not_qualified")).toBe(false);
  expect(leadConversionRunnable(blocked(), "in_progress")).toBe(false);
  expect(leadConversionRunnable(null, "in_progress")).toBe(false);
});

it("the «what is left» list leaves out the qualification the conversion does itself (live QA 2026-10-24)", () => {
  const readiness = (...reasons: string[]) => ({ blocking_reasons: reasons });
  expect(leadOpenBlockingReasons(readiness(LEAD_QUALIFICATION_REASON), "in_progress")).toEqual([]);
  expect(leadOpenBlockingReasons(readiness(LEAD_QUALIFICATION_REASON, "Patient form is not signed"), "new"))
    .toEqual(["Patient form is not signed"]);
  // A lead out of work is not qualified by the conversion: the blocker stays.
  expect(leadOpenBlockingReasons(readiness(LEAD_QUALIFICATION_REASON), "not_qualified")).toEqual([LEAD_QUALIFICATION_REASON]);
  expect(leadOpenBlockingReasons(null, "new")).toEqual([]);
});

describe("QA 2026-10-25 lead texts", () => {
  const tx = (ru: string) => ru;
  it("offers only sources with a label (the server refuses others)", () => {
    const unknown = leadSourceLabel("no_such_source", translateCatalog("ru"));
    for (const value of LEAD_SOURCE_SELECT_OPTIONS) {
      expect(leadSourceLabel(value, translateCatalog("ru"))).not.toBe(unknown);
    }
  });
  it("explains 409 use_patient_access and links the parent's own request when named", () => {
    const plain = new ApiRequestError("This login is also the parent's own patient login; reset it there", {
      status: 409, code: "use_patient_access", body: { error: "use_patient_access", message: "x" },
    });
    expect(leadErrorMessage(plain, tx)).toBe("У этого человека своя заявка — выдайте пароль в его заявке.");
    expect(guardianOwnLoginError(plain)).toEqual({ href: null, target: null });
    const conflict = (body: Record<string, unknown>) =>
      new ApiRequestError("x", { status: 409, code: "use_patient_access", body: { error: "use_patient_access", ...body } });
    // The own request first, opened in the wizard …
    expect(guardianOwnLoginError(conflict({ own_lead_id: "lead-7", patient_id: "patient-3" })))
      .toEqual({ href: "/leads?lead=lead-7&view=wizard", target: "lead" });
    // … else the patient record …
    expect(guardianOwnLoginError(conflict({ own_lead_id: null, patient_id: "patient-3" })))
      .toEqual({ href: "/patients/patient-3", target: "patient" });
    // … else only the message.
    expect(guardianOwnLoginError(conflict({ own_lead_id: null, patient_id: null }))).toEqual({ href: null, target: null });
    expect(leadErrorMessage(conflict({ own_lead_id: "lead-7" }), tx)).toBe("У этого человека своя заявка — выдайте пароль в его заявке.");
    expect(guardianOwnLoginError(new ApiRequestError("x", { status: 409, code: "other", body: {} }))).toBeNull();
    // As the server sends it: `error: "Conflict"`, the code beside it.
    const real = new ApiRequestError("x", { status: 409, code: "Conflict", body: { error: "Conflict", code: "use_patient_access", own_lead_id: null, patient_id: "patient-9" } });
    expect(guardianOwnLoginError(real)).toEqual({ href: "/patients/patient-9", target: "patient" });
  });
  it("names a refused representative key at the contact (F-11)", () => {
    const refused = new ApiRequestError("x", {
      status: 422,
      code: "trusted_contact_not_representative",
      body: { error: "trusted_contact_not_representative", contact_id: "c1", contact_field: "citizenships" },
    });
    expect(leadErrorMessage(refused, tx)).toBe("Гражданство и данные о рождении указываются только для родителя, опекуна или представителя");
    const invalid = new ApiRequestError("x", { status: 422, body: { error: "invalid_field", contact_id: "c1", contact_field: "birth_country" } });
    expect(leadErrorMessage(invalid, tx)).toBe("Выберите страну рождения из списка");
  });
});

describe("readiness check payer_identified (backend 2026-10-25)", () => {
  const tx = (ru: string) => ru;
  it("labels the check and the reason, and explains the 422 of the conversion", () => {
    expect(leadReadinessCheckLabel({ key: "payer_identified", label: "raw" }, translateCatalog("ru"))).toBe("Плательщик идентифицирован (анкета и документ)");
    expect(leadReadinessReasonLabel("Third-party payer is not identified", translateCatalog("de")))
      .toBe("Fragebogen des Zahlers über den Link ausfüllen lassen oder die auf Papier unterschriebene Selbstauskunft und den Ausweis des Zahlers hochladen");
    const refused = new ApiRequestError("Lead is not conversion-ready", {
      status: 422,
      code: "payer_not_identified",
      body: { error: "Unprocessable Entity", code: "payer_not_identified", blocking_reasons: ["Third-party payer is not identified"] },
    });
    expect(leadErrorMessage(refused, tx)).toBe("Заполните анкету плательщика по ссылке или загрузите подписанную на бумаге Selbstauskunft и документ плательщика");
  });
});

describe("leadPassportNameError (QA T9-13, T6-19)", () => {
  const tx = (ru: string) => ru;

  it("refuses a new name the lead cabinet would not take, as for a parent", () => {
    expect(leadPassportNameError("T9 Adam", "", tx)).toBe("Только латинские буквы, как в загранпаспорте.");
    expect(leadPassportNameError("Олександра", null, tx)).toBe("Только латинские буквы, как в загранпаспорте.");
    expect(leadPassportNameError("Adam2", "Adam", tx)).toBe("Только латинские буквы, как в загранпаспорте.");
  });

  it("takes passport spellings and leaves an empty or unchanged stored name alone", () => {
    expect(leadPassportNameError("Zoë Müller-Łukasz O'Neil", "", tx)).toBeNull();
    expect(leadPassportNameError("  ", "", tx)).toBeNull();
    // A name stored before the rule still saves with the rest of the step.
    expect(leadPassportNameError(" T9  Adam ", "T9 Adam", tx)).toBeNull();
  });
});

describe("lead access-request deep-link helpers", () => {
  const persisted = {
    status: "new",
    leadType: "medical",
    source: "website",
    country: "UA",
    includeArchived: "false",
  };

  it("clears conflicting persisted filters and includes archived/converted leads on ?access=<id>", () => {
    const filters = resolveInitialLeadFilters(new URLSearchParams("access=lead-99"), persisted);
    expect(filters).toEqual({
      search: "",
      status: "",
      leadType: "",
      email: "",
      phone: "",
      source: "",
      country: "",
      includeArchived: "true",
    });
  });

  it("preserves remembered filters when neither ?access nor dashboard counter params are present", () => {
    const filters = resolveInitialLeadFilters(new URLSearchParams(""), persisted);
    expect(filters).toMatchObject(persisted);
  });

  it("removes ?access and conflicting URL filter params in one step", () => {
    const next = buildLeadAccessSearchParams(
      new URLSearchParams("access=lead-99&status=new&archived=true&created_within_days=7&foo=bar"),
    );
    expect(next.get("access")).toBeNull();
    expect(next.get("status")).toBeNull();
    expect(next.get("archived")).toBeNull();
    expect(next.get("created_within_days")).toBeNull();
    expect(next.get("foo")).toBe("bar");
  });

  it("moves the target lead to index 0 so it renders expanded on page 1", () => {
    const rows = [{ id: "lead-1" }, { id: "lead-2" }, { id: "lead-99" }];
    expect(prioritizeLeadById(rows, "lead-99").map((row) => row.id)).toEqual(["lead-99", "lead-1", "lead-2"]);
    expect(prioritizeLeadById(rows, "lead-1").map((row) => row.id)).toEqual(["lead-1", "lead-2", "lead-99"]);
    expect(prioritizeLeadById(rows, "missing").map((row) => row.id)).toEqual(["lead-1", "lead-2", "lead-99"]);
    expect(prioritizeLeadById(rows, null).map((row) => row.id)).toEqual(["lead-1", "lead-2", "lead-99"]);
  });
});
