import { ReceiptText, Route, Landmark } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import {
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/record-workspace/primitives/design-tokens";
import { cn } from "@/lib/utils";
import { ApiRequestError } from "@/lib/api";
import { EmailDomainWarning, emailDomainWarningText } from "@/components/email-domain-warning";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { isKnownNoMailEmail } from "@/lib/email-domain-check";
import { mergeSavedDraft, queuedDraftFields, scopedDraftPatch } from "./lead-request-autosave";

import {
  fetchMyLeadRequest,
  saveLeadBilling,
  saveLeadBillingExtras,
  type LeadRequest,
  type LeadRequestBilling,
  type PaymentRouteBy,
} from "./lead-request-api";
import {
  BILLING_EXTRAS_FIELDS,
  PAYMENT_METHODS,
  isRemovedPaymentMethod,
  VIA_THIRD_PARTY_KINDS,
  billingExtrasPatch,
  billingExtrasValue,
  draftFromBillingExtras,
  type BillingExtrasDraft,
  type BillingExtrasField,
  asksAccount,
  asksBillingField,
  asksPaymentRoute,
  billingPatch,
  billingValue,
  changedOnServer,
  clearedOwnRoute,
  draftFromBilling,
  hasPaymentRoute,
  ownRouteToRestore,
  invoiceTargets,
  requiresBillingField,
  stillRejectedBilling,
  withInvoiceTo,
  withPaymentMethod,
  withRejectedBilling,
  withViaThirdParty,
  type BillingContext,
  type BillingDraft,
  type BillingField,
  type RejectedBilling,
} from "./lead-request-billing-model";
import type { SaveState } from "./lead-request-model";
import { CabinetSection as Section, LabeledField, RequiredMark, YesNoSelect, errorBody, useAutosave, runDraftSave, type RequestQueue } from "./lead-request-parts";
import { invoiceToLabel, type LeadRequestText } from "./lead-request-text";
import { serverDraftChanges, useServerConflicts } from "./lead-request-server-sync";

// Invoice recipient and payment route (owner spec "Patientenformular",
// sections 7 and 8; contract phase 2). Both are one record on the server,
// the payer declaration, next to "who pays": that answer may clear section 8
// or decide who answers it at all, so the form follows the request object.

/** The two sections as typed, with what the server refused. */
type BillingForm = {
  draft: BillingDraft;
  /** Who answers section 8, and whether "to the payer" is an answer. */
  context: BillingContext;
  set: <Field extends BillingField>(field: Field, value: BillingDraft[Field]) => void;
  update: (change: (draft: BillingDraft) => BillingDraft) => void;
  errorFor: (field: BillingField) => string | undefined;
};

type RefusedValues = { values: RejectedBilling; codes: Partial<Record<BillingField, string>> };

/**
 * Per lead, for this page: the patient side's own section 8 the server
 * cleared when another payer was named (QA 2026-10-11 A-08a). Module state,
 * so it survives the step's sections being mounted anew.
 */
const OWN_ROUTE_SET_ASIDE = new Map<string, { routeBy: PaymentRouteBy; route: Partial<BillingDraft> }>();

/**
 * Autosave of the two sections, like the statements for the identification:
 * only what changed, after the draft has rested; a refused value stays out
 * until it is changed and does not hold back the other fields. When the
 * server says the payer answers section 8 (409), the section is hidden and
 * the request is loaded afresh. Another save — "who pays" — may change the
 * sections on the server: the draft takes those fields over.
 */
// The client-side refusal of an address whose domain receives no mail.
const EMAIL_DOMAIN_NO_MAIL = "email_domain_no_mail";

function useBillingForm({
  request,
  billing,
  text,
  lang,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  billing: LeadRequestBilling;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}): BillingForm {
  const [draft, setDraft] = useState<BillingDraft>(() => draftFromBilling(billing));
  const savedRef = useRef<BillingDraft>(draftFromBilling(billing));
  const queuedDraftRef = useRef(savedRef.current);
  const refusedRef = useRef<RefusedValues>({ values: {}, codes: {} });
  const failedRef = useRef(false);
  const [refused, setRefused] = useState<RefusedValues>(refusedRef.current);
  // The server refused section 8 as the payer's: it stays hidden until the request object says otherwise.
  const [routeRefused, setRouteRefused] = useState(false);
  const routeBy: PaymentRouteBy = routeRefused && billing.payment_route_by !== "payer" ? "payer" : billing.payment_route_by;
  const routeByRef = useRef(routeBy);
  routeByRef.current = routeBy;

  // What "who pays" changed on the server (section 8 cleared, "to the payer"
  // taken back) replaces the draft's values; the fields being typed stay.
  // Section 8 the server cleared because another payer was named is kept
  // aside and given back when the patient side pays again (QA 2026-10-11
  // A-08a: re-ticking "the recipient is the payer" wiped the payment method).
  const lastRouteByRef = useRef<PaymentRouteBy>(billing.payment_route_by);
  // The other parent changed a field that is being typed in (owner 2026-10-23): the draft stays, the field says so.
  const draftNowRef = useRef(draft);
  draftNowRef.current = draft;
  const reportConflicts = useServerConflicts(draft, (field) => `lead-request-${field}`);
  useEffect(() => {
    setRouteRefused(false);
    const incoming = draftFromBilling(billing);
    const changed = changedOnServer(savedRef.current, incoming);
    if (changed.length > 0) {
      const baseline = savedRef.current;
      reportConflicts(serverDraftChanges(baseline, incoming, draftNowRef.current).conflicts);
      const cleared = clearedOwnRoute(savedRef.current, lastRouteByRef.current, incoming);
      if (cleared) OWN_ROUTE_SET_ASIDE.set(request.lead_id, { routeBy: lastRouteByRef.current, route: cleared });
      savedRef.current = incoming;
      queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, baseline, incoming, baseline, changed);
      setDraft((current) => mergeSavedDraft(current, baseline, incoming, baseline, changed));
    }
    lastRouteByRef.current = billing.payment_route_by;
    const kept = OWN_ROUTE_SET_ASIDE.get(request.lead_id);
    if (kept && hasPaymentRoute(incoming)) {
      // Answered anew: nothing to give back any more.
      OWN_ROUTE_SET_ASIDE.delete(request.lead_id);
      return;
    }
    const restore = ownRouteToRestore(kept, billing.payment_route_by, incoming);
    if (!restore) return;
    OWN_ROUTE_SET_ASIDE.delete(request.lead_id);
    // The autosave sends it as the patient's answer again.
    setDraft((current) => ({ ...current, ...restore }));
  }, [billing, request.lead_id, reportConflicts]);

  const save = useCallback(
    (snapshot: BillingDraft) => {
      const fields = queuedDraftFields(billingPatch(savedRef.current, snapshot, routeByRef.current), billingPatch(queuedDraftRef.current, snapshot, routeByRef.current));
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        let saved = false;
        let failed = false;
        let routeTold = false;
        let rejected = stillRejectedBilling(refusedRef.current.values, snapshot);
        const codes = { ...refusedRef.current.codes };
        // Each round either saves or sets one more refused field aside.
        for (;;) {
          const patch = scopedDraftPatch(billingPatch(savedRef.current, snapshot, routeByRef.current, rejected), fields);
          if (Object.keys(patch).length === 0) break;
          // An address the server would refuse is set aside here, like a refusal of the server.
          const typedEmail = (patch as Record<string, unknown>).invoice_email;
          const emailRefused = typeof typedEmail === "string" && typedEmail.trim() && !isValidEmailAddress(typedEmail)
            ? withRejectedBilling(rejected, "invoice_email", snapshot)
            : null;
          if (emailRefused && rejected.invoice_email === undefined) {
            rejected = emailRefused;
            codes.invoice_email = "email_invalid";
            continue;
          }
          // So is one whose domain is known to receive no mail (the server refuses it too).
          if (typeof typedEmail === "string" && isKnownNoMailEmail(typedEmail) && rejected.invoice_email === undefined) {
            rejected = withRejectedBilling(rejected, "invoice_email", snapshot) ?? rejected;
            codes.invoice_email = EMAIL_DOMAIN_NO_MAIL;
            continue;
          }
          onSaveState("saving");
          try {
            const baseline = savedRef.current;
            const next = await saveLeadBilling(request.lead_id, patch);
            if (next.billing) {
              const fresh = draftFromBilling(next.billing);
              savedRef.current = fresh;
              queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, snapshot, fresh, baseline, Object.keys(patch), fields);
              setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, Object.keys(patch), fields));
            }
            saved = true;
            onChange(next);
            break;
          } catch (cause) {
            const body = errorBody(cause);
            if (body?.code === "payment_route_by_payer" && !routeTold) {
              // The payer answers section 8 now: it goes, and the request is
              // loaded afresh; section 7 is saved in the next round.
              routeTold = true;
              routeByRef.current = "payer";
              setRouteRefused(true);
              try {
                const fresh = await fetchMyLeadRequest(request.lead_id);
                if (fresh) onChange(fresh);
              } catch {
                // The next load of the page shows the state; nothing else to do here.
              }
              continue;
            }
            const field = typeof body?.field === "string" ? body.field : "";
            const next = cause instanceof ApiRequestError && cause.status === 422 && field in patch ? withRejectedBilling(rejected, field, snapshot) : null;
            if (!next) {
              failed = true;
              break;
            }
            rejected = next;
            codes[field as BillingField] = typeof body?.code === "string" ? body.code : "";
          }
        }
        refusedRef.current = { values: rejected, codes };
        setRefused(refusedRef.current);
        const wasFailed = failedRef.current;
        failedRef.current = failed || Object.keys(rejected).length > 0;
        if (failedRef.current) onSaveState("error");
        // After the payer took section 8 over, the page shows the server's state: nothing is pending.
        else if (saved || wasFailed || routeTold) onSaveState("saved");
        return !failedRef.current;
      });
    },
    [billing.payer_declared, billing.payment_route_by, enqueue, onChange, onSaveState, request.lead_id],
  );

  useAutosave(draft, save);

  return {
    draft,
    context: { routeBy, payerDeclared: billing.payer_declared },
    set: (field, value) => setDraft((current) => ({ ...current, [field]: value })),
    update: (change) => setDraft(change),
    errorFor: (field) => {
      // The message belongs to the refused value: it goes as soon as the patient changes it.
      const value = refused.values[field];
      if (value === undefined || value !== billingValue(field, draft)) return undefined;
      if (refused.codes[field] === EMAIL_DOMAIN_NO_MAIL) return emailDomainWarningText(draft.invoice_email, lang);
      return refused.codes[field] === "email_invalid" ? text.invalidEmail : text.invalidField;
    },
  };
}

