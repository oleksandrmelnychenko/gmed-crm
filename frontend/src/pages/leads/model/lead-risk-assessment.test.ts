import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import {
  RISK_BLOCK_KEYS,
  RISK_TRIGGER_KEYS,
  normalizeLeadRiskAssessment,
  riskAssessmentStarted,
  riskAvailableDecisions,
  riskBlockLabel,
  riskCanRestart,
  riskCanWithdraw,
  riskDecisionErrorText,
  riskCauseLabel,
  riskDisplayedScore,
  riskEventLabel,
  riskGateErrorText,
  representativeDocumentFieldsMissing,
  representativeDocumentFocus,
  representativeCardPlace,
  representativeDocumentSlot,
  gwgSheetSignatureNotice,
  representativeMissingText,
  riskLevelTone,
  riskMissingLabel,
  riskPointsLine,
  riskReasonValid,
  riskReviewerRoleEligible,
  riskShowsPreview,
  riskStatusLabel,
  riskSubjectLabel,
  riskSuggestedBlocks,
  riskTriggerLabel,
  riskTriggerStateLabel,
  riskVariantLabel,
} from "./lead-risk-assessment";
import { normalizeFollowUpAnswers, normalizeRequestReason, normalizeStaffIdDataMarks } from "./lead-risk-intake";

const ru = (text: string) => text;
const de = (_ru: string, text: string) => text;

/** A level-2 lead: a Russian citizen living in Russia (T1 + T2 on list 1), a friend pays (T4 + T5). */
function levelTwo(patch: Record<string, unknown> = {}) {
  return {
    started_at: "2026-10-07T08:00:00Z",
    status: "review_required",
    level: 2,
    points: 4,
    patient_points: 4,
    payer_points: 3,
    knockout: false,
    triggers: [
      { key: "T1", subject: "patient", variant: "list_1", points: 2, active: true, first_fired_at: "2026-10-07T08:00:00Z", blocks: ["F"] },
      { key: "T2", subject: "patient", variant: "list_1", points: 2, active: false, first_fired_at: "2026-10-07T08:00:00Z", blocks: ["F"] },
      { key: "T4", subject: "payer", variant: null, points: 1, active: true, first_fired_at: "2026-10-07T08:00:00Z", blocks: ["A", "B", "C", "D"] },
      { key: "T5", subject: "payer", variant: null, points: 2, active: true, first_fired_at: "2026-10-07T08:00:00Z", blocks: ["A", "B"] },
    ],
    blocks: {
      A: { open: true, party: "cabinet", answered: false, missing: ["funds_sources"] },
      F: { open: true, party: "cabinet", answered: true, missing: [] },
      D: { open: false, party: "payer_link", answered: false, missing: [] },
    },
    requested_blocks: [],
    follow_up_answered_at: null,
    review_notice: true,
    preview: null,
    decisions: [],
    history: [{ id: "e1", at: "2026-10-07T08:00:00Z", kind: "started", level: 2, points: 4, cause: "cabinet", actor_name: null }],
    pending_proposal: null,
    config_version: 1,
    can_decide: true,
    can_confirm: false,
    four_eyes_required: false,
    reviewers_available: 2,
    ...patch,
  };
}

