import fs from "node:fs";
import path from "node:path";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

import { t as translateCatalog } from "@/lib/i18n";

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    getLang: () => "de",
    useLang: () => ({ lang: "de", t: actual.t("de"), setLang: () => {} }),
  };
});

vi.mock("@/lib/portal-i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/portal-i18n")>();
  return {
    ...actual,
    usePortalLang: () => ({
      portalLang: "de" as const,
      ptx: (copy: Record<string, string>) => copy.de ?? copy.en ?? "",
    }),
  };
});

vi.mock("@/components/ui/tabs", () => ({
  TabsContent: ({ children }: { children: ReactNode }) => <div>{children}</div>,
}));

vi.mock("./ui/shared/patient-sheet-scaffold", () => ({
  PatientSheetScaffold: ({
    open,
    title,
    children,
  }: {
    open: boolean;
    title: ReactNode;
    children: ReactNode;
  }) =>
    open ? (
      <div data-testid="mock-sheet-scaffold">
        <h2>{title}</h2>
        {children}
      </div>
    ) : null,
}));

import type {
  PatientLabResult,
  PatientRiskScore,
  PatientVitalMeasurement,
} from "./model/detail-resource-types";
import { portalInvoicesText } from "./model/portal-invoices-model";
import type {
  PortalDocumentItem,
  PortalInvoiceItem,
  PortalTranslationRequestItem,
  PortalUploadedDocumentItem,
} from "./model/portal-shared";
import { PatientTimelineTab } from "./ui/sections/patient-timeline-section";
import {
  PortalReleasedDocumentsSection,
  PortalUploadedDocumentsSection,
} from "./ui/sections/portal-document-lists";
import { PortalInvoiceListSection } from "./ui/sections/portal-invoice-list-section";
import { PatientDocumentGenerateDialog } from "./ui/sheets/patient-document-generate-dialog";
import { PatientLabResultEditSheet } from "./ui/sheets/patient-lab-result-edit-sheet";
import { PatientRiskScoreSheet } from "./ui/sheets/patient-risk-score-sheet";
import { PatientVitalsSheet } from "./ui/sheets/patient-vitals-sheet";

