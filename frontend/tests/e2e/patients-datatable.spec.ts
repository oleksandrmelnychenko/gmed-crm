import { expect, test, type Page, type Route } from "@playwright/test";

function json(route: Route, body: unknown, status = 200) {
  return route.fulfill({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
  });
}

const patients = [
  {
    id: "00000000-0000-0000-0000-000000000301",
    patient_id: "PT-0001",
    first_name: "Anna",
    last_name: "Müller",
    birth_date: "1990-01-01",
    gender: "female",
    nationality: "DE",
    residence_country: "DE",
    languages: ["de", "en"],
    functional_labels: ["high_risk", "complex coordination"],
    phone_primary: "+49 30 111111",
    email: "anna@example.com",
    insurance_provider: "AOK",
    insurance_type: "public",
    is_active: true,
    created_at: "2026-04-10T09:00:00Z",
  },
  {
    id: "00000000-0000-0000-0000-000000000302",
    patient_id: "PT-0002",
    first_name: "Boris",
    last_name: "Petrov",
    birth_date: "1973-11-02",
    gender: "male",
    nationality: "RU",
    residence_country: "DE",
    languages: ["ru", "de"],
    functional_labels: ["vip"],
    phone_primary: "+49 30 222222",
    email: null,
    insurance_provider: "Techniker",
    insurance_type: "private",
    is_active: true,
    created_at: "2026-04-15T09:00:00Z",
  },
  {
    id: "00000000-0000-0000-0000-000000000303",
    patient_id: "PT-0003",
    first_name: "Clara",
    last_name: "O'Neill",
    birth_date: "1985-05-14",
    gender: "female",
    nationality: "IE",
    residence_country: "DE",
    languages: ["en"],
    functional_labels: [],
    phone_primary: "+49 30 333333",
    email: "clara@example.com",
    insurance_provider: null,
    insurance_type: "self_pay",
    is_active: false,
    created_at: "2026-03-20T09:00:00Z",
  },
];

const patientCases = [
  {
    id: "case-0001",
    case_id: "CASE-001",
    status: "open",
    hauptanfragegrund: "Cardiology second opinion",
    created_at: "2026-04-18T09:00:00Z",
  },
];

const caseDetail = {
  id: "case-0001",
  case_uuid: "case-0001",
  case_id: "CASE-001",
  patient_id: "00000000-0000-0000-0000-000000000301",
  manager_id: "00000000-0000-0000-0000-000000000001",
  status: "open",
  hauptanfragegrund: "Cardiology second opinion",
  aktuelle_anamnese: "Patient asks for a second opinion.",
  zuweiser: null,
  notes: null,
  created_at: "2026-04-18T09:00:00Z",
  updated_at: "2026-04-18T09:00:00Z",
  retention_until: null,
  last_clinical_update_at: null,
  vorerkrankungen: [],
  allergien: [],
  operationen: [],
  medikamente: [],
  pain_records: [],
  symptome: [],
  history: [],
};

async function mockAuth(page: Page) {
  await page.route("**/auth/**", async (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === "/auth/login" && route.request().method() === "POST") {
      return json(route, {
        access_token: "test-token",
        refresh_token: "test-refresh",
        token_type: "Bearer",
        expires_in: 900,
      });
    }
    if (url.pathname === "/auth/logout") return json(route, { ok: true });
    return json(route, { message: "Not mocked" }, 404);
  });
}

async function mockPatientsApi(page: Page) {
  await page.route("**/api/v1/**", async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname.replace("/api/v1", "");

    if (path === "/auth/login" && route.request().method() === "POST") {
      return json(route, {
        access_token: "test-token",
        refresh_token: "test-refresh",
        token_type: "Bearer",
        expires_in: 900,
      });
    }
    if (path === "/auth/logout") return json(route, { ok: true });
    if (path === "/me") {
      return json(route, {
        id: "00000000-0000-0000-0000-000000000001",
        email: "admin@gmed.de",
        name: "Admin GMED",
        role: "ceo",
        created_at: "2026-01-01T00:00:00Z",
      });
    }
    if (path === "/stats/overview") {
      return json(route, { patients: 3, leads: 0, orders: 0, appointments: 0, cases: 0, users: 1 });
    }
    if (path === "/users") return json(route, []);
    if (path === "/providers") return json(route, []);
    if (path === "/patients" || path.startsWith("/patients?")) {
      const activeOnly = url.searchParams.get("active_only");
      const rows = activeOnly === "true"
          ? patients.filter((p) => p.is_active)
          : patients;
      return json(route, rows);
    }
    if (path.startsWith("/patients/")) {
      const [, , patientId, child] = path.split("/");
      if (child === "assignments") return json(route, []);
      if (child === "cases") return json(route, patientCases);
      if (["vitals", "card-entries", "medical-orders", "risk-scores"].includes(child ?? "")) {
        return json(route, { items: [] });
      }
      const patient = patients.find((p) => p.id === patientId);
      if (patient && !child) return json(route, patient);
    }
    if (path === "/cases/meta/doctors") return json(route, []);
    if (path === "/cases/text-snippets") return json(route, []);
    if (path === "/cases" || path.startsWith("/cases?")) return json(route, patientCases);
    if (path === "/cases/case-0001") return json(route, caseDetail);
    if (path === "/appointments/meta/staff") return json(route, []);
    return json(route, { message: "Not mocked" }, 404);
  });
}

