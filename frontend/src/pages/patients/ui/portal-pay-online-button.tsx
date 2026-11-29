import { useState } from "react";
import { CreditCard, LoaderCircle } from "lucide-react";

import { MollieMark } from "@/components/mollie-mark";
import { Button } from "@/components/ui/button";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { startPortalMolliePayment } from "@/pages/patients/data/portal-api";
import type { PortalInvoiceItem } from "@/pages/patients/model/portal-shared";

/**
 * «Оплатить онлайн» through Mollie (owner 2026-11-28): leaves for Mollie's
 * checkout; Mollie brings the patient back to «Мои счета». Shown only when the
 * server says the invoice is payable online by this viewer.
 */
export function PortalPayOnlineButton({
  invoice,
  className,
  size = "sm",
}: {
  invoice: Pick<PortalInvoiceItem, "id" | "online_payment_available">;
  className?: string;
  size?: "sm" | "default";
}) {
  const { lang } = useLang();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  if (!invoice.online_payment_available) return null;

  async function pay() {
    if (busy) return;
    setBusy(true);
    setFailed(false);
    try {
      const started = await startPortalMolliePayment(invoice.id);
      window.location.assign(started.checkout_url);
    } catch {
      setBusy(false);
      setFailed(true);
    }
  }

  return (
    <span className="inline-flex flex-col items-start gap-1">
      <Button
        type="button"
        size={size}
        className={cn("gap-1.5", className)}
        disabled={busy}
        data-testid="portal-invoice-pay-online"
        onClick={(event) => {
          event.stopPropagation();
          void pay();
        }}
      >
        {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <CreditCard className="size-3.5" />}
        {lang === "de" ? "Online bezahlen" : "Оплатить онлайн"}
        <MollieMark className="h-4 bg-white px-1 text-[10px] text-black dark:bg-black dark:text-white" />
      </Button>
      {failed ? (
        <span role="alert" className="text-xs text-destructive">
          {lang === "de"
            ? "Online-Zahlung gerade nicht möglich. Bitte später erneut versuchen."
            : "Онлайн-оплата сейчас недоступна. Повторите позже."}
        </span>
      ) : null}
    </span>
  );
}