describe("patients Wave 2 barrel hygiene & rendering optimizations", () => {
  it("does not statically re-export lazy patient sheets from patients/index.ts", () => {
    const barrelPath = path.resolve(__dirname, "index.ts");
    const barrelSource = fs.readFileSync(barrelPath, "utf8");
    expect(barrelSource).toContain("PatientsPage");
    expect(barrelSource).not.toMatch(/export\s*\{[^}]*MemoizedCreatePatientSheet/);
    expect(barrelSource).not.toMatch(/export\s*\{[^}]*MemoizedPatientDetailSheet/);

    const appointmentsLayerPath = path.resolve(
      __dirname,
      "../appointments/ui/sheets/linked-sheet-layers.tsx",
    );
    const appointmentsLayerSource = fs.readFileSync(appointmentsLayerPath, "utf8");
    expect(appointmentsLayerSource).toContain(
      'import("@/pages/patients/ui/sheets/patient-list-detail-sheet")',
    );
    expect(appointmentsLayerSource).not.toContain('import("@/pages/patients")');
  });

  it("renders portal document lists with content-visibility and indexed translation requests", () => {
    const deT = translateCatalog("de");
    const originalDoc = {
      id: "doc-1",
      auto_name: "Befund MRT.pdf",
      original_filename: "mrt.pdf",
      art: "medical_report",
      category: "medical",
      status: "active",
      is_medical: true,
      confirmed: true,
      requires_confirmation: false,
      outdated: false,
      shared_at: "2026-04-01T10:00:00Z",
      file_size: 4096,
      ursprung: "clinic",
      klinik: "Charite",
    } as unknown as PortalDocumentItem;
    const translatedDoc = {
      ...originalDoc,
      id: "doc-2",
      auto_name: "Übersetzung RU - Befund MRT.pdf",
      art: "translation",
      category: "translations",
      translation_source_document_id: "doc-1",
    } as unknown as PortalDocumentItem;
    const translationRequests = [
      {
        id: "tr-1",
        document_id: "doc-1",
        requested_language: "ru",
        status: "completed",
        requested_at: "2026-04-02T11:00:00Z",
      },
    ] as unknown as PortalTranslationRequestItem[];
    const uploads = [
      {
        id: "up-1",
        auto_name: "Laborbericht.pdf",
        original_filename: "labor.pdf",
        art: "lab_result",
        category: "medical",
        file_size: 2048,
        created_at: "2026-04-03T12:00:00Z",
        order_number: "ORD-1",
        appointment_title: null,
      },
    ] as unknown as PortalUploadedDocumentItem[];

    const releasedHtml = renderToStaticMarkup(
      <PortalReleasedDocumentsSection
        documents={[originalDoc, translatedDoc]}
        visibleDocuments={[originalDoc, translatedDoc]}
        translationRequests={translationRequests}
        busyId="doc-1"
        portalLang="de"
        t={deT}
        onOpenPreview={() => {}}
        onDownload={() => {}}
        onRequestTranslation={() => {}}
        onConfirm={() => {}}
      />,
    );
    expect(releasedHtml).toContain("[content-visibility:auto]");
    expect(releasedHtml).toContain("Befund MRT.pdf");
    expect(releasedHtml).toContain("portal-document-card-open-original");
    expect(releasedHtml).toContain("RU");

    const uploadedHtml = renderToStaticMarkup(
      <PortalUploadedDocumentsSection
        uploads={uploads}
        busyId={null}
        t={deT}
        onOpenPreview={() => {}}
        onDownload={() => {}}
      />,
    );
    expect(uploadedHtml).toContain("[content-visibility:auto]");
    expect(uploadedHtml).toContain("Laborbericht.pdf");
  });

  it("renders portal invoice list rows and mobile cards with content-visibility", () => {
    const invoices = [
      {
        id: "inv-1",
        invoice_number: "RE-2026-001",
        order_number: "ORD-2026-01",
        issued_at: "2026-04-01T10:00:00Z",
        status: "sent",
        invoice_type: "final",
        currency: "EUR",
        total_amount: "250.00",
        amount_to_pay: "250.00",
        balance_due: "250.00",
        online_payment_available: true,
        last_payment_proof_at: null,
        third_party_payer_name: null,
      },
      {
        id: "inv-2",
        invoice_number: "RE-2026-002",
        order_number: "ORD-2026-02",
        issued_at: "2026-04-02T10:00:00Z",
        status: "paid",
        invoice_type: "interim",
        currency: "EUR",
        total_amount: "100.00",
        amount_to_pay: "0.00",
        balance_due: "0.00",
        online_payment_available: false,
        last_payment_proof_at: null,
        third_party_payer_name: null,
      },
    ] as unknown as PortalInvoiceItem[];

    const html = renderToStaticMarkup(
      <PortalInvoiceListSection
        invoices={invoices}
        selectedInvoiceId="inv-1"
        payBusyId="inv-1"
        copy={portalInvoicesText("de")}
        onSelectInvoice={() => {}}
        onPayOnline={() => {}}
      />,
    );

    expect(html).toContain("RE-2026-001");
    expect(html).toContain("RE-2026-002");
    expect(html).toContain("[content-visibility:auto]");
    expect(html).toContain("animate-spin");
  });

  it("renders PatientTimelineTab rows with content-visibility", () => {
    const html = renderToStaticMarkup(
      <PatientTimelineTab
        l={(key) => key}
        commonSearch="Search"
        tabLoading={false}
        timeline={[
          {
            entity_type: "document",
            entity_id: "doc-1",
            title: "Arztbrief",
            status: "active",
            category: "medical",
            source: "staff",
            happened_at: "2026-04-05T09:30:00Z",
          },
        ]}
        filteredTimeline={[
          {
            entity_type: "document",
            entity_id: "doc-1",
            title: "Arztbrief",
            status: "active",
            category: "medical",
            source: "staff",
            happened_at: "2026-04-05T09:30:00Z",
          },
        ]}
        groupedTimeline={[
          {
            key: "2026-04-05",
            label: "05.04.2026",
            items: [
              {
                entity_type: "document",
                entity_id: "doc-1",
                title: "Arztbrief",
                status: "active",
                category: "medical",
                source: "staff",
                happened_at: "2026-04-05T09:30:00Z",
              },
            ],
          },
        ]}
        timelineSummary={{
          total: 1,
          open: 0,
          recent: 1,
          entityCounts: [{ entityType: "document", count: 1 }],
        }}
        timelineTotal={1}
        timelineOffset={0}
        timelineLimit={50}
        timelineHasNextPage={false}
        timelineEntityFilter="all"
        timelineCategoryFilter="all"
        timelineSourceFilter="all"
        timelineRangeFilter="all"
        timelineSearch=""
        localizedTimelineRangeOptions={[{ value: "all", label: "All" }]}
        timelineCategoryOptions={[]}
        timelineSourceOptions={[]}
        statusColors={{ active: "bg-emerald-50" }}
        statusLabel={(status) => status}
        formatDateTime={(value) => value ?? ""}
        timelineEntityDotClass={() => ""}
        timelineItemSurfaceClass={() => ""}
        timelineAccess={{
          patientId: "pat-1",
          canOpenDocumentsWorkspace: true,
          canViewContracts: true,
          canViewInvoices: true,
          canOpenComplianceWorkspace: true,
        }}
        hasTimelineFilters={false}
        onTimelineEntityFilterChange={() => {}}
        onTimelineRangeFilterChange={() => {}}
        onTimelineCategoryFilterChange={() => {}}
        onTimelineSourceFilterChange={() => {}}
        onTimelineSearchChange={() => {}}
        onResetTimelineFilters={() => {}}
        onTimelineOffsetChange={() => {}}
        onOpenRoute={() => {}}
      />,
    );

    expect(html).toContain("[content-visibility:auto]");
    expect(html).toContain("Arztbrief");
  });

  it("initializes clinical edit sheet forms on first render without set-state-in-effect", () => {
    const labItem: PatientLabResult = {
      id: "lab-1",
      measured_at: "2026-04-05T08:00:00Z",
      measured_at_precision: "datetime",
      panel: "Blutbild",
      laboratory_name: "Labor Berlin",
      analyte_name: "Hemoglobin",
      result_text: "14.2",
      numeric_result: 14.2,
      comparator: "=",
      unit: "g/dL",
      reference_text: "12.0-16.0",
      reference_low: 12,
      reference_high: 16,
      interpretation_note: null,
      abnormal_flag: "normal",
      created_at: "2026-04-05T08:05:00Z",
    };
    const vitalItem: PatientVitalMeasurement = {
      id: "vital-1",
      measured_at: "2026-04-05T08:00:00Z",
      bp_systolic: 124,
      bp_diastolic: 78,
      heart_rate: 68,
      temperature_c: 36.7,
      oxygen_saturation: 99,
      respiratory_rate: 15,
      weight_kg: 76,
      height_cm: 181,
      bmi: 23.2,
      notes: "Stabil",
      created_at: "2026-04-05T08:05:00Z",
    };
    const riskScore: PatientRiskScore = {
      id: "risk-1",
      computed_at: "2026-04-05T08:00:00Z",
      score_type: "CHA2DS2-VASc",
      score_value: 2,
      scale_max: 9,
      interpretation: "Moderate risk",
      source: "Cardiology",
      recorded_by: "u-1",
      created_at: "2026-04-05T08:05:00Z",
    };

    const labHtml = renderToStaticMarkup(
      <PatientLabResultEditSheet
        patientId="pat-1"
        item={labItem}
        open
        onOpenChange={() => {}}
        onSaved={() => {}}
      />,
    );
    expect(labHtml).toContain("Hemoglobin");
    expect(labHtml).toContain("14.2");
    expect(labHtml).toContain("Labor Berlin");

    const vitalsHtml = renderToStaticMarkup(
      <PatientVitalsSheet
        patientId="pat-1"
        initialMeasurement={vitalItem}
        open
        onOpenChange={() => {}}
        onSaved={() => {}}
      />,
    );
    expect(vitalsHtml).toContain("124");
    expect(vitalsHtml).toContain("Stabil");

    const riskHtml = renderToStaticMarkup(
      <PatientRiskScoreSheet
        patientId="pat-1"
        initialScore={riskScore}
        open
        onOpenChange={() => {}}
        onSaved={() => {}}
      />,
    );
    expect(riskHtml).toContain("Moderate risk");
    expect(riskHtml).toContain("Cardiology");
  });

  it("keys PatientDocumentGenerateDialog content across open, patientId, and initialTemplateId", () => {
    const closedEl = PatientDocumentGenerateDialog({
      open: false,
      patientId: "pat-1",
      initialTemplateId: "tpl-a",
      onOpenChange: () => {},
    });
    const openA = PatientDocumentGenerateDialog({
      open: true,
      patientId: "pat-1",
      initialTemplateId: "tpl-a",
      onOpenChange: () => {},
    });
    const openB = PatientDocumentGenerateDialog({
      open: true,
      patientId: "pat-1",
      initialTemplateId: "tpl-b",
      onOpenChange: () => {},
    });
    const openPat2 = PatientDocumentGenerateDialog({
      open: true,
      patientId: "pat-2",
      initialTemplateId: "tpl-a",
      onOpenChange: () => {},
    });

    expect(closedEl.key).not.toBe(openA.key);
    expect(openA.key).not.toBe(openB.key);
    expect(openA.key).not.toBe(openPat2.key);
  });
});
