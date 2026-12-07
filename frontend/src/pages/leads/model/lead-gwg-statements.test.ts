import { describe, expect, it } from "vitest";

describe("the details of blocks H and J", () => {
  const stated = {
    pep_self: false as boolean | null,
    pep_related: true as boolean | null,
    sanctions_links: true as boolean | null,
    pep_office: "Bürgermeister",
    pep_country: "UA",
    pep_period: "2010–2014",
    pep_relationship: "Vater",
    pep_wealth_origin: "Gehalt",
    sanctions_link_name: "ACME",
    sanctions_link_kind: "business",
    sanctions_link_since_extent: "seit 2019",
    stay_reason: "work",
  };

  it("show next to a yes only, as the Patientenformular prints them", () => {
    expect(declaredFollowUpDetails(stated)).toEqual(stated);
    const own = declaredFollowUpDetails({ ...stated, pep_self: true, pep_related: false, sanctions_links: false });
    expect(own).toMatchObject({ pep_office: "Bürgermeister", pep_relationship: null, sanctions_link_name: null, sanctions_link_kind: null });
    const none = declaredFollowUpDetails({ ...stated, pep_related: null, sanctions_links: null });
    expect(none).toMatchObject({ pep_office: null, pep_country: null, pep_period: null, pep_wealth_origin: null, sanctions_link_since_extent: null, stay_reason: "work" });
  });
});

import {
  normalizeLeadPortalBilling,
  normalizeLeadPortalIntake,
  normalizeLeadPortalPayerLink,
  normalizeLeadRepresentation,
  type LeadGwgIdentification,
  type LeadPortalBilling,
  type LeadRepresentation,
  type LeadRepresentative,
} from "../data/lead-portal-intake-api";
import {
  answerLabel,
  billingStatements,
  complianceFlagLabel,
  complianceFlagsLine,
  contactChannelsLabel,
  custodyLabel,
  custodyStatement,
  declaredFollowUpDetails,
  gwgLegalAnswers,
  hasBillingStatements,
  hasGwgStatements,
  hasRepresentationStatements,
  idDocumentTypeLabel,
  idDocumentValidity,
  ownAccountStatement,
  payerOrganisationStatements,
  portalInvoiceTo,
  paymentMethodLabel,
  paymentRouteByPayerLine,
  paymentRouteByPayerNote,
  representationStatements,
  representationWarnings,
  representationWarningText,
  representativeAddress,
  representativeName,
  representativeRoleLabel,
  salutationLabel,
} from "./lead-gwg-statements";
import { gwgStatementsTitle } from "./lead-gwg-statements";

const ru = (text: string) => text;
const de = (_ru: string, text: string) => text;

const EMPTY_IDENTIFICATION: LeadGwgIdentification = {
  salutation: null,
  former_names: null,
  birth_place: null,
  birth_country: null,
  habitual_residence_country: null,
  contact_channels: [],
  id_document_type: null,
  id_document_number: null,
  id_issuing_authority: null,
  id_issuing_country: null,
  id_issued_on: null,
  id_valid_until: null,
  pep_self: null,
  pep_self_details: null,
  pep_related: null,
  pep_related_details: null,
  high_risk_country: null,
  high_risk_country_code: null,
  sanctions_links: null,
  sanctions_links_details: null,
  payment_background: null,
  declared_correct_at: null,
  // Trigger flow 2026-10-07: who entered the document data, the follow-up answers F / B / H / J.
  id_data_entered_by_name: null,
  id_data_entered_at: null,
  residence_since: null,
  other_residences: null,
  former_citizenships: [],
  stay_reason: null,
  stay_reason_details: null,
  relationship_since: null,
  pep_office: null,
  pep_country: null,
  pep_period: null,
  pep_relationship: null,
  pep_wealth_origin: null,
  sanctions_link_name: null,
  sanctions_link_kind: null,
  sanctions_link_since_extent: null,
};

describe("GwG statements in the portal state of a lead", () => {
  it("has none when an older backend does not send them", () => {
    const intake = normalizeLeadPortalIntake({ lead_id: "lead-1", fill_mode: "patient" });
    expect(intake?.identification).toBeNull();
    expect(intake?.identification_updated_at).toBeNull();
    expect(intake?.identification_hidden).toBe(false);
    expect(intake?.identity_documents).toEqual([]);
    expect(hasGwgStatements(intake)).toBe(false);
  });

  it("knows when the server keeps the statements from the caller's role", () => {
    expect(normalizeLeadPortalIntake({ lead_id: "lead-1", identification_hidden: true })?.identification_hidden).toBe(true);
    expect(normalizeLeadPortalIntake({ lead_id: "lead-1", identification_hidden: false })?.identification_hidden).toBe(false);
  });

  it("keeps what the lead stated and fills every missing key", () => {
    const intake = normalizeLeadPortalIntake({
      lead_id: "lead-1",
      identification: {
        salutation: "ms",
        birth_place: " Kyiv ",
        birth_country: "UA",
        contact_channels: ["email", "messenger"],
        id_valid_until: "2031-04-30",
        pep_self: false,
        sanctions_links: true,
        sanctions_links_details: "Example Trading Ltd.",
      },
      identification_updated_at: "2026-10-05T09:20:00Z",
      identity_documents: [
        { id: "doc-1", file_name: "pass.pdf", uploaded_at: "2026-10-05T09:10:00Z", reviewed: false },
      ],
    });
    expect(intake?.identification).toEqual({
      ...EMPTY_IDENTIFICATION,
      salutation: "ms",
      birth_place: "Kyiv",
      birth_country: "UA",
      contact_channels: ["email", "messenger"],
      id_valid_until: "2031-04-30",
      pep_self: false,
      sanctions_links: true,
      sanctions_links_details: "Example Trading Ltd.",
    });
    expect(intake?.identification_updated_at).toBe("2026-10-05T09:20:00Z");
    expect(intake?.identity_documents).toEqual([
      { id: "doc-1", file_name: "pass.pdf", uploaded_at: "2026-10-05T09:10:00Z", reviewed: false },
    ]);
  });

  it("drops values of a wrong shape", () => {
    for (const identification of ["text", 7, [], true]) {
      expect(normalizeLeadPortalIntake({ lead_id: "lead-1", identification })?.identification).toBeNull();
    }
    const intake = normalizeLeadPortalIntake({
      lead_id: "lead-1",
      identification: {
        salutation: 5,
        former_names: "   ",
        contact_channels: ["phone", 3, "", null],
        id_issued_on: { year: 2020 },
        pep_self: "yes",
        pep_related: 1,
        high_risk_country: true,
      },
      identification_updated_at: 1759656000,
      identity_documents: [
        null,
        "pass.pdf",
        { file_name: "no-id.pdf" },
        { id: "doc-2", file_name: 9, uploaded_at: null, reviewed: "true" },
      ],
    });
    expect(intake?.identification).toEqual({
      ...EMPTY_IDENTIFICATION,
      contact_channels: ["phone"],
      high_risk_country: true,
    });
    expect(intake?.identification_updated_at).toBeNull();
    expect(intake?.identity_documents).toEqual([{ id: "doc-2", file_name: "", uploaded_at: null, reviewed: false }]);
    expect(normalizeLeadPortalIntake({ lead_id: "lead-1", identity_documents: { id: "doc-1" } })?.identity_documents).toEqual([]);
  });

  it("tells a lead who entered nothing from one who answered", () => {
    const state = (patch: Partial<LeadGwgIdentification> = {}) => ({
      identification: { ...EMPTY_IDENTIFICATION, ...patch },
      identification_updated_at: null,
      identity_documents: [],
    });
    expect(hasGwgStatements(null)).toBe(false);
    expect(hasGwgStatements(state())).toBe(false);
    // A "no" is an answer too.
    expect(hasGwgStatements(state({ pep_self: false }))).toBe(true);
    expect(hasGwgStatements(state({ contact_channels: ["email"] }))).toBe(true);
    expect(hasGwgStatements(state({ birth_place: "Kyiv" }))).toBe(true);
    expect(hasGwgStatements({ ...state(), identification_updated_at: "2026-10-05T09:20:00Z" })).toBe(true);
    expect(
      hasGwgStatements({
        ...state(),
        identification: null,
        identity_documents: [{ id: "doc-1", file_name: "pass.pdf", uploaded_at: null, reviewed: false }],
      }),
    ).toBe(true);
  });
});

