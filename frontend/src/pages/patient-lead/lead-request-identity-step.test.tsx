import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { LeadRequest, LeadRequestRepresentative } from "./lead-request-api";
import { CabinetGoToContext, MissingList } from "./lead-request-parts";
import { PayerMissingLists } from "./lead-request-payer-questionnaire";
import { payerMissingParts } from "./lead-request-payer-questionnaire-model";
import { LegalQuestionsSection, type IdentificationForm } from "./lead-request-identification";
import { draftFromIdentification } from "./lead-request-model";
import { CabinetStaffModeContext } from "./lead-request-staff-mode";
import { IdentityStep, type StepNav } from "./lead-request-step-forms";
import { leadRequestText, submitFieldLabel } from "./lead-request-text";

// Owner report 2026-10-21: a parent uploaded "my passport and my child's" on step
// "Document" — only the child's copy existed there, so only that one arrived.

const document = (id: string, name: string) => ({
  id,
  file_name: name,
  mime_type: "image/jpeg",
  size_bytes: 1024,
  uploaded_at: "2026-10-21T08:00:00Z",
  uploaded_by_me: true,
  reviewed: false,
  can_delete: true,
});

const mother: LeadRequestRepresentative = {
  id: "rep-1",
  slot: "rep1",
  role: "legal_representative",
  relation: "mother",
  mine: true,
  email_locked: true,
  can_remove: false,
  first_name: "Anna",
  last_name: "Testova",
  date_of_birth: null,
  birth_place: null,
  birth_country: null,
  citizenships: [],
  street: null,
  zip: null,
  city: null,
  country: null,
  email: "anna.testova@example.com",
  phone: null,
  identity_documents: [document("doc-mother", "pass-mutter.jpg")],
  authority_documents: [],
};

function request(options: { guardian: boolean; minor: boolean; representatives?: LeadRequestRepresentative[] }): LeadRequest {
  return {
    lead_id: "lead-1",
    access_kind: options.guardian ? "guardian" : "self",
    minor: options.minor,
    consents: { lead_inquiry_processing: { type: "lead_inquiry_processing", version: "1", texts: {}, given_at: "2026-10-21T07:00:00Z" } },
    progress: { missing_for_submit: [] },
    identification: {},
    identity_documents: [document("doc-child", "pass-kind.jpg")],
    documents: [],
    max_documents: 30,
    representation: options.minor
      ? {
          document_stage: false,
          has_representative: null,
          under_guardianship: null,
          custody: "joint",
          custody_stated: true,
          representatives: options.representatives ?? [],
        }
      : { has_representative: false, under_guardianship: null, custody: null, custody_stated: false, representatives: [] },
  } as unknown as LeadRequest;
}

const nav: StepNav = { index: 2, total: 5, onBack: () => undefined, onNext: () => undefined, missingShown: false, onShowMissing: () => undefined };

function render(lead: LeadRequest, lang: "de" | "ru" = "ru", staffMode = false) {
  return renderToStaticMarkup(
    <CabinetStaffModeContext.Provider value={staffMode}>
      <CabinetGoToContext.Provider value={() => undefined}>
        <IdentityStep
          request={lead}
          text={leadRequestText(lang)}
          lang={lang}
          enqueue={(task) => task()}
          onChange={() => undefined}
          missing={[]}
          nav={nav}
        />
      </CabinetGoToContext.Provider>
    </CabinetStaffModeContext.Provider>,
  );
}

