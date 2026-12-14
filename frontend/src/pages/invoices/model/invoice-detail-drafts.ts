import { useCallback, useState, type SetStateAction } from "react";

import { appDateKey } from "@/lib/app-time-zone";
import { hasFormChanges } from "@/lib/form-changes";
import { moneyInputText } from "@/lib/money";

import { emptyCreditNoteSelection, type CreditNoteSelectionDraft } from "./credit-note";
import type { InvoiceCreditableLine } from "./types";

export type InvoicePaymentDraft = {
  requestId: string;
  amountGross: string;
  paymentMethod: string;
  paymentReference: string;
  receivedOn: string;
  note: string;
  payerName: string;
};

export type InvoiceCreditNoteDraft = {
  requestId: string;
  selection: CreditNoteSelectionDraft;
  reason: string;
  issuedOn: string;
  portalVisible: boolean;
};

export type InvoiceRefundDraft = {
  requestId: string;
  amountGross: string;
  paymentMethod: string;
  paymentReference: string;
  refundedOn: string;
  reason: string;
  note: string;
};

export type InvoicePrepaymentDraft = {
  invoiceId: string;
  amount: string;
};

export type DraftWithBaseline<T> = {
  draft: T;
  baseline: T;
};

export function isoToday(now = new Date()) {
  return appDateKey(now);
}

export function newPaymentDraft(balanceDue: unknown, today = isoToday()): InvoicePaymentDraft {
  const balance = Number(balanceDue ?? 0);
  return {
    requestId: crypto.randomUUID(),
    amountGross: Number.isFinite(balance) && balance > 0 ? moneyInputText(balance) : "",
    paymentMethod: "bank_transfer",
    paymentReference: "",
    receivedOn: today,
    note: "",
    payerName: "",
  };
}

export function newCreditNoteDraft(
  today = isoToday(),
  creditableLines?: readonly InvoiceCreditableLine[],
  limit: number | null = null,
): InvoiceCreditNoteDraft {
  return {
    requestId: crypto.randomUUID(),
    selection: emptyCreditNoteSelection(creditableLines, limit),
    reason: "",
    issuedOn: today,
    portalVisible: true,
  };
}

export function newRefundDraft(today = isoToday()): InvoiceRefundDraft {
  return {
    requestId: crypto.randomUUID(),
    amountGross: "",
    paymentMethod: "bank_transfer",
    paymentReference: "",
    refundedOn: today,
    reason: "",
    note: "",
  };
}

function withoutRequestId(value: object) {
  return Object.fromEntries(Object.entries(value).filter(([key]) => key !== "requestId"));
}

export function draftChanged<T extends object>({ draft, baseline }: DraftWithBaseline<T>) {
  return hasFormChanges(withoutRequestId(draft), withoutRequestId(baseline));
}

export type InvoiceDetailDraftState = {
  payment: DraftWithBaseline<InvoicePaymentDraft>;
  creditNote: DraftWithBaseline<InvoiceCreditNoteDraft>;
  refund: DraftWithBaseline<InvoiceRefundDraft>;
  prepayment: DraftWithBaseline<InvoicePrepaymentDraft>;
  reversalTexts: readonly string[];
  paymentCorrectionDirty: boolean;
  internalNoteDirty?: boolean;
};

export function invoiceDetailHasUnsavedInput(state: InvoiceDetailDraftState) {
  return (
    draftChanged(state.payment) ||
    draftChanged(state.creditNote) ||
    draftChanged(state.refund) ||
    draftChanged(state.prepayment) ||
    state.reversalTexts.some((text) => text !== "") ||
    state.paymentCorrectionDirty ||
    Boolean(state.internalNoteDirty)
  );
}

function resolve<T>(next: SetStateAction<T>, current: T): T {
  return typeof next === "function" ? (next as (previous: T) => T)(current) : next;
}

export function useDraftWithBaseline<T>(create: () => T) {
  const [state, setState] = useState<DraftWithBaseline<T>>(() => {
    const initial = create();
    return { draft: initial, baseline: initial };
  });
  const setDraft = useCallback((next: SetStateAction<T>) => {
    setState((current) => ({ ...current, draft: resolve(next, current.draft) }));
  }, []);
  const resetDraft = useCallback((next: SetStateAction<T>) => {
    setState((current) => {
      const value = resolve(next, current.draft);
      return { draft: value, baseline: value };
    });
  }, []);
  return [state, setDraft, resetDraft] as const;
}
