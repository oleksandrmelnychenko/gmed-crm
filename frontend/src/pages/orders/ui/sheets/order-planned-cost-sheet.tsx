import { useRef, useState, type FormEvent } from "react";
import { Coins } from "lucide-react";
import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Banner,
  Field,
  inputClass as inputClassName,
  textareaClass as textareaClassName,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { updateOrderLeistungPlannedCost } from "../../data/order-api";
import { runWithFinally } from "../../model/async-task";
import {
  editPartnerCostAmounts,
  partnerCostAmountsError,
  partnerCostAmountsForSubmit,
  type PartnerCostAmounts,
} from "../../model/partner-cost-amounts";
import { OrderSheetSection } from "../shared/orders-primitives";

export type PlannedCostEditorTarget = {
  leistungId: string;
  serviceName: string;
  amounts: PartnerCostAmounts;
  reason: string;
  requestId: string;
};

export type OrderPlannedCostSheetProps = {
  orderId: string;
  target: PlannedCostEditorTarget;
  onClose: () => void;
  onSaved: () => void;
};

export function OrderPlannedCostSheet({
  orderId,
  target,
  onClose,
  onSaved,
}: OrderPlannedCostSheetProps) {
  const { t, lang } = useLang();
  const [amounts, setAmounts] = useState<PartnerCostAmounts>(() => target.amounts);
  const [reason, setReason] = useState(() => target.reason);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const saveInFlightRef = useRef(false);

  function handleEditAmount(field: "net" | "vat" | "gross", value: string) {
    setAmounts((current) => editPartnerCostAmounts(current, field, value));
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saveInFlightRef.current || saving) return;
    if (!orderId) return;

    const parsedAmounts = partnerCostAmountsForSubmit(amounts);
    if (!parsedAmounts) {
      setError(partnerCostAmountsError(lang));
      return;
    }
    if (!reason.trim()) {
      setError(
        lang === "de"
          ? "Bitte geben Sie einen Grund für die Änderung an."
          : "Укажите причину изменения.",
      );
      return;
    }

    saveInFlightRef.current = true;
    setSaving(true);
    setError(null);
    await runWithFinally(
      async () => {
        try {
          await updateOrderLeistungPlannedCost(orderId, target.leistungId, {
            request_id: target.requestId,
            amount_net: parsedAmounts.net.toFixed(2),
            amount_vat: parsedAmounts.vat.toFixed(2),
            amount_gross: parsedAmounts.gross.toFixed(2),
            reason: reason.trim(),
          });
          onClose();
          onSaved();
        } catch (err) {
          setError(err instanceof Error ? err.message : String(err));
        }
      },
      () => {
        saveInFlightRef.current = false;
        setSaving(false);
      },
    );
  }

  return (
    <Sheet
      requireChanges
      open
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !saving) {
          onClose();
        }
      }}
    >
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[min(92vw,30rem)] data-[side=right]:md:max-w-[30rem] data-[side=right]:lg:max-w-[30rem]"
      >
        <form onSubmit={handleSubmit} className="flex h-full min-h-0 flex-col">
          <AdminSheetScaffold
            icon={Coins}
            title={lang === "de" ? "Geplante Partnerkosten" : "Плановые затраты на партнёра"}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={lang === "de" ? "Änderung speichern" : "Сохранить изменение"}
                submittingLabel={lang === "de" ? "Wird gespeichert" : "Сохранение"}
                submitting={saving}
                submitDisabled={saving}
                onCancel={onClose}
              />
            }
            headerClassName="px-4 py-3"
            bodyClassName="min-h-0 space-y-3 px-4 py-3"
          >
            {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
            <OrderSheetSection icon={Coins} title={target.serviceName}>
              <div className="grid grid-cols-3 items-end gap-2">
                {(
                  [
                    ["net", t.orders_external_invoice_net],
                    ["vat", t.orders_external_invoice_vat],
                    ["gross", t.orders_external_invoice_gross],
                  ] as const
                ).map(([key, label]) => (
                  <Field key={key} htmlFor={`planned-partner-cost-${key}`} label={label}>
                    <div className="relative">
                      <Input
                        id={`planned-partner-cost-${key}`}
                        inputMode="decimal"
                        placeholder="0,00"
                        value={amounts[key]}
                        onChange={(event) => handleEditAmount(key, event.target.value)}
                        className={cn(inputClassName, "money pr-7 text-right")}
                      />
                      <span className="pointer-events-none absolute inset-y-0 right-3 flex items-center font-mono text-xs text-muted-foreground">
                        €
                      </span>
                    </div>
                  </Field>
                ))}
              </div>
              <Field
                htmlFor="planned-partner-cost-reason"
                label={lang === "de" ? "Grund der Änderung" : "Причина изменения"}
              >
                <textarea
                  id="planned-partner-cost-reason"
                  value={reason}
                  onChange={(event) => setReason(event.target.value)}
                  className={textareaClassName}
                />
              </Field>
            </OrderSheetSection>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