describe("labels of the lead's statements", () => {
  it("names salutation, document type and contact channels in both languages", () => {
    expect(salutationLabel("mr", ru)).toBe("Господин");
    expect(salutationLabel("ms", de)).toBe("Frau");
    expect(salutationLabel("none", de)).toBe("Keine Anrede");
    expect(idDocumentTypeLabel("passport", ru)).toBe("Паспорт");
    expect(idDocumentTypeLabel("id_card", de)).toBe("Personalausweis");
    expect(idDocumentTypeLabel("residence_permit", de)).toBe("Aufenthaltstitel");
    expect(contactChannelsLabel(["messenger", "email", "email"], ru)).toBe("E-mail, Мессенджер");
    expect(contactChannelsLabel(["phone"], de)).toBe("Telefon");
  });

  it("shows an unknown value as it is and an empty one as nothing", () => {
    expect(salutationLabel("mx", ru)).toBe("mx");
    expect(salutationLabel("constructor", ru)).toBe("constructor");
    expect(salutationLabel(null, ru)).toBe("");
    expect(idDocumentTypeLabel(undefined, de)).toBe("");
    expect(contactChannelsLabel(["fax", "phone"], ru)).toBe("Телефон, fax");
    expect(contactChannelsLabel([], ru)).toBe("");
    expect(contactChannelsLabel(null, ru)).toBe("");
  });

  it("tells yes, no and not answered apart", () => {
    expect([true, false, null, undefined].map((value) => answerLabel(value, ru))).toEqual([
      "Да",
      "Нет",
      "Не отвечено",
      "Не отвечено",
    ]);
    expect([true, false, null].map((value) => answerLabel(value, de))).toEqual(["Ja", "Nein", "Nicht beantwortet"]);
  });
});

describe("validity of the identity document", () => {
  const today = "2026-10-05";

  it("is expired from the day after the last day of validity", () => {
    expect(idDocumentValidity("2026-10-04", today)).toBe("expired");
    expect(idDocumentValidity("2026-10-05", today)).toBe("valid");
    expect(idDocumentValidity("2031-04-30", today)).toBe("valid");
    expect(idDocumentValidity("2019-12-31", today)).toBe("expired");
  });

  it("is missing without a readable date", () => {
    expect(idDocumentValidity(null, today)).toBe("missing");
    expect(idDocumentValidity(undefined, today)).toBe("missing");
    expect(idDocumentValidity("", today)).toBe("missing");
    expect(idDocumentValidity("soon", today)).toBe("missing");
  });
});

describe("legal questions", () => {
  it("lists the four answers and keeps details only for a yes", () => {
    const answers = gwgLegalAnswers(
      {
        ...EMPTY_IDENTIFICATION,
        pep_self: true,
        pep_self_details: " Member of parliament, 2021–2024 ",
        pep_related: false,
        pep_related_details: "left over",
        high_risk_country: true,
        high_risk_country_code: "IR",
      },
      ru,
      "ru",
    );
    expect(answers.map((item) => [item.key, item.answer, item.details])).toEqual([
      ["pep_self", true, "Member of parliament, 2021–2024"],
      ["pep_related", false, ""],
      ["high_risk_country", true, "Иран"],
      ["sanctions_links", null, ""],
    ]);
    expect(answers.every((item) => item.question.length > 0)).toBe(true);
  });

  it("names the high-risk country in the language of the user", () => {
    const answers = gwgLegalAnswers(
      { ...EMPTY_IDENTIFICATION, high_risk_country: true, high_risk_country_code: "KP" },
      de,
      "de",
    );
    expect(answers.find((item) => item.key === "high_risk_country")?.details).toBe("Nordkorea");
    expect(answers[0].question).toContain("PEP");
  });
});

describe("own economic interest from the payer declaration", () => {
  it("is not answered without a declaration or without the answer", () => {
    expect(ownAccountStatement(null)).toEqual({ answer: null, beneficialOwner: "" });
    expect(ownAccountStatement(undefined)).toEqual({ answer: null, beneficialOwner: "" });
    expect(ownAccountStatement({ acts_on_own_account: null })).toEqual({ answer: null, beneficialOwner: "" });
    // The stored default is not an answer.
    expect(ownAccountStatement({ acts_on_own_account: true, own_account_answered: false })).toEqual({
      answer: null,
      beneficialOwner: "",
    });
    expect(ownAccountStatement({ acts_on_own_account: true, own_account_answered: true }).answer).toBe(true);
  });

  it("names the beneficial owner only for a no", () => {
    expect(ownAccountStatement({ acts_on_own_account: true, beneficial_owner_name: "Viktor Zahler" })).toEqual({
      answer: true,
      beneficialOwner: "",
    });
    expect(
      ownAccountStatement({
        acts_on_own_account: false,
        beneficial_owner_name: " Viktor Zahler ",
        beneficial_owner_note: "born 02.03.1970 in Wien",
      }),
    ).toEqual({ answer: false, beneficialOwner: "Viktor Zahler · born 02.03.1970 in Wien" });
    expect(
      ownAccountStatement({
        acts_on_own_account: false,
        beneficial_owner: "Viktor Zahler, 02.03.1970, Wien, Musterweg 1",
        beneficial_owner_name: "ignored",
      }),
    ).toEqual({ answer: false, beneficialOwner: "Viktor Zahler, 02.03.1970, Wien, Musterweg 1" });
    expect(ownAccountStatement({ acts_on_own_account: false })).toEqual({ answer: false, beneficialOwner: "" });
  });
});

