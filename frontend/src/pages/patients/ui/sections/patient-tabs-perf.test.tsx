import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { t as translateCatalog } from "@/lib/i18n";

const perfCounters = vi.hoisted(() => ({
  dataTableMounted: 0,
  dataTableSurfaceMounted: 0,
  labEditSheetModuleLoaded: 0,
  allergyDialogsModuleLoaded: 0,
  bmpSheetModuleLoaded: 0,
}));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => "ru",
    useLang: () => ({ lang: "ru", t: actual.t("ru"), setLang: () => {} }),
  };
});

vi.mock("@/components/data-table/data-table", () => ({
  DataTable: ({ rows }: { rows: unknown[] }) => {
    perfCounters.dataTableMounted += 1;
    return <div data-testid="mock-data-table" data-rows={rows.length} />;
  },
}));

vi.mock("@/components/data-table/data-table-surface", () => ({
  DataTableSurface: ({ rows }: { rows: unknown[] }) => {
    perfCounters.dataTableSurfaceMounted += 1;
    return <div data-testid="mock-data-table-surface" data-rows={rows.length} />;
  },
}));

vi.mock("../sheets/patient-lab-result-edit-sheet", () => {
  perfCounters.labEditSheetModuleLoaded += 1;
  return {
    PatientLabResultEditSheet: () => <div data-testid="mock-lab-edit-sheet" />,
    PatientLabResultDeleteSheet: () => <div data-testid="mock-lab-delete-sheet" />,
  };
});

vi.mock("./clinical-entry/patient-allergy-dialogs", () => {
  perfCounters.allergyDialogsModuleLoaded += 1;
  return {
    AllergyChecklistDialog: () => <div data-testid="mock-allergy-checklist" />,
    AllergyEditDialog: () => <div data-testid="mock-allergy-edit" />,
  };
});

vi.mock("./medication-bmp-import-sheet", () => {
  perfCounters.bmpSheetModuleLoaded += 1;
  return {
    MedicationBmpImportSheet: () => <div data-testid="mock-bmp-sheet" />,
  };
});

import type { ClinicalDocumentImportCandidate } from "../../data/clinical-document-import";
import type { PatientLabResult } from "../../model/detail-resource-types";
import type {
  PatientAccountStatement,
  PatientFinancialLedgerEntry,
} from "../../model/detail-tab-types";
import {
  getMatchingBatchMedicationCount,
  getMedicationSeriesOptions,
  indexMedicationSeriesByIdentity,
  indexSelectedBatchMedicationCounts,
  lookupMatchingBatchMedicationCount,
  lookupMedicationSeriesOptions,
} from "./clinical-document-import/apply-flow";
import type { ExistingClinicalImportItems } from "./clinical-document-import/constants-and-helpers";
import { PatientAllergySection } from "./clinical-entry/patient-allergy-section";
import { groupedClinicalItems } from "./clinical-tab/helpers";
import { MedicationBmpImportAction } from "./clinical-tab/medication-bmp-import-trigger";
import { MedicationHistoryTree } from "./clinical-tab/medication-history-tree";
import { PatientLabHistorySection } from "./clinical-tab/patient-lab-history-section";
import { AccountStatementSection } from "./invoices-tab/account-statement-section";
import { AccountingLedgerSection } from "./invoices-tab/accounting-ledger-section";

const tx = (ru: string) => ru;

function makeLabResult(id: string, analyteName: string, measuredAt: string): PatientLabResult {
  return {
    id,
    analyte_name: analyteName,
    result_text: "4.2",
    unit: "mmol/L",
    abnormal_flag: "normal",
    measured_at: measuredAt,
    created_at: measuredAt,
  };
}

function makeMedicationCandidate(
  id: string,
  wirkstoff: string,
  selected: boolean,
): ClinicalDocumentImportCandidate {
  return {
    id,
    target: "medication",
    selected,
    value: wirkstoff,
    confidence: 0.9,
    source: { section: "Medikation", text: wirkstoff },
    normalized: { wirkstoff },
  };
}

