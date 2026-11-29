import { describe, expect, it } from "vitest";

import {
  DOCUMENT_BINDING_FIELDS,
  buildBindingsPayload,
  childConsentBindingDefaults,
  defaultPayerBindings,
  payerBindingsForOrder,
  documentTemplateUsesOrderServices,
  enhancedDueDiligenceBindingDefaults,
  enhancedDueDiligenceTierRequiresCheck,
  formatCostEstimateGenerationError,
  formatDocumentGenerationError,
  formatEnhancedDueDiligenceError,
  hydrateDocumentBindings,
  isDesignedAgencyDocumentTemplate,
  isFixedLegalDocumentTemplate,
  isAdultOn,
  isLeadOnlyDocumentTemplate,
  isTemplateForPatientAge,
  keepPatientPartyBindings,
  patientPartyBindingDefaults,
  prefillDocumentBindingsFromText,
  validateEnhancedDueDiligenceBindings,
} from "./document-bindings";

describe("template defaults from the patient's relations (QA 2026-10-12 B3-06, B3-09)", () => {
  const relations = [
    {
      related_name: "Beispiel GmbH",
      relation_type: "other",
      is_default_payer: true,
      email: "rechnung@example.com",
      address_street: "Hauptstr. 5",
      address_zip: "10115",
      address_city: "Berlin",
      address_country: "RU",
      created_at: "2026-10-12T09:00:00Z",
    },
    {
      related_name: "Ben Muster",
      relation_type: "father",
      created_at: "2026-10-12T10:00:00Z",
    },
    {
      related_name: "Anna Muster",
      relation_type: "mother",
      address_street: "Musterweg 1",
      address_zip: "10115",
      address_city: "Berlin",
      created_at: "2026-10-12T08:00:00Z",
    },
  ];

  it("starts the Kostenübernehmer with the default payer", () => {
    expect(defaultPayerBindings(relations)).toEqual({
      payer_name: "Beispiel GmbH",
      payer_street: "Hauptstr. 5",
      payer_zip: "10115",
      payer_city: "Berlin",
      payer_country: "RU",
      payer_email: "rechnung@example.com",
    });
    expect(defaultPayerBindings([])).toEqual({});
  });

  it("lets an order's payer replace an untouched default payer", () => {
    const prefilled = { ...defaultPayerBindings(relations), order_sequence: "1" };
    expect(payerBindingsForOrder(prefilled, "order-1", relations)).toEqual({ order_sequence: "1" });
    // A name the user typed stays.
    const typed = { ...prefilled, payer_name: "Viktor Zahler" };
    expect(payerBindingsForOrder(typed, "order-1", relations)).toMatchObject({ payer_name: "Viktor Zahler" });
    // Without an order the default payer is back.
    expect(payerBindingsForOrder({ order_sequence: "1" }, "", relations)).toMatchObject({
      payer_name: "Beispiel GmbH",
    });
  });

  it("names the child and the parents with the first parent's address", () => {
    const child = {
      name: "Lia Muster",
      birth_date: "2016-05-01",
      address_street: "Musterweg 1",
      address_zip: "10115",
      address_city: "Berlin",
    };
    expect(childConsentBindingDefaults("consent_data_release_single", child, relations)).toEqual({
      child_name: "Lia Muster",
      child_birth_date: "2016-05-01",
      child_address: "Musterweg 1, 10115 Berlin",
      guardian_name: "Anna Muster",
      guardian_address: "Musterweg 1, 10115 Berlin",
    });
    expect(childConsentBindingDefaults("consent_data_release_child", child, relations)).toMatchObject({
      guardian_name: "Anna Muster",
      guardian2_name: "Ben Muster",
    });
    expect(childConsentBindingDefaults("privacy_consents", child, relations)).toEqual({});
  });
});

