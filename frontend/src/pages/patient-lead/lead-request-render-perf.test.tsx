import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { LEAD_WIZARD_SERVICE_OPTIONS } from "@/pages/leads/model/leads-model";
import * as leadRequestApi from "./lead-request-api";
import {
  HEALTH_CONSENT,
  INQUIRY_CONSENT,
  NO_CONSENT_FORM_CHOICES,
  type LeadPayerQuestionnaire,
  type LeadRequest,
  type LeadRequestRepresentative,
} from "./lead-request-api";
import { mergeSavedDraft, sameDraftValue, scopedDraftPatch } from "./lead-request-autosave";
import { BillingSections } from "./lead-request-billing";
import { ConsentFormChoicesSection } from "./lead-request-consent-form";
import { consentFormText } from "./lead-request-consent-form-text";
import { followUpMissing, followUpMissingAll } from "./lead-request-follow-up-model";
import { AgencyContactLine, loadAgencyContact, resetAgencyContactCacheForTests, useAgencyContact } from "./health-consent-text";
import * as identificationModule from "./lead-request-identification";
import { LeadRequestIdentityRecognition } from "./lead-request-identity-recognition";
import { InvoiceRecipientSection } from "./lead-request-invoice-recipient";
import * as leadRequestParts from "./lead-request-parts";
import {
  CabinetGoToContext,
  ConsentCheckbox,
  FileUploadField,
  MissingList,
  UploadedFileList,
  runWithCleanup,
} from "./lead-request-parts";
import { PayerQuestionnaireForm, PayerQuestionnaireSection } from "./lead-request-payer-questionnaire";
import { CostEstimateConsent, PayerSection } from "./lead-request-payer-section";
import { RepresentationSection } from "./lead-request-representation";
import { RepresentativeIdentityData } from "./lead-request-representative-identity-data";
import { RepresentativePepQuestions, RepresentativeQuestionsBlock } from "./lead-request-representative-questions";
import { SendStep, SummaryRows } from "./lead-request-send-step";
import { SummaryRows as StandaloneSummaryRows } from "./lead-request-summary-rows";
import { ServiceInfo } from "./lead-request-services-step";
import { ServicesStep } from "./lead-request-services-step-view";
import { CabinetStaffModeContext } from "./lead-request-staff-mode";
import { BillingStep, ContactStep, DocumentsStep, IdentityStep, PersonStep, type StepNav } from "./lead-request-step-forms";
import { LeadRequestSwitcher } from "./lead-request-switcher";
import { leadRequestText } from "./lead-request-text";
import { TrustedPersonsEditor, TrustedPersonsList } from "./lead-trusted-persons-editor";
import {
  disclosureChanged,
  disclosureChangedFromSaved,
  disclosureDraft,
  recipientsToSend,
  type RecipientDraft,
} from "./lead-trusted-persons-model";

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({ user: { id: "lead-1" }, logout: vi.fn() }),
}));

const REACT_MEMO_TYPE = Symbol.for("react.memo");
const noopQueue = <Result,>(task: () => Promise<Result>) => task();
const defaultNav: StepNav = {
  index: 1,
  total: 6,
  onBack: () => undefined,
  onNext: () => undefined,
  missingShown: false,
  onShowMissing: () => undefined,
};

function makeMother(): LeadRequestRepresentative {
  return {
    id: "rep-1",
    slot: "rep1",
    role: "legal_representative",
    relation: "mother",
    mine: true,
    email_locked: true,
    can_remove: false,
    first_name: "Anna",
    last_name: "Muster",
    date_of_birth: null,
    birth_place: null,
    birth_country: null,
    citizenships: [],
    street: null,
    zip: null,
    city: null,
    country: null,
    email: "anna.muster@example.test",
    phone: null,
    identity_documents: [],
    authority_documents: [],
  };
}

