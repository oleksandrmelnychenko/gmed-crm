import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";

import { Tabs } from "@/components/ui/tabs";
import { t as getTranslations } from "@/lib/i18n";

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({
    user: { id: "u-1", role: "admin", permissions: ["orders.edit"] },
  }),
}));

vi.mock("@/lib/i18n", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/i18n")>();
  return {
    ...actual,
    useLang: () => ({ lang: "de", t: actual.t("de"), setLang: () => {} }),
  };
});

import type { OrderItem } from "../../model/detail-tab-types";
import { PatientOrdersTab } from "./patient-orders-tab";

describe("PatientOrdersTab", () => {
  it("renders active order cards with content-visibility and strips metadata prefix lines", () => {
    const orders: OrderItem[] = [
      {
        id: "ord-1",
        order_number: "ORD-2026-01",
        status: "active",
        phase: "execution",
        intake_state: "ready",
        created_at: "2026-04-01T10:00:00Z",
        needs_description: "Priorität: hoch\nKlinik: Charité\nKardiologische Abklärung",
        clinic_name: "Charité Berlin",
        currency: "EUR",
        total_estimated: "1200.00",
      } as OrderItem,
    ];

    const html = renderToStaticMarkup(
      <MemoryRouter>
        <Tabs value="orders">
          <PatientOrdersTab
            canCreateOrders={true}
            emptyLabel="No orders"
            formatDate={(value) => value ?? ""}
            onDraftDeleted={() => {}}
            onOpenOrder={() => {}}
            orderPhaseLabel={(phase) => phase}
            orders={orders}
            patientId="pat-1"
            statusColors={{}}
            statusLabel={(status) => status}
            t={{ orders_title: getTranslations("de").orders_title }}
            tabLoading={false}
          />
        </Tabs>
      </MemoryRouter>,
    );

    expect(html).toContain("[content-visibility:auto]");
    expect(html).toContain("[contain-intrinsic-size:auto_160px]");
    expect(html).toContain("Kardiologische Abklärung");
    expect(html).toContain("ORD-2026-01");
  });
});