describe("the risk assessment of a lead (staff)", () => {
  it("reads the server's answer with every key present", () => {
    const assessment = normalizeLeadRiskAssessment(levelTwo())!;
    expect(assessment.level).toBe(2);
    expect(assessment.points).toBe(4);
    expect(assessment.triggers.map((trigger) => trigger.key)).toEqual(["T1", "T2", "T4", "T5"]);
    expect(assessment.triggers[1]).toMatchObject({ active: false, variant: "list_1", blocks: ["F"] });
    // The blocks in letter order, unknown letters dropped.
    expect(assessment.blocks.map((block) => block.key)).toEqual(["A", "D", "F"]);
    expect(assessment.blocks[1]).toMatchObject({ party: "payer_link", open: false });
    expect(assessment.history[0]).toMatchObject({ kind: "started", cause: "cabinet" });
    expect(riskPointsLine(assessment, ru)).toBe("4 (большее из: пациент 4 · плательщик 3)");
  });

  it("is nothing for an answer that is not one", () => {
    for (const value of [null, [], "x", {}, { level: 2 }]) {
      expect(normalizeLeadRiskAssessment(value)).toBeNull();
    }
  });

  it("puts any K.o. trigger on level 3, whatever the points", () => {
    const assessment = normalizeLeadRiskAssessment(
      levelTwo({
        level: 1,
        points: 0,
        triggers: [{ key: "T14", subject: "patient", points: 0, active: true, first_fired_at: null, blocks: ["H"] }],
      }),
    )!;
    expect(assessment.knockout).toBe(true);
    expect(assessment.level).toBe(3);
    // Four-eyes removed (owner 2026-10-25): level 3 stays level 3, the server flag is false.
    expect(assessment.four_eyes_required).toBe(false);
    expect(riskLevelTone(assessment.level)).toBe("error");
    expect(riskLevelTone(2)).toBe("warning");
    expect(riskLevelTone(1)).toBe("success");
  });

  it("shows the live preview before the start and for a grandfathered lead", () => {
    const preview = { level: 2, points: 4, patient_points: 4, payer_points: 0, knockout: false, triggers: [{ key: "T1", subject: "patient", variant: "list_1", points: 2 }] };
    const notStarted = normalizeLeadRiskAssessment({ started_at: null, status: null, preview, can_decide: true })!;
    expect(riskAssessmentStarted(notStarted)).toBe(false);
    expect(riskShowsPreview(notStarted)).toBe(true);
    expect(riskDisplayedScore(notStarted).level).toBe(2);
    expect(riskCanRestart(notStarted)).toBe(true);
    expect(riskAvailableDecisions(notStarted)).toEqual([]);
    const grandfathered = normalizeLeadRiskAssessment({ ...levelTwo({ status: "grandfathered", level: 1, points: 0, triggers: [] }), preview })!;
    expect(riskAssessmentStarted(grandfathered)).toBe(false);
    expect(riskDisplayedScore(grandfathered).points).toBe(4);
    expect(riskCanRestart(grandfathered)).toBe(true);
    expect(riskCanRestart(normalizeLeadRiskAssessment(levelTwo())!)).toBe(false);
    expect(riskCanRestart({ ...grandfathered, can_decide: false })).toBe(false);
  });

  it("preserves country-question preview without promoting it to a started assessment", () => {
    const preview = { level: 1, points: 2, patient_points: 2, payer_points: 0, triggers: [{ key: "T1", subject: "patient", variant: "list_1", points: 2 }] };
    const value = normalizeLeadRiskAssessment({
      started_at: null, status: null, level: null, points: null, triggers: [],
      before_submit: true, preview, can_decide: false, can_restart: true,
      blocks: { L: { open: true, party: "cabinet", answered: false, missing: ["pep_self", "sanctions_links"] } },
    })!;
    expect(value.before_submit).toBe(true);
    expect(value.blocks).toEqual([{ key: "L", open: true, party: "cabinet", answered: false, missing: ["pep_self", "sanctions_links"] }]);
    expect(value.started_at).toBeNull();
    expect(value.triggers).toEqual([]);
    expect(value.points).toBe(0);
    expect(riskDisplayedScore(value).points).toBe(2);
    expect(riskAssessmentStarted(value)).toBe(false);
    expect(riskAvailableDecisions(value)).toEqual([]);
    expect(riskCanRestart(value)).toBe(true);
    for (const before_submit of [undefined, false, "true"]) {
      expect(normalizeLeadRiskAssessment({ preview, before_submit })?.before_submit).toBe(false);
    }
  });

  it("offers the decisions by level and status", () => {
    const two = normalizeLeadRiskAssessment(levelTwo())!;
    expect(riskAvailableDecisions(two)).toEqual(["release", "request_more", "reject"]);
    // Level 1 needs no release, but staff may still ask or reject.
    const one = normalizeLeadRiskAssessment(levelTwo({ level: 1, points: 2, status: "clear" }))!;
    expect(riskAvailableDecisions(one)).toEqual(["request_more", "reject"]);
    // A release may follow a reject.
    expect(riskAvailableDecisions({ ...one, status: "rejected" })).toEqual(["release", "request_more"]);
    expect(riskAvailableDecisions({ ...two, status: "released" })).toEqual(["request_more", "reject"]);
    // Nothing for a non-reviewer or while a proposal waits.
    expect(riskAvailableDecisions({ ...two, can_decide: false })).toEqual([]);
    const proposed = normalizeLeadRiskAssessment(
      levelTwo({ level: 3, status: "proposed", pending_proposal: { id: "d1", decision: "release", reason: "Herkunft geprüft", decided_by_name: "Test CEO", decided_at: "2026-10-07T09:00:00Z" } }),
    )!;
    expect(riskAvailableDecisions(proposed)).toEqual([]);
    // A confirmed sanctions match is final: no release (QA 2026-10-11 N-09).
    const sanctioned = normalizeLeadRiskAssessment(levelTwo({ level: 3, sanctions_confirmed: true }))!;
    expect(sanctioned.sanctions_confirmed).toBe(true);
    expect(riskAvailableDecisions(sanctioned)).toEqual(["request_more", "reject"]);
    expect(normalizeLeadRiskAssessment(levelTwo())!.sanctions_confirmed).toBe(false);
  });

  it("says since when a sticky trigger no longer holds, a corrected answer as such (QA 2026-10-11 A-51)", () => {
    const assessment = normalizeLeadRiskAssessment(
      levelTwo({
        level: 3,
        triggers: [
          { key: "T14", subject: "patient", points: 0, active: false, first_fired_at: "2026-10-11T19:07:58Z", inactive_since: "2026-10-11T19:08:10Z", blocks: ["H"] },
          { key: "T2", subject: "patient", variant: "list_1", points: 2, active: false, first_fired_at: "2026-10-07T08:00:00Z", inactive_since: "2026-10-09T08:00:00Z", blocks: ["F"] },
          { key: "T9", subject: "patient", points: 4, active: true, first_fired_at: "2026-10-11T19:00:00Z", inactive_since: "2026-10-09T08:00:00Z", blocks: ["C"] },
        ],
      }),
    )!;
    const date = (value: string) => value.slice(0, 10).split("-").reverse().join(".");
    const [pep, residence, cash] = assessment.triggers;
    expect(pep.inactive_since).toBe("2026-10-11T19:08:10Z");
    expect(riskTriggerStateLabel(pep, ru, date)).toBe("ответ изменён на «Нет» 11.10.2026 · триггер сохраняется");
    expect(riskTriggerStateLabel(pep, de, date)).toBe("Antwort auf „Nein“ geändert 11.10.2026 · Auslöser bleibt bestehen");
    expect(riskTriggerStateLabel({ ...pep, inactive_since: null }, ru, date)).toBe("ответ изменён на «Нет» · триггер сохраняется");
    expect(riskTriggerStateLabel(residence, ru, date)).toBe("зафиксирован (данные изменились) 09.10.2026");
    // A parent’s PEP answer: the role or the person changed, not necessarily the answer (QA 2026-11-03, R-F4).
    expect(riskTriggerStateLabel({ ...pep, subject: "representative" }, ru, date)).toBe("зафиксирован (данные изменились) 11.10.2026 · триггер сохраняется");
    // An active trigger has no "since": the date is ignored.
    expect(cash.inactive_since).toBeNull();
    expect(riskTriggerStateLabel(cash, ru, date)).toBe("действует");
    expect(riskTriggerLabel("T16", ru)).toBe("Подтверждённое совпадение с санкционным списком");
  });

  it("lets one reviewer release or reject at level 3 directly (four-eyes removed 2026-10-25)", () => {
    const three = normalizeLeadRiskAssessment(levelTwo({ level: 3, points: 9, reviewers_available: 1, four_eyes_required: false }))!;
    expect(three.four_eyes_required).toBe(false);
    expect(riskAvailableDecisions(three)).toEqual(expect.arrayContaining(["release", "reject", "request_more"]));
  });

  it("lets any reviewer withdraw an old proposal", () => {
    const proposal = { id: "d1", decision: "reject", reason: "Mittelherkunft unklar", decided_by: "user-1", decided_by_name: "Test CEO", decided_at: null };
    const pending = normalizeLeadRiskAssessment(levelTwo({ level: 3, pending_proposal: proposal, can_confirm: true }))!;
    // The server does not say: any reviewer.
    expect(pending.can_withdraw).toBeNull();
    expect(riskCanWithdraw(pending)).toBe(true);
    expect(riskCanWithdraw({ ...pending, can_decide: false })).toBe(false);
    // The server's answer wins.
    expect(riskCanWithdraw({ ...pending, can_withdraw: false })).toBe(false);
    expect(riskCanWithdraw({ ...pending, can_decide: false, can_withdraw: true })).toBe(true);
    // No proposal, nothing to withdraw; and no new decision while one waits.
    expect(riskAvailableDecisions(pending)).toEqual([]);
    expect(riskCanWithdraw(normalizeLeadRiskAssessment(levelTwo())!)).toBe(false);
  });

  it("suggests the blocks of the triggers neither requested nor answered yet", () => {
    const assessment = normalizeLeadRiskAssessment(levelTwo({ requested_blocks: ["b"] }))!;
    expect(assessment.requested_blocks).toEqual(["B"]);
    // F is answered already: not pre-ticked (asking it again re-opens it for the lead).
    expect(riskSuggestedBlocks(assessment)).toEqual(["A", "C", "D"]);
  });

  it("requires a reason of at least 10 characters", () => {
    expect(riskReasonValid("kurz")).toBe(false);
    expect(riskReasonValid("   zehn Zeichen   ")).toBe(true);
  });

  it("names every trigger, block and status in both languages", () => {
    for (const key of RISK_TRIGGER_KEYS) {
      expect(riskTriggerLabel(key, ru)).not.toBe(key);
      expect(riskTriggerLabel(key, de)).not.toBe(key);
    }
    for (const key of RISK_BLOCK_KEYS) {
      expect(riskBlockLabel(key, de)).not.toBe(key);
    }
    expect(riskStatusLabel("proposed", de)).toBe("Wartet auf Bestätigung (alter Vorschlag)");
    expect(riskStatusLabel(null, ru)).toBe("Не начата");
  });

  it("says why a trigger was withdrawn: a false positive or a valid identity document", () => {
    const event = (cause: string) => ({
      id: "e1",
      at: null,
      kind: "trigger_withdrawn",
      level: 1,
      points: 2,
      cause,
      actor_name: null,
      status: null,
    });
    expect(riskEventLabel(event("hit_decision"), de)).toBe("Auslöser zurückgenommen (falsch positiv)");
    expect(riskEventLabel(event("cabinet"), de)).toBe("Auslöser zurückgenommen (Voraussetzung entfallen)");
    expect(riskEventLabel(event("staff"), ru)).toBe("Триггер снят (условие больше не выполняется)");
  });

  it("names staff's send for the client, not the patient (QA 2026-11-30)", () => {
    const sent = (actorStaff: boolean) => ({
      id: "e2", at: null, kind: "follow_up_answered", level: 1, points: 0,
      cause: "cabinet", actor_name: "Paula Managerin", actor_staff: actorStaff, status: null,
    });
    expect(riskEventLabel(sent(true), ru)).toBe("Сотрудник отправил доп. сведения за клиента");
    expect(riskEventLabel(sent(false), ru)).toBe("Пациент отправил доп. сведения");
    expect(riskCauseLabel("cabinet", ru, true)).toBe("сотрудник за клиента");
    expect(riskCauseLabel("cabinet", ru)).toBe("кабинет пациента");
    const normalized = normalizeLeadRiskAssessment({
      lead_id: "l1", started_at: "2026-11-30T10:00:00Z", follow_up_answered_by_staff: true, history: [sent(true)],
    });
    expect(normalized?.follow_up_answered_by_staff).toBe(true);
    expect(normalized?.history[0]?.actor_staff).toBe(true);
  });

  it("explains the server's decision errors", () => {
    const error = (code: string, status = 409) => new ApiRequestError(code, { status, code, body: { error: code } });
    expect(riskDecisionErrorText(error("four_eyes_same_user"), de)).toBeNull();
    expect(riskDecisionErrorText(error("proposal_pending"), ru)).toBe("Есть старое предложение — подтвердите или отзовите его.");
    expect(riskDecisionErrorText(error("assessment_changed"), ru)).toContain("Оценка изменилась");
    expect(riskDecisionErrorText(error("sanctions_confirmed"), ru)).toBe(
      "Подтверждено совпадение с санкционным списком: разрешение невозможно. Обновите страницу.",
    );
    expect(riskDecisionErrorText(error("reason_required", 422), ru)).toContain("минимум 10 символов");
    expect(riskDecisionErrorText(error("forbidden", 403), de)).toContain("CEO");
    expect(riskDecisionErrorText(error("something_else", 500), de)).toBeNull();
    expect(riskDecisionErrorText(new Error("x"), de)).toBeNull();
    expect(riskGateErrorText(error("risk_review_required"), de)).toContain("Risikobewertung");
    expect(riskGateErrorText(error("payer_gate_blocked"), de)).toBeNull();
    expect(riskGateErrorText(new ApiRequestError("Unprocessable Entity", {
      status: 422,
      code: "Unprocessable Entity",
      body: { error: "Unprocessable Entity", code: "representative_details_incomplete" },
    }), ru)).toContain("родителей");
    // The patient's own GwG sheet with an expired document (owner 2026-10-22).
    const expired = new ApiRequestError("Unprocessable Entity", {
      status: 422,
      code: "Unprocessable Entity",
      body: {
        error: "Unprocessable Entity",
        code: "representative_details_incomplete",
        scope: "person",
        missing: ["patient_id_issuing_authority", "patient_id_document_expired"],
      },
    });
    const text = riskGateErrorText(expired, ru) ?? "";
    expect(text).toContain("Подтвердить идентификацию нельзя");
    expect(text).toContain("пациент — кем выдан документ, документ просрочен — нужен действующий");
    expect(text).toContain("«Документ, удостоверяющий личность»");
    expect(representativeDocumentSlot(expired)).toBe("patient");
    // Only the second parent's validity is missing: one place, no card, no cabinet (QA 2026-11-10).
    const validity = riskGateErrorText(new ApiRequestError("Unprocessable Entity", {
      status: 422,
      code: "Unprocessable Entity",
      body: { code: "representative_details_incomplete", missing: ["rep2_id_valid_until"] },
    }), ru) ?? "";
    expect(validity).toContain("не хватает документов родителей");
    expect(validity).toContain("шаге «Документы»");
    expect(validity).not.toContain("кнопка ✎");
    expect(validity).not.toContain("В кабинете можно запросить");
  });

  it("names deputies only from eligible roles", () => {
    expect(riskReviewerRoleEligible("patient_manager", true)).toBe(true);
    expect(riskReviewerRoleEligible("billing", true)).toBe(true);
    for (const role of ["sales", "ceo_assistant", "interpreter", "teamlead_interpreter"]) {
      expect(riskReviewerRoleEligible(role, true)).toBe(false);
    }
    expect(riskReviewerRoleEligible("it_admin", false)).toBe(false);
  });
});