describe("child consent forms only for a minor (QA 2026-10-12 B2-05)", () => {
  it("tells an adult from a minor on the Berlin date", () => {
    expect(isAdultOn("1988-05-12", "2026-10-12")).toBe(true);
    expect(isAdultOn("2008-10-12", "2026-10-12")).toBe(true);
    expect(isAdultOn("2008-10-13", "2026-10-12")).toBe(false);
    expect(isAdultOn("2016-05-01", "2026-10-12")).toBe(false);
    expect(isAdultOn(null, "2026-10-12")).toBe(false);
  });

  it("hides the child forms for an adult, keeps the other templates", () => {
    for (const template of ["consent_data_release_child", "consent_data_release_single"]) {
      expect(isTemplateForPatientAge(template, "1988-05-12", "2026-10-12")).toBe(false);
      expect(isTemplateForPatientAge(template, "2016-05-01", "2026-10-12")).toBe(true);
      // Without a birth date nothing is hidden; the server checks.
      expect(isTemplateForPatientAge(template, null, "2026-10-12")).toBe(true);
    }
    expect(isTemplateForPatientAge("privacy_consents", "1988-05-12", "2026-10-12")).toBe(true);
  });

  it("hides the adult consent forms for a minor, which the server refuses (QA B3-06)", () => {
    for (const template of ["privacy_consents", "confidentiality_release"]) {
      expect(isTemplateForPatientAge(template, "2016-05-01", "2026-10-12")).toBe(false);
      expect(isTemplateForPatientAge(template, "1988-05-12", "2026-10-12")).toBe(true);
      expect(isTemplateForPatientAge(template, null, "2026-10-12")).toBe(true);
    }
    expect(isTemplateForPatientAge("medication_summary", "2016-05-01", "2026-10-12")).toBe(true);
  });

  it("explains the refusal in RU and DE, and says 'приём', not 'термин'", () => {
    const refused = { code: "child_consent_for_adult", message: "The consent forms for a child are generated only for a minor patient" };
    expect(formatDocumentGenerationError(refused, "ru")).toContain("несовершеннолетнего");
    expect(formatDocumentGenerationError(refused, "de")).toContain("minderjährige");
    expect(
      formatDocumentGenerationError(
        new Error("Treatment plan template requires at least one appointment"),
        "ru",
      ),
    ).not.toMatch(/термин/i);
  });
});