describe("Patient tabs lazy rendering and indexing optimizations", () => {
  beforeEach(() => {
    perfCounters.dataTableMounted = 0;
    perfCounters.dataTableSurfaceMounted = 0;
    perfCounters.labEditSheetModuleLoaded = 0;
    perfCounters.allergyDialogsModuleLoaded = 0;
    perfCounters.bmpSheetModuleLoaded = 0;
  });

  it("mounts only the first expanded lab analyte table and defers edit/delete sheets", () => {
    const html = renderToStaticMarkup(
      <PatientLabHistorySection
        patientId="pat-1"
        labResults={[
          makeLabResult("lab-1", "CRP", "2026-10-01T10:00:00Z"),
          makeLabResult("lab-2", "Glucose", "2026-10-01T10:00:00Z"),
          makeLabResult("lab-3", "Hemoglobin", "2026-10-01T10:00:00Z"),
        ]}
        labPeriodDraft={{ dateFrom: "", dateTo: "" }}
        labPeriodApplied={{ dateFrom: "", dateTo: "" }}
        canManage
        tx={tx}
        onLabPeriodDraftChange={() => {}}
        onLabPeriodAppliedChange={() => {}}
        onLabResultsChange={() => {}}
        onReload={() => {}}
      />,
    );

    expect(html).toContain("CRP");
    expect(html).toContain("Glucose");
    expect(html).toContain("Hemoglobin");
    expect(perfCounters.dataTableMounted).toBe(1);
    expect(perfCounters.labEditSheetModuleLoaded).toBe(0);
  });

  it("defers mounting collapsed account statement and accounting ledger tables", () => {
    const dict = translateCatalog("ru");
    const statement: PatientAccountStatement = {
      patient_id: "pat-1",
      currency: "EUR",
      amounts_complete: true,
      summary: {
        opening_balance: "0.00",
        closing_balance: "150.00",
        patient_invoiced_gross: "150.00",
        patient_paid_gross: "0.00",
        patient_due_gross: "150.00",
        external_billed_gross: "0.00",
        external_paid_by_company_gross: "0.00",
        external_paid_by_patient_gross: "0.00",
        external_allocated_gross: "0.00",
        external_unallocated_gross: "0.00",
        advance_credit_available: "0.00",
        reconciliation_required: false,
      },
      movements: [
        {
          id: "mov-1",
          entry_date: "2026-10-01",
          direction: "debit",
          kind: "invoice",
          description: "Rechnung",
          document_number: "RE-1",
          order_number: "AUF-1",
          debit: "150.00",
          credit: "0.00",
          balance_after: "150.00",
          currency: "EUR",
        },
      ],
      items: [
        {
          id: "item-1",
          kind: "invoice",
          entry_date: "2026-10-01",
          description: "Rechnung",
          document_number: "RE-1",
          order_number: "AUF-1",
          payment_state: "unpaid",
          paid_by: "patient",
          amounts_visible: true,
          amount_gross: "150.00",
          amount_due: "150.00",
          cash_paid: "0.00",
          prepayment_applied: "0.00",
          allocated_receivable: "0.00",
          advance_credit: "0.00",
          credit_applied: "0.00",
          currency: "EUR",
        },
      ],
    };
    const ledgerEntries: PatientFinancialLedgerEntry[] = [
      {
        id: "led-1",
        entry_date: "2026-10-01",
        direction: "revenue",
        category: "invoice",
        description: "Rechnung",
        order_number: "AUF-1",
        invoice_number: "RE-1",
        external_invoice_number: null,
        amount_gross: "150.00",
        currency: "EUR",
      },
    ];

    const statementHtml = renderToStaticMarkup(
      <AccountStatementSection
        accountStatement={statement}
        balanceAdjustments={[]}
        canManageBalance={false}
        balanceAdjustmentBusy={false}
        balanceAdjustmentError=""
        reversingBalanceAdjustmentId=""
        balanceAdjustmentReversalReason=""
        lang="ru"
        t={dict}
        formatDate={(value) => value ?? "—"}
        formatMoney={(value, currency) => `${value ?? "0"} ${currency ?? "EUR"}`}
        onOpenBalanceAdjustment={() => {}}
        onStartReversal={() => {}}
        onReversalReasonChange={() => {}}
        onCancelReversal={() => {}}
        onSubmitReversal={() => {}}
      />,
    );
    const ledgerHtml = renderToStaticMarkup(
      <AccountingLedgerSection
        tabLoading={false}
        ledgerEntries={ledgerEntries}
        commonNotSet="—"
        lang="ru"
        t={dict}
        formatDate={(value) => value ?? "—"}
        formatMoney={(value, currency) => `${value ?? "0"} ${currency ?? "EUR"}`}
      />,
    );

    expect(statementHtml).toContain("Движения взаиморасчётов и документы (1)");
    expect(ledgerHtml).toContain("(1)");
    expect(perfCounters.dataTableSurfaceMounted).toBe(0);
  });

  it("defers loading allergy dialogs and BMP import sheet until opened", () => {
    const allergyHtml = renderToStaticMarkup(
      <PatientAllergySection
        items={[]}
        canManage
        lang="ru"
        onSave={async () => undefined}
      />,
    );
    const bmpHtml = renderToStaticMarkup(
      <MedicationBmpImportAction patientId="pat-1" />,
    );

    expect(allergyHtml).toContain("Аллергии");
    expect(bmpHtml).toContain("Импорт BMP-XML");
    expect(perfCounters.allergyDialogsModuleLoaded).toBe(0);
    expect(perfCounters.bmpSheetModuleLoaded).toBe(0);
  });

  it("renders only the first open medication history series details initially", () => {
    const html = renderToStaticMarkup(
      <MedicationHistoryTree
        series={[
          {
            key: "series-1",
            identity: "Bisoprolol",
            current: null,
            events: [
              {
                id: "ev-1",
                patient_id: "pat-1",
                medication_id: "med-1",
                medication_series_id: "series-1",
                event_type: "created",
                new_value: { staerke: "5 mg" },
                created_at: "2026-10-01T10:00:00Z",
                source_raw_text: "FIRST_SERIES_EVENT_RAW",
              },
            ],
          },
          {
            key: "series-2",
            identity: "Metformin",
            current: null,
            events: [
              {
                id: "ev-2",
                patient_id: "pat-1",
                medication_id: "med-2",
                medication_series_id: "series-2",
                event_type: "created",
                new_value: { staerke: "500 mg" },
                created_at: "2026-10-02T10:00:00Z",
                source_raw_text: "SECOND_SERIES_EVENT_RAW",
              },
            ],
          },
        ]}
        total={2}
        loadingMore={false}
        tx={tx}
        onLoadMore={() => {}}
      />,
    );

    expect(html).toContain("Bisoprolol");
    expect(html).toContain("Metformin");
    expect(html).toContain("FIRST_SERIES_EVENT_RAW");
    expect(html).not.toContain("SECOND_SERIES_EVENT_RAW");
  });

  it("matches indexed medication import lookups and single-pass clinical grouping", () => {
    const existingItems: ExistingClinicalImportItems = {
      diagnosis: [],
      anamnesis: [],
      medication: [
        { id: "m1", primary: "Eliquis", medicationSeriesId: "s1", medicationIdentity: "Apixaban" },
        { id: "m2", primary: "Eliquis dup", medicationSeriesId: "s1", medicationIdentity: "apixaban " },
        { id: "m3", primary: "Apixaban alt", medicationSeriesId: "s2", medicationIdentity: "Apixaban" },
      ],
      examination: [],
      lab_result: [],
      vital: [],
      recommendation: [],
    };
    const candidates = [
      makeMedicationCandidate("c1", "Apixaban", true),
      makeMedicationCandidate("c2", "apixaban  ", true),
      makeMedicationCandidate("c3", "Apixaban", false),
    ];

    const seriesIndex = indexMedicationSeriesByIdentity(existingItems);
    const batchCounts = indexSelectedBatchMedicationCounts(candidates);

    for (const candidate of candidates) {
      expect(lookupMedicationSeriesOptions(candidate, seriesIndex)).toEqual(
        getMedicationSeriesOptions(candidate, existingItems),
      );
      expect(lookupMatchingBatchMedicationCount(candidate, batchCounts)).toBe(
        getMatchingBatchMedicationCount(candidate, candidates),
      );
    }

    const grouped = groupedClinicalItems(
      [
        { item: { group: "b" }, index: 0 },
        { item: { group: "unknown" }, index: 1 },
        { item: { group: "a" }, index: 2 },
      ],
      [
        { key: "a", label: "Group A" },
        { key: "b", label: "Group B" },
      ],
      (item) => item.group,
      "Other",
    );
    expect(grouped.map((section) => [section.key, section.rows.map((r) => r.index)])).toEqual([
      ["a", [2]],
      ["b", [0]],
      ["other", [1]],
    ]);
  });
});
