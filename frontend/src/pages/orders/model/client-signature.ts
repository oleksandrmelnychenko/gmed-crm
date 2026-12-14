import { ApiRequestError } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { uiText } from "@/lib/i18n";
import { formatMoneyLabel } from "@/lib/money";

import type { OrderClientSignature } from "./types";

export const SIGNED_TERMS_CHANGE = "order_signed_terms_change";

export function isSignedTermsChange(error: unknown): error is ApiRequestError {
  return error instanceof ApiRequestError && error.status === 409 && error.code === SIGNED_TERMS_CHANGE;
}

export class SignedTermsChangeCancelled extends Error {
  constructor() {
    super(uiText("orders_signed_terms_change_cancelled"));
    this.name = "SignedTermsChangeCancelled";
  }
}

export type SignedTermsChoice = "cancel" | "keep_signature" | "reset_signature";

export function keepsSignatureOnServiceAdd(phase: string | null | undefined): boolean {
  return phase === "execution" || phase === "closure";
}

export async function withSignedTermsChoice<T>(
  attempt: (mode: "initial" | "keep_signature" | "reset_signature") => Promise<T>,
  choose: (refusal: ApiRequestError) => SignedTermsChoice | Promise<SignedTermsChoice>,
): Promise<T> {
  try {
    return await attempt("initial");
  } catch (error) {
    if (!isSignedTermsChange(error)) throw error;
    const choice = await choose(error);
    if (choice === "cancel") throw new SignedTermsChangeCancelled();
    return attempt(choice);
  }
}

export function signedTermsBudgetBufferNote(
  refusal: ApiRequestError,
  lang: string,
  bufferPercent = 20,
): string | null {
  const body = (refusal.body ?? {}) as Record<string, unknown>;
  const ownTotals = body.signed_own_total != null || body.new_own_total != null;
  const amount = (key: string) =>
    body[key] == null ? Number.NaN : Number(String(body[key]).replace(",", "."));
  const signed = amount(ownTotals ? "signed_own_total" : "signed_total");
  const next = amount(ownTotals ? "new_own_total" : "new_total");
  if (!Number.isFinite(signed) || !Number.isFinite(next) || signed <= 0) return null;
  const pct = ((next - signed) / signed) * 100;
  const formattedPct = `${pct >= 0 ? "+" : ""}${pct.toFixed(1).replace(".", ",")} %`;
  const de = lang === "de";
  if (pct <= bufferPercent) {
    return de
      ? `Abweichung ${formattedPct} (innerhalb des Budgetpuffers von +${bufferPercent} %). Sie können die Leistung im Ablauf hinzufügen, ohne die Unterschrift zurückzusetzen.`
      : `Отклонение ${formattedPct} (в пределах буфера бюджета +${bufferPercent} %). Можно добавить услугу в работе без сброса подписи.`;
  }
  return de
    ? `Abweichung ${formattedPct} (über dem Budgetpuffer von +${bufferPercent} %). Ohne Neuunterschrift erfolgt die Leistung auf eigenes Risiko — kurz mit dem Patienten abstimmen.`
    : `Отклонение ${formattedPct} (свыше буфера бюджета +${bufferPercent} %). Без переподписания услуга добавляется под ответственность координатора — согласуйте кратко с пациентом.`;
}

export async function withSignedTermsConfirmation<T>(
  attempt: (confirmSignatureReset: boolean) => Promise<T>,
  confirmChange: (refusal: ApiRequestError) => boolean | Promise<boolean>,
): Promise<T> {
  try {
    return await attempt(false);
  } catch (error) {
    if (!isSignedTermsChange(error)) throw error;
    if (!(await confirmChange(error))) throw new SignedTermsChangeCancelled();
    return attempt(true);
  }
}

export function signedTermsChangeConfirmText(refusal: ApiRequestError, newTotal: number | null): string {
  const body = (refusal.body ?? {}) as Record<string, unknown>;
  const label = (value: unknown) => (typeof value === "string" && value ? value : "—");
  const signedTotal = label(body.signed_total_label);
  const shownTotal = newTotal != null && Number.isFinite(newTotal) && newTotal > 0
    ? formatMoneyLabel(newTotal, "EUR")
    : label(body.new_total_label);
  const changes = signedTermsChanges(body, label);
  if (changes && signedTotal === shownTotal) {
    return uiText("api_orders_signed_terms_change_same_total", undefined, {
      signed_total_label: signedTotal,
      changes,
    });
  }
  const text = uiText("api_orders_signed_terms_change", undefined, {
    signed_total_label: signedTotal,
    new_total_label: shownTotal,
  });
  return changes
    ? `${uiText("orders_signed_terms_changes_line", undefined, { changes })} ${text}`
    : text;
}

function signedTermsChanges(body: Record<string, unknown>, label: (value: unknown) => string): string {
  const changed = Array.isArray(body.changed_terms) ? body.changed_terms : [];
  return changed
    .map((term) => {
      switch (term) {
        case "prepayment":
          return uiText("orders_signed_terms_changed_prepayment", undefined, {
            from: label(body.signed_prepayment_label),
            to: label(body.new_prepayment_label),
          });
        case "services": return uiText("orders_signed_terms_changed_services");
        case "period": return uiText("orders_signed_terms_changed_period");
        case "purpose": return uiText("orders_signed_terms_changed_purpose");
        case "contract": return uiText("orders_signed_terms_changed_contract");
        default: return "";
      }
    })
    .filter(Boolean)
    .join(", ");
}

export function documentMatchesOrderTerms(
  documentCreatedAt: string | null | undefined,
  termsChangedAt: string | null | undefined,
): boolean {
  if (!termsChangedAt) return true;
  if (!documentCreatedAt) return false;
  const created = Date.parse(documentCreatedAt);
  const changed = Date.parse(termsChangedAt);
  if (!Number.isFinite(created) || !Number.isFinite(changed)) return true;
  return created >= changed;
}

function sameAmount(left: unknown, right: unknown): boolean {
  const a = Number(String(left ?? "").replace(",", "."));
  const b = Number(String(right ?? "").replace(",", "."));
  return Number.isFinite(a) && Number.isFinite(b) && Math.round(a * 100) === Math.round(b * 100);
}

export function clientSignatureNote(
  signature: OrderClientSignature | null | undefined,
  signedPatient: boolean,
  currentTotal: unknown,
  currency: string | null | undefined,
  deliveredTotal: unknown,
): { tone: "warning" | "info"; text: string } | null {
  if (!signature?.signed_total) return null;
  const signedTotal = formatMoneyLabel(signature.signed_total, currency);
  const signedAt = signature.signed_at ? formatAppDate(signature.signed_at) : "—";
  if (!signedPatient && signature.changes_await_signature) {
    return {
      tone: "warning",
      text: uiText("orders_client_signature_changes_await", undefined, {
        signed_total: signedTotal,
        signed_at: signedAt,
      }),
    };
  }
  if (signedPatient && currentTotal != null && !sameAmount(signature.signed_total, currentTotal)) {
    return {
      tone: "info",
      text: uiText("orders_client_signature_signed_total_actuals", undefined, {
        signed_total: signedTotal,
        current_total: formatMoneyLabel(currentTotal, currency),
        delivered_total: formatMoneyLabel(deliveredTotal ?? 0, currency),
      }),
    };
  }
  return null;
}
