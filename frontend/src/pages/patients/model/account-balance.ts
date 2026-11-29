export type PatientBalanceSide = "debit" | "credit" | "settled" | "reconciliation_required";

type PatientBalanceSummary = {
  closing_balance: string | null;
  /** The calculated balance while a reconciliation is open (staff only, QA 2026-10-31). */
  provisional_balance?: string | null;
  /** Patient-own settlement balance excluding third-party invoices, advances, and credits. */
  patient_own_balance?: string | null;
  patient_own_provisional_balance?: string | null;
  balance_side: "debit" | "credit" | "settled" | "reconciliation_required";
};

type CreditSummary = {
  closing_balance: string | null;
  patient_own_balance?: string | null;
  available_prepayment?: string | null;
  patient_own_available_prepayment?: string | null;
  third_party_open_due?: string | null;
};

function parseOptionalNumber(raw: unknown): number | null {
  if (typeof raw !== "string" || raw.trim() === "") return null;
  const parsed = Number(raw);
  return Number.isFinite(parsed) ? parsed : null;
}

function parseThirdPartyDue(summary: unknown): number {
  if (typeof summary !== "object" || summary == null) return 0;
  const parsed = parseOptionalNumber((summary as { third_party_open_due?: unknown }).third_party_open_due);
  return parsed != null ? Math.max(0, parsed) : 0;
}

function ownAvailablePrepayment(summary: CreditSummary): number {
  const own = parseOptionalNumber(summary.patient_own_available_prepayment);
  if (own != null) return Math.max(0, own);
  const raw = Number(summary.available_prepayment ?? 0);
  return Number.isFinite(raw) ? Math.max(0, raw) : 0;
}

function ownSignedBalance(summary: CreditSummary): number | null {
  const explicitOwn = parseOptionalNumber(summary.patient_own_balance);
  if (explicitOwn != null) {
    return Math.round(explicitOwn * 100) / 100;
  }
  if (summary.closing_balance == null || summary.closing_balance.trim() === "") return null;
  const ledgerAmount = Number(summary.closing_balance);
  if (!Number.isFinite(ledgerAmount)) return null;
  const thirdPartyDue = parseThirdPartyDue(summary);
  return Math.round((ledgerAmount - thirdPartyDue) * 100) / 100;
}

/**
 * A paid advance is on the credit side until a final invoice bills the
 * services: it is no overpayment next to «still to pay» (QA 2026-11-01, R4-5).
 * Compare against the patient's own signed balance (excluding third-party debt)
 * so third-party open dues never misclassify overpayment as prepayment.
 */
function creditIsPaidAdvance(summary: CreditSummary) {
  const advance = ownAvailablePrepayment(summary);
  const signedAmount = ownSignedBalance(summary);
  if (!(advance > 0) || signedAmount == null || !(signedAmount < 0)) return false;
  return advance >= Math.abs(signedAmount);
}

/** The word beside a credit balance in the portal. */
export function portalCreditSideLabel(summary: CreditSummary, lang: string) {
  if (creditIsPaidAdvance(summary)) {
    return lang === "de" ? "Vorauszahlung" : "предоплата";
  }
  return lang === "de" ? "Guthaben" : "переплата";
}

/** The same word in the staff card's header (QA 2026-11-01, X2 bug 6). */
export function staffCreditSideLabel(
  summary: CreditSummary | null | undefined,
  lang: string,
  balance?: PatientBalancePresentation | null,
) {
  if (balance?.creditKind === "overpayment") {
    return lang === "de" ? "Guthaben" : "Переплата";
  }
  if (summary && creditIsPaidAdvance(summary)) {
    return lang === "de" ? "Vorauszahlung" : "Предоплата";
  }
  return lang === "de" ? "Guthaben" : "Переплата";
}

/**
 * The staff header shows a paid advance not yet set off on its own
 * («Предоплата (не зачтена)»), so a credit above it counts as «Переплата»
 * only with the advance taken out: 1.027,33 credit with a 1.000,00 advance is
 * 27,33 overpaid (QA 2026-11-15, A-3). A credit the advance covers in full
 * stays as it was (labelled «Предоплата»).
 */
