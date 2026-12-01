import type { AnchorHTMLAttributes, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("@/components/staff-link", () => ({
  StaffLink: ({
    to,
    children,
    ...rest
  }: { to: string; children?: ReactNode } & AnchorHTMLAttributes<HTMLAnchorElement>) => (
    <a href={to} {...rest}>
      {children}
    </a>
  ),
}));

import { OrderConciergeServiceRow } from "./order-concierge-services";

function renderRow(
  overrides: Partial<Parameters<typeof OrderConciergeServiceRow>[0]["service"]> = {},
  lang: "ru" | "de" = "ru",
) {
  return renderToStaticMarkup(
    <ul>
      <OrderConciergeServiceRow
        lang={lang}
        service={{
          id: "svc-1",
          title: "Airport Transfer",
          status: "planned",
          order_id: "ord-1",
          starts_at: null,
          billing_status: "draft",
          assigned_concierge_name: "Anna Concierge",
          linked_task_id: "task-42",
          linked_task_status: "review",
          ...overrides,
        }}
      />
    </ul>,
  );
}

describe("OrderConciergeServiceRow", () => {
  it("renders assignee, «Бух» badge, and highlighted Work Center task link when in review", () => {
    const html = renderRow();
    expect(html).toContain("Airport Transfer");
    expect(html).toContain("Anna Concierge");
    expect(html).toContain("Бух");
    expect(html).not.toContain("Не бух");
    expect(html).toContain("На проверке");
    expect(html).toContain('href="/task-manager?task=task-42"');
  });

  it("renders «Не бух» for waived services and localized open/on_hold/review task statuses", () => {
    const ruWaived = renderRow({ billing_status: "waived", linked_task_status: "open" }, "ru");
    expect(ruWaived).toContain("Не бух");
    expect(ruWaived).toContain("К выполнению");

    const ruHold = renderRow({ linked_task_status: "on_hold" }, "ru");
    expect(ruHold).toContain("На паузе");

    const deWaived = renderRow({ billing_status: "waived", linked_task_status: "review" }, "de");
    expect(deWaived).toContain("Ohne Abr.");
    expect(deWaived).toContain("Zur Prüfung");
  });
});
