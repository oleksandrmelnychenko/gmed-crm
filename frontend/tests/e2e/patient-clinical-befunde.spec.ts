import { expect, test, type Page } from "@playwright/test";
import { emptyPatientConsentState } from "./helpers";

const patientId = "3f1b7c2e-5a44-4d1e-9c8b-1d2e3f4a5b6c";
const firstId = "0b6a9a3e-1111-4c1e-8a0b-000000000001";
const secondId = "0b6a9a3e-2222-4c1e-8a0b-000000000002";
const longBefund = "Leber: homogen, 15 cm.\nMilz: 11 cm.\n\nBeurteilung:\nKein Hinweis auf fokale Läsionen.";

function examination(id: string, title: string, result: string | null) {
  return {
    id, kind: "sonography", title, performed_on: "2026-11-20", status: "final", result,
    note: null, red_flags: null, specialization_ids: [], specializations: [],
    provider_id: null, provider_name: "Synthetische Klinik", doctor_id: null,
    doctor_name: "Erika Muster", doctor_title: "Dr.", doctor_fachbereich: null,
  };
}

async function prepare(page: Page, lang: "ru" | "de") {
  await page.addInitScript(lang => {
    localStorage.setItem("gmed_access_token", "befunde-test-token");
    localStorage.setItem("gmed_refresh_token", "befunde-test-refresh");
    localStorage.setItem("gmed_lang", lang);
  }, lang);
  await page.routeWebSocket("**/api/**", socket => socket.close());
  await page.route("**/api/v1/**", async route => {
    const path = new URL(route.request().url()).pathname.replace("/api/v1", "");
    let body: unknown = [];
    if (path === "/me") body = {id:"befunde-user", email:"befunde@example.org", name:"Befunde test", role:"ceo", created_at:"2026-01-01T00:00:00Z"};
    if (path === "/auth/refresh") body = {access_token:"befunde-test-token", refresh_token:"befunde-test-refresh", expires_in:900};
    if (path === "/stats/overview" || path === "/portal-requests/summary") body = {};
    if (path === "/patients/birthdays/today") body = {items:[]};
    if (path.endsWith("/account-statement")) body = {summary:{calculated_balance:"0", closing_balance:"0", balance_side:"settled"}, entries:[]};
    if (path === "/documents/meta/categories") body = {categories:[], arts:[]};
    if (path === "/documents/templates") body = {templates:[], text_blocks:[]};
    if (path === "/patients/" + patientId) body = {
      id:patientId, patient_id:"P-DEMO-BEFUND", first_name:"Berta", last_name:"Beispiel",
      birth_date:"1970-05-01", gender:"female", is_active:true, languages:["de"],
      functional_labels:[], created_at:"2026-08-01T00:00:00Z",
    };
    if (path === "/patients/" + patientId + "/consent-choices") body = emptyPatientConsentState(patientId);
    if (path.endsWith("/clinical")) {
      body = {
        diagnoses:[], medications:[], procedures:[], allergien:[], cave:[], verlauf:[], narrative:null,
        examinations:[
          examination(firstId, "Sonografie Abdomen", longBefund),
          examination(secondId, "Röntgen-Thorax", "Herz und Lunge unauffällig."),
        ],
      };
    }
    if (/\/(vitals|lab-results|risk-scores|card-entries|medical-orders|clinical-document-imports)$/.test(path)) body = {items:[]};
    await route.fulfill({json:body});
  });
  await page.goto(`/patients/${patientId}?tab=clinical`);
  await expect(page.getByRole("heading", {name:"Berta Beispiel", exact:true})).toBeVisible();
}

test("Befunde start collapsed, open per row and all at once, and keep paragraphs", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1440, height: 1000 });
  await prepare(page, "ru");
  const first = page.getByRole("button", { name: "Развернуть: Sonografie Abdomen" });
  await expect(first).toHaveAttribute("aria-expanded", "false");
  await expect(page.getByText("Kein Hinweis auf fokale Läsionen.")).toBeHidden();
  await expect(page.getByText(/Назначил: .*Erika Muster/).first()).toBeVisible();

  // Keyboard: the chevron is a real button.
  await first.focus();
  await page.keyboard.press("Enter");
  const opened = page.getByRole("button", { name: "Свернуть: Sonografie Abdomen" });
  await expect(opened).toHaveAttribute("aria-expanded", "true");
  const details = page.locator(`#${await opened.getAttribute("aria-controls")}`);
  await expect(details.locator("p")).toHaveCount(2);
  await expect(details.locator("p").first()).toHaveText("Leber: homogen, 15 cm.\nMilz: 11 cm.", { useInnerText: true });
  await page.screenshot({ path: testInfo.outputPath("befunde-one-open.png") });

  // A click on the row title toggles too; the second one stays closed.
  await page.getByText("Sonografie Abdomen", { exact: true }).click();
  await expect(first).toHaveAttribute("aria-expanded", "false");
  await expect(page.getByRole("button", { name: "Развернуть: Röntgen-Thorax" })).toHaveAttribute("aria-expanded", "false");

  await page.getByRole("button", { name: "Развернуть все", exact: true }).click();
  await expect(page.getByText("Herz und Lunge unauffällig.")).toBeVisible();
  await expect(page.getByText("Kein Hinweis auf fokale Läsionen.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Развернуть все", exact: true })).toBeDisabled();
  await page.getByRole("button", { name: "Свернуть все", exact: true }).click();
  await expect(page.getByText("Herz und Lunge unauffällig.")).toBeHidden();

  // An open Befund stays open when the list is saved and re-rendered.
  await page.getByRole("button", { name: "Развернуть: Sonografie Abdomen" }).click();
  const saved = page.waitForRequest(request => request.method() === "POST" && request.url().endsWith(`/patients/${patientId}/examinations`));
  await page.locator("[data-examination-row]").filter({ hasText: "Röntgen-Thorax" }).locator("xpath=../..").getByRole("button", { name: "Удалить" }).click();
  await saved;
  await expect(page.getByText("Röntgen-Thorax", { exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Свернуть: Sonografie Abdomen" })).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByText("Kein Hinweis auf fokale Läsionen.")).toBeVisible();
});

test("Befunde header actions are German in the German UI", async ({ page }) => {
  await prepare(page, "de");
  await page.getByRole("button", { name: "Alle aufklappen", exact: true }).click();
  await expect(page.getByRole("button", { name: "Zuklappen: Röntgen-Thorax" })).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByRole("button", { name: "Alle zuklappen", exact: true })).toBeEnabled();
});