/**
 * The sections "invoice recipient" (`part="invoice"`, step "Versicherung &
 * Rechnung") and "payment route" (`part="route"`, follow-up block C, trigger
 * flow 2026-10-07). Section 8 is asked of the patient or the paying parent;
 * when the payer answers it, a note says so.
 */
export function BillingSections({
  request,
  billing,
  text,
  lang,
  enqueue,
  onChange,
  onSaveState,
  part,
  bare = false,
}: {
  request: LeadRequest;
  billing: LeadRequestBilling;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
  /**
   * `invoice`: section 7 as an older server asks it; `method`: only how the
   * patient side will pay (step 3 since 2026-10-11, after who pays);
   * `route`: section 8 (follow-up block C).
   */
  part: "invoice" | "method" | "route";
  /** Without the own heading: follow-up block C has the same title (QA 2026-10-10). */
  bare?: boolean;
}) {
  const guardian = request.access_kind === "guardian";
  const form = useBillingForm({ request, billing, text, lang, enqueue, onChange, onSaveState });
  // The other parent pays and answers section 8 in the own access (owner 2026-10-23).
  const routeNote = guardian && request.payer?.payer_kind === "representative" ? text.paymentRouteByOtherParent : text.paymentRouteByPayer;
  const { draft, context } = form;
  // The name of the person who pays is offered as account holder once, while the field is empty.
  const offeredRef = useRef(false);

  const asks = (field: BillingField) => asksBillingField(field, draft, context);
  const required = (field: BillingField) => requiresBillingField(field, draft, context);
  const fieldId = (field: BillingField) => `lead-request-${field}`;
  const control = (field: BillingField, describedBy?: string) => {
    const invalid = Boolean(form.errorFor(field));
    const ids = [describedBy, invalid ? `${fieldId(field)}-error` : ""].filter(Boolean).join(" ");
    return {
      id: fieldId(field),
      "aria-invalid": invalid || undefined,
      "aria-describedby": ids || undefined,
    };
  };
  const labeled = (field: BillingField, className?: string) => ({
    id: fieldId(field),
    label: text.billingFields[field],
    error: form.errorFor(field),
    required: required(field),
    className,
  });
  const textInput = (field: BillingField, maxLength: number, type: "text" | "email" = "text", describedBy?: string) => (
    <Input
      {...control(field, describedBy)}
      className={inputClass}
      type={type}
      autoComplete="off"
      maxLength={maxLength}
      value={draft[field]}
      onChange={(event) => form.set(field, event.target.value)}
    />
  );
  const countrySelect = (field: "invoice_country" | "account_country") => (
    <CountrySelect
      value={draft[field] || null}
      lang={lang}
      className={selectClass}
      aria-label={text.billingFields[field]}
      onChange={(code) => form.set(field, code ?? "")}
    />
  );

  const invoiceToError = form.errorFor("invoice_to");
  const accountAsked = asksAccount(draft.payment_method);

  const paymentMethodField = (
    <LabeledField {...labeled("payment_method")}>
      <NativeComboboxSelect
        {...control("payment_method")}
        className={selectClass}
        value={draft.payment_method}
        // A method no longer offered (cryptocurrency, "other") keeps its label until it is changed.
        missingValueLabel={isRemovedPaymentMethod(draft.payment_method) ? text.paymentMethodOptions[draft.payment_method] : undefined}
        onChange={(event) => {
          const method = event.target.value;
          // The account holder is offered only where the account is asked (block C):
          // the bare method of the base form stores no account data (QA 2026-10-10).
          const suggestion = offeredRef.current || part !== "route" ? null : billing.account_holder_suggestion;
          if (suggestion?.trim() && asksAccount(method) && !draft.account_holder.trim()) offeredRef.current = true;
          form.update((current) => withPaymentMethod(current, method, suggestion));
        }}
      >
        <option value="">{text.choose}</option>
        {PAYMENT_METHODS.map((method) => (
          <option key={method} value={method}>
            {text.paymentMethodOptions[method]}
          </option>
        ))}
      </NativeComboboxSelect>
    </LabeledField>
  );

  return (
    <>
      {part === "invoice" ? (
      <Section icon={ReceiptText} title={text.sectionBilling}>
        <div className="space-y-3" data-testid="lead-request-billing">
          <div
            role="radiogroup"
            aria-labelledby="lead-request-invoice_to-label"
            aria-invalid={Boolean(invoiceToError) || undefined}
            aria-describedby={invoiceToError ? "lead-request-invoice_to-error" : undefined}
            className="space-y-1.5"
            data-testid="lead-request-invoice-to"
          >
            <p id="lead-request-invoice_to-label" className="block font-mono text-xs font-medium leading-5 text-foreground/75">
              {text.billingFields.invoice_to}
              <RequiredMark />
            </p>
            {/* Sentence options stack on phones and share the row when there is room. */}
            <div className="grid gap-2 sm:grid-cols-2">
              {invoiceTargets(context).map((target) => {
                const checked = draft.invoice_to === target;
                return (
                  <label
                    key={target}
                    className={cn(
                      "flex min-h-11 cursor-pointer items-start gap-2.5 rounded-lg border px-3 py-2.5 text-sm leading-5 transition-colors focus-within:ring-2 focus-within:ring-ring focus-within:ring-offset-2",
                      checked ? "border-primary/40 bg-primary/10 font-medium text-foreground" : "border-border bg-card hover:border-primary/40 hover:bg-muted/40",
                    )}
                  >
                    {/* Named by the visible answer, never by the raw value. */}
                    <input
                      type="radio"
                      id={`lead-request-invoice_to-${target}`}
                      name="lead-request-invoice_to"
                      value={target}
                      aria-label={invoiceToLabel(text, target, guardian, context.routeBy)}
                      className="mt-0.5 size-4 shrink-0 accent-[var(--brand)]"
                      checked={checked}
                      onChange={() => form.update((current) => withInvoiceTo(current, target))}
                    />
                    <span className="min-w-0">
                      {invoiceToLabel(text, target, guardian, context.routeBy)}
                    </span>
                  </label>
                );
              })}
            </div>
            {invoiceToError ? (
              <p id="lead-request-invoice_to-error" role="alert" className="text-xs text-destructive">
                {invoiceToError}
              </p>
            ) : null}
          </div>
          {/* Another address exists only for the answer "another address". */}
          {draft.invoice_to === "other" ? (
            <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3" data-testid="lead-request-invoice-address">
              <LabeledField {...labeled("invoice_name", "sm:col-span-2 lg:col-span-3")}>{textInput("invoice_name", 200)}</LabeledField>
              <LabeledField {...labeled("invoice_address_supplement", "sm:col-span-2 lg:col-span-3")}>{textInput("invoice_address_supplement", 200)}</LabeledField>
              <LabeledField {...labeled("invoice_street", "sm:col-span-2 lg:col-span-3")}>{textInput("invoice_street", 200)}</LabeledField>
              <LabeledField {...labeled("invoice_zip")}>{textInput("invoice_zip", 20)}</LabeledField>
              <LabeledField {...labeled("invoice_city")}>{textInput("invoice_city", 200)}</LabeledField>
              <LabeledField {...labeled("invoice_country")}>{countrySelect("invoice_country")}</LabeledField>
            </div>
          ) : null}
          {asks("invoice_email") ? (
            <LabeledField {...labeled("invoice_email", "sm:max-w-[calc(50%-0.5rem)]")}>
              {textInput("invoice_email", 254, "email")}
              {form.errorFor("invoice_email") ? null : <EmailDomainWarning email={draft.invoice_email} lang={lang} />}
            </LabeledField>
          ) : null}
          {/* How the patient will pay, without the account (owner 2026-10-10): cash or
              crypto counts for the risk at once; the details are follow-up block C. */}
          {asksPaymentRoute(context.routeBy) && request.follow_up !== undefined ? (
            <div className="sm:max-w-[calc(50%-0.5rem)]" data-testid="lead-request-payment-method-base">
              {paymentMethodField}
            </div>
          ) : null}
        </div>
      </Section>
      ) : null}

      {/* How the patient side will pay, without the account (owner 2026-10-10): cash or crypto
          counts for the risk at once; the details are follow-up block C. */}
      {part === "method" && asksPaymentRoute(context.routeBy) ? (
        <Section icon={Route} title={text.sectionPaymentRoute}>
          <div className="sm:max-w-[calc(50%-0.5rem)]" data-testid="lead-request-payment-method-base">
            {paymentMethodField}
          </div>
        </Section>
      ) : null}

      {/* Nothing to answer here: one muted line, not a card of its own (labels audit 2026-10-26, B7). */}
      {part === "method" && !asksPaymentRoute(context.routeBy) ? (
        <p role="note" className="px-1 text-sm text-muted-foreground" data-testid="lead-request-payment-route-by-payer">{routeNote}</p>
      ) : null}

      {/* Nothing to answer: the note stands as one muted line, not as a card (labels audit 2026-10-26, B7). */}
      {part === "route" ? (
      <RouteFrame bare={bare || !asksPaymentRoute(context.routeBy)} title={text.sectionPaymentRoute}>
        {asksPaymentRoute(context.routeBy) ? (
          <div className="space-y-3" data-testid="lead-request-payment-route">
            <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
              {paymentMethodField}
              {/* "Other" says in words what the list does not offer. */}
              {asks("payment_method_details") ? (
                <LabeledField {...labeled("payment_method_details")}>{textInput("payment_method_details", 200)}</LabeledField>
              ) : null}
              {/* No note on cash: what GMED checks is never told to the lead (no tipping-off). */}
              {/* The account the payment comes from: with a bank transfer or a card. */}
              {accountAsked ? (
                <>
                  <LabeledField {...labeled("account_country", "sm:col-start-1")}>{countrySelect("account_country")}</LabeledField>
                  <LabeledField {...labeled("account_holder")}>{textInput("account_holder", 200)}</LabeledField>
                  <LabeledField {...labeled("bank_name")}>{textInput("bank_name", 200)}</LabeledField>
                </>
              ) : null}
            </div>
            <div className="space-y-3">
              <LabeledField {...labeled("via_third_party")} question>
                <YesNoSelect
                  id={fieldId("via_third_party")}
                  className="sm:max-w-[calc(50%-0.5rem)]"
                  value={draft.via_third_party}
                  text={text}
                  invalid={Boolean(form.errorFor("via_third_party"))}
                  onChange={(answer) => form.update((current) => withViaThirdParty(current, answer))}
                />
              </LabeledField>
              {/* The details exist only for a "yes". */}
              {asks("via_third_party_details") ? (
                <LabeledField {...labeled("via_third_party_details")}>
                  <textarea
                    {...control("via_third_party_details")}
                    // 16 px on phones: a smaller text makes iOS zoom into the field.
                    className={cn(textareaClass, "text-base md:text-sm")}
                    rows={3}
                    maxLength={2000}
                    autoComplete="off"
                    value={draft.via_third_party_details}
                    onChange={(event) => form.set("via_third_party_details", event.target.value)}
                  />
                </LabeledField>
              ) : null}
            </div>
            {/* Block C asks through whom a payment via a third party goes. */}
            {billing.via_third_party_kind !== undefined || billing.expected_total_eur !== undefined ? (
              <BillingExtras
                request={request}
                billing={billing}
                viaThirdParty={draft.via_third_party === "yes"}
                text={text}
                enqueue={enqueue}
                onChange={onChange}
                onSaveState={onSaveState}
              />
            ) : null}
          </div>
        ) : (
          <p
            role="note"
            className="px-1 text-sm leading-snug text-muted-foreground"
            data-testid="lead-request-payment-route-by-payer"
          >
            {routeNote}
          </p>
        )}
      </RouteFrame>
      ) : null}
    </>
  );
}