describe("trigger-flow additions to the portal state", () => {
  it("reads the staff marks of the identity document data", () => {
    expect(normalizeStaffIdDataMarks({ id_document_unreadable: true, id_data_entered_by_name: " Ben Muster ", id_data_entered_at: "2026-10-07T10:00:00Z" })).toEqual({
      id_document_unreadable: true,
      id_data_entered_by_name: "Ben Muster",
      id_data_entered_at: "2026-10-07T10:00:00Z",
    });
    // An unset flag is no answer of anybody.
    expect(normalizeStaffIdDataMarks({ id_document_unreadable: false })).not.toHaveProperty("id_document_unreadable");
  });

  it("reads the follow-up answers with ISO codes upper-cased", () => {
    const answers = normalizeFollowUpAnswers({ former_citizenships: ["ru", "", 3], pep_country: "at", stay_reason: "work" });
    expect(answers.former_citizenships).toEqual(["RU"]);
    expect(answers.pep_country).toBe("AT");
    expect(answers.stay_reason).toBe("work");
    expect(answers.sanctions_link_name).toBeNull();
  });

  it("reads the lead's reason for the request in either shape", () => {
    expect(normalizeRequestReason({ request_reason: { text: " Rückenschmerzen ", updated_at: "2026-10-07T08:00:00Z" } })).toEqual({
      text: "Rückenschmerzen",
      updated_at: "2026-10-07T08:00:00Z",
    });
    expect(normalizeRequestReason({ request_reason: "Knie", request_reason_updated_at: "2026-10-06T08:00:00Z" })).toEqual({
      text: "Knie",
      updated_at: "2026-10-06T08:00:00Z",
    });
    expect(normalizeRequestReason({ portal_concern: { text: "Kopf" } })).toEqual({ text: "Kopf", updated_at: null });
    expect(normalizeRequestReason({ request_reason: "  " })).toBeNull();
    expect(normalizeRequestReason({})).toBeNull();
  });
});