const ANNA_ID = "11111111-1111-4111-8111-111111111111";
const BEN_ID = "22222222-2222-4222-8222-222222222222";

/** A representative as the server sends it; only the id is required. */
function person(patch: Partial<LeadRepresentative> & { id: string }): LeadRepresentative {
  const normalized = normalizeLeadRepresentation({ representatives: [patch] })?.representatives[0];
  if (!normalized) throw new Error("not a representative");
  return normalized;
}

function representation(patch: Partial<LeadRepresentation> = {}): LeadRepresentation {
  return {
    has_representative: null,
    under_guardianship: null,
    custody: null,
    custody_stated: false,
    representatives: [],
    ...patch,
  };
}

const anna = person({ id: ANNA_ID, slot: "rep1", relation: "parent", first_name: "Anna", last_name: "Muster", has_data: true });
const ben = person({ id: BEN_ID, slot: "rep2", relation: "parent", first_name: "Ben", last_name: "Muster" });

describe("who acts for the lead, in the portal state", () => {
  it("has none when the server sends none (an older backend, or a role that may not read it)", () => {
    for (const raw of [{ lead_id: "lead-1" }, { lead_id: "lead-1", representation: null }, { lead_id: "lead-1", representation: "joint" }]) {
      const intake = normalizeLeadPortalIntake(raw);
      expect(intake?.representation).toBeNull();
      expect(intake?.representation_updated_at).toBeNull();
      expect(representationStatements(intake, ru)).toBeNull();
      expect(hasRepresentationStatements(intake)).toBe(false);
    }
  });

  it("keeps the answers, the custody and each person with every key present", () => {
    const intake = normalizeLeadPortalIntake({
      lead_id: "lead-1",
      minor: true,
      representation_updated_at: "2026-10-05T09:40:00Z",
      representation: {
        has_representative: null,
        under_guardianship: null,
        custody: "sole_parent",
        custody_stated: true,
        representatives: [
          {
            id: ANNA_ID,
            slot: "rep1",
            role: "legal_representative",
            relation: "parent",
            first_name: " Anna ",
            last_name: "Muster",
            date_of_birth: "1985-03-02",
            citizenships: ["DE", "", 4, "UA"],
            email: "anna.muster@example.com",
            id_document_type: "passport",
            id_valid_until: "2031-04-30",
            identity_documents: [{ id: "doc-a", file_name: "anna-pass.pdf", uploaded_at: "2026-10-05T09:10:00Z", reviewed: true }],
            authority_documents: "none",
            has_login: true,
            has_data: true,
            contact_origin: "staff",
          },
          // Not a person: no id.
          { first_name: "Nobody" },
          null,
        ],
      },
    });
    expect(intake?.representation_updated_at).toBe("2026-10-05T09:40:00Z");
    expect(intake?.representation).toEqual({
      has_representative: null,
      under_guardianship: null,
      custody: "sole_parent",
      custody_stated: true,
      representatives: [
        {
          id: ANNA_ID,
          slot: "rep1",
          role: "legal_representative",
          relation: "parent",
          first_name: "Anna",
          last_name: "Muster",
          date_of_birth: "1985-03-02",
          birth_place: null,
          birth_country: null,
          citizenships: ["DE", "UA"],
          address_supplement: null,
          street: null,
          zip: null,
          city: null,
          country: null,
          email: "anna.muster@example.com",
          phone: null,
          id_document_type: "passport",
          id_document_number: null,
          id_issuing_authority: null,
          id_issuing_country: null,
          id_issued_on: null,
          id_valid_until: "2031-04-30",
          identity_documents: [{ id: "doc-a", file_name: "anna-pass.pdf", uploaded_at: "2026-10-05T09:10:00Z", reviewed: true }],
          authority_documents: [],
          has_login: true,
          has_data: true,
          contact_origin: "staff",
          // Staff enter the document data (trigger flow 2026-10-07): nobody did yet.
          id_data_entered_by_name: null,
          id_data_typed_by_client: false,
          id_data_entered_at: null,
        },
      ],
    });
  });

  it("reads an unknown custody as not stated", () => {
    expect(normalizeLeadRepresentation({ custody: "shared", custody_stated: true })).toMatchObject({
      custody: null,
      custody_stated: false,
    });
    expect(normalizeLeadRepresentation({ custody: "joint" })).toMatchObject({ custody: "joint", custody_stated: false });
    expect(normalizeLeadRepresentation({ custody: "guardian", custody_stated: true })).toMatchObject({
      custody: "guardian",
      custody_stated: true,
    });
  });

  it("counts what was entered in the cabinet as the lead's statements, not what staff know", () => {
    // A parent who is only a trusted contact, and a custody staff stated.
    const known = { representation: representation({ custody: "joint", custody_stated: true, representatives: [ben] }) };
    expect(hasRepresentationStatements(known)).toBe(false);
    expect(hasRepresentationStatements({ ...known, representation_updated_at: "2026-10-05T09:40:00Z" })).toBe(true);
    expect(hasRepresentationStatements({ representation: representation({ representatives: [anna] }) })).toBe(true);
    expect(
      hasRepresentationStatements({
        representation: representation({
          representatives: [person({ id: BEN_ID, authority_documents: [{ id: "doc-b", file_name: "order.pdf", uploaded_at: null, reviewed: false }] })],
        }),
      }),
    ).toBe(true);
    // An adult's "no" is an answer.
    expect(hasRepresentationStatements({ representation: representation({ has_representative: false }) })).toBe(true);
    expect(hasRepresentationStatements({ representation: representation({ under_guardianship: true }) })).toBe(true);
    expect(hasRepresentationStatements({ representation: representation() })).toBe(false);
    // The whole block is then no longer "nothing entered yet".
    expect(
      hasGwgStatements({
        identification: EMPTY_IDENTIFICATION,
        identification_updated_at: null,
        identity_documents: [],
        representation: representation({ has_representative: false }),
      }),
    ).toBe(true);
  });
});

