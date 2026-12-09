import { AdapterDayjs } from "@mui/x-date-pickers/AdapterDayjs";
import { LocalizationProvider } from "@mui/x-date-pickers/LocalizationProvider";
import { createRef } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import type { DocumentItem } from "@/pages/documents/model/types";

import type { LeadPortalIntake } from "../../data/lead-portal-intake-api";
import { EMPTY_REPRESENTATIVE_DETAILS } from "../../model/lead-representative-details";
import { computeLeadNextAction, computeWizardStepStatuses } from "../../model/lead-wizard-next-action";
import { LeadIdentityDocumentData } from "../lead-identity-document-data";
import { PendingRepresentativeDetailsForm } from "../lead-representative-details";
import { LeadWizardHeader, LeadWizardNextActionBar, LeadWizardStepNav } from "./lead-wizard-shell";
import { WizardSigningTracker } from "./step-signing-tracker";
import { WizardCollapsibleCard } from "./wizard-collapsible-card";
import { documentPackRowExpansion, WizardDocumentsPackTable, type DocumentPackRow } from "./wizard-documents-table";

const ru = (text: string) => text;
const de = (_ru: string, text: string) => text;

describe("Lead Wizard 5-step shell components", () => {
  it("renders header badges, retention chip, and 5-step semantic stepper in RU and DE", () => {
    const statuses = computeWizardStepStatuses(
      {
        leadId: "lead-1",
        leadConverted: false,
        isRepeatIntake: false,
        isMinor: true,
        masterErrorCount: 0,
        waitingForPatientData: false,
        portalSubmitted: true,
        requestHasContent: true,
        hasSpecialties: true,
        riskHeld: false,
        riskLevel: 2,
        riskStatus: "released",
        payerLinkWaiting: true,
        amlPending: false,
        orderLinesUnsaved: false,
        periodIssueCount: 0,
        quoteAndPrepaymentReady: true,
        openBlockingReasons: ["Third-party payer is not identified"],
        conversionReady: false,
      },
      ru,
    );
    const nextAction = computeLeadNextAction(
      {
        leadId: "lead-1",
        leadConverted: false,
        isRepeatIntake: false,
        isMinor: true,
        masterErrorCount: 0,
        waitingForPatientData: false,
        portalSubmitted: true,
        requestHasContent: true,
        hasSpecialties: true,
        riskHeld: false,
        riskLevel: 2,
        riskStatus: "released",
        payerLinkWaiting: true,
        amlPending: false,
        orderLinesUnsaved: false,
        periodIssueCount: 0,
        quoteAndPrepaymentReady: true,
        openBlockingReasons: ["Third-party payer is not identified"],
        conversionReady: false,
      },
      ru,
    );

    const html = renderToStaticMarkup(
      <>
        <LeadWizardHeader
          title="Mia Muster"
          badges={[
            { key: "minor", label: "Несовершеннолетний", tone: "info" },
            { key: "risk", label: "Риск: уровень 2", tone: "warning" },
          ]}
          canMarkNotQualified
          canReopen={false}
          canArchive
          canShowDetails
          canRefresh
          loading={false}
          disabled={false}
          tx={ru}
          onNotQualified={() => undefined}
          onReopen={() => undefined}
          onArchive={() => undefined}
          onShowDetails={() => undefined}
          onRefresh={() => undefined}
        />
        <LeadWizardNextActionBar
          action={nextAction}
          currentStep="payer_compliance"
          disabled={false}
          onJump={() => undefined}
        />
        <LeadWizardStepNav
          step="payer_compliance"
          statuses={statuses}
          isRepeatIntake={false}
          disabled={false}
          tx={ru}
          stepNavRef={createRef()}
          stepTabsRef={createRef()}
          stepPillRef={createRef()}
          onSelect={() => undefined}
        />
      </>,
    );

    expect(html).toContain("Mia Muster");
    expect(html).toContain("Несовершеннолетний");
    expect(html).toContain("Риск: уровень 2");
    expect(html).toContain('data-testid="lead-wizard-next-action"');
    expect(html).toContain('data-tone="info"');
    expect(html).toContain('data-actor="payer"');
    expect(html).toContain('data-step="client"');
    expect(html).toContain('data-step="request"');
    expect(html).toContain('data-step="payer_compliance"');
    expect(html).toContain('data-step="order_docs"');
    expect(html).toContain('data-step="signing_release"');
    expect(html).toContain('data-step-status="waiting"');
  });

  it("renders unified Document Pack table with heading semantics, outdated badges, and dataAttrs", () => {
    const rows: DocumentPackRow[] = [
      {
        id: "framework_contract",
        anchorId: "lead-wizard-framework-document",
        title: "Рамочный договор",
        required: true,
        state: "outdated",
        stateLabel: "Устарел",
        documents: [],
      },
      {
        id: "lead_self_disclosure",
        anchorId: "lead-wizard-self-disclosure",
        testId: "lead-wizard-self-disclosure-section",
        dataAttrs: { "data-available": "true", "data-requirement": "required" },
        title: "Анкета пациента",
        required: true,
        state: "signed",
        stateLabel: "Подписана",
        documents: [],
      },
      {
        id: "privacy_information",
        title: "Информационный лист",
        required: false,
        state: "optional",
        stateLabel: "Необязательно",
        documents: [],
      },
    ];
    const html = renderToStaticMarkup(<WizardDocumentsPackTable rows={rows} tx={ru} />);
    expect(html).toContain('data-testid="lead-wizard-documents-pack"');
    expect(html).toContain('data-testid="lead-wizard-pack-check"');
    expect(html).toContain("Устарело: 1");
    expect(html).toContain('data-testid="lead-wizard-self-disclosure-section"');
    expect(html).toContain('data-available="true"');
    expect(html).toContain('data-requirement="required"');
    expect(html).toContain("<h4");
    expect(html).toContain("Анкета пациента");
    expect(html).toContain("Необязательно");
  });

  it("opens a pack row when its first or a new document arrives, keeps a manual choice otherwise", () => {
    const document = (id: string, createdAt: string) =>
      ({ id, created_at: createdAt, is_latest_version: true, status: "active" }) as DocumentItem;
    const row = (documents: DocumentItem[]) => ({ state: "current" as const, documents });
    const empty = documentPackRowExpansion(null, { state: "missing", documents: [] });
    expect(empty.expanded).toBe(false);
    // Release QA 2026-11-30: the row created its first document but stayed closed.
    const created = documentPackRowExpansion(empty, row([document("vks-1", "2026-11-30T10:00:00Z")]));
    expect(created).toEqual({ expanded: true, latestId: "vks-1" });
    const collapsed = { ...created, expanded: false };
    expect(documentPackRowExpansion(collapsed, row([document("vks-1", "2026-11-30T10:00:00Z")]))).toBe(collapsed);
    expect(documentPackRowExpansion(collapsed, row([
      document("vks-1", "2026-11-30T10:00:00Z"),
      document("vks-2", "2026-11-30T11:00:00Z"),
    ])).expanded).toBe(true);
  });

  it("renders signing tracker for 2 parties (self-pay) and 3 parties (third-party payer) with minor labels", () => {
    const selfPayHtml = renderToStaticMarkup(
      <WizardSigningTracker
        isMinor={false}
        hasThirdPartyPayer={false}
        clientSigned
        contractSigned
        payerSigned={false}
        payerRequired={false}
        agencySigned={false}
        riskHeld={false}
        demoChecks={[]}
        tx={ru}
      />,
    );
    expect(selfPayHtml).toContain("1. Клиент");
    expect(selfPayHtml).toContain("2. GMED");
    expect(selfPayHtml).not.toContain("Сторонний плательщик");
    expect(selfPayHtml).toContain("Готово к подтверждению");

    const minorThirdPartyHtml = renderToStaticMarkup(
      <WizardSigningTracker
        isMinor
        hasThirdPartyPayer
        clientSigned={false}
        contractSigned={false}
        payerSigned={false}
        payerRequired
        agencySigned={false}
        riskHeld
        demoChecks={[]}
        tx={de}
      />,
    );
    expect(minorThirdPartyHtml).toContain("1. Eltern / Vormund");
    expect(minorThirdPartyHtml).toContain("2. Dritter Zahler");
    expect(minorThirdPartyHtml).toContain("3. GMED");
    expect(minorThirdPartyHtml).toContain("Durch Risikobewertung gesperrt");
  });

  it("renders collapsible card collapsed by default with summary", () => {
    const html = renderToStaticMarkup(
      <WizardCollapsibleCard title="Данные опросника" summary="Сайт · Онлайн" defaultOpen={false}>
        <p>Inner content</p>
      </WizardCollapsibleCard>,
    );
    expect(html).toContain('data-open="false"');
    expect(html).toContain("Данные опросника");
    expect(html).toContain("Сайт · Онлайн");
  });

  it("folds child ID below parents for minors in LeadIdentityDocumentData", () => {
    const minorIntake: LeadPortalIntake = {
      lead_id: "lead-minor",
      fill_mode: "staff",
      submitted_at: null,
      updated_at: null,
      minor: true,
      request_reason: null,
      identification_hidden: false,
      identification: null,
      identity_documents: [],
      uploads: [],
      representation: {
        has_representative: null,
        under_guardianship: null,
        custody: "joint",
        custody_stated: true,
        representatives: [
          {
            id: "rep-1",
            slot: "rep1",
            role: "legal_representative",
            relation: "mother",
            first_name: "Anna",
            last_name: "Muster",
            date_of_birth: "1985-03-02",
            birth_place: "Kyiv",
            birth_country: "UA",
            citizenships: ["UA"],
            street: "Musterweg 1",
            zip: "10115",
            city: "Berlin",
            country: "DE",
            email: "anna@example.com",
            phone: null,
            has_login: false,
            has_data: true,
            id_document_type: null,
            id_document_number: null,
            id_issuing_authority: null,
            id_issuing_country: null,
            id_issued_on: null,
            id_valid_until: null,
            id_document_unreadable: false,
            id_document_verified: false,
            identity_documents: [],
            authority_documents: [],
            country_questions: null,
          },
        ],
      },
      patient_payer: null,
      billing: null,
      enhanced_details: null,
      trusted_persons: [],
      disclosure: null,
      consent_form: null,
    };

    const html = renderToStaticMarkup(
      <LocalizationProvider dateAdapter={AdapterDayjs}>
        <LeadIdentityDocumentData
          leadId="lead-minor"
          intake={minorIntake}
          minor
          tx={ru}
          lang="ru"
          onSaved={() => undefined}
        />
      </LocalizationProvider>,
    );
    const parentPos = html.indexOf("Документы родителей или законных представителей");
    const childDisclosurePos = html.indexOf('data-testid="lead-minor-child-id-disclosure"');
    expect(parentPos).toBeGreaterThan(-1);
    expect(childDisclosurePos).toBeGreaterThan(parentPos);
    expect(html).not.toContain('data-testid="lead-minor-child-id-disclosure" open');
    // The cabinet sends the request only with the child's scan (QA T9-14).
    expect(html).not.toContain("необязательно");
    expect(html).toContain('data-testid="lead-minor-child-id-required"');
    expect(html).toContain("Обязательно");
  });

  it("offers 1-click copy child address in PendingRepresentativeDetailsForm when child address exists", () => {
    const html = renderToStaticMarkup(
      <PendingRepresentativeDetailsForm
        value={EMPTY_REPRESENTATIVE_DETAILS}
        childAddress={{ street: "Musterweg 1", zip: "10115", city: "Berlin", country: "DE" }}
        tx={ru}
        lang="ru"
        onChange={() => undefined}
      />,
    );
    expect(html).toContain('data-testid="copy-child-address-button"');
    expect(html).toContain("Скопировать адрес ребёнка");
  });
});
