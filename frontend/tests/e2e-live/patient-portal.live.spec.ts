import { expect, test, type Locator, type Page } from "@playwright/test";
import { pickerSection } from "../e2e/helpers";

import {
  authenticateApiClient,
  bootstrapAndLogin,
  chooseComboboxOption,
  ensureLiveBackendHealthy,
  expectPageHeading,
  setGermanLanguage,
} from "./support/live-helpers";

const MINIMAL_PDF = Buffer.from(
  "%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n",
  "utf8",
);
const SEEDED_MEDICAL_PROVIDER_ID = "c0000000-0000-0000-0000-000000000001";

async function submitPortalFeedback(
  page: Page,
  comment: string,
  improvement: string,
) {
  await page.getByPlaceholder(/Was ist gut gelaufen\?|What worked well\?/i).fill(comment);
  await page
    .getByPlaceholder(/Was sollte das Team verbessern\?|What should the team improve\?/i)
    .fill(improvement);
  // No scale is pre-set: the two mandatory scores are chosen by hand.
  await page.getByRole("button", { name: "Gesamt: 5", exact: true }).click();
  await page.getByRole("button", { name: "NPS 0–10: 10", exact: true }).click();
  await page.getByRole("button", { name: /Feedback senden|Submit feedback/i }).click();
}

function escapeRegExp(value: string) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

async function openInvoiceDetail(page: Page, invoiceNumber: string) {
  await page.goto("/invoices");
  await expect(page.getByText(invoiceNumber).filter({ visible: true }).first()).toBeVisible();

  const invoicePattern = new RegExp(escapeRegExp(invoiceNumber), "i");
  const invoiceButton = page.getByRole("button", { name: invoicePattern }).first();
  if (await invoiceButton.isVisible().catch(() => false)) {
    await invoiceButton.click();
  } else {
    await page.locator("article").filter({ hasText: invoiceNumber }).first().click();
  }

  await expect(page.getByRole("heading", { name: invoiceNumber })).toBeVisible();
}

/**
 * Date fields are MUI pickers: the element with the id is a hidden input that
 * ignores programmatic values, so the day/month/year sections next to it are
 * typed like a user would.
 */
async function fillMuiDate(container: Locator, selector: string, value: string) {
  const [year = "", month = "", day = ""] = value.split("-");
  const field = container
    .locator(selector)
    .locator("xpath=ancestor::*[.//*[@role='spinbutton']][1]");
  const yearField = field.getByRole("spinbutton", { name: pickerSection.year });
  const monthField = field.getByRole("spinbutton", { name: pickerSection.month });
  const dayField = field.getByRole("spinbutton", { name: pickerSection.day });
  await yearField.fill(year);
  await monthField.fill(month);
  await dayField.fill(day);
  await expect(dayField).toHaveText(day);
  await expect(monthField).toHaveText(month);
  await expect(yearField).toHaveText(year);
}

function isoDateInDays(days: number) {
  const value = new Date();
  value.setHours(12, 0, 0, 0);
  value.setDate(value.getDate() + days);
  const month = String(value.getMonth() + 1).padStart(2, "0");
  const day = String(value.getDate()).padStart(2, "0");
  return `${value.getFullYear()}-${month}-${day}`;
}

