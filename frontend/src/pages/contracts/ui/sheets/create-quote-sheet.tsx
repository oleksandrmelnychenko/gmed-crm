import type { FormEvent, SetStateAction } from "react";
import { ClipboardCheck, FilePlus2, StickyNote } from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { inputClass as shellInputClassName, tokens } from "@/components/ui-shell";
import type { useLang } from "@/lib/i18n";
import { INTERNAL_NOTE_MAX_LENGTH } from "@/lib/internal-note";
import { cn } from "@/lib/utils";

import { formatCurrency, orderOptionLabel } from "../../model/contracts-model";
import {
  selectClassName,
  textareaClassName,
  type ContractsPageText,
} from "../../model/contracts-page-helpers";
import type { OrderOption, QuoteFormState } from "../../model/types";
import { Field } from "../shared/contracts-primitives";

export function CreateQuoteSheet({
  open,
  form,
  busy,
  error,
  optionsLoading,
  filteredOrderOptions,
  selectedCreateOrder,
  lang,
  t,
  text,
  onFormChange,
  onOpenChange,
  onSubmit,
}: {
  open: boolean;
  form: QuoteFormState;
  busy: boolean;
  error: string | null;
  optionsLoading: boolean;
  filteredOrderOptions: OrderOption[];
  selectedCreateOrder: OrderOption | null;
  lang: "de" | "ru";
  t: ReturnType<typeof useLang>["t"];
  text: ContractsPageText;
  onFormChange: (nextValue: SetStateAction<QuoteFormState>) => void;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <form className="flex h-full flex-col" onSubmit={onSubmit}>
          <AdminSheetScaffold
            icon={FilePlus2}
            title={text.newQuote}
            description={text.createQuoteDescription}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                error={error}
                submitLabel={text.createQuote}
                submitting={busy}
                submitDisabled={!form.orderId}
                onCancel={() => onOpenChange(false)}
              />
            }
          >
            <div className="space-y-4 rounded-xl">
              <section className="rounded-lg border border-border/70 bg-card p-5">
                <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ClipboardCheck}>{text.quoteOrderSection}</SectionHeading></h2>
                <div className="mt-5 grid gap-4 sm:grid-cols-2">
                  <Field label={lang === "de" ? "Auftrag" : "Заказ"} className="sm:col-span-2">
                    <NativeComboboxSelect
                      aria-label={lang === "de" ? "Auftrag" : "Заказ"}
                      value={form.orderId || "__empty__"}
                      onChange={(event) =>
                        onFormChange((current) => ({
                          ...current,
                          orderId:
                            event.target.value && event.target.value !== "__empty__"
                              ? event.target.value
                              : "",
                        }))
                      }
                      disabled={optionsLoading}
                      className={selectClassName}
                    >
                      <option value="__empty__">
                        {optionsLoading ? text.loadingOrders : text.selectOrder}
                      </option>
                      {filteredOrderOptions.map((order) => (
                        <option key={order.id} value={order.id}>
                          {orderOptionLabel(order)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field label={lang === "de" ? "Auftragsnummer · Patient · Summe" : "Номер заказа · пациент · сумма"}>
                    <Input
                      readOnly
                      className={cn(shellInputClassName, !selectedCreateOrder && "text-muted-foreground")}
                      value={
                        selectedCreateOrder
                          ? `${selectedCreateOrder.order_number} - ${selectedCreateOrder.patient_pid} - ${formatCurrency(selectedCreateOrder.total_estimated, selectedCreateOrder.currency)}`
                          : text.chooseOrder
                      }
                    />
                  </Field>
                  <Field label={t.providers_service_valid_to}>
                    <Input
                      type="date"
                      className={shellInputClassName}
                      value={form.validUntil}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, validUntil: event.target.value }))
                      }
                    />
                  </Field>
                </div>
              </section>

              <section className="rounded-lg border border-border/70 bg-card p-5">
                <h2 className={tokens.text.sectionTitle}><SectionHeading icon={StickyNote}>{text.quoteNotesSection}</SectionHeading></h2>
                <div className="mt-5">
                  <Field label={t.finance_quote_printed_notes}>
                    <textarea
                      className={textareaClassName}
                      value={form.notes}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, notes: event.target.value }))
                      }
                      placeholder={t.patients_notes}
                    />
                  </Field>
                </div>
                <div className="mt-5">
                  <Field label={t.finance_internal_note}>
                    <textarea
                      className={textareaClassName}
                      value={form.internalNote}
                      maxLength={INTERNAL_NOTE_MAX_LENGTH}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, internalNote: event.target.value }))
                      }
                    />
                  </Field>
                </div>
              </section>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