describe("block I asks for a current identity copy (QA 2026-10-12)", () => {
  it("never speaks of a second document: a lead without any document gets the block too", () => {
    expect(riskMissingLabel("id_document_upload", ru)).toBe("актуальная копия документа личности (файл)");
    expect(riskMissingLabel("id_document_upload", de)).toBe("aktuelle Kopie des Ausweisdokuments (Datei)");
    expect(riskMissingLabel("id_document_upload", ru)).not.toContain("второй");
  });
});

describe("T16 of the invoice recipient (QA 2026-10-12, round 3)", () => {
  it("names the recipient, not the payer, for a confirmed hit of the recipient alone", () => {
    const assessment = normalizeLeadRiskAssessment({
      status: "review_required",
      level: 3,
      points: 0,
      knockout: true,
      triggers: [
        { key: "T16", subject: "payer", variant: "recipient", points: 0, knockout: true, active: true, first_fired_at: "2026-10-12T08:00:00Z" },
        { key: "T16", subject: "patient", variant: "somewhere", points: 0, knockout: true, active: true, first_fired_at: "2026-10-12T08:00:00Z" },
      ],
    });
    const [recipient, patient] = assessment.triggers;
    expect(recipient.variant).toBe("recipient");
    expect(patient.variant).toBeNull();
    expect(patient.representative_id).toBeNull();
    expect(patient.representative_name).toBeNull();
    expect(riskSubjectLabel(recipient.subject, ru, recipient.variant)).toBe("получатель счёта");
    expect(riskSubjectLabel(recipient.subject, de, recipient.variant)).toBe("Rechnungsempfänger");
    expect(riskSubjectLabel("payer", ru)).toBe("плательщик");
    expect(riskVariantLabel("recipient", ru)).toBe("");
  });

  it("names the representative a trigger concerns", () => {
    // The trigger names the representative by id (QA 2026-10-24, B-6); a trigger stored before
    // the id existed names the one representative on file and with several stays "представитель".
    const anna = { id: "rep-1", name: "Anna Muster" };
    const otto = { id: "rep-2", name: "Otto Muster" };
    const of = (representative_id: string | null, representative_name: string | null = null) => ({ representative_id, representative_name });
    expect(riskSubjectLabel("representative", ru, null, [anna, otto], of("rep-2"))).toBe("представитель: Otto Muster");
    expect(riskSubjectLabel("representative", de, null, [anna, otto], of("rep-2"))).toBe("Vertreter: Otto Muster");
    // The assessment lists only the representatives with country questions: a PEP "yes" of a
    // parent without a listed country is named by the name the trigger carries.
    expect(riskSubjectLabel("representative", ru, null, [anna], of("rep-2", "Otto Muster"))).toBe("представитель: Otto Muster");
    // An id nobody answers to does not borrow the one listed person's name.
    expect(riskSubjectLabel("representative", ru, null, [anna], of("rep-9"))).toBe("представитель");
    expect(riskSubjectLabel("representative", ru, null, [], of("rep-9", " "))).toBe("представитель");
    // Without an id (stored before 2026-10-24): the single-representative heuristic.
    expect(riskSubjectLabel("representative", ru, null, [anna], of(null))).toBe("представитель: Anna Muster");
    expect(riskSubjectLabel("representative", ru, null, [anna])).toBe("представитель: Anna Muster");
    expect(riskSubjectLabel("representative", de, null, [anna])).toBe("Vertreter: Anna Muster");
    expect(riskSubjectLabel("representative", ru, null, [anna, otto])).toBe("представитель");
    expect(riskSubjectLabel("representative", ru, null, [{ id: "rep-3", name: " " }])).toBe("представитель");
    expect(riskSubjectLabel("representative", ru)).toBe("представитель");
    expect(riskSubjectLabel("patient", ru, null, [anna])).toBe("пациент");
  });
});