function makeRequest(overrides: Partial<LeadRequest> = {}): LeadRequest {
  return {
    lead_id: "lead-perf-1",
    access_kind: "self",
    minor: false,
    submitted_at: null,
    personal_data: {
      first_name: "Max",
      middle_name: null,
      last_name: "Muster",
      date_of_birth: "1990-05-06",
      legal_sex: "male",
      citizenships: ["DE"],
      address_supplement: null,
      street_address: "Hauptstr. 1",
      zip_code: "10115",
      city: "Berlin",
      country: "DE",
      phone: "+49 30 5550100",
      primary_language: "de",
      has_insurance: false,
      insurance_type: null,
      insurance_provider: null,
      insurance_number: null,
      insurance_covers_germany: null,
    },
    consents: {
      [INQUIRY_CONSENT]: { type: INQUIRY_CONSENT, version: "1", texts: {}, given_at: "2026-10-20T08:00:00Z" },
      [HEALTH_CONSENT]: { type: HEALTH_CONSENT, version: "1", texts: {}, given_at: "2026-10-20T08:00:00Z" },
    },
    consent_form: {
      version: "2026-10-12",
      choices: null,
      chosen_at: null,
    },
    progress: { missing_for_submit: [] },
    identity_documents: [],
    documents: [],
    max_documents: 30,
    service_preferences: {
      services: [LEAD_WIZARD_SERVICE_OPTIONS[0]],
      service_comments: { [LEAD_WIZARD_SERVICE_OPTIONS[0]]: "DE/RU" },
      program_date_from: "",
      notes: "",
    },
    ...overrides,
  } as unknown as LeadRequest;
}

afterEach(() => {
  vi.restoreAllMocks();
  resetAgencyContactCacheForTests();
});