async function loginAsCeo(page: Page) {
  await page.goto("/login");
  await page.locator("#email").waitFor();
  await page.evaluate(() => {
    window.localStorage.removeItem("patients.hiddenColumns");
    window.localStorage.removeItem("patients.frozenColumns");
    window.localStorage.removeItem("patients.density");
  });
  await page.locator("#email").fill("admin@gmed.de");
  await page.locator("#password").fill("admin123");
  await page.getByRole("button", { name: /Anmelden|Войти/i }).click();
  await page.waitForURL(/\/$/, { timeout: 15_000 });
}

// The DataTable also renders a card list for phones (hidden from `sm` up), so
// row texts exist twice in the DOM. Desktop assertions target the grid.
function patientGrid(page: Page) {
  return page.getByRole("table");
}

async function openPatientsAsCeo(page: Page) {
  await loginAsCeo(page).then(() => page.goto("/patients"));
}

// The colour a person sees on a cell. Pinned cells (the patient column) lay the row
// colour as a gradient over an opaque card background since 60278971b (2026-11-17),
// so their `background-color` is always the card; the row colour is the gradient.
function paintedBackground(element: Element) {
  const style = getComputedStyle(element);
  const layer = /^linear-gradient\((.+?), \1\)$/.exec(style.backgroundImage);
  return layer ? layer[1] : style.backgroundColor;
}

