import { describe, expect, it } from "vitest";

import {
  buildInterpreterLanguagesPath,
  buildInterpreterListPath,
  buildInterpreterProfileDocumentDownloadPath,
  buildInterpreterProfileDocumentsPath,
  canCreateInterpreterUserAccount,
  canEditInterpreterProfiles,
  interpreterLanguagesToPayload,
  normalizeInterpreterAccountDraft,
  resolveInterpreterAssignmentEligibility,
} from "./interpreters.model";

describe("buildInterpreterListPath", () => {
  it("omits empty filters", () => {
    expect(
      buildInterpreterListPath({
        search: "   ",
        status: "",
        contractType: "",
      }),
    ).toBe("/interpreters");
  });

  it("maps UI filters to interpreter API query parameters", () => {
    expect(
      buildInterpreterListPath({
        search: " Daniela Tutas ",
        status: "active",
        contractType: "freelancer",
      }),
    ).toBe(
      "/interpreters?search=Daniela+Tutas&status=active&contract_type=freelancer",
    );
  });
});

describe("interpreter account eligibility", () => {
  it("allows user-account creation only for internal interpreters", () => {
    expect(
      canCreateInterpreterUserAccount({
        employmentKind: "internal",
        contractType: "employee",
      }),
    ).toBe(true);
    expect(
      canCreateInterpreterUserAccount({
        employmentKind: "internal",
        contractType: "freelancer",
      }),
    ).toBe(true);
    expect(
      canCreateInterpreterUserAccount({
        employmentKind: "external",
        contractType: "employee",
      }),
    ).toBe(false);
    expect(
      canCreateInterpreterUserAccount({
        employmentKind: "external",
        contractType: "freelancer",
      }),
    ).toBe(false);
  });

  it("clears the create-account checkbox for external translator drafts", () => {
    expect(
      normalizeInterpreterAccountDraft({
        employmentKind: "external",
        contractType: "freelancer",
        createUserAccount: true,
      }),
    ).toEqual({
      employmentKind: "external",
      contractType: "freelancer",
      createUserAccount: false,
    });
  });
});

describe("buildInterpreterLanguagesPath", () => {
  it("targets the interpreter language replacement endpoint", () => {
    expect(buildInterpreterLanguagesPath("int-123")).toBe(
      "/interpreters/int-123/languages",
    );
  });
});

describe("interpreter profile document paths", () => {
  it("targets upload and download endpoints", () => {
    expect(buildInterpreterProfileDocumentsPath("int-123")).toBe(
      "/interpreters/int-123/profile/documents",
    );
    expect(
      buildInterpreterProfileDocumentDownloadPath("int-123", "doc-456"),
    ).toBe("/interpreters/int-123/profile/documents/doc-456/download");
  });
});

describe("interpreterLanguagesToPayload", () => {
  it("normalizes language rows and drops empty or duplicate codes", () => {
    expect(
      interpreterLanguagesToPayload([
        {
          formKey: "row-1",
          languageCode: " DE ",
          languageLabel: " Deutsch ",
          proficiency: "fluent",
          cefrLevel: " c1 ",
          specialization: " Medizin ",
        },
        {
          formKey: "row-2",
          languageCode: "de",
          languageLabel: "Duplicate",
          proficiency: "basic",
          cefrLevel: "a2",
          specialization: "Everyday",
        },
        {
          formKey: "row-3",
          languageCode: " ",
          languageLabel: "Blank",
          proficiency: "working",
          cefrLevel: "",
          specialization: "",
        },
      ]),
    ).toEqual([
      {
        languageCode: "de",
        languageLabel: "Deutsch",
        proficiency: "fluent",
        cefrLevel: "C1",
        specialization: "Medizin",
      },
    ]);
  });
});