describe("patient-lead render isolation and memoization boundaries", () => {
  it("wraps isolated wizard sections in React.memo", () => {
    const memoizedComponents = [
      BillingSections,
      ConsentFormChoicesSection,
      PayerSection,
      CostEstimateConsent,
      InvoiceRecipientSection,
      PayerQuestionnaireSection,
      RepresentationSection,
      RepresentativeQuestionsBlock,
      RepresentativePepQuestions,
      RepresentativeIdentityData,
      identificationModule.IdentityDocumentSection,
      LeadRequestIdentityRecognition,
      LeadRequestSwitcher,
      TrustedPersonsEditor,
      TrustedPersonsList,
      ServiceInfo,
      ConsentCheckbox,
      MissingList,
      FileUploadField,
      UploadedFileList,
      SummaryRows,
    ];
    for (const component of memoizedComponents) {
      expect((component as { $$typeof?: symbol }).$$typeof).toBe(REACT_MEMO_TYPE);
    }
  });

  it("mounts useIdentificationForm only when required by the active step", () => {
    const spy = vi.spyOn(identificationModule, "useIdentificationForm");
    const text = leadRequestText("de");
    const wrap = (element: React.ReactNode, staffMode = false) =>
      renderToStaticMarkup(
        <CabinetStaffModeContext.Provider value={staffMode}>
          <CabinetGoToContext.Provider value={() => undefined}>{element}</CabinetGoToContext.Provider>
        </CabinetStaffModeContext.Provider>,
      );

    // PersonStep: skips identification form when request.identification is undefined
    wrap(
      <PersonStep
        request={makeRequest({ identification: undefined })}
        text={text}
        lang="de"
        enqueue={noopQueue}
        onChange={() => undefined}
        missing={[]}
        nav={defaultNav}
      />,
    );
    expect(spy).toHaveBeenCalledTimes(0);

    wrap(
      <PersonStep
        request={makeRequest({ identification: {} as LeadRequest["identification"] })}
        text={text}
        lang="de"
        enqueue={noopQueue}
        onChange={() => undefined}
        missing={[]}
        nav={defaultNav}
      />,
    );
    expect(spy).toHaveBeenCalledTimes(1);

    // ContactStep: skips identification form when request.identification is undefined
    spy.mockClear();
    wrap(
      <ContactStep
        request={makeRequest({ identification: undefined })}
        text={text}
        lang="de"
        enqueue={noopQueue}
        onChange={() => undefined}
        missing={[]}
        nav={defaultNav}
      />,
    );
    expect(spy).toHaveBeenCalledTimes(0);

    wrap(
      <ContactStep
        request={makeRequest({ identification: {} as LeadRequest["identification"] })}
        text={text}
        lang="de"
        enqueue={noopQueue}
        onChange={() => undefined}
        missing={[]}
        nav={defaultNav}
      />,
    );
    expect(spy).toHaveBeenCalledTimes(1);

    // IdentityStep: skips identification form in non-staff mode even when identification exists
    spy.mockClear();
    wrap(
      <IdentityStep
        request={makeRequest({ identification: {} as LeadRequest["identification"] })}
        text={text}
        lang="de"
        enqueue={noopQueue}
        onChange={() => undefined}
        missing={[]}
        nav={defaultNav}
      />,
      false,
    );
    expect(spy).toHaveBeenCalledTimes(0);

    wrap(
      <IdentityStep
        request={makeRequest({ identification: {} as LeadRequest["identification"] })}
        text={text}
        lang="de"
        enqueue={noopQueue}
        onChange={() => undefined}
        missing={[]}
        nav={defaultNav}
      />,
      true,
    );
    expect(spy).toHaveBeenCalledTimes(1);

    // BillingStep: skips identification form when request.identification is undefined
    spy.mockClear();
    wrap(
      <BillingStep
        request={makeRequest({ identification: undefined })}
        text={text}
        lang="de"
        enqueue={noopQueue}
        onChange={() => undefined}
        missing={[]}
        nav={defaultNav}
      />,
    );
    expect(spy).toHaveBeenCalledTimes(0);

    // DocumentsStep: skips identification form when request_reason is not asked
    spy.mockClear();
    const docsHtmlNoReason = wrap(
      <DocumentsStep
        request={makeRequest({ identification: undefined })}
        text={text}
        lang="de"
        enqueue={noopQueue}
        onChange={() => undefined}
        missing={[]}
        nav={defaultNav}
      />,
    );
    expect(spy).toHaveBeenCalledTimes(0);
    expect(docsHtmlNoReason).toContain('id="lead-request-files"');
    expect(docsHtmlNoReason).toContain('aria-hidden="true"');
    expect(docsHtmlNoReason).not.toContain(`aria-label="${text.uploadButton}"`);
    expect(docsHtmlNoReason).toContain(text.uploadButton);

    wrap(
      <DocumentsStep
        request={makeRequest({
          identification: { request_reason: "Second opinion" } as LeadRequest["identification"],
        })}
        text={text}
        lang="de"
        enqueue={noopQueue}
        onChange={() => undefined}
        missing={[]}
        nav={defaultNav}
      />,
    );
    expect(spy).toHaveBeenCalledTimes(1);
  });

  it("preserves copy-child-address state in PersonStep and renders ServicesStep, SendStep, and TrustedPersonsEditor cleanly", () => {
    const text = leadRequestText("de");
    const minorRequest = makeRequest({
      access_kind: "guardian",
      minor: true,
      representation: {
        document_stage: false,
        has_representative: null,
        under_guardianship: null,
        custody: "joint",
        custody_stated: true,
        representatives: [makeMother()],
      },
    });
    const personHtml = renderToStaticMarkup(
      <CabinetGoToContext.Provider value={() => undefined}>
        <PersonStep
          request={minorRequest}
          text={text}
          lang="de"
          enqueue={noopQueue}
          onChange={() => undefined}
          missing={[]}
          nav={defaultNav}
        />
      </CabinetGoToContext.Provider>,
    );
    const copyButton = (html: string) =>
      html.match(new RegExp(`<button[^>]*>${text.copyChildAddress}</button>`))?.[0] ?? "";
    expect(copyButton(personHtml)).toBeTruthy();
    expect(copyButton(personHtml)).not.toContain('disabled=""');

    const minorWithoutAddress = makeRequest({
      ...minorRequest,
      personal_data: {
        ...minorRequest.personal_data,
        street_address: null,
        zip_code: null,
        city: null,
        country: null,
      },
    });
    const personNoAddressHtml = renderToStaticMarkup(
      <CabinetGoToContext.Provider value={() => undefined}>
        <PersonStep
          request={minorWithoutAddress}
          text={text}
          lang="de"
          enqueue={noopQueue}
          onChange={() => undefined}
          missing={[]}
          nav={defaultNav}
        />
      </CabinetGoToContext.Provider>,
    );
    expect(copyButton(personNoAddressHtml)).toContain('disabled=""');

    const servicesHtml = renderToStaticMarkup(
      <CabinetGoToContext.Provider value={() => undefined}>
        <ServicesStep
          request={makeRequest()}
          text={text}
          lang="de"
          enqueue={noopQueue}
          onChange={() => undefined}
          missing={[]}
          nav={defaultNav}
        />
      </CabinetGoToContext.Provider>,
    );
    expect(servicesHtml).toContain(`lead-request-service-comment-${LEAD_WIZARD_SERVICE_OPTIONS[0]}`);

    const sendHtml = renderToStaticMarkup(
      <CabinetGoToContext.Provider value={() => undefined}>
        <SendStep
          request={makeRequest()}
          text={text}
          lang="de"
          enqueue={noopQueue}
          onChange={() => undefined}
          onEdit={() => undefined}
        />
      </CabinetGoToContext.Provider>,
    );
    expect(sendHtml).toContain("lead-request-summary");
    expect(sendHtml).toContain("lead-summary-group");

    const fileListHtml = renderToStaticMarkup(
      <UploadedFileList
        documents={[
          {
            id: "doc-1",
            file_name: "report.pdf",
            mime_type: "application/pdf",
            size_bytes: 2048,
            uploaded_at: "2026-10-20T08:00:00Z",
            uploaded_by_me: true,
            reviewed: false,
            can_delete: true,
          },
        ]}
        text={text}
        emptyText={text.noDocuments}
        testId="perf-files"
        onRemove={() => undefined}
      />,
    );
    expect(fileListHtml).toContain("lead-uploaded-file-row");
    expect(fileListHtml).toContain("report.pdf");

    expect(SummaryRows).toBe(StandaloneSummaryRows);
    const dupSummaryHtml = renderToStaticMarkup(
      <StandaloneSummaryRows
        rows={[
          { label: "Hinweis", value: "A" },
          { label: "Hinweis", value: "A" },
        ]}
      />,
    );
    expect(dupSummaryHtml.match(/<dt /g)).toHaveLength(2);

    const people: RecipientDraft[] = [
      { name: "Eva Muster", relation: "friend", phone: "+49 30 111111", birthDate: "1980-01-02", contact: "", scope: "", scopeCodes: ["medical"] },
      { name: "Otto Muster", relation: "relative", phone: "+49 30 222222", birthDate: "1975-03-04", contact: "", scope: "", scopeCodes: ["all"] },
    ];
    const editorHtml = renderToStaticMarkup(
      <TrustedPersonsEditor persons={people} lang="de" onChange={() => undefined} />,
    );
    expect(editorHtml).toContain("Eva Muster");
    expect(editorHtml).toContain("Otto Muster");
  });
});