/**
 * Block C's extras (trigger flow 2026-10-07): through whom a payment via a
 * third party goes (a person or a payment service provider). It saves on the
 * billing route on its own, only what changed. The expected total in EUR is
 * no longer asked (owner 2026-10-12: GMED sets the order for the treatment).
 */
function BillingExtras({
  request,
  billing,
  viaThirdParty,
  text,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  billing: LeadRequestBilling;
  /** The answer "through a third party?" as typed above. */
  viaThirdParty: boolean;
  text: LeadRequestText;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}) {
  const [draft, setDraft] = useState<BillingExtrasDraft>(() => draftFromBillingExtras(billing));
  const savedRef = useRef<BillingExtrasDraft>(draftFromBillingExtras(billing));
  const queuedDraftRef = useRef(savedRef.current);
  const refusedRef = useRef<Partial<Record<BillingExtrasField, string>>>({});
  const [refused, setRefused] = useState<Partial<Record<BillingExtrasField, string>>>({});

  // "Through a third party?" answered with no clears the kind on the server: the draft follows.
  useEffect(() => {
    const incoming = draftFromBillingExtras(billing);
    const saved = savedRef.current;
    const changed = BILLING_EXTRAS_FIELDS.filter((field) => billingExtrasValue(field, incoming) !== billingExtrasValue(field, saved));
    if (changed.length === 0) return;
    savedRef.current = incoming;
    queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, saved, incoming, saved, changed);
    setDraft((current) => mergeSavedDraft(current, saved, incoming, saved, changed));
  }, [billing]);

  const save = useCallback(
    (snapshot: BillingExtrasDraft) => {
      const fields = queuedDraftFields(billingExtrasPatch(savedRef.current, snapshot), billingExtrasPatch(queuedDraftRef.current, snapshot));
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        refusedRef.current = Object.fromEntries(Object.entries(refusedRef.current).filter(
          ([field, value]) => billingExtrasValue(field as BillingExtrasField, snapshot) === value,
        ));
        const patch = scopedDraftPatch(billingExtrasPatch(savedRef.current, snapshot, refusedRef.current), fields);
        if (Object.keys(patch).length === 0) return Object.keys(refusedRef.current).length === 0;
        onSaveState("saving");
        try {
          const baseline = savedRef.current;
          const next = await saveLeadBillingExtras(request.lead_id, patch);
          if (next.billing) {
            const fresh = draftFromBillingExtras(next.billing);
            savedRef.current = fresh;
            queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, snapshot, fresh, baseline, Object.keys(patch), fields);
            setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, Object.keys(patch), fields));
          }
          refusedRef.current = {};
          setRefused({});
          onSaveState("saved");
          onChange(next);
          return Object.keys(refusedRef.current).length === 0;
        } catch (cause) {
          const field = errorBody(cause)?.field;
          if (cause instanceof ApiRequestError && cause.status === 422 && (field === "via_third_party_kind" || field === "expected_total_eur")) {
            refusedRef.current = { ...refusedRef.current, [field]: billingExtrasValue(field, snapshot) };
            setRefused(refusedRef.current);
          }
          onSaveState("error");
          return false;
        }
      });
    },
    [enqueue, onChange, onSaveState, request.lead_id],
  );

  useAutosave(draft, save);

  const errorFor = (field: BillingExtrasField) => {
    return refused[field] !== undefined && refused[field] === billingExtrasValue(field, draft) ? text.invalidField : undefined;
  };
  const control = (field: BillingExtrasField) => ({
    id: `lead-request-${field}`,
    "aria-invalid": Boolean(errorFor(field)) || undefined,
    "aria-describedby": errorFor(field) ? `lead-request-${field}-error` : undefined,
  });

  return (
    <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3" data-testid="lead-request-payment-route-extras">
      {viaThirdParty ? (
        <LabeledField
          id="lead-request-via_third_party_kind"
          label={text.billingExtrasFields.via_third_party_kind}
          error={errorFor("via_third_party_kind")}
          required
        >
          <NativeComboboxSelect
            {...control("via_third_party_kind")}
            className={selectClass}
            value={draft.via_third_party_kind}
            onChange={(event) => setDraft((current) => ({ ...current, via_third_party_kind: event.target.value }))}
          >
            <option value="">{text.choose}</option>
            {VIA_THIRD_PARTY_KINDS.map((kind) => (
              <option key={kind} value={kind}>
                {text.viaThirdPartyKindOptions[kind]}
              </option>
            ))}
          </NativeComboboxSelect>
        </LabeledField>
      ) : null}
      {/* The expected total is no longer asked (owner 2026-10-12): GMED sets the order. */}
    </div>
  );
}

/** The payment route's section, or only its content inside follow-up block C. */
function RouteFrame({ bare, title, children }: { bare: boolean; title: string; children: ReactNode }) {
  return bare ? <div>{children}</div> : <Section icon={Landmark} title={title}>{children}</Section>;
}