describe("labels of the representation", () => {
  it("names the custody and says when nobody stated it", () => {
    expect(custodyLabel("joint", ru)).toBe("Оба родителя совместно");
    expect(custodyLabel("sole_parent", de)).toBe("Ein Elternteil allein (alleiniges Sorgerecht)");
    expect(custodyLabel("guardian", de)).toBe("Vormund oder Pfleger");
    expect(custodyLabel(null, ru)).toBe("");
    expect(custodyStatement({ custody: "joint", custody_stated: false }, ru)).toBe("не указано — оба родителя");
    expect(custodyStatement({ custody: "joint", custody_stated: false }, de)).toBe("nicht angegeben – beide Eltern");
    expect(custodyStatement({ custody: "joint", custody_stated: true }, ru)).toBe("Оба родителя совместно");
    expect(custodyStatement({ custody: "guardian", custody_stated: true }, ru)).toBe("Опекун или попечитель");
    expect(custodyStatement({ custody: null, custody_stated: true }, ru)).toBe("не указано — оба родителя");
  });

  it("names the capacity a person acts in", () => {
    expect(representativeRoleLabel({ role: "legal_representative", relation: "parent" }, ru)).toBe("Родитель");
    expect(representativeRoleLabel({ role: "legal_representative", relation: "Guardian" }, de)).toBe("Vormund");
    // A relation staff typed freely.
    expect(representativeRoleLabel({ role: "legal_representative", relation: "Mutter" }, ru)).toBe("Мать");
    expect(representativeRoleLabel({ role: "legal_representative", relation: "father" }, de)).toBe("Vater");
    expect(representativeRoleLabel({ role: "authorised_representative", relation: "representative" }, ru)).toBe(
      "Уполномоченный представитель",
    );
    expect(representativeRoleLabel({ role: "authorised_representative", relation: null }, de)).toBe("Bevollmächtigte Person");
    expect(representativeRoleLabel({ role: "legal_guardian", relation: "guardian" }, de)).toBe("Betreuer/in");
  });

  it("writes the name and the address from the parts that are known", () => {
    expect(representativeName(anna)).toBe("Anna Muster");
    expect(representativeName({ first_name: null, last_name: " Muster " })).toBe("Muster");
    expect(representativeName({ first_name: null, last_name: null })).toBe("");
    expect(representativeAddress({ street: "Musterweg 1", zip: "10115", city: "Berlin", country: "DE" }, "ru")).toBe(
      "Musterweg 1, 10115 Berlin, Германия",
    );
    expect(representativeAddress({ street: null, zip: null, city: "Wien", country: "AT" }, "de")).toBe("Wien, Österreich");
    expect(representativeAddress({ street: null, zip: null, city: null, country: null }, "ru")).toBe("");
  });
});

describe("warnings about the representation of a minor", () => {
  it("asks for a parent or guardian when nobody is on file", () => {
    expect(representationWarnings(representation({ custody: "joint" }), true)).toEqual(["no_representative"]);
    expect(representationWarnings(representation({ custody: "sole_parent", custody_stated: true }), true)).toEqual([
      "no_representative",
    ]);
    expect(representationWarningText("no_representative", ru)).toBe("Добавьте родителя или законного представителя");
  });

  it("misses the second parent while both represent the child", () => {
    expect(representationWarnings(representation({ custody: "joint", representatives: [anna] }), true)).toEqual([
      "joint_custody_incomplete",
    ]);
    // Without an answer both parents represent the child.
    expect(representationWarnings(representation({ custody: null, representatives: [anna] }), true)).toEqual([
      "joint_custody_incomplete",
    ]);
    expect(representationWarnings(representation({ custody: "joint", representatives: [anna, ben] }), true)).toEqual([]);
    expect(representationWarningText("joint_custody_incomplete", de)).toContain("nur ein Elternteil erfasst");
  });

  it("points at several representatives when one person represents the child alone", () => {
    for (const custody of ["sole_parent", "guardian"] as const) {
      expect(representationWarnings(representation({ custody, custody_stated: true, representatives: [anna, ben] }), true)).toEqual([
        "single_custody_several",
      ]);
      expect(representationWarnings(representation({ custody, custody_stated: true, representatives: [anna] }), true)).toEqual([]);
    }
    expect(representationWarningText("single_custody_several", ru)).toContain("указано несколько представителей");
  });

  it("has none for an adult or without the representation", () => {
    expect(representationWarnings(representation({ representatives: [] }), false)).toEqual([]);
    expect(representationWarnings(representation({ has_representative: true, representatives: [anna, ben] }), false)).toEqual([]);
    expect(representationWarnings(null, true)).toEqual([]);
  });
});

/** Sections 7–8 as the server sends them for a self-payer who has answered nothing yet. */
function billing(patch: Partial<LeadPortalBilling> = {}): LeadPortalBilling {
  return {
    recipient_updated_at: null,
    invoice_to: null,
    invoice_name: null,
    invoice_address_supplement: null,
    invoice_street: null,
    invoice_zip: null,
    invoice_city: null,
    invoice_country: null,
    invoice_email: null,
    invoice_vat_id: null,
    invoice_tax_number: null,
    payment_route_by: "patient",
    payment_method: null,
    payment_method_details: null,
    account_country: null,
    account_holder: null,
    bank_name: null,
    via_third_party: null,
    via_third_party_kind: null,
    via_third_party_details: null,
    expected_total_eur: undefined,
    compliance_flags: [],
    ...patch,
  };
}

const rows = (statements: ReturnType<typeof billingStatements>["invoice"]) =>
  statements.map((row) => [row.key, row.value, row.details, row.warning]);

describe("invoice recipient and payment route in the portal state", () => {
  it("has none when the server sends none (an older backend, or a role that may not read it)", () => {
    for (const raw of [{ lead_id: "lead-1" }, { lead_id: "lead-1", billing: null }, { lead_id: "lead-1", billing: "self" }]) {
      const intake = normalizeLeadPortalIntake(raw);
      expect(intake?.billing).toBeNull();
      expect(intake?.billing_updated_at).toBeNull();
      expect(hasBillingStatements(intake)).toBe(false);
    }
  });

  it("keeps the answers with every key present and reads unknown values as not answered", () => {
    const intake = normalizeLeadPortalIntake({
      lead_id: "lead-1",
      billing_updated_at: "2026-10-06T09:40:00Z",
      billing: {
        invoice_to: "other",
        invoice_name: " Beispiel GmbH ",
        invoice_street: "Beispielstraße 2",
        invoice_zip: "10117",
        invoice_city: "Berlin",
        invoice_country: "DE",
        invoice_email: "rechnung@example.com",
        invoice_vat_id: "DE123456789",
        payment_route_by: "patient",
        payment_method: "cash",
        via_third_party: true,
        via_third_party_details: "Paid by my brother through a payment service",
        compliance_flags: ["cash_payment", "third_party_payment", "something_new", 4],
      },
    });
    expect(intake?.billing_updated_at).toBe("2026-10-06T09:40:00Z");
    expect(intake?.billing).toEqual(
      billing({
        invoice_to: "other",
        invoice_name: "Beispiel GmbH",
        invoice_street: "Beispielstraße 2",
        invoice_zip: "10117",
        invoice_city: "Berlin",
        invoice_country: "DE",
        invoice_email: "rechnung@example.com",
        invoice_vat_id: "DE123456789",
        payment_method: "cash",
        via_third_party: true,
        via_third_party_details: "Paid by my brother through a payment service",
        compliance_flags: ["cash_payment", "third_party_payment"],
      }),
    );
    expect(normalizeLeadPortalBilling({ invoice_to: "parents", payment_method: "paypal", payment_route_by: "guardian", via_third_party: "yes" })).toEqual(
      billing(),
    );
    expect(normalizeLeadPortalBilling({ payment_route_by: "payer" })?.payment_route_by).toBe("payer");
    expect(normalizeLeadPortalBilling({ compliance_flags: "cash_payment" })?.compliance_flags).toEqual([]);
  });

  it("counts the lead's answers as statements, not the staff fields", () => {
    expect(hasBillingStatements({ billing: billing() })).toBe(false);
    expect(hasBillingStatements({ billing: billing({ invoice_vat_id: "DE123456789", invoice_tax_number: "12/345/67890" }) })).toBe(false);
    expect(hasBillingStatements({ billing: billing({ compliance_flags: ["cash_payment"] }) })).toBe(false);
    expect(hasBillingStatements({ billing: billing(), billing_updated_at: "2026-10-06T09:40:00Z" })).toBe(true);
    expect(hasBillingStatements({ billing: billing({ invoice_to: "self" }) })).toBe(true);
    // A "no" is an answer too.
    expect(hasBillingStatements({ billing: billing({ via_third_party: false }) })).toBe(true);
    expect(hasBillingStatements({ billing: billing({ payment_method: "bank_transfer" }) })).toBe(true);
    // The whole block is then no longer "nothing entered yet".
    expect(
      hasGwgStatements({
        identification: EMPTY_IDENTIFICATION,
        identification_updated_at: null,
        identity_documents: [],
        billing: billing({ invoice_to: "self" }),
      }),
    ).toBe(true);
    expect(
      hasGwgStatements({ identification: EMPTY_IDENTIFICATION, identification_updated_at: null, identity_documents: [], billing: billing() }),
    ).toBe(false);
  });
});