describe("resolveInterpreterAssignmentEligibility", () => {
  it("marks active internal user accounts as eligible", () => {
    expect(
      resolveInterpreterAssignmentEligibility(
        { status: "active", employmentKind: "internal", contractType: "employee" },
        "user",
      ),
    ).toEqual({
      code: "eligible",
      eligible: true,
      needsAvv: false,
      avvSigned: false,
      isStandalone: false,
    });
  });

  it("treats users without profile details as eligible like the backend SQL", () => {
    expect(resolveInterpreterAssignmentEligibility({}, "user")).toMatchObject({
      code: "eligible",
      eligible: true,
    });
  });

  it("blocks interpreters whose status is blocked or terminated regardless of AVV", () => {
    expect(
      resolveInterpreterAssignmentEligibility(
        { status: "blocked", employmentKind: "internal" },
        "user",
      ),
    ).toMatchObject({ code: "blocked", eligible: false });

    expect(
      resolveInterpreterAssignmentEligibility(
        {
          status: "terminated",
          employmentKind: "external",
          compliance: { avvStatus: "pending" },
        },
        "user",
      ),
    ).toMatchObject({ code: "blocked", eligible: false, needsAvv: true, avvSigned: false });
  });

  it("requires a signed AVV for external interpreters and freelancers", () => {
    expect(
      resolveInterpreterAssignmentEligibility(
        { status: "active", employmentKind: "external" },
        "user",
      ),
    ).toMatchObject({
      code: "avv_missing",
      eligible: false,
      needsAvv: true,
      avvSigned: false,
    });

    expect(
      resolveInterpreterAssignmentEligibility(
        {
          status: "active",
          employmentKind: "internal",
          contractType: "freelancer",
          compliance: { avvStatus: "pending" },
        },
        "user",
      ),
    ).toMatchObject({
      code: "avv_missing",
      eligible: false,
      needsAvv: true,
      avvSigned: false,
    });

    expect(
      resolveInterpreterAssignmentEligibility(
        {
          status: "active",
          employmentKind: "external",
          contractType: "freelancer",
          compliance: { avvStatus: "signed" },
        },
        "user",
      ),
    ).toMatchObject({
      code: "eligible",
      eligible: true,
      needsAvv: true,
      avvSigned: true,
    });
  });

  it("prefers structured compliance.avvStatus over legacy top-level avvStatus and falls back when absent", () => {
    expect(
      resolveInterpreterAssignmentEligibility(
        {
          status: "active",
          employmentKind: "external",
          avvStatus: "signed",
          compliance: { avvStatus: "pending" },
        },
        "user",
      ),
    ).toMatchObject({ code: "avv_missing", eligible: false, avvSigned: false });

    expect(
      resolveInterpreterAssignmentEligibility(
        {
          status: "active",
          contractType: "freelancer",
          avvStatus: "signed",
        },
        "user",
      ),
    ).toMatchObject({ code: "eligible", eligible: true, avvSigned: true });
  });

  it("distinguishes standalone profiles with and without a signed AVV", () => {
    expect(
      resolveInterpreterAssignmentEligibility(
        {
          status: "active",
          employmentKind: "external",
          compliance: { avvStatus: "signed" },
        },
        "standalone",
      ),
    ).toEqual({
      code: "standalone_only",
      eligible: false,
      needsAvv: true,
      avvSigned: true,
      isStandalone: true,
    });

    expect(
      resolveInterpreterAssignmentEligibility(
        {
          status: "active",
          employmentKind: "external",
        },
        "standalone",
      ),
    ).toEqual({
      code: "avv_missing",
      eligible: false,
      needsAvv: true,
      avvSigned: false,
      isStandalone: true,
    });
  });
});

describe("canEditInterpreterProfiles", () => {
  it("allows only CEO, patient manager, and interpreter team lead to edit profiles", () => {
    expect(canEditInterpreterProfiles("ceo")).toBe(true);
    expect(canEditInterpreterProfiles("patient_manager")).toBe(true);
    expect(canEditInterpreterProfiles("teamlead_interpreter")).toBe(true);
    expect(canEditInterpreterProfiles("ceo_assistant")).toBe(false);
    expect(canEditInterpreterProfiles("interpreter")).toBe(false);
    expect(canEditInterpreterProfiles("concierge")).toBe(false);
    expect(canEditInterpreterProfiles(undefined)).toBe(false);
  });
});
