import { AdapterDayjs } from "@mui/x-date-pickers/AdapterDayjs";
import { LocalizationProvider } from "@mui/x-date-pickers/LocalizationProvider";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { OrderPrepaymentCard } from "./order-prepayment-card";
import { OrderPrepaymentFields } from "./order-prepayment-fields";

const order = { id: "order", prepayment_required: true, prepayment_amount: "87.40", prepayment_due_at: "2026-11-20T11:00:00Z" };

function render(status?: string) {
  return renderToStaticMarkup(
    <OrderPrepaymentCard
      order={{ ...order, process_gates: status ? { payment_tracking: { status } } : null }}
      canEdit={false}
      lang="ru"
      onSaved={() => undefined}
    />,
  );
}

describe("OrderPrepaymentCard", () => {
  it("says the prepayment is paid (QA 2026-11-01, U-7)", () => {
    expect(render("paid")).toContain("Оплачено");
    expect(render("partially_paid")).toContain("Частично оплачено");
  });

  it("adds no paid word while it is open", () => {
    expect(render("awaiting_payment")).not.toContain("order-prepayment-paid");
    expect(render()).not.toContain("order-prepayment-paid");
  });
});

describe("OrderPrepaymentFields", () => {
  it("shows no duplicate EUR suffix and respects non-EUR currencies", () => {
    const eurHtml = renderToStaticMarkup(
      <LocalizationProvider dateAdapter={AdapterDayjs}>
        <OrderPrepaymentFields
          value={{ prepayment_required: true, prepayment_amount: "1500", prepayment_due_at: null }}
          maxAmount={1000}
          lang="ru"
          onChange={() => undefined}
        />
      </LocalizationProvider>,
    );
    expect(eurHtml).toContain("1.000,00");
    expect(eurHtml).toContain("€)");
    expect(eurHtml).not.toContain("€ EUR");

    const usdHtml = renderToStaticMarkup(
      <LocalizationProvider dateAdapter={AdapterDayjs}>
        <OrderPrepaymentFields
          value={{ prepayment_required: true, prepayment_amount: "1500", prepayment_due_at: null }}
          maxAmount={1000}
          currency="USD"
          lang="de"
          onChange={() => undefined}
        />
      </LocalizationProvider>,
    );
    expect(usdHtml).toContain("Vorauszahlung, USD");
    expect(usdHtml).toContain("$)");
    expect(usdHtml).not.toContain("€");
  });
});