describe("step \"Document\" in a parent's login for a minor", () => {
  it("shows the child's document and the parent's own, each with its uploaded files", () => {
    const html = render(request({ guardian: true, minor: true, representatives: [mother] }));
    expect(html).toContain("Документ ребёнка");
    expect(html).toContain("Ваш документ (родитель / законный представитель)");
    // The child's copy: the lead's own upload.
    expect(html).toContain("lead-request-identity-upload");
    expect(html).toContain("pass-kind.jpg");
    // The parent's copy: the same upload as in the representative's block.
    expect(html).toContain("lead-request-rep1-identity-upload");
    expect(html).toContain("pass-mutter.jpg");
    expect(html).not.toContain("lead-request-own-document-needs-person");
  });

  it("names both blocks in every language", () => {
    for (const lang of ["de", "ru", "uk", "en"] as const) {
      const text = leadRequestText(lang);
      expect(text.childDocumentTitle, lang).toBeTruthy();
      expect(text.ownRepresentativeDocumentTitle, lang).toBeTruthy();
      expect(text.ownRepresentativeDocumentTitle, lang).not.toBe(text.childDocumentTitle);
    }
    expect(leadRequestText("de").childDocumentTitle).toBe("Ausweisdokument des Kindes");
    expect(render(request({ guardian: true, minor: true, representatives: [mother] }), "de")).toContain("Ihr Ausweisdokument (Elternteil / gesetzlicher Vertreter)");
  });

  it("without the parent as a representative yet: a hint with the way to that section", () => {
    const other = { ...mother, id: "rep-2", slot: "rep2" as const, mine: false };
    const html = render(request({ guardian: true, minor: true, representatives: [other] }));
    expect(html).toContain("lead-request-own-document-needs-person");
    expect(html).toContain("Чтобы загрузить свой документ, сначала укажите свои данные в разделе «Законные представители».");
    expect(html).toContain('data-testid="lead-request-own-document-go"');
    expect(html).toContain('data-target-step="person"');
    expect(html).toContain('data-target-anchor="lead-request-section-representatives"');
    // The other parent's files are not offered as the viewer's own.
    expect(html).not.toContain("lead-request-rep2-identity-upload");
  });

  it("staff on a minor's form upload each parent's copy too (owner 2026-10-30)", () => {
    const staffMother = { ...mother, mine: false };
    const father = { ...mother, id: "rep-2", slot: "rep2" as const, mine: false, first_name: "Ben", identity_documents: [] };
    const lead = { ...request({ guardian: false, minor: true, representatives: [staffMother, father] }), access_kind: "staff" } as LeadRequest;
    const html = render(lead);
    expect(html).toContain("Документ ребёнка");
    expect(html).toContain("Документ родителя (Anna Testova)");
    expect(html).toContain("Документ родителя (Ben Testova)");
    expect(html).toContain("lead-request-rep1-identity-upload");
    expect(html).toContain("lead-request-rep2-identity-upload");
    expect(html).toContain("pass-mutter.jpg");
    // Staff are none of the parents: no "your own document".
    expect(html).not.toContain("Ваш документ");
    expect(html).not.toContain("lead-request-own-document");
  });

  it("an adult's own view is unchanged: one document, no parent block", () => {
    const html = render(request({ guardian: false, minor: false }));
    expect(html).toContain("lead-request-identity-upload");
    expect(html).not.toContain("lead-request-own-document");
    expect(html).toContain(leadRequestText("ru").sectionIdentity);
    expect(html).not.toContain("Документ ребёнка");
  });

  it("clearly reflects a parent's reused passport from their own lead request without demanding re-upload", () => {
    const reusedPassport = {
      ...document("doc-mother-own", "passport-oksana.pdf"),
      can_delete: false,
      from_other_request: true,
    };
    const motherWithReused: LeadRequestRepresentative = {
      ...mother,
      identity_documents: [reusedPassport],
    };
    const fatherEmpty: LeadRequestRepresentative = {
      ...mother,
      id: "rep-2",
      slot: "rep2",
      mine: false,
      first_name: "Oleg",
      last_name: "Csip",
      identity_documents: [],
    };
    const lead = {
      ...request({ guardian: true, minor: true, representatives: [motherWithReused, fatherEmpty] }),
      identity_documents: [],
      progress: { missing_for_submit: ["id_document_upload"] },
    } as LeadRequest;

    const html = render(lead, "ru");
    // Child card is required; mother card shows reused badge + confirmation + file; father card is optional.
    expect(html).toContain('data-testid="lead-request-identity-status" data-identity-status="required"');
    expect(html).toContain("Обязательно");
    expect(html).toContain('data-testid="lead-request-own-document-status" data-identity-status="reused"');
    expect(html).toContain("Уже загружен");
    expect(html).toContain('data-testid="lead-request-rep1-identity-reused-note"');
    expect(html).toContain(leadRequestText("ru").identityDocumentReusedHint);
    expect(html).toContain("passport-oksana.pdf");
    expect(html).toContain("Из вашей другой заявки");
    expect(html).toContain("Загрузить другой файл");
    // Accessible button label remains intact for existing E2E selectors.
    expect(html).toContain('aria-label="Фото или скан документа, удостоверяющего личность: Выбрать файлы"');
    expect(html).toContain('data-testid="lead-request-other-parent-document-status" data-identity-status="optional"');
    expect(html).toContain("Необязательно сейчас");
  });

  it("shows third-person reused wording for the other parent's patient-record passport and own wording on an adult request", () => {
    const patientRecordPassport = {
      ...document("doc-father-patient", "pass-father.pdf"),
      uploaded_by_me: false,
      reviewed: true,
      can_delete: false,
      from_patient_record: true,
    };
    const fatherWithRecord: LeadRequestRepresentative = {
      ...mother,
      id: "rep-2",
      slot: "rep2",
      mine: false,
      first_name: "Ben",
      identity_documents: [patientRecordPassport],
    };
    const childHtml = render(request({ guardian: true, minor: true, representatives: [mother, fatherWithRecord] }), "de");
    expect(childHtml).toContain('data-testid="lead-request-rep2-identity-reused-note"');
    expect(childHtml).toContain(leadRequestText("de").identityDocumentReusedOtherHint);
    expect(childHtml).toContain("Bereits bei GMED hinterlegt");

    const adultWithReused = {
      ...request({ guardian: false, minor: false }),
      identity_documents: [{
        ...document("doc-adult-reused", "pass-adult.pdf"),
        can_delete: false,
        from_other_request: true,
      }],
    } as LeadRequest;
    const adultHtml = render(adultWithReused, "uk");
    expect(adultHtml).toContain('data-testid="lead-request-identity-status" data-identity-status="reused"');
    expect(adultHtml).toContain('data-testid="lead-request-identity-reused-note"');
    expect(adultHtml).toContain(leadRequestText("uk").identityDocumentReusedHint);
    expect(adultHtml).toContain("З вашої іншої заявки");
    expect(adultHtml).toContain("Завантажити інший файл");
  });

  it("marks the other parent's document as from another request, not «your other request» (QA 2026-12-08, T9-07)", () => {
    const fromOwnRequest = (id: string, name: string) => ({
      ...document(id, name),
      uploaded_by_me: false,
      can_delete: false,
      from_other_request: true,
    });
    const father: LeadRequestRepresentative = {
      ...mother,
      id: "rep-2",
      slot: "rep2",
      mine: false,
      first_name: "Adam",
      identity_documents: [fromOwnRequest("doc-father-own", "pass-adam.jpg")],
    };
    const html = render(request({ guardian: true, minor: true, representatives: [mother, father] }), "ru");
    expect(html).toContain("pass-adam.jpg");
    expect(html).toContain("Из другой заявки");
    expect(html).not.toContain("Из вашей другой заявки");

    // The parent's own reused document keeps «your»; staff never read «your».
    const motherReused = { ...mother, identity_documents: [fromOwnRequest("doc-mother-own", "pass-anna.jpg")] };
    const own = render(request({ guardian: true, minor: true, representatives: [motherReused] }), "ru");
    expect(own).toContain("Из вашей другой заявки");
    const staff = render(request({ guardian: true, minor: true, representatives: [motherReused] }), "ru", true);
    expect(staff).toContain("Из другой заявки");
    expect(staff).not.toContain("Из вашей другой заявки");
  });
});