export function staffBalanceWithoutUnappliedAdvance(
  balance: PatientBalancePresentation | null,
  summary: CreditSummary | null | undefined,
): PatientBalancePresentation | null {
  if (!balance || !summary || balance.side !== "credit" || balance.amount == null) return balance;
  const advance = ownAvailablePrepayment(summary);
  if (!(advance > 0) || advance >= balance.amount) return balance;
  return {
    ...balance,
    amount: Math.round((balance.amount - advance) * 100) / 100,
    creditKind: "overpayment",
  };
}

/**
 * The patients list balance from the card header's statement summary (QA
 * verify2 B-3): the same figure and the same credit word as the header.
 * `null` when the row carries no summary (no invoices: the plain list value).
 */
export function patientListBalance(
  summary: (CreditSummary & { balance_side?: string }) | null | undefined,
  lang: string,
): { amount: number; side: PatientBalanceSide; creditLabel: string | null } | null {
  if (!summary) return null;
  const balance = staffBalanceWithoutUnappliedAdvance(resolvePatientBalancePresentation(summary), summary);
  if (!balance) return null;
  if (balance.needsReconciliation) {
    return { amount: balance.signedAmount ?? 0, side: "reconciliation_required", creditLabel: null };
  }
  const amount = balance.amount ?? 0;
  return {
    amount: balance.side === "credit" ? -amount : amount,
    side: balance.side,
    creditLabel: balance.side === "credit" ? staffCreditSideLabel(summary, lang, balance) : null,
  };
}

export type PatientBalancePresentation = {
  amount: number | null;
  /** With the reconciliation still open: the calculated balance with its sign. */
  signedAmount?: number | null;
  side: PatientBalanceSide;
  needsReconciliation: boolean;
  /** Open on invoices a third party pays: shown beside, not in, the balance. */
  thirdPartyDue?: number;
  /** Explicit classification after stripping unapplied advance from credit. */
  creditKind?: "overpayment";
};

export function resolvePatientBalancePresentation(
  summary: unknown,
): PatientBalancePresentation | null {
  if (typeof summary !== "object" || summary == null || Array.isArray(summary)) {
    return null;
  }

  const {
    closing_balance: rawBalance,
    provisional_balance: provisional,
    patient_own_balance: explicitOwnBalance,
    patient_own_provisional_balance: explicitOwnProvisional,
    balance_side: balanceSide,
  } = summary as Partial<PatientBalanceSummary>;
  if (
    (rawBalance !== null && typeof rawBalance !== "string") ||
    !["debit", "credit", "settled", "reconciliation_required"].includes(balanceSide ?? "")
  ) {
    return null;
  }

  const thirdPartyDue = parseThirdPartyDue(summary);
  const needsReconciliation =
    rawBalance == null || balanceSide === "reconciliation_required";
  if (needsReconciliation) {
    const explicitProvisional = parseOptionalNumber(explicitOwnProvisional);
    const provisionalAmount = parseOptionalNumber(provisional);
    const signedProvisional =
      explicitProvisional != null
        ? Math.round(explicitProvisional * 100) / 100
        : provisionalAmount != null
          ? Math.round((provisionalAmount - thirdPartyDue) * 100) / 100
          : null;
    return {
      amount: signedProvisional != null ? Math.abs(signedProvisional) : null,
      ...(signedProvisional != null ? { signedAmount: signedProvisional } : {}),
      side: "reconciliation_required",
      needsReconciliation: true,
      ...(thirdPartyDue > 0 ? { thirdPartyDue } : {}),
    };
  }

  const explicitOwn = parseOptionalNumber(explicitOwnBalance);
  let signedAmount: number;
  if (explicitOwn != null) {
    signedAmount = Math.round(explicitOwn * 100) / 100;
  } else {
    if (rawBalance.trim() === "") return null;
    const ledgerAmount = Number(rawBalance);
    if (!Number.isFinite(ledgerAmount)) return null;
    // A third party's open invoice is not the patient's own debt (owner
    // 2026-11-12 #7, QA 2026-11-13 F-x6): the header leaves it out and names it.
    signedAmount = Math.round((ledgerAmount - thirdPartyDue) * 100) / 100;
  }

  return {
    amount: Math.abs(signedAmount),
    side: signedAmount > 0 ? "debit" : signedAmount < 0 ? "credit" : "settled",
    needsReconciliation,
    ...(thirdPartyDue > 0 ? { thirdPartyDue } : {}),
  };
}