describe("autosave, model caching, and fetch deduplication optimizations", () => {
  it("compares draft values accurately and keeps current reference in mergeSavedDraft when unchanged", () => {
    expect(sameDraftValue("a", "a")).toBe(true);
    expect(sameDraftValue("a", "b")).toBe(false);
    expect(sameDraftValue(["DE", "UA"], ["DE", "UA"])).toBe(true);
    expect(sameDraftValue(["DE", "UA"], ["DE"])).toBe(false);
    expect(sameDraftValue(["DE", "UA"], ["UA", "DE"])).toBe(false);
    expect(sameDraftValue({ a: 1 }, { a: 1 })).toBe(true);
    expect(sameDraftValue({ a: 1 }, { a: 2 })).toBe(false);

    const current = { first_name: "Max", citizenships: ["DE"] };
    const mergedSame = mergeSavedDraft(current, current, { first_name: "Max", citizenships: ["DE"] }, current, ["first_name", "citizenships"]);
    expect(mergedSame).toBe(current);

    const typed = { first_name: "Maximilian", citizenships: ["DE"] };
    const baseline = { first_name: "Max", citizenships: ["DE"] };
    const fresh = { first_name: "Max", citizenships: ["DE", "AT"] };
    const mergedPartial = mergeSavedDraft(typed, baseline, fresh, baseline, ["first_name", "citizenships"]);
    expect(mergedPartial).toEqual({ first_name: "Maximilian", citizenships: ["DE", "AT"] });

    expect(scopedDraftPatch({ a: "1", b: "2" }, new Set(["b"]))).toEqual({ b: "2" });
  });

  it("caches consentFormText objects by language and guardianship flags", () => {
    const first = consentFormText("de", true, false);
    const second = consentFormText("de", true, false);
    const other = consentFormText("de", false, false);
    expect(first).toBe(second);
    expect(first).not.toBe(other);
  });

  it("keeps disclosureChangedFromSaved consistent with disclosureChanged", () => {
    const request = {
      disclosure: null,
      disclosure_company_name: "GMED",
      trusted_persons: [],
      consent_form: { version: "v1", chosen_at: null, choices: NO_CONSENT_FORM_CHOICES, recipients: [] },
    };
    const saved = disclosureDraft(request, "lead-1");
    const savedSent = recipientsToSend(saved.persons);
    expect(disclosureChangedFromSaved(saved, saved, savedSent, false)).toBe(disclosureChanged(saved, request, "lead-1"));

    const answeredNo = { ...saved, answered: true };
    expect(disclosureChangedFromSaved(answeredNo, saved, savedSent, false)).toBe(true);
    expect(disclosureChangedFromSaved(answeredNo, saved, savedSent, false)).toBe(disclosureChanged(answeredNo, request, "lead-1"));

    const allowWithPerson = {
      allowDisclosure: true,
      consentGiven: true,
      persons: [{ name: "Eva Muster", relation: "friend" as const, phone: "+49 30 5550100", birthDate: "1970-05-06", contact: "", scope: "", scopeCodes: ["medical" as const] }],
    };
    expect(disclosureChangedFromSaved(allowWithPerson, saved, savedSent, false)).toBe(
      disclosureChanged(allowWithPerson, request, "lead-1"),
    );
  });

  it("computes followUpMissingAll in block order matching per-block followUpMissing", () => {
    const req = makeRequest({
      follow_up: {
        required: true,
        before_submit: true,
        blocks: ["K", "A", "F"],
        missing: {
          K: ["birth_place"],
          A: ["funds_source", "occupation"],
          F: ["residence_since"],
        },
        answered_at: null,
      } as LeadRequest["follow_up"],
    });
    const all = followUpMissingAll(req);
    expect(all).toEqual([
      ...followUpMissing(req, "K").map((key) => ({ block: "K", key })),
      ...followUpMissing(req, "A").map((key) => ({ block: "A", key })),
      ...followUpMissing(req, "F").map((key) => ({ block: "F", key })),
    ]);
  });

  it("deduplicates concurrent and repeated /public/legal fetches in loadAgencyContact and stays SSR-safe in useAgencyContact", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: async () => ({ agency_email: "info@gmed.test", agency_phone: "+49 30 123456" }),
    });
    vi.stubGlobal("fetch", fetchMock);

    function Probe() {
      const contact = useAgencyContact();
      return <AgencyContactLine contact={contact} label="Kontakt" />;
    }
    expect(renderToStaticMarkup(<Probe />)).toBe("");
    expect(fetchMock).toHaveBeenCalledTimes(0);

    const [a, b] = await Promise.all([loadAgencyContact(), loadAgencyContact()]);
    const c = await loadAgencyContact();
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(a).toEqual({ email: "info@gmed.test", phone: "+49 30 123456" });
    expect(b).toEqual(a);
    expect(c).toEqual(a);
  });

  it("defers LazyPayerQuestionnaireSection in BillingStep when payer_questionnaire is absent", () => {
    const text = leadRequestText("de");
    const htmlWithoutQuestionnaire = renderToStaticMarkup(
      <CabinetGoToContext.Provider value={() => undefined}>
        <BillingStep
          request={makeRequest({ payer_questionnaire: undefined })}
          text={text}
          lang="de"
          enqueue={noopQueue}
          onChange={() => undefined}
          missing={[]}
          nav={defaultNav}
        />
      </CabinetGoToContext.Provider>,
    );
    expect(htmlWithoutQuestionnaire).not.toContain('data-lead-step-loading="true"');
  });

  it("persists copied representative legal answers when PayerQuestionnaireForm mounts already writable", async () => {
    const text = leadRequestText("de");
    const mother = makeMother();
    const requestWithLegal = makeRequest({
      access_kind: "guardian",
      minor: true,
      representation: {
        document_stage: false,
        has_representative: null,
        under_guardianship: null,
        custody: "joint",
        custody_stated: true,
        representatives: [mother],
      },
      follow_up: {
        required: true,
        before_submit: false,
        blocks: ["R"],
        missing: {},
        answered_at: null,
        representatives: [
          {
            id: mother.id,
            name: "Anna Muster",
            fields: {
              pep_self: true,
              pep_office: "Minister",
              pep_related: false,
              sanctions_links: false,
            },
            country_questions: true,
            missing: [],
          },
        ],
      } as LeadRequest["follow_up"],
    });
    const questionnaire: LeadPayerQuestionnaire = {
      state: "open",
      email: "anna.muster@example.test",
      privacy: {
        acknowledged_at: "2026-10-20T09:00:00Z",
        text_version: "2026-10-12",
        contact_channels: [],
      },
      answers: {
        occupation: null,
        employer_or_business: null,
        funds_sources: [],
        funds_description: null,
        birth_place: null,
        birth_country: null,
        residence_since: null,
        stay_reason: null,
        stay_reason_details: null,
        former_citizenships: [],
        other_residences: null,
        pep_self: null,
        pep_self_details: null,
        pep_related: null,
        pep_related_details: null,
        sanctions_links: null,
        sanctions_links_details: null,
      },
      funds_proof_documents: [],
      funds_proof_required: false,
      funds_required: true,
      missing_for_submit: [],
      declared_correct_at: null,
      submitted_at: null,
      signature_package: null,
    };

    let capturedDraft: unknown;
    let capturedSave: ((snapshot: unknown) => Promise<boolean> | boolean) | undefined;
    vi.spyOn(leadRequestParts, "useAutosave").mockImplementation((draft, save) => {
      capturedDraft = draft;
      capturedSave = save as (snapshot: unknown) => Promise<boolean> | boolean;
    });
    const saveApiSpy = vi.spyOn(leadRequestApi, "saveLeadPayerQuestionnaire").mockResolvedValue(questionnaire);

    renderToStaticMarkup(
      <PayerQuestionnaireForm
        request={requestWithLegal}
        questionnaire={questionnaire}
        text={text}
        lang="de"
        enqueue={noopQueue}
        apply={() => undefined}
        reload={async () => questionnaire}
        onSaveState={() => undefined}
      />,
    );

    expect(capturedSave).toBeDefined();
    await capturedSave!(capturedDraft);
    expect(saveApiSpy).toHaveBeenCalledTimes(1);
    expect(saveApiSpy).toHaveBeenCalledWith(
      requestWithLegal.lead_id,
      expect.objectContaining({
        pep_self: true,
        pep_related: false,
        sanctions_links: false,
      }),
    );
  });

  it("always runs cleanup in runWithCleanup on resolve and reject", async () => {
    const cleanupOk = vi.fn();
    await expect(runWithCleanup(async () => "done", cleanupOk)).resolves.toBe("done");
    expect(cleanupOk).toHaveBeenCalledTimes(1);

    const cleanupErr = vi.fn();
    await expect(
      runWithCleanup(async () => {
        throw new Error("boom");
      }, cleanupErr),
    ).rejects.toThrow("boom");
    expect(cleanupErr).toHaveBeenCalledTimes(1);
  });
});