describe("a box that names another section", () => {
  it("carries a button to that section", () => {
    const text = leadRequestText("ru");
    const html = renderToStaticMarkup(
      <CabinetGoToContext.Provider value={() => undefined}>
        <PayerMissingLists
          request={{ follow_up: undefined, submitted_at: null } as unknown as LeadRequest}
          text={text}
          parts={payerMissingParts(["occupation", "id_document_upload", "relationship_kind", "payment_method"])}
        />
      </CabinetGoToContext.Provider>,
    );
    expect(html).toContain("Пожалуйста, дополните в разделе «Законные представители»:");
    expect(html).toContain("Ваш документ (родитель / законный представитель)");
    expect(html).toContain("Перейти к разделу «Законные представители»");
    expect(html).toContain('data-testid="lead-request-payer-missing-representatives-go"');
    expect(html).toContain('data-testid="lead-request-payer-missing-payer-go"');
    expect(html).toContain('data-testid="lead-request-payer-missing-payment-route-go"');
    // The own questions are answered right here: no button.
    expect(html).not.toContain("lead-request-payer-missing-own-go");
    // Every item answered elsewhere is a link to its field there (owner 2026-10-21); the own ones are not.
    expect(html).toContain('data-field="id_document_upload"');
    expect(html).toContain('data-field="relationship_kind"');
    expect(html).toContain('data-field="payment_method"');
    expect(html).not.toContain('data-field="occupation"');
  });

  it("shows no button where the cabinet page does not navigate", () => {
    const html = renderToStaticMarkup(
      <PayerMissingLists
        request={{ follow_up: undefined, submitted_at: null } as unknown as LeadRequest}
        text={leadRequestText("ru")}
        parts={payerMissingParts(["id_document_upload"])}
      />,
    );
    expect(html).toContain("lead-request-payer-missing-representatives");
    expect(html).not.toContain("-go\"");
    expect(html).not.toContain("lead-request-missing-item");
  });
});