describe("document template binding payloads", () => {
  it("casts order sequence bindings to numbers", () => {
    expect(
      buildBindingsPayload("single_order", {
        order_sequence: " 3 ",
        order_number: " EA-123 ",
        unknown_field: "drop me",
      }),
    ).toEqual({
      order_sequence: 3,
      order_number: "EA-123",
    });
  });

  it("omits invalid number fields instead of sending malformed bindings", () => {
    expect(
      buildBindingsPayload("cost_coverage_declaration", {
        order_sequence: "3.5",
        payer_name: "Justus Geldgeber",
      }),
    ).toEqual({
      payer_name: "Justus Geldgeber",
    });
    expect(
      buildBindingsPayload("single_order", {
        order_sequence: "0",
        order_number: "EA-123",
      }),
    ).toEqual({
      order_number: "EA-123",
    });
  });

  it("parses cost coverage service lines from textarea input", () => {
    const payload = buildBindingsPayload("cost_coverage_declaration", {
      service_lines_text:
        "Organisation der Behandlung | 999,00 EUR | 1 | 999,00 EUR | inkl. Planung\n\nDolmetscher | 150,00 EUR",
      payer_name: "Justus Geldgeber",
    });

    expect(payload).toMatchObject({
      payer_name: "Justus Geldgeber",
      service_lines: [
        {
          description: "Organisation der Behandlung",
          fee: "999,00 EUR",
          quantity: "1",
          line_total: "999,00 EUR",
          note: "inkl. Planung",
        },
        {
          description: "Dolmetscher",
          fee: "150,00 EUR",
        },
      ],
    });
  });

  it("maps cost estimate second column to the line total range", () => {
    expect(
      buildBindingsPayload("cost_estimate", {
        service_lines_text: "Kardiologische Untersuchung | 100,00 - 1000,00 EUR",
      }),
    ).toMatchObject({
      service_lines: [
        {
          description: "Kardiologische Untersuchung",
          line_total: "100,00 - 1000,00 EUR",
        },
      ],
    });
  });

  it("parses clinic textarea rows for correspondence templates", () => {
    expect(
      buildBindingsPayload("appointment_confirmation", {
        clinics_text:
          "Klinik München | Musterstr. 1, München\nPraxis Berlin",
        passport_number: "MA1234567",
        passport_valid_until: "2050-01-01",
      }),
    ).toEqual({
      passport_number: "MA1234567",
      passport_valid_until: "2050-01-01",
      clinics: [
        { name: "Klinik München", address: "Musterstr. 1, München" },
        { name: "Praxis Berlin", address: undefined },
      ],
    });
  });

  it("shows passport sockets first for appointment confirmation", () => {
    expect(
      DOCUMENT_BINDING_FIELDS.appointment_confirmation
        .slice(0, 2)
        .map((field) => field.key),
    ).toEqual(["passport_number", "passport_valid_until"]);
    expect(
      DOCUMENT_BINDING_FIELDS.appointment_confirmation.some(
        (field) => field.key === "doc_id",
      ),
    ).toBe(false);
  });

  it("prefills passport bindings from extracted PDF text", () => {
    expect(
      prefillDocumentBindingsFromText(
        "appointment_confirmation",
        "hiermit bestätigen wir, dass Herr MUSTERMAN, Max, geb. am 01.01.1930, Reisepass Nr.: MA1234567, gültig bis 01.01.2050, sämtliche Termine hat.",
      ),
    ).toEqual({
      passport_number: "MA1234567",
      passport_valid_until: "2050-01-01",
    });
    expect(
      prefillDocumentBindingsFromText(
        "visa_invitation_letter",
        "Hiermit bestätigen wir, dass Frau MUSTER, Anna, Reisepass Nr.: AA987654, gültig bis 31.12.2049, eingeladen ist.",
      ),
    ).toEqual({
      passport_number: "AA987654",
      passport_valid_until: "2049-12-31",
    });
  });

  it("does not prefill blank appointment confirmation passport sockets", () => {
    expect(
      prefillDocumentBindingsFromText(
        "appointment_confirmation",
        "Reisepass Nr.: ____________, gültig bis ____________, sämtliche Termine",
      ),
    ).toEqual({});
  });

  it("returns null when a template has no non-empty known bindings", () => {
    expect(
      buildBindingsPayload("visa_invitation_letter", {
        passport_number: "   ",
        unknown_field: "ignored",
      }),
    ).toBeNull();
  });

  it("never sends consent options for the consent form: only the person's own choice ticks them", () => {
    const payload = buildBindingsPayload("privacy_consents", {
      consent_healthcare: "true",
      consent_privacy: "true",
      consent_email: "true",
      consent_whatsapp: "true",
      extra_release_recipients: "Maria Beispiel",
      party_sign_place: "Berlin",
    });
    expect(payload).toMatchObject({ extra_release_recipients: "Maria Beispiel", party_sign_place: "Berlin" });
    expect(Object.keys(payload ?? {}).filter((key) => key.startsWith("consent_"))).toEqual([]);
    expect(buildBindingsPayload("privacy_consents", {})).toBeNull();
  });

  it("serializes the complete AML form with the lead wizard backend contract", () => {
    expect(
      buildBindingsPayload("enhanced_due_diligence", {
        riskTier: "blacklist",
        triggeredCountries: "IR, KP",
        internalRiskAnalysis: "true",
        individualReview: "false",
        riskReason: "Bezug zu einer Hochrisiko-Jurisdiktion",
        assetOrigin: "Dokumentierte Eigenmittel",
        pepContractPartner: "false",
        pepBeneficialOwner: "true",
        pepOfficeFunction: "Minister",
        pepAssetOrigin: "Geprüfte Einkünfte",
        highRiskCountryTransaction: "true",
        highRiskCountryResident: "true",
        affectedThirdCountry: "Iran, Nordkorea",
        additionalContractPartnerInfo: "Identität verifiziert",
        additionalBeneficialOwnerInfo: "Registerauszug geprüft",
        intendedBusinessRelationshipInfo: "Medizinische Koordination",
        contractPartnerAssetInfo: "Banknachweis",
        beneficialOwnerAssetInfo: "Vermögensnachweis",
        transactionReasons: "Behandlungskosten",
        plannedAssetUse: "Behandlung und Betreuung",
        managerApprovalName: "Leitung Beispiel",
        unusualComplexOrLarge: "true",
        unusualPattern: "false",
        noLawfulPurpose: "false",
        investigationResults: "Keine weiteren Auffälligkeiten",
        continuousMonitoring: "Prüfung jeder Zahlung",
        additionalMeasures: "Vier-Augen-Prinzip",
        reviewerName: "Prüfer Beispiel",
        reviewDate: "2026-08-01",
      }),
    ).toEqual({
      aml_enhanced_due_diligence: {
        riskTier: "blacklist",
        triggeredCountries: ["IR", "KP"],
        internalRiskAnalysis: true,
        individualReview: false,
        riskReason: "Bezug zu einer Hochrisiko-Jurisdiktion",
        assetOrigin: "Dokumentierte Eigenmittel",
        pepContractPartner: false,
        pepBeneficialOwner: true,
        pepOfficeFunction: "Minister",
        pepAssetOrigin: "Geprüfte Einkünfte",
        highRiskCountryTransaction: true,
        highRiskCountryResident: true,
        affectedThirdCountry: "Iran, Nordkorea",
        additionalContractPartnerInfo: "Identität verifiziert",
        additionalBeneficialOwnerInfo: "Registerauszug geprüft",
        intendedBusinessRelationshipInfo: "Medizinische Koordination",
        contractPartnerAssetInfo: "Banknachweis",
        beneficialOwnerAssetInfo: "Vermögensnachweis",
        transactionReasons: "Behandlungskosten",
        plannedAssetUse: "Behandlung und Betreuung",
        managerApprovalName: "Leitung Beispiel",
        unusualComplexOrLarge: true,
        unusualPattern: false,
        noLawfulPurpose: false,
        investigationResults: "Keine weiteren Auffälligkeiten",
        continuousMonitoring: "Prüfung jeder Zahlung",
        additionalMeasures: "Vier-Augen-Prinzip",
        reviewerName: "Prüfer Beispiel",
        reviewDate: "2026-08-01",
      },
    });
  });

  it("hydrates a persisted nested AML form for document versioning", () => {
    expect(
      hydrateDocumentBindings(
        "enhanced_due_diligence",
        {
          aml_enhanced_due_diligence: {
            riskTier: "high_risk",
            triggeredCountries: ["SY", "MM"],
            internalRiskAnalysis: true,
            individualReview: false,
            riskReason: "Länderrisiko",
            reviewDate: "2026-08-01",
          },
        },
        null,
      ),
    ).toMatchObject({
      riskTier: "high_risk",
      triggeredCountries: "SY,MM",
      internalRiskAnalysis: "true",
      individualReview: "false",
      riskReason: "Länderrisiko",
      reviewDate: "2026-08-01",
    });
  });

  it("carries the uploaded proofs of the origin of assets through the AML form", () => {
    const evidence = [
      { documentId: "11111111-1111-4111-8111-111111111111", filename: "Kontoauszug.pdf" },
      { documentId: "22222222-2222-4222-8222-222222222222", filename: "Kaufvertrag.pdf" },
    ];
    const payload = buildBindingsPayload("enhanced_due_diligence", {
      riskTier: "pep",
      assetOrigin: "Verkauf einer Immobilie",
      assetOriginEvidence: JSON.stringify(evidence),
    }) as { aml_enhanced_due_diligence: Record<string, unknown> };
    expect(payload.aml_enhanced_due_diligence.assetOriginEvidence).toEqual(evidence);
    // Nothing attached: the key is left out.
    expect(
      buildBindingsPayload("enhanced_due_diligence", { riskTier: "pep", assetOriginEvidence: "" }),
    ).toEqual({ aml_enhanced_due_diligence: expect.not.objectContaining({ assetOriginEvidence: expect.anything() }) });

    // The server adds the upload date; a new version starts from the same files.
    const hydrated = hydrateDocumentBindings(
      "enhanced_due_diligence",
      {
        aml_enhanced_due_diligence: {
          riskTier: "pep",
          assetOriginEvidence: evidence.map((item) => ({ ...item, uploadedOn: "2026-10-03" })),
        },
      },
      null,
    );
    expect(JSON.parse(hydrated.assetOriginEvidence)).toEqual(evidence);
    expect(
      hydrateDocumentBindings("enhanced_due_diligence", { aml_enhanced_due_diligence: { riskTier: "pep" } }, null)
        .assetOriginEvidence,
    ).toBeUndefined();
  });

  it("ticks the internal risk analysis only for a check the rule requires", () => {
    // Nothing is pre-ticked before the risk tier is chosen (QA 2026-10-11).
    expect(enhancedDueDiligenceBindingDefaults()).toMatchObject({
      internalRiskAnalysis: "false",
      individualReview: "false",
    });
    expect(enhancedDueDiligenceTierRequiresCheck("blacklist")).toBe(true);
    expect(enhancedDueDiligenceTierRequiresCheck("sanctions")).toBe(true);
    for (const tier of ["high_risk", "pep", "individual", "", null, undefined]) {
      expect(enhancedDueDiligenceTierRequiresCheck(tier)).toBe(false);
    }
  });

  it("validates common, country-risk, and PEP AML requirements in RU and DE", () => {
    const base = {
      ...enhancedDueDiligenceBindingDefaults(),
      riskTier: "high_risk",
      riskReason: "Länderrisiko",
      managerApprovalName: "Leitung Beispiel",
      continuousMonitoring: "Laufende Prüfung",
      reviewerName: "Prüfer Beispiel",
      affectedThirdCountry: "Syrien",
      additionalContractPartnerInfo: "Geprüft",
      intendedBusinessRelationshipInfo: "Medizinische Betreuung",
      contractPartnerAssetInfo: "Nachgewiesen",
      transactionReasons: "Behandlung",
      plannedAssetUse: "Behandlungskosten",
    };
    expect(validateEnhancedDueDiligenceBindings(base, "de")).toBe("");
    expect(
      validateEnhancedDueDiligenceBindings(
        { ...base, pepContractPartner: "true", pepOfficeFunction: "" },
        "ru",
      ),
    ).toContain("Должность / функция");
    expect(
      validateEnhancedDueDiligenceBindings(
        { ...base, riskReason: "" },
        "de",
      ),
    ).toContain("Begründung des erhöhten Risikos");
  });

  it("localizes backend AML validation fallbacks", () => {
    const error = new Error("Required enhanced due diligence fields are missing");
    expect(formatEnhancedDueDiligenceError(error, "ru")).toContain(
      "Обязательные поля AML-проверки",
    );
    expect(formatEnhancedDueDiligenceError(error, "de")).toContain(
      "Pflichtfelder der AML-Prüfung",
    );
  });

  it("never takes the preliminary cost calculation lines from the order", () => {
    expect(documentTemplateUsesOrderServices("single_order", "order-1")).toBe(true);
    expect(documentTemplateUsesOrderServices("order_cost_estimate", "order-1")).toBe(true);
    expect(documentTemplateUsesOrderServices("cost_estimate", "order-1")).toBe(false);
    expect(documentTemplateUsesOrderServices("single_order", null)).toBe(false);
    expect(DOCUMENT_BINDING_FIELDS.cost_estimate?.some((field) => field.key === "service_lines_text")).toBe(true);
  });

  it("explains a cost calculation refused for missing medical services", () => {
    const noWorkTypes = new Error("Select medical work types before creating the preliminary cost calculation");
    const noLines = new Error("Enter the medical services before creating the preliminary cost calculation");
    expect(formatCostEstimateGenerationError(noWorkTypes, "ru")).toContain("медицинские виды работ");
    expect(formatCostEstimateGenerationError(noWorkTypes, "de")).toContain("medizinischen Leistungsarten");
    expect(formatCostEstimateGenerationError(noLines, "de")).toContain("Agenturleistungen aus dem Auftrag");
    expect(formatCostEstimateGenerationError(new Error("Unknown document template"), "ru")).toBeNull();
  });

  it("never shows a raw English generation refusal (QA 2026-10-11 B-19)", () => {
    const treatmentPlan = new Error("Treatment plan template requires at least one appointment in scope");
    expect(formatDocumentGenerationError(treatmentPlan, "ru")).toContain("программы обследований");
    expect(formatDocumentGenerationError(treatmentPlan, "ru")).not.toContain("Treatment plan");
    expect(formatDocumentGenerationError(treatmentPlan, "de")).toContain("Untersuchungsplan");
    const leadOnly = Object.assign(new Error("The patient form is generated for a lead"), {
      code: "lead_document_only",
    });
    expect(formatDocumentGenerationError(leadOnly, "ru")).toContain("только для лида");
    expect(
      formatDocumentGenerationError(new Error("Order context is required for this document"), "de"),
    ).toBe("Wählen Sie einen Auftrag für dieses Dokument aus.");
    // The cost estimate and AML messages keep their own wording.
    expect(
      formatDocumentGenerationError(
        new Error("Select medical work types before creating the preliminary cost calculation"),
        "ru",
      ),
    ).toContain("медицинские виды работ");
    expect(
      formatDocumentGenerationError(new Error("Enhanced due diligence data is required"), "de"),
    ).toContain("AML-Prüfung");
    // Unknown refusals get a localized lead-in; localized client errors stay.
    expect(formatDocumentGenerationError(new Error("Something new"), "ru")).toBe(
      "Не удалось создать документ. (Something new)",
    );
    const pending = Object.assign(new Error("Документ отправлен на подпись."), {
      code: "signature_pending",
    });
    expect(formatDocumentGenerationError(pending, "ru")).toBe("Документ отправлен на подпись.");
  });

  it("hides the lead's own templates from patient dialogs (QA 2026-10-11 B-19)", () => {
    expect(isLeadOnlyDocumentTemplate({ id: "gwg_identification" })).toBe(true);
    expect(isLeadOnlyDocumentTemplate({ id: "lead_self_disclosure", lead_only: false })).toBe(true);
    expect(isLeadOnlyDocumentTemplate({ id: "provider:x", lead_only: true })).toBe(true);
    expect(isLeadOnlyDocumentTemplate({ id: "confidentiality_release", lead_only: false })).toBe(false);
    expect(isLeadOnlyDocumentTemplate({ id: "enhanced_due_diligence" })).toBe(false);
  });

  it("labels every template field in Russian (QA 2026-10-11 B-19)", () => {
    for (const templateId of [
      "appointment_confirmation",
      "visa_invitation_letter",
      "cost_coverage_declaration",
      "consent_data_release_child",
      "consent_data_release_single",
    ]) {
      for (const field of DOCUMENT_BINDING_FIELDS[templateId] ?? []) {
        if (["bank_swift", "bank_iban"].includes(field.key)) continue;
        expect(field.labelRu, `${templateId}.${field.key}`).toBeTruthy();
      }
    }
  });

  it("keeps fixed legal templates on the protected renderer", () => {
    expect(isFixedLegalDocumentTemplate("confidentiality_release")).toBe(true);
    expect(isFixedLegalDocumentTemplate("privacy_information")).toBe(true);
    expect(isFixedLegalDocumentTemplate("privacy_consents")).toBe(true);
    expect(isFixedLegalDocumentTemplate("enhanced_due_diligence")).toBe(true);
    // The payer's signature package (phase 3b).
    // With the lead's patient form, filled by the server from the sent request.
    for (const templateId of ["payer_self_disclosure", "patient_payer_statement", "payer_cost_estimate", "lead_self_disclosure"]) {
      expect(isFixedLegalDocumentTemplate(templateId)).toBe(true);
      expect(isDesignedAgencyDocumentTemplate(templateId)).toBe(true);
    }
    expect(isFixedLegalDocumentTemplate("cost_estimate")).toBe(false);
  });

  it("keeps every structured built-in document on its designed PDF renderer", () => {
    for (const templateId of [
      "treatment_plan",
      "medication_summary",
      "framework_contract",
      "visa_invitation_letter",
      "patient_sticker_compact",
      "patient_sticker_standard",
      "patient_sticker_sheet",
      "single_order",
      "order_cost_estimate",
      "cost_coverage_declaration",
      "cost_estimate",
      "appointment_confirmation",
      "confidentiality_release",
      "privacy_information",
      "privacy_consents",
      "enhanced_due_diligence",
      "consent_data_release_child",
      "consent_data_release_single",
    ]) {
      expect(isDesignedAgencyDocumentTemplate(templateId)).toBe(true);
    }
    expect(isDesignedAgencyDocumentTemplate("free_text_document")).toBe(false);
    expect(isDesignedAgencyDocumentTemplate("provider_template:demo")).toBe(false);
  });

  it("prefills visible party fields without binding trusted contacts", () => {
    expect(
      patientPartyBindingDefaults({
        address_street: "Musterallee 11",
        address_zip: "81735",
        address_city: "München",
        address_country: "",
        residence_country: "Germany",
        nationality: "Ukraine",
        email: "patient@example.test",
        phone_primary: "+49 89 123",
        intake_profile: {
          trusted_contacts: [
            {
              name: "Alex Beispiel",
              birth_date: "1989-02-03",
              relation: "Bruder",
              phone: "+49 30 123",
            },
          ],
        },
      }),
    ).toEqual({
      party_street: "Musterallee 11",
      party_zip: "81735",
      party_city: "München",
      party_country: "Germany",
      party_email: "patient@example.test",
      party_phone: "+49 89 123",
      party_sign_place: "München",
    });
  });

  it("keeps patient defaults while dropping fields from the previous template", () => {
    expect(
      keepPatientPartyBindings({
        party_city: "München",
        party_email: "patient@example.test",
        order_number: "A-1",
        estimate_total: "1.000,00 EUR",
      }),
    ).toEqual({
      party_city: "München",
      party_email: "patient@example.test",
    });
  });

  it("uses country selectors for patient and payer country bindings", () => {
    expect(
      DOCUMENT_BINDING_FIELDS.framework_contract.find(
        (field) => field.key === "party_country",
      ),
    ).toMatchObject({ kind: "country" });
    expect(
      DOCUMENT_BINDING_FIELDS.cost_coverage_declaration.find(
        (field) => field.key === "payer_country",
      ),
    ).toMatchObject({ kind: "country" });
  });

  it("submits selected ISO countries in German and preserves legacy free text", () => {
    expect(
      hydrateDocumentBindings(
        "single_order",
        { party_country: "Germany" },
        null,
      ),
    ).toMatchObject({ party_country: "Germany" });
    expect(
      buildBindingsPayload("single_order", {
        party_country: "Germany",
      }),
    ).toMatchObject({ party_country: "Deutschland" });
    expect(
      buildBindingsPayload("cost_coverage_declaration", {
        payer_country: " FR ",
        payer_name: " Justus Geldgeber ",
      }),
    ).toMatchObject({
      payer_country: "Frankreich",
      payer_name: "Justus Geldgeber",
    });
    expect(
      buildBindingsPayload("single_order", {
        party_country: "Legacy free-text country",
      }),
    ).toMatchObject({ party_country: "Legacy free-text country" });
  });

  it("exposes code fields for every patient sticker template", () => {
    for (const templateId of [
      "patient_sticker_compact",
      "patient_sticker_standard",
      "patient_sticker_sheet",
    ]) {
      expect(
        DOCUMENT_BINDING_FIELDS[templateId].map((field) => field.key),
      ).toEqual(["kt1", "kt2", "cost_code"]);
    }
  });

  it("round-trips description objects and multiline notes when editing a new version", () => {
    const lines = [{
      description: "Coordination | Support", fee: "100 EUR", quantity: "2", vat_rate: "7",
      note: "First paragraph\n\nSecond paragraph",
      description_items: [
        { id: "second", text: "A single point\n\nwith paragraphs" },
        { id: "first", text: "Another point" },
      ],
    }];
    const hydrated = hydrateDocumentBindings("single_order", { service_lines: lines }, null);
    expect(buildBindingsPayload("single_order", hydrated)?.service_lines).toEqual(lines);
  });

  it("keeps the pass-through flag of a service line when editing a new version", () => {
    const lines = [{ description: "Klinikrechnung", fee: "800 EUR", is_cost_passthrough: true }];
    const hydrated = hydrateDocumentBindings("order_cost_estimate", { service_lines: lines }, null);
    expect(buildBindingsPayload("order_cost_estimate", hydrated)?.service_lines).toEqual(lines);
  });

  it("hydrates every persisted scalar and structured binding for a new version", () => {
    expect(
      hydrateDocumentBindings(
        "cost_coverage_declaration",
        {
          order_sequence: 3,
          payer_name: "Justus Geldgeber",
          payer_sign_place: "Monaco",
          service_lines: [
            {
              description: "Dolmetscher-/Betreuungsleistung",
              fee: "100,00 EUR/1 Stunde",
              quantity: "4",
              line_total: "400,00 EUR",
              note: "Leistungsumfang 10, 11",
            },
          ],
        },
        null,
      ),
    ).toEqual({
      order_sequence: "3",
      payer_name: "Justus Geldgeber",
      payer_sign_place: "Monaco",
      service_lines_text:
        "Dolmetscher-/Betreuungsleistung | 100,00 EUR/1 Stunde | 4 | 400,00 EUR | Leistungsumfang 10, 11",
    });
  });

  it("keeps explicit per-party signatures ahead of legacy shared signatures", () => {
    expect(
      hydrateDocumentBindings(
        "single_order",
        {
          sign_place: "Legacy place",
          sign_date: "2025-11-11",
          party_sign_place: "Patient place",
          party_sign_date: "2025-11-12",
        },
        null,
      ),
    ).toMatchObject({
      party_sign_place: "Patient place",
      party_sign_date: "2025-11-12",
    });
  });

  it("falls back to PDF passport extraction only when no persisted value exists", () => {
    expect(
      hydrateDocumentBindings(
        "appointment_confirmation",
        { passport_number: "PERSISTED-1" },
        "Reisepass Nr.: EXTRACTED-2, gültig bis 31.12.2049, sämtliche Termine",
      ),
    ).toMatchObject({
      passport_number: "PERSISTED-1",
      passport_valid_until: "2049-12-31",
    });
  });

  it("does not bring back consent options staff stored on older consent forms", () => {
    const hydrated = hydrateDocumentBindings(
      "privacy_consents",
      {
        consent_healthcare: true,
        consent_whatsapp: true,
        extra_release_recipients: "Maria Beispiel",
      },
      null,
    );
    expect(hydrated).toMatchObject({ extra_release_recipients: "Maria Beispiel" });
    expect(Object.keys(hydrated).filter((key) => key.startsWith("consent_"))).toEqual([]);
  });

  it("hydrates persisted checked and unchecked boolean values", () => {
    expect(
      hydrateDocumentBindings(
        "enhanced_due_diligence",
        { aml_enhanced_due_diligence: { internalRiskAnalysis: true, individualReview: false } },
        null,
      ),
    ).toMatchObject({ internalRiskAnalysis: "true", individualReview: "false" });
  });
});