describe("labels of sections 7–8", () => {
  it("names the payment methods and the compliance flags in both languages", () => {
    expect(["bank_transfer", "card", "cash", "crypto", "other"].map((value) => paymentMethodLabel(value, ru))).toEqual([
      "Банковский перевод",
      "Банковская карта",
      "Наличные",
      "Криптовалюта",
      "Иной способ",
    ]);
    expect(["bank_transfer", "card", "cash", "crypto", "other"].map((value) => paymentMethodLabel(value, de))).toEqual([
      "Überweisung",
      "Karte",
      "Bar",
      "Kryptowährung",
      "Sonstiges",
    ]);
    expect(paymentMethodLabel(null, ru)).toBe("");
    expect(paymentMethodLabel("cheque", ru)).toBe("cheque");
    expect(["cash_payment", "crypto_payment", "other_method", "third_party_payment"].map((flag) => complianceFlagLabel(flag, ru))).toEqual([
      "наличные",
      "криптовалюта",
      "иной способ оплаты",
      "платёж через третье лицо",
    ]);
    expect(["cash_payment", "crypto_payment", "other_method", "third_party_payment"].map((flag) => complianceFlagLabel(flag, de))).toEqual([
      "Barzahlung",
      "Kryptowährung",
      "sonstiger Zahlungsweg",
      "Zahlung über Dritte",
    ]);
    expect(complianceFlagsLine([], ru)).toBe("");
    expect(complianceFlagsLine(["cash_payment", "third_party_payment"], ru)).toBe(
      "Требуется проверка комплаенса: наличные, платёж через третье лицо",
    );
    expect(complianceFlagsLine(["crypto_payment"], de)).toBe("Compliance-Prüfung erforderlich: Kryptowährung");
    expect(paymentRouteByPayerNote(de)).toBe("Den Zahlungsweg gibt der Zahler selbst über den eigenen Link an");
  });
});