test.describe("patients data-table", () => {
  test.beforeEach(async ({ page }) => {
    await mockAuth(page);
    await mockPatientsApi(page);
  });

  test("renders active patients by default", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();
    await expect(patientGrid(page).getByText("PT-0002")).toBeVisible();
    await expect(patientGrid(page).getByText("PT-0003")).not.toBeVisible();
    await expect(page.locator('[role="table"] input[type="checkbox"]')).toHaveCount(0);
    // The ID column is labelled and the footer counts in the right form ("2 пациента", not "2 пациенты").
    await expect(page.locator('[role="columnheader"][data-column-id="no"]')).toContainText("ID пациента");
    await expect(page.getByText(/^2( \/ \d+)? пациента$/)).toBeVisible();
  });

  test("global search filters rows", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0002")).toBeVisible();
    const searchInput = page.getByPlaceholder(/search|Suchen|Поиск/i).first();
    await searchInput.fill("Petrov");
    await expect(page).toHaveURL(/q=Petrov/);
    await expect(patientGrid(page).getByText("PT-0001")).not.toBeVisible();
    await expect(patientGrid(page).getByText("PT-0002")).toBeVisible();
  });

  test("slash key focuses global search", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();
    await page.keyboard.press("/");
    const searchInput = page.getByPlaceholder(/search|Suchen|Поиск/i).first();
    await expect(searchInput).toBeFocused();
  });

  test("row click opens the patient edit page", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();
    await page.getByText("Anna Müller").first().click();
    await expect(page).toHaveURL(/\/patients\/00000000-0000-0000-0000-000000000301$/);
  });

  test("patient grid does not reserve an empty trailing actions column", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    const header = page.locator('[role="row"][aria-rowindex="1"]');
    const [headerColumnCount, gridTrackCount] = await Promise.all([
      page.locator('[role="columnheader"]').count(),
      header.evaluate((element) =>
        getComputedStyle(element).gridTemplateColumns.split(" ").filter(Boolean).length,
      ),
    ]);

    expect(gridTrackCount).toBe(headerColumnCount);
  });

  test("patient rows have a visible hover state", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    const firstRow = page.locator('[role="row"][aria-rowindex="2"]');
    const patientCell = firstRow.locator('[role="cell"][data-column-id="patient"]');
    const beforeHover = await patientCell.evaluate(paintedBackground);

    await firstRow.hover();

    // The cell colour fades in over 150 ms, so the value read right after the
    // pointer arrives is still the resting one: wait until the fade has begun
    // and is over, then compare the colour the user ends up seeing.
    await expect
      .poll(() => patientCell.evaluate(paintedBackground))
      .not.toBe(beforeHover);
    await expect
      .poll(() =>
        patientCell.evaluate((element) => element.getAnimations().length),
      )
      .toBe(0);
    const afterHover = await patientCell.evaluate(paintedBackground);

    expect(afterHover).not.toBe(beforeHover);
    await expect
      .poll(() =>
        firstRow.evaluate((element) =>
          Number(getComputedStyle(element, "::before").opacity),
        ),
      )
      .toBeGreaterThan(0.8);
  });

  test("patient functional labels render as translated color chips", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    // Since the labels moved out of the patient cell (2026-06-25) they live in
    // their own default-visible "Labels" column.
    const annaRow = patientGrid(page).locator('[role="row"]').filter({ hasText: "Anna Müller" }).first();
    await expect(
      annaRow.locator('[role="cell"][data-column-id="patient"] [data-patient-functional-label]'),
    ).toHaveCount(0);

    const labelsCell = annaRow.locator('[role="cell"][data-column-id="functional_labels"]');
    const complexChip = labelsCell.locator('[data-patient-functional-label="complex_coordination"]');
    const highRiskChip = labelsCell.locator('[data-patient-functional-label="high_risk"]');
    await complexChip.scrollIntoViewIfNeeded();
    await expect(complexChip).toBeVisible();
    await expect(complexChip).toHaveText(/Сложная координация|Komplexe Koordination|Complex coordination/i);
    await expect(highRiskChip).toBeVisible();
    await expect(highRiskChip).toHaveText(/Высокий риск|Hohes Risiko|High risk/i);

    const chipStyles = (chip: typeof complexChip) =>
      chip.evaluate((element) => {
        const styles = getComputedStyle(element);
        return {
          backgroundColor: styles.backgroundColor,
          borderColor: styles.borderColor,
        };
      });
    const [complexStyles, highRiskStyles] = await Promise.all([
      chipStyles(complexChip),
      chipStyles(highRiskChip),
    ]);

    expect(complexStyles.backgroundColor).not.toBe("rgba(0, 0, 0, 0)");
    expect(complexStyles.borderColor).not.toBe("rgba(0, 0, 0, 0)");
    expect(highRiskStyles.backgroundColor).not.toBe("rgba(0, 0, 0, 0)");
    expect(highRiskStyles.backgroundColor).not.toBe(complexStyles.backgroundColor);
  });

  test("legacy case links open the patient's clinical profile in the patient workspace", async ({ page }) => {
    // The case workspace was retired on 2026-08-07 (clinical work lives on the
    // patient). Old `?tab=cases` and `/cases/<id>` links must land on the
    // patient's clinical tab, never on a separate case rail or a sheet.
    const clinicalUrl = /\/patients\/00000000-0000-0000-0000-000000000301\?tab=clinical$/;
    const patientRail = page.locator('[data-workspace-rail="patient"]');
    const activeRailItem = patientRail.locator('[aria-current="page"]');

    await loginAsCeo(page);
    await page.goto("/patients/00000000-0000-0000-0000-000000000301?tab=cases");
    await expect(page.getByRole("heading", { name: "Anna Müller" })).toBeVisible();
    await expect(page).toHaveURL(clinicalUrl);
    await expect(activeRailItem).toHaveAttribute("href", /\?tab=clinical$/);

    await page.goto("/cases/case-0001");
    await expect(page).toHaveURL(clinicalUrl);
    await expect(activeRailItem).toHaveAttribute("href", /\?tab=clinical$/);

    await page.goto("/cases/case-0001?patient=00000000-0000-0000-0000-000000000301");
    await expect(page).toHaveURL(clinicalUrl);
    await expect(patientRail).toBeVisible();
    await expect(page.locator('[data-workspace-rail="case"]')).toHaveCount(0);
    await expect(page.locator('[data-slot="sheet-content"]')).toHaveCount(0);
    await expect(page.locator('[data-slot="sheet-overlay"]')).toHaveCount(0);
  });

  test("columns menu can freeze an extra visible column", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    await page.getByRole("button", { name: /Columns|Колонки|Spalten/i }).click();
    await page.getByRole("button", { name: /(Freeze|Закрепить|Fixieren).*(Status|Статус)/i }).click();

    const frozenStatusHeader = page.locator(
      '[role="columnheader"][data-column-id="status"][data-pinned="left"]',
    );
    await expect(frozenStatusHeader).toBeVisible();

    await page.reload();
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();
    await expect(frozenStatusHeader).toBeVisible();

    await page.locator('[role="table"]').evaluate((element) => {
      element.scrollLeft = 320;
      element.dispatchEvent(new Event("scroll"));
    });
    const frozenStatusCell = page.locator(
      '[role="cell"][data-column-id="status"][data-pinned="left"][data-frozen-opaque="true"]',
    ).first();
    await expect(frozenStatusCell).toBeVisible();
    const background = await frozenStatusCell.evaluate((element) =>
      getComputedStyle(element).backgroundColor,
    );
    expect(background).not.toMatch(/transparent|rgba\([^)]*,\s*0(?:\.0+)?\)|\/\s*0?\.[0-9]+/i);
  });

  test("default frozen columns render as one left block", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    const noHeader = page.locator('[role="columnheader"][data-column-id="no"]');
    const patientHeader = page.locator('[role="columnheader"][data-column-id="patient"]');
    const statusHeader = page.locator('[role="columnheader"][data-column-id="status"]');
    await expect(noHeader).toBeVisible();
    await expect(patientHeader).toBeVisible();
    await expect(statusHeader).toBeVisible();

    const [noBox, patientBox, statusBox] = await Promise.all([
      noHeader.boundingBox(),
      patientHeader.boundingBox(),
      statusHeader.boundingBox(),
    ]);
    expect(noBox).not.toBeNull();
    expect(patientBox).not.toBeNull();
    expect(statusBox).not.toBeNull();

    expect(patientBox!.x).toBeGreaterThanOrEqual(noBox!.x + noBox!.width - 1);
    expect(statusBox!.x).toBeGreaterThanOrEqual(patientBox!.x + patientBox!.width - 1);

    const noCell = page.locator('[role="cell"][data-column-id="no"]').first();
    const patientCell = page.locator('[role="cell"][data-column-id="patient"]').first();
    const statusCell = page.locator('[role="cell"][data-column-id="status"]').first();
    const [noCellBox, patientCellBox, statusCellBox] = await Promise.all([
      noCell.boundingBox(),
      patientCell.boundingBox(),
      statusCell.boundingBox(),
    ]);
    expect(noCellBox).not.toBeNull();
    expect(patientCellBox).not.toBeNull();
    expect(statusCellBox).not.toBeNull();
    expect(patientCellBox!.x).toBeGreaterThanOrEqual(noCellBox!.x + noCellBox!.width - 1);
    expect(statusCellBox!.x).toBeGreaterThanOrEqual(patientCellBox!.x + patientCellBox!.width - 1);

    await page.locator('[role="table"]').evaluate((element) => {
      element.scrollLeft = 260;
      element.dispatchEvent(new Event("scroll"));
    });
    const [scrolledNoCellBox, scrolledPatientCellBox, scrolledStatusCellBox] = await Promise.all([
      noCell.boundingBox(),
      patientCell.boundingBox(),
      statusCell.boundingBox(),
    ]);
    expect(scrolledNoCellBox).not.toBeNull();
    expect(scrolledPatientCellBox).not.toBeNull();
    expect(scrolledStatusCellBox).not.toBeNull();
    expect(Math.abs(scrolledNoCellBox!.x - noCellBox!.x)).toBeLessThan(1);
    expect(Math.abs(scrolledPatientCellBox!.x - patientCellBox!.x)).toBeLessThan(1);
    expect(scrolledStatusCellBox!.x).toBeLessThan(statusCellBox!.x);
  });

  test("status column renders color pills per status", async ({ page }) => {
    await loginAsCeo(page);
    await page.goto("/patients?active=");
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();
    await expect(patientGrid(page).getByText("PT-0003")).toBeVisible();

    const activePill = page.locator('[data-patient-status-pill="active"]').first();
    const inactivePill = page.locator('[data-patient-status-pill="inactive"]').first();
    await expect(activePill).toBeVisible();
    await expect(inactivePill).toBeVisible();

    const [activeStyles, inactiveStyles] = await Promise.all([
      activePill.evaluate((element) => {
        const styles = getComputedStyle(element);
        return {
          backgroundColor: styles.backgroundColor,
          borderColor: styles.borderColor,
          color: styles.color,
        };
      }),
      inactivePill.evaluate((element) => {
        const styles = getComputedStyle(element);
        return {
          backgroundColor: styles.backgroundColor,
          borderColor: styles.borderColor,
          color: styles.color,
        };
      }),
    ]);

    expect(activeStyles.backgroundColor).not.toBe(inactiveStyles.backgroundColor);
    expect(activeStyles.borderColor).not.toBe(inactiveStyles.borderColor);
    expect(activeStyles.color).not.toBe(inactiveStyles.color);
  });

  test("sort menu opens under its trigger above the grid", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    const sortButton = page.getByRole("button", { name: /Created|Создан|Erstellt/i }).first();
    await sortButton.click();
    const menu = page.locator("[data-table-sort-menu]");
    await expect(menu).toBeVisible();

    const [buttonBox, menuBox] = await Promise.all([sortButton.boundingBox(), menu.boundingBox()]);
    const viewport = page.viewportSize();
    expect(buttonBox).not.toBeNull();
    expect(menuBox).not.toBeNull();
    expect(viewport).not.toBeNull();
    // Opens below the trigger, left-aligned with it; when that would overflow
    // the viewport the menu is shifted left to stay 8px inside the edge.
    expect(menuBox!.y).toBeGreaterThanOrEqual(buttonBox!.y + buttonBox!.height - 1);
    const expectedLeft = Math.max(
      8,
      Math.min(buttonBox!.x, viewport!.width - menuBox!.width - 8),
    );
    expect(Math.abs(menuBox!.x - expectedLeft)).toBeLessThanOrEqual(1);
    expect(menuBox!.x + menuBox!.width).toBeLessThanOrEqual(viewport!.width);
    expect(menuBox!.x).toBeLessThan(buttonBox!.x + buttonBox!.width);

    const [menuZ, headerZ] = await Promise.all([
      menu.evaluate((element) => Number(getComputedStyle(element).zIndex)),
      page
        .locator('[role="row"][aria-rowindex="1"]')
        .evaluate((element) => Number(getComputedStyle(element).zIndex)),
    ]);
    expect(menuZ).toBeGreaterThan(headerZ);
  });

  test("column header context menu toggles frozen state", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    const statusHeader = page.locator('[role="columnheader"][data-column-id="status"]');
    await statusHeader.click({ button: "right" });

    const menu = page.locator("[data-column-header-context-menu]");
    await expect(menu).toBeVisible();
    await menu.getByRole("menuitemcheckbox", { name: /Freeze|Закрепить|Fixieren/i }).click();

    await expect(
      page.locator('[role="columnheader"][data-column-id="status"][data-pinned="left"]'),
    ).toBeVisible();

    await statusHeader.click({ button: "right" });
    await expect(menu).toBeVisible();
    await menu.getByRole("menuitemcheckbox", { name: /Unfreeze|Открепить|Lösen/i }).click();

    await expect(
      page.locator('[role="columnheader"][data-column-id="status"][data-pinned="left"]'),
    ).toHaveCount(0);
  });

  test("newly shown columns keep row styling", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    await page.getByRole("button", { name: /Columns|Колонки|Spalten/i }).click();
    await page.getByRole("menuitemcheckbox", { name: /Email|E-Mail|Электронная почта/i }).click();
    await page.getByRole("menuitemcheckbox", { name: /Nationality|Гражданство|Staatsangehörigkeit/i }).click();
    await page.getByRole("menuitemcheckbox", { name: /Residence|Страна проживания|Wohnsitzland/i }).click();
    await page.getByRole("menuitemcheckbox", { name: /Languages|Языки|Sprachen/i }).click();
    await page.keyboard.press("Escape");

    const emailCell = page.locator('[role="cell"][data-column-id="email"]').nth(1);
    const patientCell = page.locator('[role="cell"][data-column-id="patient"]').nth(1);
    await emailCell.scrollIntoViewIfNeeded();
    await expect(emailCell).toBeVisible();
    await expect(patientCell).toBeVisible();

    const className = await emailCell.getAttribute("class");
    expect(className ?? "").toContain("data-table-cell");
    await expect(emailCell.locator('[data-patient-cell-render="email"]')).toBeVisible();

    // Polled: if the pointer rests on the row, the unpinned cell fades its colour.
    await expect
      .poll(async () => {
        const [emailBackground, patientBackground] = await Promise.all([
          emailCell.evaluate(paintedBackground),
          patientCell.evaluate(paintedBackground),
        ]);
        return emailBackground === patientBackground ? "same" : `${emailBackground} vs ${patientBackground}`;
      })
      .toBe("same");

    const topCellColumn = await emailCell.evaluate((element) => {
      const rect = element.getBoundingClientRect();
      const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
      return hit?.closest('[role="cell"]')?.getAttribute("data-column-id");
    });
    expect(topCellColumn).toBe("email");

    await Promise.all([
      ["nationality", "nationality"],
      ["residence_country", "residence_country"],
      ["languages", "languages"],
    ].map(async ([columnId, renderId]) => {
      const cell = page.locator(`[role="cell"][data-column-id="${columnId}"]`).nth(1);
      await cell.scrollIntoViewIfNeeded();
      await expect(cell.locator(`[data-patient-cell-render="${renderId}"]`)).toBeVisible();
      const styledToken = cell.locator(".rounded-md").first();
      await expect(styledToken).toBeVisible();
    }));
  });

  test("newly shown column headers keep the same flat surface", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    await page.getByRole("button", { name: /Columns|Колонки|Spalten/i }).click();
    await page.getByRole("menuitemcheckbox", { name: /Birth date|Дата рождения|Geburtsdatum/i }).click();
    await page.getByRole("menuitemcheckbox", { name: /Gender|Пол|Geschlecht/i }).click();
    await page.keyboard.press("Escape");

    await page.locator('[role="columnheader"][data-column-id="created_at"]').scrollIntoViewIfNeeded();

    const headerStyles = await Promise.all(
      ["birth_date", "gender", "created_at"].map((columnId) =>
        page.locator(`[role="columnheader"][data-column-id="${columnId}"]`).evaluate((element) => {
          const styles = getComputedStyle(element);
          return {
            backgroundColor: styles.backgroundColor,
            borderBottomStyle: styles.borderBottomStyle,
            borderBottomWidth: styles.borderBottomWidth,
            boxShadow: styles.boxShadow,
          };
        }),
      ),
    );

    expect(new Set(headerStyles.map((style) => style.backgroundColor)).size).toBe(1);
    expect(headerStyles.every((style) => style.borderBottomStyle === "solid")).toBe(true);
    expect(headerStyles.every((style) => Number.parseFloat(style.borderBottomWidth) >= 1)).toBe(true);
    expect(headerStyles.every((style) => style.boxShadow === "none")).toBe(true);
  });

  test("created filter editor opens above grid menus", async ({ page }) => {
    await openPatientsAsCeo(page);
    await expect(patientGrid(page).getByText("PT-0001")).toBeVisible();

    await page.getByRole("button", { name: /Filter|Фильтр/i }).click();
    const filterPicker = page.locator("[data-table-filter-picker]");
    await expect(filterPicker).toBeVisible();
    // The field picker names the column groups in the UI language, never by
    // their keys (N-17 for every table, not only the leads).
    await expect(
      filterPicker.getByRole("menuitem", { name: /Created|Создан|Erstellt/i }),
    ).toContainText(/Audit|Аудит/);
    await expect(
      filterPicker.getByText(/^(identity|contact|insurance|metadata|financial|audit)$/),
    ).toHaveCount(0);
    await filterPicker.getByRole("menuitem", { name: /Created|Создан|Erstellt/i }).click();

    const editor = page.locator("[data-table-filter-editor]");
    await expect(editor).toBeVisible();
    await expect(page.locator('[data-filter-field="created_at"]')).toBeVisible();

    const zIndex = await editor.evaluate((element) => getComputedStyle(element).zIndex);
    expect(Number(zIndex)).toBeGreaterThan(50);
  });

  test("URL filter state round-trip", async ({ page }) => {
    await loginAsCeo(page);
    await page.goto("/patients?q=Petrov");
    await expect(patientGrid(page).getByText("PT-0002")).toBeVisible();
    await expect(patientGrid(page).getByText("PT-0001")).not.toBeVisible();
  });

  test("open portal requests show as a chip in the row and as a count in the header", async ({ page }) => {
    const anna = {
      ...patients[0],
      open_portal_requests: [
        { kind: "medical", id: "req-1", requested_at: "2026-12-10T13:41:00Z" },
        { kind: "service", id: "svc-1", requested_at: "2026-12-10T13:41:30Z" },
      ],
    };
    const listCalls: string[] = [];
    await page.route((url) => url.pathname === "/api/v1/patients", (route) => {
      const url = new URL(route.request().url());
      listCalls.push(url.search);
      return json(route, url.searchParams.get("open_requests") === "true" ? [anna] : [anna, patients[1]]);
    });
    await page.route(
      (url) => url.pathname === "/api/v1/portal-requests/summary",
      (route) => json(route, { patients: { subjects: 1, requests: 2 }, leads: { subjects: 0, requests: 0 } }),
    );
    await openPatientsAsCeo(page);

    // The collapsed row: «Новый запрос · 2», the kinds and times in the tooltip.
    const chip = patientGrid(page).getByTestId("portal-request-pill");
    await expect(chip).toHaveCount(1);
    await expect(chip).toBeInViewport();
    await expect(chip).toContainText(/Neue Anfrage|Новый запрос/);
    await expect(chip).toContainText("· 2");
    await expect(chip).toHaveAttribute("title", /(Medizinische Anfrage|Медицинский запрос) · 10\.12\.2026 14:41/);
    await expect(chip).toHaveAttribute("href", "/appointments?queue=requests");

    // The header count opens the patients with open requests.
    const pill = page.getByTestId("portal-requests-header-pill");
    await expect(pill).toContainText(/(Patientenanfragen|Запросы пациентов)\s*· 2/);
    await page.screenshot({ path: test.info().outputPath("patients-portal-requests.png") });
    await pill.click();
    await expect(page).toHaveURL(/\/patients\?requests=open/);
    await expect(page.getByTestId("patients-open-requests-filter")).toBeVisible();
    await expect.poll(() => listCalls.some((search) => search.includes("open_requests=true"))).toBe(true);
    await expect(patientGrid(page).getByText("PT-0002")).toHaveCount(0);
  });

  test("a patient row shows the login and the account type and issues a new password", async ({ page }) => {
    const anna = {
      ...patients[0],
      portal_account: {
        user_id: "user-anna",
        email: "anna@example.com",
        is_active: true,
        password_change_pending: false,
        last_login_at: "2026-10-04T08:30:00Z",
        login_emailed_at: "2026-10-04T09:00:00Z",
        login_email_delivery: "bounced",
        access_requested_at: "2026-12-10T12:36:00Z",
      },
      subscription: {
        kind: "gmed_reserve",
        package_key: "gmed_reserve_programm_35to49_1",
        name: "GMED Reserve Membership Programm (35 to 49 y.o.)",
        status: "active",
        starts_on: "2026-10-01",
        ends_on: "2027-09-30",
      },
    };
    const issued: string[] = [];
    await page.route((url) => url.pathname === "/api/v1/patients", (route) => json(route, [anna, patients[1]]));
    await page.route(
      (url) => url.pathname === `/api/v1/patients/${anna.id}/portal-login-email`,
      (route) => json(route, {
        available: false,
        reason_code: "mail_api_key_missing",
        can_send: true,
        default_language: "de",
        lead_language: "de",
        sent: [],
      }),
    );
    await page.route(
      (url) => url.pathname === `/api/v1/patients/${anna.id}/portal-account`,
      (route) => {
        issued.push(route.request().method());
        return json(route, {
          user_id: "user-anna",
          email: "anna@example.com",
          created: false,
          one_time_password: "Kq7-mP2x-Rw9t",
        });
      },
    );
    await openPatientsAsCeo(page);

    // The open «Passwort vergessen?» request shows in the collapsed row.
    const request = patientGrid(page).getByTestId("patient-access-request");
    await expect(request).toHaveCount(1);
    await expect(request).toBeInViewport();
    await expect(request).toContainText(/Neuer Zugang angefragt|Просит новый доступ/);
    await expect(request).toHaveAttribute("title", /10\.12\.2026 13:36/);
    await page.screenshot({ path: test.info().outputPath("patients-access-request.png") });

    await patientGrid(page).getByTestId(`patient-expand-${anna.id}`).click();
    const row = page.getByTestId("patient-portal-access").first();
    await expect(row).toBeVisible();
    await expect(row.getByTestId("patient-account-type")).toContainText("GMED Reserve");
    await expect(row.getByTestId("patient-account-type")).toContainText("30.09.2027");
    await expect(row).toContainText("anna@example.com");
    // Patients have no GwG sheet in this row.
    await expect(row.getByText("Doku-Bogen GwG")).toHaveCount(0);
    // The mail provider reported the access e-mail as undeliverable.
    await expect(row.getByTestId("portal-login-email-delivery")).toHaveAttribute("data-status", "bounced");
    await expect(row.getByTestId("portal-login-email-fact")).toContainText(/Unzustellbar|Не доставлено/);
    // A row without login data from the server has no chevron.
    await expect(patientGrid(page).getByTestId(`patient-expand-${patients[1].id}`)).toHaveCount(0);

    // Portal details stay within the viewport even at the end of the wide grid.
    const grid = patientGrid(page);
    await grid.evaluate((element) => { element.scrollLeft = element.scrollWidth; });
    const viewport = await grid.boundingBox();
    await expect.poll(async () => {
      const bounds = await row.boundingBox();
      return Math.abs(bounds!.x - viewport!.x) + Math.abs(bounds!.width - viewport!.width);
    }).toBeLessThan(2);
    await expect(row.getByTestId("patient-portal-issue")).toBeInViewport();

    // One action: «Новый пароль» opens the window that e-mails that same password (owner 2026-12-10).
    await expect(row.getByRole("group").getByRole("button")).toHaveCount(1);
    await expect(row.getByTestId("patient-portal-send-email")).toHaveCount(0);
    // The action stands still (owner 2026-12-10: the buttons shook): its box is the same over 2 s.
    const boxes = await row.getByTestId("patient-portal-issue").evaluate(async (button) => {
      const seen = new Set<string>();
      const start = performance.now();
      while (performance.now() - start < 2000) {
        await new Promise((resolve) => requestAnimationFrame(resolve));
        const { x, y, width, height } = button.getBoundingClientRect();
        seen.add([x, y, width, height].join("/"));
      }
      return [...seen];
    });
    expect(boxes).toHaveLength(1);

    await row.getByTestId("patient-portal-issue").click();
    await page.getByRole("button", { name: /Passwort ausgeben|Выдать пароль/ }).click();
    await expect(page.getByTestId("portal-credentials-password")).toHaveText("Kq7-mP2x-Rw9t");
    expect(issued).toEqual(["POST"]);
  });

  test("today's birthday shows as a chip in the row and as a count in the header", async ({ page }) => {
    // Today in Berlin; the patient was born 40 years ago today.
    const todayKey = new Intl.DateTimeFormat("en-CA", { timeZone: "Europe/Berlin" }).format(new Date());
    const [year, month, day] = todayKey.split("-");
    const birthDate = `${Number(year) - 40}-${month}-${day}`;
    const anna = { ...patients[0], birth_date: birthDate };
    const listCalls: string[] = [];
    await page.route((url) => url.pathname === "/api/v1/patients", (route) => {
      const url = new URL(route.request().url());
      listCalls.push(url.search);
      return json(route, url.searchParams.get("birthday") === "today" ? [anna] : [anna, patients[1]]);
    });
    await page.route(
      (url) => url.pathname === "/api/v1/patients/birthdays/today",
      (route) => json(route, { date: todayKey, count: 1 }),
    );
    await openPatientsAsCeo(page);

    // The collapsed row: «День рождения · 40», the birth date as the tooltip.
    const chip = patientGrid(page).getByTestId("patient-birthday-chip");
    await expect(chip).toHaveCount(1);
    await expect(chip).toBeInViewport();
    await expect(chip).toContainText(/(Geburtstag|День рождения)\s*· 40/);
    await expect(chip).toHaveAttribute("title", `${day}.${month}.${Number(year) - 40}`);

    // The header count opens today's birthdays.
    const pill = page.getByTestId("birthdays-header-pill");
    await expect(pill).toContainText(/(Geburtstag|День рождения)\s*· 1/);
    await page.screenshot({ path: test.info().outputPath("patients-birthdays.png") });
    await pill.click();
    await expect(page).toHaveURL(/\/patients\?birthday=today/);
    await expect(page.getByTestId("patients-birthday-filter")).toBeVisible();
    await expect.poll(() => listCalls.some((search) => search.includes("birthday=today"))).toBe(true);
    await expect(patientGrid(page).getByText("PT-0002")).toHaveCount(0);
  });
});