describe("the contract gate names the missing parent details (staff report 2026-10-19)", () => {
  const ru = (text: string) => text;
  const de = (_ru: string, text: string) => text;

  it("groups the missing fields by parent", () => {
    expect(representativeMissingText(["rep1_date_of_birth", "rep1_street", "rep2_id_upload", "rep2_id_valid_until"], ru)).toBe(
      "Не хватает: первый родитель / представитель — дата рождения, улица и дом; второй родитель — скан документа, срок действия документа.",
    );
    expect(representativeMissingText(["rep2_phone"], de)).toBe("Es fehlt: zweiter Elternteil — Telefon.");
    expect(representativeMissingText([], ru)).toBeNull();
    expect(representativeMissingText(undefined, ru)).toBeNull();
  });

  it("names what a generated GwG sheet still lacks before its signature is confirmed", () => {
    expect(gwgSheetSignatureNotice({ missing: ["rep2_phone"], scope: "person" }, de)).toBe(
      "Der Bogen wurde erstellt, die Unterschrift kann aber noch nicht bestätigt werden. Es fehlt: zweiter Elternteil — Telefon.",
    );
    expect(gwgSheetSignatureNotice({ missing: [] }, de)).toBeNull();
    expect(gwgSheetSignatureNotice(null, de)).toBeNull();
  });

  it("names a paying organisation's gaps as the signature refusal does, not as representatives", () => {
    const notice = gwgSheetSignatureNotice({ missing: ["legal_form", "seat_address", "id_upload"], scope: "payer" }, ru);
    expect(notice).toBe(
      "Лист создан, но подпись на нём пока нельзя будет подтвердить. Не хватает данных организации-плательщика: правовая форма, юридический адрес, скан документа представителя. "
      + "Эти данные организация-плательщик вносит по своей ссылке, либо их вносит сотрудник с подписанной бумажной анкеты («Анкета плательщика» → «На бумаге» в разделе «Кто платит»); затем сформируйте лист заново.",
    );
    expect(notice).not.toContain("представители —");
  });

  it("adds the list to the contract refusal", () => {
    const error = new ApiRequestError("x", {
      status: 422,
      code: "representative_details_incomplete",
      body: { code: "representative_details_incomplete", missing: ["rep1_citizenships"] },
    });
    expect(riskGateErrorText(error, ru)).toContain("Не хватает: первый родитель / представитель — гражданство.");
    // Walk-through 2026-10-24: the text names the parent's card, not only «Данные клиента».
    expect(riskGateErrorText(error, ru)).toContain("блок «Родитель или законный представитель» — кнопка ✎ у родителя, раздел «Адрес и данные для анкеты GwG»");
    expect(riskGateErrorText(error, de)).toContain("Block „Elternteil oder gesetzlicher Vertreter“");
    expect(representativeCardPlace(["agent_street"], ru)).toContain("«Лица и учреждения»");
    expect(representativeCardPlace(["patient_id_valid_until"], ru)).toBe("шаг «Данные клиента»");
  });

  it("sends the parents' PEP and sanctions answers to the client's questionnaire (release QA C S3-1)", () => {
    const only = representativeCardPlace(["rep1_pep_self", "rep1_sanctions_links"], ru);
    expect(only).toContain("«Анкета клиента»");
    expect(only).not.toContain("«Адрес и данные для анкеты GwG»");
    const mixed = representativeCardPlace(["rep1_street", "rep1_pep_related"], ru);
    expect(mixed).toContain("«Адрес и данные для анкеты GwG»");
    expect(mixed).toContain("«Анкета клиента»");
  });

  it("names only the person of a per-person document (DEV 2026-10-19)", () => {
    const error = new ApiRequestError("x", {
      status: 422,
      code: "representative_details_incomplete",
      body: { code: "representative_details_incomplete", scope: "person", missing: ["rep2_phone"] },
    });
    const text = riskGateErrorText(error, ru) ?? "";
    expect(text).toContain("данные этого лица");
    expect(text).not.toContain("Перед договором");
    expect(text).toContain("Не хватает: второй родитель — телефон.");
    // A phone is no document field: no hint to the documents step.
    expect(text).not.toContain("шаге «Документы»");
  });

  it("sends staff to the documents step for missing document data (DEV 2026-10-22)", () => {
    const error = new ApiRequestError("x", {
      status: 422,
      code: "representative_details_incomplete",
      body: {
        code: "representative_details_incomplete",
        scope: "person",
        missing: ["rep1_id_document_type", "rep1_id_document_number", "rep1_id_valid_until"],
      },
    });
    const text = riskGateErrorText(error, ru) ?? "";
    expect(text).toContain("Не хватает: первый родитель / представитель — вид документа, номер документа, срок действия документа.");
    expect(text).toContain("шаге «Документы», блок «Документ, удостоверяющий личность»");
    expect(riskGateErrorText(error, de)).toContain("Schritt „Unterlagen“");
    expect(representativeDocumentFieldsMissing(["rep2_authority_upload"])).toBe(true);
    expect(representativeDocumentFieldsMissing(["rep1_street", "rep1_citizenships"])).toBe(false);
    expect(representativeDocumentFieldsMissing(null)).toBe(false);
    expect(representativeDocumentSlot(error)).toBe("rep1");
    const phoneOnly = new ApiRequestError("x", {
      status: 422,
      code: "representative_details_incomplete",
      body: { code: "representative_details_incomplete", missing: ["rep2_phone", "rep2_id_upload"] },
    });
    expect(representativeDocumentSlot(phoneOnly)).toBe("rep2");
    expect(representativeDocumentSlot(new Error("x"))).toBeNull();
  });

  it("points at the proof of authority when only that is missing (DEV 2026-10-27)", () => {
    const authority = new ApiRequestError("x", {
      status: 422,
      code: "representative_details_incomplete",
      body: { code: "representative_details_incomplete", scope: "person", missing: ["rep1_authority_upload"] },
    });
    const text = riskGateErrorText(authority, ru) ?? "";
    expect(text).toContain("не хватает документов этого лица");
    expect(text).not.toContain("не годится");
    expect(text).toContain("Загрузите подтверждение полномочий");
    expect(text).toContain("«Документы представителей»");
    expect(representativeDocumentFocus(authority)).toBe("authority");
    expect(representativeDocumentSlot(authority)).toBe("rep1");
    const both = new ApiRequestError("x", {
      status: 422,
      code: "representative_details_incomplete",
      body: { code: "representative_details_incomplete", missing: ["rep1_authority_upload", "rep1_id_document_number"] },
    });
    expect(representativeDocumentFocus(both)).toBe("identity");
    expect(representativeDocumentFocus(new Error("x"))).toBeNull();
  });
});