describe("a step's list of what is missing", () => {
  it("makes each item a link to its field inside the cabinet, plain text elsewhere", () => {
    const list = (
      <MissingList title="Missing" labels={["City", "Consent", "City"]} fields={["city", null, "city"]} step="person" testId="missing" />
    );
    const linked = renderToStaticMarkup(<CabinetGoToContext.Provider value={() => undefined}>{list}</CabinetGoToContext.Provider>);
    expect(linked.match(/data-testid="lead-request-missing-item"/g)).toHaveLength(1);
    expect(linked).toContain('data-field="city"');
    expect(linked).toContain("<li class=\"break-words\">Consent</li>");
    expect(renderToStaticMarkup(list)).not.toContain("lead-request-missing-item");
  });
});

describe("the missing lists and the summary name the child's document alike", () => {
  it("names the copy as the child's for a minor and as before for an adult", () => {
    const ru = leadRequestText("ru");
    expect(submitFieldLabel(ru, "id_document_upload", true, null, true)).toBe(ru.childIdentityFiles);
    expect(submitFieldLabel(ru, "id_document_upload")).toBe(`${ru.sectionIdentity}: ${ru.identityFiles}`);
  });
});

describe("the legal questions of a minor", () => {
  const form: IdentificationForm = {
    draft: draftFromIdentification(null),
    set: () => undefined,
    update: () => undefined,
    errorFor: () => undefined,
  };
  const legal = (minor: boolean) => renderToStaticMarkup(<LegalQuestionsSection form={form} text={leadRequestText("de")} guardian={minor} minor={minor} />);

  it("asks a child no own public office (owner 2026-10-24), an adult all three questions", () => {
    const child = legal(true);
    expect(child).not.toContain("lead-request-legal-pep_self");
    expect(child).toContain("lead-request-legal-pep_related");
    expect(child).toContain("lead-request-legal-sanctions_links");
    const adult = legal(false);
    for (const question of ["pep_self", "pep_related", "sanctions_links"]) expect(adult).toContain(`lead-request-legal-${question}`);
  });
});

// Owner 2026-11-21 (reverses 2026-11-10): the client's form asks for the photo or scan of the
// identity document only; type, number, authority, country and dates are entered by staff.
describe("the client uploads the identity document only", () => {
  const dataFields = ["id_document_type", "id_document_number", "id_issuing_authority", "id_issuing_country", "id_issued_on", "id_valid_until"];
  const sent = { ...request({ guardian: false, minor: false }), submitted_at: "2026-11-10T10:00:00Z" } as LeadRequest;

  it("shows the upload without the document's data fields, before and after the send", () => {
    for (const lead of [request({ guardian: false, minor: false }), sent]) {
      for (const lang of ["ru", "de"] as const) {
        const html = render(lead, lang);
        expect(html).toContain("lead-request-identity-upload");
        expect(html).not.toContain("lead-request-identity-data");
        for (const field of dataFields) expect(html).not.toContain(`id="lead-request-${field}"`);
        // No mistranslated «exhibition» country anywhere (owner 2026-11-21).
        expect(html).not.toMatch(/выставк|виставк/i);
      }
    }
  });

  it("asks a parent's own document without its data either", () => {
    const html = render(request({ guardian: true, minor: true, representatives: [mother] }));
    expect(html).toContain("pass-mutter.jpg");
    expect(html).not.toContain("lead-request-rep1-identity-data");
    for (const field of dataFields) expect(html).not.toContain(`id="lead-request-rep1_${field}"`);
  });

  it("keeps the data fields for staff filling in the form for the client", () => {
    const html = render(request({ guardian: false, minor: false }), "ru", true);
    expect(html).toContain("lead-request-identity-data");
    for (const field of ["id_document_type", "id_document_number", "id_issuing_authority"]) {
      expect(html).toContain(`id="lead-request-${field}"`);
    }
    expect(html).toContain("Страна выдачи");
    // Staff keep editing after the send (QA 2026-11-13 D-08).
    expect(render(sent, "ru", true)).toContain("lead-request-identity-data");
  });
});