test.describe("patient portal live workflows", () => {
  test("patient dashboard shows required document alerts from the live backend", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    await bootstrapAndLogin(page, request, "patient");

    await page.goto("/");
    await expectPageHeading(page, /Hallo,|Hello,/i);
    await expect(
      page.getByText(/Erforderliche Dokumente|Required documents/i).first(),
    ).toBeVisible();
    await expect(
      page.getByText(/Pflichtdokumente?\.|required documents? still missing/i),
    ).toBeVisible();
    await expect(page.getByText("Reisepass")).toBeVisible();
    await expect(page.getByText("Einverständniserklärung")).toBeVisible();

    await page.getByRole("link", { name: /Dokumente öffnen|Open documents/i }).click();
    await expect(page).toHaveURL(/\/documents$/);
  });

  test("patient can open documents and invoices released from the live backend", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    const scenario = await bootstrapAndLogin(page, request, "patient");

    await page.goto("/documents");
    await expect(page.getByText(scenario.documents.released.title)).toBeVisible();

    await openInvoiceDetail(page, scenario.invoice.invoice_number);
  });

  test("patient can upload payment proof from invoice detail", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    const scenario = await bootstrapAndLogin(page, request, "patient");

    await openInvoiceDetail(page, scenario.invoice.invoice_number);

    await page.getByRole("button", { name: /Zahlungsnachweis hochladen|Upload payment proof/i }).click();
    await page
      .locator("#invoice-payment-proof")
      .setInputFiles({
        name: "payment-proof.pdf",
        mimeType: "application/pdf",
        buffer: MINIMAL_PDF,
      });
    await page
      .locator("#invoice-payment-proof-note")
      .fill("Bank transfer sent.");
    await page.getByRole("button", { name: /Nachweis senden|Send proof/i }).click();

    await expect(
      page.getByText(/Zahlungsnachweis wurde für das Abrechnungsteam hochgeladen|Payment proof uploaded for the billing team/i),
    ).toBeVisible();

    const api = await authenticateApiClient(
      request,
      scenario.credentials.patient.email,
      scenario.credentials.password,
    );
    await expect(async () => {
      const invoiceResponse = await request.get(
        `${api.backendUrl}/api/v1/me/invoices/${scenario.invoice.id}`,
        { headers: api.headers },
      );
      expect(invoiceResponse.ok()).toBe(true);
      const invoice = (await invoiceResponse.json()) as {
        payment_proof_count: number;
        last_payment_proof_at: string | null;
      };
      expect(invoice.payment_proof_count).toBeGreaterThanOrEqual(1);
      expect(invoice.last_payment_proof_at).not.toBeNull();
    }).toPass({ timeout: 15_000 });
  });

  test("patient can export data and submit a privacy request", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    const scenario = await bootstrapAndLogin(page, request, "patient");

    const exportRequest = page.waitForRequest((next) =>
      next.method() === "GET" && next.url().includes("/api/v1/me/export?format=zip"),
    );

    await page.getByRole("button", { name: /Meine Daten exportieren|Export my data/i }).click();
    await exportRequest;

    await page.goto("/privacy");
    await chooseComboboxOption(
      page,
      page.locator("#privacy-type"),
      /Weitergabe an Dritte widerrufen|Revoke third-party sharing/i,
    );
    await page
      .locator("#privacy-reason")
      .fill("Please stop sharing my records with external providers.");
    await page.getByRole("button", { name: /Anfrage senden|Submit request/i }).click();

    const submittedRequest = page.locator("article").filter({
      hasText: "Please stop sharing my records with external providers.",
    });
    await expect(page.getByText(/Datenschutzanfrage wurde eingereicht|Privacy request submitted/i)).toBeVisible();
    await expect(submittedRequest).toBeVisible();

    const api = await authenticateApiClient(
      request,
      scenario.credentials.patient.email,
      scenario.credentials.password,
    );
    await expect(async () => {
      const response = await request.get(
        `${api.backendUrl}/api/v1/me/privacy-requests`,
        { headers: api.headers },
      );
      expect(response.ok()).toBe(true);
      const items = (await response.json()) as Array<{
        request_type: string;
        reason: string | null;
        status: string;
      }>;
      const submitted = items.find(
        (item) =>
          item.request_type === "third_party_revoke" &&
          item.reason ===
            "Please stop sharing my records with external providers.",
      );
      expect(submitted).toBeDefined();
    }).toPass({ timeout: 15_000 });
  });

  test("patient can confirm a released document receipt", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    const scenario = await bootstrapAndLogin(page, request, "patient");

    await page.goto("/documents");
    const releasedCard = page.locator("article").filter({
      hasText: scenario.documents.released.title,
    });
    await expect(releasedCard).toBeVisible();
    await releasedCard.getByRole("button", { name: /Empfang bestätigen|Confirm receipt/i }).click();

    await expect(page.getByText(/Dokumentenerhalt bestätigt|Document receipt confirmed/i)).toBeVisible();
    await expect(releasedCard.getByText(/Bestätigt|Confirmed/i)).toBeVisible();

    const api = await authenticateApiClient(
      request,
      scenario.credentials.patient.email,
      scenario.credentials.password,
    );
    await expect(async () => {
      const response = await request.get(
        `${api.backendUrl}/api/v1/me/documents`,
        { headers: api.headers },
      );
      expect(response.ok()).toBe(true);
      const documents = (await response.json()) as Array<{
        id: string;
        confirmed: boolean;
        confirmed_at: string | null;
      }>;
      const released = documents.find(
        (doc) => doc.id === scenario.documents.released.id,
      );
      expect(released).toBeDefined();
      expect(released!.confirmed).toBe(true);
      expect(released!.confirmed_at).not.toBeNull();
    }).toPass({ timeout: 15_000 });
  });

  test("patient can confirm receipt for an auto-sent provider preparation document", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    const scenario = await bootstrapAndLogin(page, request, "patient");
    const templateLabel = `Portal auto prep ${scenario.tag}`;
    const templateFileName = `Portal prep ${scenario.tag}`;

    const pmApi = await authenticateApiClient(
      request,
      scenario.credentials.pm.email,
      scenario.credentials.password,
    );
    const createTemplateResponse = await request.post(
      `${pmApi.backendUrl}/api/v1/providers/${SEEDED_MEDICAL_PROVIDER_ID}/templates`,
      {
        headers: {
          ...pmApi.headers,
          "Content-Type": "application/json",
        },
        data: {
          label: templateLabel,
          description: "Auto-sent provider preparation packet for patient portal receipt proof.",
          doctor_id: null,
          art: "provider_template_instruction",
          category: "provider_template",
          default_auto_name: templateFileName,
          default_status: "draft",
          default_visibility: "patient_visible",
          is_medical: true,
          is_active: true,
          supported_languages: ["de"],
          body_de:
            "Hallo {{patient_name}}, bitte erscheinen Sie zu {{appointment_title}} am {{appointment_date}}.",
          body_en: null,
          body_uk: null,
          body_ru: null,
          notes: "Live patient portal receipt proof",
          auto_send_on_confirmed_appointment: true,
        },
      },
    );
    expect(createTemplateResponse.ok()).toBe(true);

    const statusResponses = await Promise.all(
      Array.from({ length: 2 }, () =>
        request.post(
          `${pmApi.backendUrl}/api/v1/appointments/${scenario.appointment.id}/status`,
          {
            headers: pmApi.headers,
            data: { status: "confirmed" },
          },
        ),
      ),
    );
    for (const response of statusResponses) {
      expect(response.ok()).toBe(true);
    }

    const patientApi = await authenticateApiClient(
      request,
      scenario.credentials.patient.email,
      scenario.credentials.password,
    );
    await expect(async () => {
      const response = await request.get(
        `${patientApi.backendUrl}/api/v1/me/documents`,
        { headers: patientApi.headers },
      );
      expect(response.ok()).toBe(true);
      const documents = (await response.json()) as Array<{
        id: string;
        auto_name: string;
        visibility: string;
        confirmed: boolean;
      }>;
      const generated = documents.filter((item) =>
        item.auto_name.startsWith(templateFileName),
      );
      expect(generated).toHaveLength(1);
      expect(generated[0]!.visibility).toBe("patient_visible");
      expect(generated[0]!.confirmed).toBe(false);
    }).toPass({ timeout: 15_000 });

    await page.goto("/documents");
    const generatedCard = page.locator("article").filter({
      hasText: templateFileName,
    });
    await expect(generatedCard).toHaveCount(1);
    await generatedCard
      .getByRole("button", { name: /Empfang bestätigen|Confirm receipt/i })
      .click();

    await expect(page.getByText(/Dokumentenerhalt bestätigt|Document receipt confirmed/i)).toBeVisible();
    await expect(generatedCard.getByText(/Bestätigt|Confirmed/i)).toBeVisible();

    await expect(async () => {
      const response = await request.get(
        `${patientApi.backendUrl}/api/v1/me/documents`,
        { headers: patientApi.headers },
      );
      expect(response.ok()).toBe(true);
      const documents = (await response.json()) as Array<{
        id: string;
        auto_name: string;
        confirmed: boolean;
        confirmed_at: string | null;
      }>;
      const generated = documents.find((item) =>
        item.auto_name.startsWith(templateFileName),
      );
      expect(generated).toBeDefined();
      expect(generated!.confirmed).toBe(true);
      expect(generated!.confirmed_at).not.toBeNull();
    }).toPass({ timeout: 15_000 });
  });

  test("patient can upload own document and download released plus uploaded files", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    const scenario = await bootstrapAndLogin(page, request, "patient");

    await page.goto("/documents");

    const releasedCard = page.locator("article").filter({
      hasText: scenario.documents.released.title,
    });
    const releasedDownloadRequest = page.waitForRequest((next) =>
      next.method() === "GET" &&
      next.url().includes(`/api/v1/me/documents/${scenario.documents.released.id}/download`),
    );
    await releasedCard.getByRole("button", { name: /^Herunterladen$|^Download$/i }).click();
    await releasedDownloadRequest;

    await chooseComboboxOption(
      page,
      page.locator("#portal-document-upload-kind"),
      /Versicherungsdokument|Insurance document/i,
    );
    await page.getByLabel(/Titel|Title/i).fill("Insurance card April");
    await page.getByLabel(/Datei|File/i).setInputFiles({
      name: "insurance-card.pdf",
      mimeType: "application/pdf",
      buffer: MINIMAL_PDF,
    });
    await page.getByLabel(/Notiz|Note/i).fill("Front and back scanned.");
    await page.getByRole("button", { name: /Datei senden|Upload senden|Send upload/i }).click();

    await expect(
      page.getByText(/Datei wurde an das Betreuungsteam gesendet|Upload sent to the care team/i),
    ).toBeVisible();

    const uploadedCard = page.locator("article").filter({
      hasText: "Insurance card April",
    });
    await expect(uploadedCard).toBeVisible();
    const uploadDownloadRequest = page.waitForRequest((next) =>
      next.method() === "GET" &&
      next.url().includes("/api/v1/me/documents/uploads/"),
    );
    await uploadedCard.getByRole("button", { name: /^Herunterladen$|^Download$/i }).click();
    await uploadDownloadRequest;

    const api = await authenticateApiClient(
      request,
      scenario.credentials.patient.email,
      scenario.credentials.password,
    );
    await expect(async () => {
      const response = await request.get(
        `${api.backendUrl}/api/v1/me/documents/uploads`,
        { headers: api.headers },
      );
      expect(response.ok()).toBe(true);
      const uploads = (await response.json()) as Array<{
        auto_name: string;
        art: string;
        notes: string | null;
        ursprung: string | null;
        original_filename: string | null;
      }>;
      const uploaded = uploads.find(
        (item) => item.auto_name === "Insurance card April",
      );
      expect(uploaded).toBeDefined();
      expect(uploaded!.art).toBe("insurance_document");
      expect(uploaded!.notes).toBe("Front and back scanned.");
      expect(uploaded!.ursprung).toBe("patient_portal");
      expect(uploaded!.original_filename).toBe("insurance-card.pdf");
    }).toPass({ timeout: 15_000 });
  });

  test("patient can submit an appointment request and see it in history", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    const scenario = await bootstrapAndLogin(page, request, "patient");

    await page.goto("/appointments");
    await page
      .getByRole("button", {
        name: /Terminanfrage senden|Send appointment request/i,
      })
      .click();
    const requestSheet = page
      .getByRole("dialog")
      .filter({
        has: page.getByRole("heading", {
          name: /Termin anfragen|Request a visit/i,
        }),
      })
      .last();
    await expect(requestSheet).toBeVisible();
    const requestForm = requestSheet.locator("form").first();
    const preferredFrom = isoDateInDays(30);
    const preferredTo = isoDateInDays(32);
    await fillMuiDate(requestForm, "#portal-appointment-preferred-from", preferredFrom);
    await fillMuiDate(requestForm, "#portal-appointment-preferred-to", preferredTo);
    await requestForm
      .getByLabel(/Fachgebiet oder Thema|Specialty or topic/i)
      .fill("Cardiology follow-up");
    await requestForm.getByLabel(/Ortpräferenz|Location preference/i).fill("Clinic Cologne");
    await requestForm
      .getByLabel(/Anlass|Reason/i)
      .fill("Need a follow-up appointment after receiving the latest findings.");
    await requestForm
      .getByLabel(/Zusätzliche Notiz|Additional note/i)
      .fill("Morning slots preferred.");
    await requestForm
      .getByRole("button", { name: /Terminanfrage senden|Send appointment request/i })
      .click();

    const requestCard = page.locator("article").filter({
      hasText: "Need a follow-up appointment after receiving the latest findings.",
    });
    await expect(page.getByText(/Terminanfrage wurde an das Betreuungsteam gesendet|Appointment request sent to the care team/i)).toBeVisible();
    await expect(requestCard).toBeVisible();

    const api = await authenticateApiClient(
      request,
      scenario.credentials.patient.email,
      scenario.credentials.password,
    );
    await expect(async () => {
      const response = await request.get(
        `${api.backendUrl}/api/v1/me/appointment-requests`,
        { headers: api.headers },
      );
      expect(response.ok()).toBe(true);
      const items = (await response.json()) as Array<{
        patient_id: string;
        preferred_date_from: string | null;
        preferred_date_to: string | null;
        specialty: string | null;
        location: string | null;
        reason: string | null;
        notes: string | null;
        status: string;
        converted_appointment_id: string | null;
      }>;
      const submitted = items.find(
        (item) =>
          item.reason ===
          "Need a follow-up appointment after receiving the latest findings.",
      );
      expect(submitted).toBeDefined();
      expect(submitted!.patient_id).toBe(scenario.patient.id);
      expect(submitted!.preferred_date_from).toBe(preferredFrom);
      expect(submitted!.preferred_date_to).toBe(preferredTo);
      expect(submitted!.specialty).toBe("Cardiology follow-up");
      expect(submitted!.location).toBe("Clinic Cologne");
      expect(submitted!.notes).toBe("Morning slots preferred.");
      expect(submitted!.status).toBe("requested");
      expect(submitted!.converted_appointment_id).toBeNull();
    }).toPass({ timeout: 15_000 });
  });

  test("patient can request and cancel an additional service", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    const scenario = await bootstrapAndLogin(page, request, "patient");

    await page.goto("/services");
    await page.getByLabel(/Titel|Title/i).fill("Hotel near clinic");
    await page.getByLabel(/Bevorzugter Anbieter|Preferred vendor/i).fill("River Hotel");
    await page.getByLabel(/Kontakt des Anbieters|Vendor contact/i).fill("booking@river.example");
    await page.getByLabel(/Geschätztes Budget \(EUR\)|Estimated budget \(EUR\)/i).fill("240");
    await page
      .getByLabel(/Notizen|Notes/i)
      .fill("Need a quiet room close to the clinic for two nights.");
    await page.getByRole("button", { name: /Anfrage senden|Send request/i }).click();

    const createdCard = page.locator("article").filter({
      hasText: "Hotel near clinic",
    });
    await expect(page.getByText(/Serviceanfrage wurde an das Betreuungsteam gesendet|Additional service request sent to the care team/i)).toBeVisible();
    await expect(createdCard).toBeVisible();
    await createdCard.getByRole("button", { name: /Anfrage stornieren|Cancel request/i }).click();
    await createdCard.getByRole("button", { name: /Wirklich stornieren\?|Точно отменить\?|Confirm/i }).click();
    await expect(page.getByText(/Serviceanfrage wurde storniert|Service request cancelled/i)).toBeVisible();
    await expect(createdCard.getByText(/storniert|cancelled/i)).toBeVisible();

    const api = await authenticateApiClient(
      request,
      scenario.credentials.patient.email,
      scenario.credentials.password,
    );
    await expect(async () => {
      const response = await request.get(
        `${api.backendUrl}/api/v1/me/concierge-services`,
        { headers: api.headers },
      );
      expect(response.ok()).toBe(true);
      const items = (await response.json()) as Array<{
        title: string;
        status: string;
        vendor_name: string | null;
        vendor_contact?: string | null;
        cost_estimate?: string | number | null;
        patient_budget?: string | null;
        service_notes?: string | null;
        patient_note: string | null;
        request_source: string | null;
      }>;
      const created = items.find((item) => item.title === "Hotel near clinic");
      expect(created).toBeDefined();
      expect(created!.status).toBe("cancelled");
      expect(created!.vendor_name).toBe("River Hotel");
      expect(created!.patient_note).toBe(
        "Need a quiet room close to the clinic for two nights.",
      );
      // Release QA S2-1: the portal API carries no internal staff fields.
      expect(created!.vendor_contact).toBeUndefined();
      expect(created!.cost_estimate).toBeUndefined();
      // The patient's own budget is theirs to see (owner 2026-11-11).
      expect(created!.patient_budget).toBe("240.00");
      expect(created!.service_notes).toBeUndefined();
      expect(created!.request_source).toBe("patient_portal");
    }).toPass({ timeout: 15_000 });
  });

  test("patient can submit feedback and see it in portal history", async ({
    page,
    request,
  }) => {
    await setGermanLanguage(page);
    const scenario = await bootstrapAndLogin(page, request, "patient");

    await page.goto("/feedback");
    await expect(
      page.getByRole("heading", { name: /Mein Feedback|My feedback/i }),
    ).toBeVisible();
    const comment = "The doctor explained the next steps clearly.";
    const improvement = "Waiting area signage could be clearer.";
    await submitPortalFeedback(page, comment, improvement);

    const successNotice = page.getByText(/Feedback wurde gesendet\. Vielen Dank\.|Feedback submitted\. Thank you\./i);
    try {
      await expect(successNotice).toBeVisible({ timeout: 10_000 });
    } catch {
      const networkAlert = page.getByRole("alert").filter({
        hasText: /Failed to fetch/i,
      });
      await expect(networkAlert).toBeVisible();
      await ensureLiveBackendHealthy(true);
      await page.goto("/feedback");
      await expect(
        page.getByRole("heading", { name: /Mein Feedback|My feedback/i }),
      ).toBeVisible();
      await submitPortalFeedback(page, comment, improvement);
      await expect(successNotice).toBeVisible();
    }

    const feedbackRow = page
      .getByRole("row")
      .filter({ hasText: /Allgemeines Feedback|General feedback/i })
      .filter({ hasText: /10|Promotor|Promoter/i })
      .first();
    await expect(feedbackRow).toBeVisible();

    const api = await authenticateApiClient(
      request,
      scenario.credentials.patient.email,
      scenario.credentials.password,
    );
    await expect(async () => {
      const response = await request.get(
        `${api.backendUrl}/api/v1/me/feedback`,
        { headers: api.headers },
      );
      expect(response.ok()).toBe(true);
      const items = (await response.json()) as Array<{
        comments: string | null;
        improvement_notes: string | null;
        source: string;
        status: string;
      }>;
      const submitted = items.find(
        (item) =>
          item.comments === comment && item.improvement_notes === improvement,
      );
      expect(submitted).toBeDefined();
      expect(submitted!.source).toBe("patient_portal");
    }).toPass({ timeout: 15_000 });
  });
});