describe("sections 7–8 as the group shows them", () => {
  it("does not revive an old declaration address or e-mail after the cabinet clears recipient fields", () => {
    const value = normalizeLeadPortalBilling({
      invoice_recipient: "third_party", invoice_recipient_is_payer: false,
      recipient: { type: "person", name: null, street: null, zip: null, city: null, country: null, email: null },
      invoice_to: "other", invoice_name: "Old recipient", invoice_street: "Old address", invoice_email: "old@example.com",
    })!;
    const invoice = billingStatements(value, ru, "ru").invoice;
    // The recipient's name is the step-3 row; no second "name on the invoice".
    expect(invoice.find((row) => row.key === "invoice_name")).toBeUndefined();
    expect(invoice.find((row) => row.key === "invoice_recipient")?.value).toBe("Физическое лицо");
    expect(invoice.map((row) => row.value).join(" ")).not.toContain("Old recipient");
    expect(invoice.find((row) => row.key === "invoice_address")?.value).toBe("");
    expect(invoice.find((row) => row.key === "invoice_email")?.value).toBe("");
    expect(portalInvoiceTo({ ...value, invoice_recipient_is_payer: null, invoice_to: "payer" })).toBeNull();
  });

  it("shows the third-party payment kind only for an affirmative payment route", () => {
    const value = normalizeLeadPortalBilling({
      via_third_party: true, via_third_party_kind: "psp", via_third_party_details: "Payment service account",
    })!;
    const payment = billingStatements(value, de, "de").payment;
    expect(payment.find((row) => row.key === "via_third_party_kind")?.value).toBe("Zahlungsdienstleister");
    expect(payment.find((row) => row.key === "via_third_party")?.details).toBe("Payment service account");
    expect(billingStatements({ ...value, via_third_party: false }, de, "de").payment.map((row) => row.key))
      .not.toContain("via_third_party_kind");
    expect(billingStatements({ ...value, via_third_party_kind: "person" }, ru, "ru").payment
      .find((row) => row.key === "via_third_party_kind")?.value).toBe("Физическое лицо");
  });

  it("reads a recipient directly before the payer declaration has been created", () => {
    const value = normalizeLeadPortalBilling({
      invoice_recipient: "third_party",
      invoice_recipient_is_payer: false,
      invoice_to: null,
      recipient: {
        type: "person", name: "Mia Muster", street: "Musterweg 4", zip: "10115", city: "Berlin",
        country: "DE", email: "mia@example.com", relationship_kind: "friend",
      },
    })!;
    expect(portalInvoiceTo(value)).toBe("other");
    const invoice = billingStatements(value, de, "de").invoice;
    expect(invoice.find((row) => row.key === "invoice_recipient")?.value).toBe("Privatperson: Mia Muster");
    expect(invoice.find((row) => row.key === "invoice_name")).toBeUndefined();
    expect(invoice.find((row) => row.key === "invoice_address")?.value).toContain("Musterweg 4");
    expect(invoice.find((row) => row.key === "invoice_address")?.value).toContain("Deutschland");
    expect(invoice.find((row) => row.key === "invoice_email")?.value).toBe("mia@example.com");
    expect(invoice.find((row) => row.key === "invoice_to")?.value).toBe("an eine andere Adresse");
  });

  it("reads the stored payer's relation for a recipient who pays, as a replaced payer's goes with him", () => {
    const value = normalizeLeadPortalBilling({
      invoice_recipient: "third_party",
      invoice_recipient_is_payer: true,
      invoice_to: "self",
      recipient: { type: "person", name: "Ruth Nussbaum", relationship_kind: "spouse" },
    })!;
    const relation = (payer: { relationship_kind: string | null } | null) =>
      billingStatements(value, de, "de", false, false, null, false, null, payer).invoice
        .find((row) => row.key === "recipient_relationship")?.value;
    expect(relation(null)).toContain("Ehe");
    expect(relation({ relationship_kind: "friend" })).toBe("Freund/in");
    expect(relation({ relationship_kind: null })).toBe("");
  });

  it("keeps paying organisation recipient details visible in the read-only invoice rows", () => {
    const value = normalizeLeadPortalBilling({
      invoice_recipient: "third_party",
      invoice_recipient_is_payer: true,
      invoice_to: "self",
      recipient: {
        type: "organisation", name: "Beispiel GmbH", legal_form: "GmbH", contact_name: "Ben Muster",
        street: "Musterweg 4", zip: "10115", city: "Berlin", country: "DE", email: "rechnung@example.com",
        phone: "+49 30 5550100", payment_reason: "Arbeitgeber bezahlt die Behandlung.",
      },
    })!;
    expect(portalInvoiceTo(value)).toBe("payer");
    const invoice = billingStatements(value, de, "de").invoice;
    expect(invoice.find((row) => row.key === "recipient_legal_form")?.value).toBe("GmbH");
    expect(invoice.find((row) => row.key === "recipient_contact_name")?.value).toBe("Ben Muster");
    expect(invoice.find((row) => row.key === "recipient_address")?.value).toContain("Musterweg 4");
    expect(invoice.find((row) => row.key === "invoice_email")?.value).toBe("rechnung@example.com");
    expect(invoice.find((row) => row.key === "recipient_phone")?.value).toBe("+49 30 5550100");
  });

  it("takes the payer's legal form for a recipient that is the payer and has none (QA 2026-11-01)", () => {
    const billing = (isPayer: boolean, legalForm: string | null) => normalizeLeadPortalBilling({
      invoice_recipient: "third_party",
      invoice_recipient_is_payer: isPayer,
      invoice_to: "self",
      recipient: { type: "organisation", name: "Müller GmbH", legal_form: legalForm },
    })!;
    const legalForm = (value: ReturnType<typeof billing>) =>
      billingStatements(value, de, "de", false, false, null, false, "GmbH").invoice.find((row) => row.key === "recipient_legal_form")?.value;
    expect(legalForm(billing(true, null))).toBe("GmbH");
    expect(legalForm(billing(true, "AG"))).toBe("AG");
    expect(legalForm(billing(false, null))).toBe("");
  });

  it("says a minor's parent was named by staff when staff filled in the client's form (owner 2026-10-30)", () => {
    const value = normalizeLeadPortalBilling({ invoice_recipient: "self", invoice_recipient_is_payer: true })!;
    const who = (byStaff: boolean) =>
      billingStatements(value, ru, "ru", false, true, null, byStaff).invoice.find((row) => row.key === "invoice_recipient")?.value;
    expect(who(false)).toBe("Родитель / законный представитель, заполнявший кабинет");
    expect(who(true)).toBe("Родитель / законный представитель (внёс сотрудник)");
    expect(billingStatements(value, de, "de", false, true, null, true).invoice.find((row) => row.key === "invoice_recipient")?.value)
      .toBe("Elternteil / gesetzliche Vertretung (von Mitarbeitenden eingetragen)");
  });

  it("names the parent who receives and reads her as the payer once she pays (QA 2026-11-01, V4)", () => {
    const value = normalizeLeadPortalBilling({
      invoice_recipient: "self",
      invoice_recipient_is_payer: false,
      recipient: { type: null, name: "Anke Quitte", representative_id: "anke" },
    })!;
    const row = (key: string, payerId: string | null) =>
      billingStatements(value, ru, "ru", false, true, null, false, null, { payer_representative_id: payerId })
        .invoice.find((item) => item.key === key)?.value;
    expect(row("invoice_recipient", "rolf")).toBe("Родитель / законный представитель: Anke Quitte");
    expect(row("invoice_recipient_is_payer", "rolf")).toBe("Нет");
    expect(row("invoice_recipient_is_payer", "anke")).toBe("Да");
  });

  it("keeps the legacy invoice choice when the server sends no recipient fields", () => {
    const value = normalizeLeadPortalBilling({ invoice_to: "payer", invoice_email: "legacy@example.com" })!;
    expect(portalInvoiceTo(value)).toBe("payer");
    expect(billingStatements(value, ru, "ru").invoice.find((row) => row.key === "invoice_email")?.value).toBe("legacy@example.com");
  });

  it("labels and trims the cabinet organisation mask without requiring optional registration", () => {
    expect(payerOrganisationStatements({ legal_form: " GmbH ", register_number: null, contact_name: " Ben Muster " }, de))
      .toEqual([
        { key: "legal_form", label: "Rechtsform", value: "GmbH" },
        { key: "register_number", label: "Registernummer", value: "" },
        { key: "contact_name", label: "Ansprechperson", value: "Ben Muster" },
      ]);
  });

  it("shows the invoice recipient of step 3 as the lead answered it (owner spec 2026-10-11)", () => {
    const raw = {
      invoice_to: "other",
      invoice_name: "Beispiel GmbH",
      invoice_recipient: "third_party",
      invoice_recipient_is_payer: false,
      recipient: {
        type: "organisation",
        name: "Beispiel GmbH",
        legal_form: "GmbH",
        contact_name: "Ben Muster",
        phone: "+49 30 123456",
        payment_reason: "Der Arbeitgeber erhält die Rechnung.",
      },
    };
    const normalized = normalizeLeadPortalBilling(raw)!;
    expect(normalized.invoice_recipient).toBe("third_party");
    expect(normalized.recipient?.type).toBe("organisation");
    const keys = billingStatements(normalized, ru, "ru").invoice.map((row) => [row.key, row.value]);
    expect(keys.slice(0, 6)).toEqual([
      ["invoice_recipient", "Организация: Beispiel GmbH"],
      ["invoice_recipient_is_payer", "Нет"],
      ["recipient_legal_form", "GmbH"],
      ["recipient_contact_name", "Ben Muster"],
      ["recipient_reason", "Der Arbeitgeber erhält die Rechnung."],
      ["recipient_phone", "+49 30 123456"],
    ]);
    // A person: the relationship to the patient.
    const person = normalizeLeadPortalBilling({
      ...raw,
      recipient: { type: "person", name: "Mia Muster", relationship_kind: "friend" },
    })!;
    expect(billingStatements(person, de, "de").invoice.find((row) => row.key === "recipient_relationship")?.value).toBe("Freund/in");
    // The patient side pays: nothing of a third party.
    const own = normalizeLeadPortalBilling({ invoice_to: "self", invoice_recipient: "self", invoice_recipient_is_payer: true })!;
    expect(billingStatements(own, de, "de").invoice.map((row) => row.key)).toEqual([
      "invoice_recipient",
      "invoice_recipient_is_payer",
      "invoice_to",
      "invoice_email",
    ]);
    // An older server sends no recipient: the rows as before.
    expect(normalizeLeadPortalBilling({ invoice_to: "self" })).not.toHaveProperty("invoice_recipient");
    expect(hasBillingStatements({ billing: own, billing_updated_at: null })).toBe(true);
  });

  it("shows the expected total of block C once the lead gave it (QA 2026-10-10)", () => {
    const cash = billing({ payment_method: "cash", expected_total_eur: "6000.00", compliance_flags: ["cash_payment"] });
    expect(rows(billingStatements(cash, ru, "ru").payment)).toContainEqual([
      "expected_total",
      // The owner money format in both languages: "6.000,00 €".
      "6.000,00\u00a0€",
      "",
      false,
    ]);
    const german = billingStatements(cash, de, "de").payment.find((row) => row.key === "expected_total");
    expect(german?.label).toBe("Voraussichtlicher Gesamtbetrag (alte Angabe)");
    expect(billingStatements(cash, ru, "ru").payment.find((row) => row.key === "expected_total")?.label).toBe("Ожидаемая общая сумма (старый ответ)");
    expect(german?.value).toBe("6.000,00\u00a0€");
    // Not given, or an older server: no row.
    expect(billingStatements(billing({ payment_method: "cash", expected_total_eur: null }), ru, "ru").payment.map((row) => row.key))
      .not.toContain("expected_total");
    expect(billingStatements(billing({ payment_method: "cash" }), ru, "ru").payment.map((row) => row.key)).not.toContain("expected_total");
    // The server's text and a number are both read.
    expect(normalizeLeadPortalBilling({ expected_total_eur: "6000.00" })?.expected_total_eur).toBe("6000.00");
    expect(normalizeLeadPortalBilling({ expected_total_eur: 6000 })?.expected_total_eur).toBe("6000.00");
    expect(normalizeLeadPortalBilling({})?.expected_total_eur).toBeUndefined();
  });

  it("lists a self-payer's transfer without a warning", () => {
    const statements = billingStatements(
      billing({
        invoice_to: "self",
        invoice_email: "anna.muster@example.com",
        payment_method: "bank_transfer",
        account_country: "DE",
        account_holder: "Anna Muster",
        bank_name: "Musterbank",
        via_third_party: false,
      }),
      ru,
      "ru",
    );
    expect(rows(statements.invoice)).toEqual([
      ["invoice_to", "пациенту", "", false],
      ["invoice_email", "anna.muster@example.com", "", false],
    ]);
    expect(rows(statements.payment)).toEqual([
      ["payment_method", "Банковский перевод", "", false],
      ["account_country", "Германия", "", false],
      ["account_holder", "Anna Muster", "", false],
      ["bank_name", "Musterbank", "", false],
      ["via_third_party", "Нет", "", false],
    ]);
    expect(statements.byPayer).toBe(false);
    expect(statements.complianceLine).toBe("");
  });

  it("warns about cash and a payment through a third party, and names the other address", () => {
    const statements = billingStatements(
      billing({
        invoice_to: "other",
        invoice_name: "Beispiel GmbH",
        invoice_street: "Beispielstraße 2",
        invoice_zip: "10117",
        invoice_city: "Berlin",
        invoice_country: "DE",
        invoice_email: "rechnung@example.com",
        invoice_vat_id: "DE123456789",
        invoice_tax_number: "30/123/45678",
        payment_method: "cash",
        via_third_party: true,
        via_third_party_details: "My brother brings the money",
        compliance_flags: ["cash_payment", "third_party_payment"],
      }),
      ru,
      "ru",
    );
    expect(rows(statements.invoice)).toEqual([
      ["invoice_to", "по другому адресу", "", false],
      ["invoice_name", "Beispiel GmbH", "", false],
      ["invoice_address", "Beispielstraße 2, 10117 Berlin, Германия", "", false],
      ["invoice_email", "rechnung@example.com", "", false],
      ["invoice_tax", "USt-IdNr. DE123456789 · Steuernummer 30/123/45678", "", false],
    ]);
    // No account for cash: the server clears it.
    expect(rows(statements.payment)).toEqual([
      ["payment_method", "Наличные", "", true],
      ["via_third_party", "Да", "My brother brings the money", true],
    ]);
    expect(statements.complianceLine).toBe("Требуется проверка комплаенса: наличные, платёж через третье лицо");
  });

  it("warns about crypto and another method, with what the lead described", () => {
    const crypto = billingStatements(billing({ payment_method: "crypto", compliance_flags: ["crypto_payment"] }), de, "de");
    expect(rows(crypto.payment)[0]).toEqual(["payment_method", "Kryptowährung", "", true]);
    // The third-party question is block C's: not asked, not shown (QA 2026-10-10).
    expect(crypto.payment.map((row) => row.key)).toEqual(["payment_method"]);
    expect(crypto.complianceLine).toBe("Compliance-Prüfung erforderlich: Kryptowährung");

    const other = billingStatements(
      billing({ payment_method: "other", payment_method_details: " Cheque from abroad ", compliance_flags: ["other_method"] }),
      ru,
      "ru",
    );
    expect(rows(other.payment)[0]).toEqual(["payment_method", "Иной способ", "Cheque from abroad", true]);
    expect(other.complianceLine).toBe("Требуется проверка комплаенса: иной способ оплаты");

    // A card needs the account rows; the bank is optional there.
    const card = billingStatements(billing({ payment_method: "card", account_country: "AT", account_holder: "Anna Muster" }), de, "de");
    expect(rows(card.payment)).toEqual([
      ["payment_method", "Karte", "", false],
      ["account_country", "Österreich", "", false],
      ["account_holder", "Anna Muster", "", false],
      ["bank_name", "", "", false],
    ]);
  });

  it("shows a lead who has not answered yet the base form's rows only, empty", () => {
    const statements = billingStatements(billing(), ru, "ru");
    expect(rows(statements.invoice)).toEqual([
      ["invoice_to", "не указано", "", false],
      ["invoice_email", "", "", false],
    ]);
    // The account and the third-party question belong to block C, never asked here.
    expect(rows(statements.payment)).toEqual([["payment_method", "", "", false]]);
    expect(statements.complianceLine).toBe("");
    // A transfer chosen in the base form: still no account rows (derived holder or not).
    const transfer = billingStatements(billing({ payment_method: "bank_transfer", account_holder: "Anna Muster" }), ru, "ru");
    expect(transfer.payment.map((row) => row.key)).toEqual(["payment_method"]);
  });

  it("asks nothing of section 8 while the third-party payer answers it himself", () => {
    const statements = billingStatements(
      billing({ invoice_to: "payer", invoice_vat_id: "ATU12345678", payment_route_by: "payer" }),
      ru,
      "ru",
    );
    expect(statements.byPayer).toBe(true);
    expect(statements.payment).toEqual([]);
    expect(rows(statements.invoice)).toEqual([
      ["invoice_to", "плательщику", "", false],
      ["invoice_email", "", "", false],
      ["invoice_tax", "USt-IdNr. ATU12345678", "", false],
    ]);
    expect(statements.complianceLine).toBe("");
  });

  it("reads in German too", () => {
    const statements = billingStatements(
      billing({
        invoice_to: "other",
        invoice_name: "Beispiel GmbH",
        invoice_city: "Wien",
        invoice_country: "AT",
        payment_method: "bank_transfer",
        account_country: "AT",
        via_third_party: true,
        via_third_party_details: "Zahlungsdienstleister",
        compliance_flags: ["third_party_payment"],
      }),
      de,
      "de",
    );
    expect(statements.invoice.map((row) => [row.label, row.value])).toEqual([
      ["Rechnung geht an", "an eine andere Adresse"],
      ["Name auf der Rechnung", "Beispiel GmbH"],
      ["Rechnungsanschrift", "Wien, Österreich"],
      ["E-Mail für Rechnungen", ""],
    ]);
    expect(statements.payment.map((row) => [row.label, row.value, row.details, row.warning])).toEqual([
      ["Bevorzugte Zahlungsart für Rechnungen", "Überweisung", "", false],
      ["Land des Kontos", "Österreich", "", false],
      ["Kontoinhaber/in", "", "", false],
      ["Bank", "", "", false],
      ["Zahlung über Dritte / Zahlungsdienstleister", "Ja", "Zahlungsdienstleister", true],
    ]);
    expect(statements.complianceLine).toBe("Compliance-Prüfung erforderlich: Zahlung über Dritte");
  });
});

describe("the representation as the block shows it", () => {
  it("shows a minor the custody, the legal representatives and the warnings", () => {
    const statements = representationStatements(
      { minor: true, representation: representation({ custody: "joint", representatives: [anna] }) },
      ru,
    );
    expect(statements).toEqual({
      kind: "minor",
      custody: "не указано — оба родителя",
      persons: [anna],
      warnings: ["joint_custody_incomplete"],
    });
  });

  it("shows an adult the two answers and the persons a yes names", () => {
    const agent = person({ id: ANNA_ID, slot: "agent", role: "authorised_representative", first_name: "Anna", last_name: "Muster", has_data: true });
    expect(
      representationStatements(
        {
          minor: false,
          representation: representation({ has_representative: true, under_guardianship: false, representatives: [agent] }),
        },
        de,
      ),
    ).toEqual({ kind: "adult", hasRepresentative: true, underGuardianship: false, persons: [agent] });
    expect(representationStatements({ minor: false, representation: representation() }, ru)).toEqual({
      kind: "adult",
      hasRepresentative: null,
      underGuardianship: null,
      persons: [],
    });
  });
});

describe("section 8 of a third-party payer with the own link (phase 3a)", () => {
  it("reads the payer link in short, and none on an older server", () => {
    expect(normalizeLeadPortalIntake({ lead_id: "lead-1" })?.payer_link).toBeNull();
    expect(
      normalizeLeadPortalIntake({
        lead_id: "lead-1",
        payer_link: { mode: "link", status: "submitted", sent_at: "2026-10-06T08:00:00Z", submitted_at: "2026-10-06T08:30:00Z", check_level: 2 },
      })?.payer_link,
    ).toEqual({
      mode: "link",
      status: "submitted",
      sent_at: "2026-10-06T08:00:00Z",
      submitted_at: "2026-10-06T08:30:00Z",
      check_level: 2,
      entered_by_staff: false,
      payment_route_by_staff: false,
    });
    expect(normalizeLeadPortalPayerLink({ mode: "other", check_level: "2" })).toEqual({
      mode: null,
      status: null,
      sent_at: null,
      submitted_at: null,
      check_level: null,
      entered_by_staff: false,
      payment_route_by_staff: false,
    });
  });

  it("says staff entered the route on the paper path instead of awaiting the link (DEV QA 2026-10-30)", () => {
    expect(paymentRouteByPayerLine({ submitted_at: null, payment_route_by_staff: true }, ru)).toBe(
      "Способ оплаты: внёс сотрудник (раздел «Кто платит»)",
    );
    expect(paymentRouteByPayerLine({ submitted_at: "2026-10-06T08:30:00Z", entered_by_staff: true }, de)).toBe(
      "Zahlungsweg: von GMED erfasst (Abschnitt „Wer zahlt“)",
    );
  });

  it("says the payer states the route through the link, or when the payer stated it", () => {
    expect(paymentRouteByPayerLine({ submitted_at: null }, de)).toBe("Zahlungsweg: gibt der Zahler über den Link an");
    expect(paymentRouteByPayerLine({ submitted_at: "2026-10-06T08:30:00Z" }, de)).toBe(
      "Zahlungsweg: angegeben vom Zahler am 06.10.2026 10:30",
    );
    expect(paymentRouteByPayerLine({ submitted_at: null }, ru)).toBe("Способ оплаты: укажет плательщик по ссылке");
    // An older server knows no payer link: the note of before.
    expect(paymentRouteByPayerLine(null, de)).toBe(paymentRouteByPayerNote(de));
  });

  it("shows the payer's answer of section 8 once the payer sent it", () => {
    const answered = billing({ payment_route_by: "payer", payment_method: "card", account_country: "AT", account_holder: "Viktor Zahler", via_third_party: false });
    expect(billingStatements(answered, de, "de").payment).toEqual([]);
    const shown = billingStatements(answered, de, "de", true);
    expect(shown.byPayer).toBe(true);
    expect(shown.payment.map((row) => [row.key, row.value])).toEqual([
      ["payment_method", "Karte"],
      ["account_country", "Österreich"],
      ["account_holder", "Viktor Zahler"],
      ["bank_name", ""],
      ["via_third_party", "Nein"],
    ]);
  });
});

describe("F7: the heading names who entered the data", () => {
  it("says «Внесено сотрудником» when only staff entered the document data", () => {
    const staffOnly = { identification: { declared_correct_at: null, id_data_entered_at: "2026-10-25T10:00:00Z", id_data_entered_by_name: "Ben" }, identification_updated_at: null };
    expect(gwgStatementsTitle(staffOnly, ru)).toBe("Внесено сотрудником");
    // Staff filled the client's form: their answers never read as the patient's (QA 2026-10-31).
    expect(gwgStatementsTitle({ ...staffOnly, identification_updated_at: "2026-10-24T10:00:00Z", marker_kinds: { identification: "staff" } }, ru)).toBe("Внесено сотрудником");
    expect(gwgStatementsTitle({ ...staffOnly, identification_updated_at: "2026-10-24T10:00:00Z" }, ru)).toBe("Данные от пациента и сотрудника");
    expect(gwgStatementsTitle({ identification: { declared_correct_at: "2026-10-24T10:00:00Z" }, identification_updated_at: null }, ru)).toBe("Данные от пациента");
    expect(gwgStatementsTitle({ identification: null }, ru)).toBe("Данные от пациента");
  });
});
