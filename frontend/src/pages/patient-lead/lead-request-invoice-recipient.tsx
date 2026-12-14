import { Circle, CircleCheck, ContactRound, Wallet, ListPlus, UserRound, UsersRound, CircleAlert } from "lucide-react";
import { memo, useCallback, useMemo, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { CitizenshipMultiSelect } from "@/components/ui/citizenship-multi-select";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import {
  checkboxClass,
  inputClass,
  selectClass,
  textareaClass,
  tokens,
} from "@/components/record-workspace/primitives/design-tokens";
import { appDateKey } from "@/lib/app-time-zone";
import { ApiRequestError } from "@/lib/api";
import { EmailDomainWarning, emailDomainWarningText } from "@/components/email-domain-warning";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { isKnownNoMailEmail } from "@/lib/email-domain-check";
import { cn } from "@/lib/utils";

import { actsAsGuardian, staffForChild } from "./lead-request-access";
import { PAYER_REPLACEMENT_UNCONFIRMED, fetchMyLeadRequest, saveLeadInvoiceRecipient, type LeadRequest } from "./lead-request-api";
import { mergeSavedDraft, queuedDraftFields, scopedDraftPatch } from "./lead-request-autosave";
import type { IdentificationForm } from "./lead-request-identification";
import { useDateRefusal } from "./lead-request-date-refusal";
import {
  PAYER_BORN_AFTER_PATIENT,
  RELATIONSHIP_KINDS,
  costEstimateConsentAsked,
  draftFromPayer,
  nameCorrected,
  otherParentOf,
  payerAnswer,
  payerIdentityKey,
  unansweredPayerDraft,
  payerDraftFromRecipient,
  recipientPayerExtras,
  withPayerChoice,
  type PayerDraft,
  type RecipientPayerExtras,
  type RecipientPayerMemo,
  type SaveState,
} from "./lead-request-model";
import {
  CabinetSection as Section,
  ConsentNeededNote,
  LabeledField,
  RequiredMark,
  useStepMissingError,
  errorBody,
  useAutosave,
  runDraftSave,
  type RequestQueue,
} from "./lead-request-parts";
import {
  CostEstimateConsent,
  MessengerField,
  PayerContactConsent,
  PayerSection,
  PaymentReasonField,
  usePayerAutosave,
  usePayerEdits,
  type PayerEdits,
} from "./lead-request-payer-section";
import {
  OTHER_PAYER_CHOICES,
  PAYER_PARTIES,
  RECIPIENT_ANSWERS,
  RECIPIENT_TYPES,
  draftFromRecipient,
  flowOf,
  payerFitsFlow,
  payerOnFileName,
  payerPartyOf,
  thirdPartyPayerOnFile,
  recipientFieldOf,
  recipientExpected,
  recipientPatch,
  recipientPayerReady,
  recipientValue,
  withOwnParent,
  withRecipientAnswer,
  withRecipientRelationship,
  withRecipientType,
  type PayerParty,
  type RecipientDraft,
  type RecipientField,
} from "./lead-request-recipient-model";
import { useServerDraftSync } from "./lead-request-server-sync";
import { payerAnsweredByPayer } from "./lead-request-summary";
import { PERSON_CITY_MAX } from "@/lib/person-fields";
import { actsAsVormund, asLeadCabinetLang, payerFieldLabel, recipientFieldLabel, recipientOptions, type LeadRequestText } from "./lead-request-text";

type Refused = Partial<Record<keyof RecipientDraft, string>>;

const EMAIL_DOMAIN_NO_MAIL = "email_domain_no_mail";
const OTHER_PAYER_CHOICES_GUARDIAN = ["guardian", ...OTHER_PAYER_CHOICES] as const;
const OTHER_PAYER_CHOICES_PARENT = ["other_parent", ...OTHER_PAYER_CHOICES] as const;
const GUARDIAN_ONLY_PAYER_CHOICES = ["guardian"] as const;
const PERSON_ONLY_PAYER_CHOICES = ["person"] as const;

export const InvoiceRecipientSection = memo(function InvoiceRecipientSection({
  request,
  text,
  lang,
  identification,
  enqueue,
  onChange,
  partState,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  identification?: IdentificationForm;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  partState: (part: string) => (state: SaveState) => void;
}) {
  const guardian = actsAsGuardian(request);
  const template = guardian ? (request.payer_self_template ?? null) : null;
  const answered = payerAnsweredByPayer(request);
  const onRecipientState = partState("recipient");
  const parents = guardian ? request.representation?.representatives.filter((person) => person.slot === "rep1" || person.slot === "rep2") ?? [] : [];
  const ownParent = parents.find((person) => person.mine) ?? null;
  const incomingRecipient = useMemo(() => draftFromRecipient(request.billing), [request.billing]);
  const [draft, setDraft] = useState<RecipientDraft>(incomingRecipient);
  const invoiceParent = parents.find((person) => person.id === draft.representative_id);
  const parentNotNamed = draft.recipient === "self" && !invoiceParent && (parents.length > 1 || Boolean(draft.representative_id));
  const parentChoiceShown = guardian && flowOf(draft).recipient === "self" && parents.length > 0
    && (!ownParent || parentNotNamed || Boolean(draft.representative_id && draft.representative_id !== ownParent.id));
  const parentChoiceNeeded = !invoiceParent && (parents.length > 1 || Boolean(draft.representative_id));
  const savedRef = useRef<RecipientDraft>(incomingRecipient);
  const queuedDraftRef = useRef<RecipientDraft>(incomingRecipient);
  const refusedRef = useRef<Refused>({});
  const [refused, setRefused] = useState<Refused>({});
  const refusedCodesRef = useRef<Refused>({});
  const [refusedCodes, setRefusedCodes] = useState<Refused>({});
  const [changedMeanwhile, setChangedMeanwhile] = useState(false);
  const parentPays =
    payerAnswer(request.payer, template) === "guardian" || request.billing?.payment_route_by === "guardian";
  const payerOnFile = answered ? null : thirdPartyPayerOnFile(request.payer, parentPays, request.representation?.representatives);
  const payerReplaceConfirmedRef = useRef(false);
  const [payerKept, setPayerKept] = useState(false);
  const confirmPayerReplacement = () => {
    const confirmed = window.confirm(text.recipient.payerReplaceConfirm(payerOnFileName(payerOnFile)));
    setPayerKept(!confirmed);
    return confirmed;
  };

  const save = useCallback(
    (snapshot: RecipientDraft) => {
      const fields = queuedDraftFields(recipientPatch(savedRef.current, snapshot), recipientPatch(queuedDraftRef.current, snapshot));
      const edited = new Set(Array.from(fields).map(recipientFieldOf).filter((field): field is keyof RecipientDraft => field !== null));
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        const hadRefusal = Object.keys(refusedRef.current).length > 0;
        const rejected = Object.fromEntries(Object.entries(refusedRef.current).filter(
          ([field, value]) => recipientValue(field as keyof RecipientDraft, snapshot) === value,
        )) as Refused;
        const codes: Refused = Object.fromEntries(Object.keys(rejected).map((field) => [field, refusedCodesRef.current[field as keyof RecipientDraft] ?? ""]));
        let saved = false;
        let failed = false;
        while (true) {
          const patch = scopedDraftPatch(recipientPatch(savedRef.current, snapshot, rejected), fields);
          if (Object.keys(patch).length === 0) break;
          const typedEmail = (patch as Record<string, unknown>).recipient_email;
          if (typeof typedEmail === "string" && typedEmail.trim() && (!isValidEmailAddress(typedEmail) || isKnownNoMailEmail(typedEmail)) && rejected.email === undefined) {
            rejected.email = recipientValue("email", snapshot);
            codes.email = isKnownNoMailEmail(typedEmail) ? EMAIL_DOMAIN_NO_MAIL : "email_invalid";
            continue;
          }
          onRecipientState("saving");
          const baseline = savedRef.current;
          const replacing = payerReplaceConfirmedRef.current && (patch as Record<string, unknown>).invoice_recipient_is_payer === true;
          try {
            const next = await saveLeadInvoiceRecipient(request.lead_id, patch, recipientExpected(baseline), replacing);
            if (replacing) payerReplaceConfirmedRef.current = false;
            setPayerKept(false);
            const fresh = draftFromRecipient(next.billing);
            const written = Object.keys(patch).map(recipientFieldOf).filter((field): field is keyof RecipientDraft => field !== null);
            savedRef.current = fresh;
            queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, snapshot, fresh, baseline, written, edited);
            setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, written, edited));
            onChange(next);
            setChangedMeanwhile(false);
            saved = true;
            break;
          } catch (cause) {
            const body = errorBody(cause);
            const payerRefused = cause instanceof ApiRequestError && cause.status === 409 && body?.code === PAYER_REPLACEMENT_UNCONFIRMED;
            if (payerRefused || (cause instanceof ApiRequestError && cause.status === 409 && body?.code === "recipient_changed")) {
              try {
                const current = await fetchMyLeadRequest(request.lead_id);
                const fresh = draftFromRecipient(current.billing);
                savedRef.current = fresh;
                queuedDraftRef.current = fresh;
                setDraft(fresh);
                onChange(current);
              } catch {
                void 0;
              }
              for (const field of Object.keys(rejected)) delete rejected[field as keyof RecipientDraft];
              payerReplaceConfirmedRef.current = false;
              if (payerRefused) setPayerKept(true);
              else setChangedMeanwhile(true);
              failed = true;
              break;
            }
            const key = body?.field;
            const field = typeof key === "string" ? recipientFieldOf(key) : null;
            if (cause instanceof ApiRequestError && cause.status === 422 && field && typeof key === "string" && key in patch && rejected[field] === undefined) {
              rejected[field] = recipientValue(field, snapshot);
              codes[field] = typeof body?.code === "string" ? body.code : "";
              continue;
            }
            failed = true;
            break;
          }
        }
        refusedRef.current = rejected;
        refusedCodesRef.current = codes;
        setRefused(rejected);
        setRefusedCodes(codes);
        if (failed || Object.keys(rejected).length > 0) onRecipientState("error");
        else if (saved || hadRefusal) onRecipientState("saved");
        return !failed && Object.keys(rejected).length === 0;
      });
    },
    [enqueue, onChange, onRecipientState, request.lead_id],
  );
  useAutosave(draft, save);
  useServerDraftSync({
    incoming: incomingRecipient,
    draft,
    savedRef,
    queuedDraftRef,
    setDraft,
    idOf: (field) => `lead-request-recipient_${field}`,
  });

  const flow = flowOf(draft);
  const third = flow.recipient === "third_party";
  const organisation = draft.type === "organisation";
  const recipientPays = flow.isPayer === "yes";
  const locked = answered;
  const lockedParty = answered && third && recipientPays;
  const [partyChoice, setPartyChoice] = useState<PayerParty | null>(null);
  const [patientPaysConfirmed, setPatientPaysConfirmed] = useState(false);
  const storedParty =
    third && flow.isPayer === "no" && payerFitsFlow(flow, request.payer, draft, parentPays, request.representation?.representatives)
      ? payerPartyOf(request.payer, parentPays)
      : "";
  const party = partyChoice ?? storedParty;

  const payerEditsRef = usePayerEdits();
  const [payerMemo, setPayerMemo] = useState<RecipientPayerMemo | null>(null);
  const rememberPayerMemo = useCallback((next: RecipientPayerMemo) => {
    setPayerMemo((current) =>
      current
      && current.name === next.name
      && current.organisation === next.organisation
      && current.consentAskedAgain === next.consentAskedAgain
      && JSON.stringify(current.extras) === JSON.stringify(next.extras)
        ? current
        : next,
    );
  }, []);
  const partyEditsRef = usePayerEdits();
  const update = (change: (current: RecipientDraft) => RecipientDraft) => {
    payerEditsRef.current.made += 1;
    setDraft(change);
  };
  const set = (field: RecipientField, value: string) => {
    if (
      (field === "first_name" || field === "last_name" || field === "organisation_name")
      && flow.isPayer === "yes"
      && third
      && draft.type
    ) {
      const currentFits = payerFitsFlow(
        { recipient: "third_party", isPayer: "yes" },
        request.payer,
        draft,
        payerAnswer(request.payer, template) === "guardian",
        request.representation?.representatives,
      );
      if (currentFits) {
        const currentName = organisation ? draft.organisation_name : [draft.first_name, draft.last_name].join(" ");
        if (!payerMemo || payerMemo.name !== currentName || payerMemo.organisation !== organisation) {
          rememberPayerMemo({
            name: currentName,
            organisation,
            extras: recipientPayerExtras(request.payer),
            consentAskedAgain: false,
          });
        }
      }
    }
    update((current) => ({ ...current, [field]: value }));
  };
  const confirmParentChange = (next: RecipientDraft): boolean => {
    if (next.recipient !== "self" || !next.representative_id || savedRef.current.recipient !== "self") return true;
    const from = parents.find((person) => person.id === savedRef.current.representative_id);
    const to = parents.find((person) => person.id === next.representative_id);
    if (!from || !to || from.id === to.id) return true;
    const nameOf = (person: { first_name: string | null; last_name: string | null }) =>
      [person.first_name, person.last_name].filter(Boolean).join(" ");
    return window.confirm(text.recipient.parentChangeConfirm(nameOf(from), nameOf(to), flowOf(next).isPayer !== "no"));
  };
  const errorFor = (field: keyof RecipientDraft) => {
    if (refused[field] === undefined || refused[field] !== recipientValue(field, draft)) return undefined;
    if (field === "phone") return text.invalidPhone;
    if (field !== "email") return text.invalidField;
    return refusedCodes.email === EMAIL_DOMAIN_NO_MAIL || isKnownNoMailEmail(draft.email)
      ? emailDomainWarningText(draft.email, lang)
      : text.invalidEmail;
  };
  const control = (field: keyof RecipientDraft) => ({
    id: `lead-request-recipient_${field}`,
    "aria-invalid": Boolean(errorFor(field)) || undefined,
    "aria-describedby": errorFor(field) ? `lead-request-recipient_${field}-error` : undefined,
  });
  const labeled = (field: keyof RecipientDraft, required = false, className?: string) => ({
    id: `lead-request-recipient_${field}`,
    label: field === "representative_id" && vormund ? text.recipient.parentQuestionVormund : recipientFieldLabel(text, field, guardian),
    error: errorFor(field),
    required,
    className,
  });
  const textInput = (field: RecipientField, maxLength: number, type: "text" | "email" | "tel" = "text") => (
    <Input
      {...control(field)}
      className={inputClass}
      type={type}
      autoComplete="off"
      maxLength={maxLength}
      disabled={lockedParty}
      value={draft[field]}
      onChange={(event) => set(field, event.target.value)}
    />
  );

  const answerIsPayer = (answer: string) => {
    if (answer === draft.is_payer) return;
    if (answer === "yes" && flow.recipient === "self" && payerOnFile) {
      if (!confirmPayerReplacement()) return;
      payerReplaceConfirmedRef.current = true;
    }
    setPartyChoice(null);
    if (third && organisation && identification) {
      if (answer === "yes") {
        if (draft.payment_reason.trim() && !identification.draft.payment_background.trim()) {
          identification.set("payment_background", draft.payment_reason);
        }
        update((current) => ({ ...current, is_payer: answer, payment_reason: "" }));
        return;
      }
      if (draft.is_payer === "yes") {
        const reason = identification.draft.payment_background;
        identification.set("payment_background", "");
        update((current) => ({ ...current, is_payer: answer, payment_reason: current.payment_reason || reason }));
        return;
      }
    }
    update((current) => ({ ...current, is_payer: answer }));
  };

  const otherParentReceives = guardian && parents.length > 0
    && (!ownParent || parentNotNamed || Boolean(draft.representative_id && draft.representative_id !== ownParent.id));
  const vormund = actsAsVormund(request);
  const options = recipientOptions(text, request, otherParentReceives);
  const payerPartyOptions = staffForChild(request) ? text.recipient.payerPartyParents
    : guardian && request.minor ? text.recipient.payerPartyGuardian : text.recipient.payerParty;
  const isPayerLabel = flow.recipient === "self"
    ? otherParentReceives ? (vormund ? text.recipient.isPayerVormund : text.recipient.isPayerOtherParent) : text.recipient.isPayerSelf
    : organisation ? text.recipient.isPayerOrganisation : text.recipient.isPayerThirdParty;
  const recipientMissing = useStepMissingError("lead-request-invoice_recipient");
  const emailRequired = third && recipientPays;

  return (
    <>
      <Section icon={ContactRound} title={text.recipient.section}>
        <div className="grid gap-x-4 gap-y-2.5 sm:grid-cols-2" data-testid="lead-request-invoice-recipient">
          {changedMeanwhile && (
            <p role="alert" className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm leading-5 text-amber-900 sm:col-span-2 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200" data-testid="lead-request-recipient-changed">
              {text.recipient.changedMeanwhile}
            </p>
          )}
          {payerKept && <PayerKeptNotice text={text} className="sm:col-span-2" />}
          <div role="radiogroup" aria-labelledby="lead-request-invoice_recipient-label" className="space-y-1.5 sm:col-span-2">
            <p id="lead-request-invoice_recipient-label" className={cn(tokens.text.label, "block")}>
              {text.recipient.question}
              <RequiredMark />
            </p>
            <div className="grid max-w-2xl gap-2 sm:grid-cols-2">
              {RECIPIENT_ANSWERS.map((answer) => {
                const checked = draft.recipient === answer;
                const Icon = answer === "self" ? UserRound : UsersRound;
                const SelectionIcon = checked ? CircleCheck : Circle;
                return (
                  <label
                    key={answer}
                    className={cn("relative min-w-0", locked ? "cursor-default" : "cursor-pointer")}
                  >
                    <input
                      type="radio"
                      id={`lead-request-invoice_recipient-${answer}`}
                      name="lead-request-invoice_recipient"
                      value={answer}
                      aria-label={options[answer]}
                      className="peer sr-only"
                      checked={checked}
                      disabled={locked}
                      onChange={() => {
                        const keep = Boolean(payerOnFile);
                        if (!confirmParentChange(withOwnParent(withRecipientAnswer(draft, answer, keep), ownParent?.id))) return;
                        setPartyChoice(null);
                        if (identification && third && organisation && recipientPays) identification.set("payment_background", "");
                        update((current) => withOwnParent(withRecipientAnswer(current, answer, keep), ownParent?.id));
                      }}
                    />
                    <span className={cn(
                      "flex h-full min-h-12 items-center gap-2.5 rounded-lg border px-3 py-2.5 text-sm leading-5 transition-colors peer-focus-visible:outline-none peer-focus-visible:ring-2 peer-focus-visible:ring-ring/30",
                      checked
                        ? "border-foreground/30 bg-muted/60 font-semibold text-foreground"
                        : "border-border bg-card text-foreground peer-enabled:hover:border-foreground/25 peer-enabled:hover:bg-muted/30",
                    )}>
                      <Icon aria-hidden="true" className="size-4 shrink-0" />
                      <span className="min-w-0 flex-1">{options[answer]}</span>
                      <SelectionIcon aria-hidden="true" className={cn("size-4 shrink-0", !checked && "text-muted-foreground/60")} />
                    </span>
                  </label>
                );
              })}
            </div>
            {errorFor("recipient") || (!draft.recipient && recipientMissing) ? (
              <p role="alert" className="text-xs text-destructive">
                {errorFor("recipient") || recipientMissing}
              </p>
            ) : null}
          </div>

          {parentChoiceShown ? (
            <LabeledField {...labeled("representative_id", parents.length > 1 || parentChoiceNeeded, "w-full max-w-xl")}>
              <NativeComboboxSelect
                {...control("representative_id")}
                className={selectClass}
                value={invoiceParent ? draft.representative_id : ""}
                disabled={locked}
                onChange={(event) => {
                  const chosen = event.target.value;
                  if (!confirmParentChange({ ...draft, representative_id: chosen, email: "" })) return;
                  update((current) => ({ ...current, representative_id: chosen, email: "" }));
                }}
              >
                <option value="">{text.choose}</option>
                {parents.map((person) => <option key={person.id} value={person.id}>{[person.first_name, person.last_name].filter(Boolean).join(" ")}</option>)}
              </NativeComboboxSelect>
            </LabeledField>
          ) : null}

          {third ? (
            <div className="space-y-2.5 sm:col-span-2" data-testid="lead-request-recipient-party">
              <LabeledField {...labeled("type", true, "w-full max-w-xl")}>
                <NativeComboboxSelect
                  {...control("type")}
                  className={selectClass}
                  value={draft.type}
                  disabled={lockedParty}
                  onChange={(event) => {
                    if (identification && organisation && event.target.value !== "organisation" && recipientPays) identification.set("payment_background", "");
                    update((current) => withRecipientType(current, event.target.value));
                  }}
                >
                  <option value="">{text.choose}</option>
                  {RECIPIENT_TYPES.map((type) => (
                    <option key={type} value={type}>
                      {text.recipient.typeOptions[type]}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </LabeledField>
              {draft.type ? (
                <div className="grid gap-x-3 gap-y-2.5 sm:grid-cols-2 lg:grid-cols-3">
                  {organisation ? (
                    <>
                      <LabeledField {...labeled("organisation_name", true, "sm:col-span-2")}>
                        {textInput("organisation_name", 200)}
                      </LabeledField>
                      <LabeledField {...labeled("legal_form", recipientPays)}>{textInput("legal_form", 100)}</LabeledField>
                      <LabeledField {...labeled("contact_name", recipientPays)}>{textInput("contact_name", 200)}</LabeledField>
                    </>
                  ) : (
                    <>
                      <LabeledField {...labeled("first_name", true)}>{textInput("first_name", 100)}</LabeledField>
                      <LabeledField {...labeled("last_name", true)}>{textInput("last_name", 100)}</LabeledField>
                      <LabeledField {...labeled("relationship_kind", true)}>
                        <NativeComboboxSelect
                          {...control("relationship_kind")}
                          className={selectClass}
                          value={draft.relationship_kind}
                          disabled={lockedParty}
                          onChange={(event) => update((current) => withRecipientRelationship(current, event.target.value))}
                        >
                          <option value="">{text.choose}</option>
                          {RELATIONSHIP_KINDS.map((value) => (
                            <option key={value} value={value}>
                              {text.payerRelationshipOptions[value]}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </LabeledField>
                      {draft.relationship_kind === "other" ? (
                        <LabeledField
                          id="lead-request-recipient_relationship"
                          label={guardian ? text.payerRelationshipOther : text.payerRelationshipOtherToYou}
                          error={errorFor("relationship")}
                          required
                        >
                          {textInput("relationship", 200)}
                        </LabeledField>
                      ) : null}
                    </>
                  )}
                  <LabeledField {...labeled("address_supplement", false, "sm:col-span-2 lg:col-span-3")}>{textInput("address_supplement", 200)}</LabeledField>
                  <LabeledField {...labeled("street", true, "sm:col-span-2 lg:col-span-3")}>{textInput("street", 200)}</LabeledField>
                  <LabeledField {...labeled("zip", true)}>{textInput("zip", 20)}</LabeledField>
                  <LabeledField {...labeled("city", true)}>{textInput("city", PERSON_CITY_MAX)}</LabeledField>
                  <LabeledField {...labeled("country", true)}>
                    <CountrySelect
                      value={draft.country || null}
                      lang={lang}
                      disabled={lockedParty}
                      className={selectClass}
                      aria-label={recipientFieldLabel(text, "country")}
                      onChange={(code) => set("country", code ?? "")}
                    />
                  </LabeledField>
                  <LabeledField {...labeled("email", emailRequired)}>
                    {textInput("email", 254, "email")}
                    {errorFor("email") ? null : <EmailDomainWarning email={draft.email} lang={lang} />}
                  </LabeledField>
                  <LabeledField {...labeled("phone")}>{textInput("phone", 40, "tel")}</LabeledField>
                  {organisation ? (
                    recipientPays && identification ? (
                      <PaymentReasonField identification={identification} text={text} />
                    ) : (
                      <LabeledField {...labeled("payment_reason", true, "sm:col-span-2 lg:col-span-3")}>
                        <textarea
                          {...control("payment_reason")}
                          className={cn(textareaClass, "text-base md:text-sm")}
                          rows={3}
                          maxLength={2000}
                          autoComplete="off"
                          disabled={lockedParty}
                          value={draft.payment_reason}
                          onChange={(event) => set("payment_reason", event.target.value)}
                        />
                      </LabeledField>
                    )
                  ) : null}
                </div>
              ) : null}
            </div>
          ) : null}

          {flow.recipient === "self" ? (
            <LabeledField
              id="lead-request-recipient_email"
              label={text.billingFields.invoice_email}
              error={errorFor("email")}
              className="w-full max-w-xl"
            >
              {textInput("email", 254, "email")}
              {errorFor("email") ? null : <EmailDomainWarning email={draft.email} lang={lang} />}
            </LabeledField>
          ) : null}

          {flow.recipient ? (
            <div className="space-y-1.5 sm:col-span-2" data-testid="lead-request-recipient-is-payer">
              <label
                className={cn(
                  "flex min-h-11 cursor-pointer items-start gap-3 rounded-lg border border-border/60 bg-muted/20 p-3 text-sm leading-snug transition-colors hover:bg-muted/35 sm:min-h-0 sm:border-transparent sm:bg-transparent sm:p-0 sm:hover:bg-transparent",
                  locked && "cursor-not-allowed opacity-70",
                )}
              >
                <input
                  {...control("is_payer")}
                  aria-label={isPayerLabel}
                  type="checkbox"
                  className={cn(checkboxClass, "mt-0.5")}
                  checked={draft.is_payer === "yes"}
                  disabled={locked}
                  onChange={(event) => answerIsPayer(event.target.checked ? "yes" : "no")}
                />
                <span className="min-w-0">{isPayerLabel}</span>
              </label>
              {errorFor("is_payer") ? (
                <p id="lead-request-recipient_is_payer-error" role="alert" className="text-xs text-destructive">
                  {errorFor("is_payer")}
                </p>
              ) : null}
            </div>
          ) : null}

          {!answered && third && flow.isPayer === "no" ? (
            <div
              role="radiogroup"
              aria-label={text.recipient.payerQuestion}
              className="grid max-w-3xl gap-2 sm:col-span-2 sm:grid-cols-2"
              data-testid="lead-request-payer-party"
            >
              {PAYER_PARTIES.map((value) => {
                const checked = party === value;
                return (
                  <label
                    key={value}
                    className={cn(
                      "flex min-h-11 min-w-0 max-w-full cursor-pointer items-start gap-2.5 rounded-lg border px-3 py-2.5 text-sm leading-snug transition-colors",
                      checked ? "border-primary/40 bg-primary/10 font-medium text-foreground" : "border-border bg-card hover:border-primary/40 hover:bg-muted/40",
                    )}
                  >
                    <input
                      type="radio"
                      id={`lead-request-payer_party-${value}`}
                      name="lead-request-payer_party"
                      value={value}
                      aria-label={payerPartyOptions[value]}
                      className={cn(checkboxClass, "mt-0.5 rounded-full")}
                      checked={checked}
                      onChange={() => {
                        if (value === "patient" && payerOnFile) {
                          if (!confirmPayerReplacement()) return;
                          setPatientPaysConfirmed(true);
                        }
                        partyEditsRef.current.made += 1;
                        setPartyChoice(value);
                      }}
                    />
                    <span className="min-w-0">
                      {payerPartyOptions[value]}
                    </span>
                  </label>
                );
              })}
            </div>
          ) : null}
          {!answered && flow.recipient === "self" && flow.isPayer === "no" ? (
            <p className="text-xs leading-5 text-muted-foreground sm:col-span-2" data-testid="lead-request-payer-party-other">
              {text.recipient.payerParty.other}
            </p>
          ) : null}
        </div>
      </Section>

      {answered ? (
        <PayerSection
          request={request}
          text={text}
          lang={lang}
          identification={identification}
          enqueue={enqueue}
          onChange={onChange}
          onSaveState={partState("payer")}
        />
      ) : flow.isPayer === "no" && (flow.recipient === "self" || party === "other") ? (
        <PayerSection
          key={`payer-other-${flow.recipient}-${draft.representative_id}`}
          request={request}
          text={text}
          lang={lang}
          identification={identification}
          enqueue={enqueue}
          onChange={onChange}
          onSaveState={partState("payer")}
          choices={request.access_kind === "guardian" && invoiceParent && !invoiceParent.mine
            ? OTHER_PAYER_CHOICES_GUARDIAN
            : otherParentOf(request, draft.representative_id) && (third || invoiceParent)
              ? OTHER_PAYER_CHOICES_PARENT
              : OTHER_PAYER_CHOICES}
          flow={flow}
          recipient={draft}
          question={text.recipient.payerTypeQuestion}
        />
      ) : flow.isPayer === "no" && third && party === "patient" ? (
        <PatientSidePayer
          key="payer-patient"
          request={request}
          editsRef={partyEditsRef}
          replacementConfirmed={patientPaysConfirmed}
          text={text}
          lang={lang}
          identification={identification}
          enqueue={enqueue}
          onChange={onChange}
          onSaveState={partState("payer")}
        />
      ) : flow.isPayer === "yes" && third && !draft.type ? null : flow.isPayer === "yes" && third ? (
        <RecipientPayer
          key={JSON.stringify([draft.type, draft.first_name, draft.last_name, draft.organisation_name])}
          request={request}
          text={text}
          lang={lang}
          recipient={draft}
          memo={payerMemo}
          onMemoChange={rememberPayerMemo}
          editsRef={payerEditsRef}
          enqueue={enqueue}
          onChange={onChange}
          onSaveState={partState("payer")}
        />
      ) : flow.isPayer === "yes" && flow.recipient === "self" && !parentChoiceNeeded && guardian && !invoiceParent
        && request.payer?.payer_kind === "self" ? (
        <PatientSidePayer
          key="payer-own"
          request={request}
          editsRef={partyEditsRef}
          text={text}
          lang={lang}
          identification={identification}
          enqueue={enqueue}
          onChange={onChange}
          onSaveState={partState("payer")}
        />
      ) : null}
    </>
  );
});

function PayerKeptNotice({ text, className }: { text: LeadRequestText; className?: string }) {
  return (
    <p role="alert" className={cn("rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm leading-5 text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200", className)} data-testid="lead-request-payer-kept">
      {text.recipient.payerReplaceKept}
    </p>
  );
}

const PatientSidePayer = memo(function PatientSidePayer({
  request,
  editsRef,
  parentSelected: parentSelectedProp,
  replacementConfirmed: replacementConfirmedProp,
  text,
  lang,
  identification,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  editsRef: PayerEdits;
  parentSelected?: boolean;
  replacementConfirmed?: boolean;
  text: LeadRequestText;
  lang: string;
  identification?: IdentificationForm;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}) {
  const parentSelected = parentSelectedProp ?? false;
  const replacementConfirmed = replacementConfirmedProp ?? false;
  if (staffForChild(request)) {
    return <ParentPayer request={request} text={text} enqueue={enqueue} onChange={onChange} onSaveState={onSaveState} />;
  }
  const guardian = request.access_kind === "guardian";
  const template = guardian ? (request.payer_self_template ?? null) : null;
  if (guardian && (!template || (request.payer?.payer_kind === "self" && !parentSelected))) {
    return (
      <PayerSection
        request={request}
        text={text}
        lang={lang}
        identification={identification}
        enqueue={enqueue}
        onChange={onChange}
        onSaveState={onSaveState}
        choices={template ? GUARDIAN_ONLY_PAYER_CHOICES : PERSON_ONLY_PAYER_CHOICES}
      />
    );
  }
  return <OwnPayer request={request} editsRef={editsRef} parentSelected={parentSelected} text={text} replacementConfirmed={replacementConfirmed} enqueue={enqueue} onChange={onChange} onSaveState={onSaveState} />;
});

const OwnPayer = memo(function OwnPayer({
  request,
  editsRef,
  parentSelected: parentSelectedProp,
  text,
  replacementConfirmed: replacementConfirmedProp,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  editsRef: PayerEdits;
  parentSelected?: boolean;
  text: LeadRequestText;
  replacementConfirmed?: boolean;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}) {
  const parentSelected = parentSelectedProp ?? false;
  const replacementConfirmed = replacementConfirmedProp ?? false;
  const guardian = request.access_kind === "guardian";
  const template = guardian ? (request.payer_self_template ?? null) : null;
  const [draft] = useState<PayerDraft>(() => {
    const sameParent = payerAnswer(request.payer, template) === "guardian"
      && request.payer?.email?.trim().toLowerCase() === template?.email?.trim().toLowerCase();
    const payer = parentSelected && !sameParent ? null : request.payer;
    return withPayerChoice(draftFromPayer(payer, template), guardian && template ? "guardian" : "self", template);
  });
  usePayerAutosave({ request, draft, editsRef, enqueue, onChange, onSaveState, text, replacementConfirmed });
  return null;
});

const ParentPayer = memo(function ParentPayer({
  request,
  text,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}) {
  const parents = request.representation?.representatives.filter((person) => person.slot === "rep1" || person.slot === "rep2") ?? [];
  const [draft, setDraft] = useState<PayerDraft>(() =>
    request.payer?.payer_kind === "representative" ? draftFromPayer(request.payer) : unansweredPayerDraft(request.payer));
  const editsRef = usePayerEdits();
  usePayerAutosave({ request, draft, editsRef, enqueue, onChange, onSaveState, text });
  const chosen = draft.payer_kind === "third_party" && parents.some((person) => person.id === draft.representative_id)
    ? draft.representative_id ?? ""
    : "";
  return (
    <Section icon={Wallet} title={text.recipient.payerSection}>
      <div data-testid="lead-request-parent-payer">
        <LabeledField
          id="lead-request-payer_kind"
          label={text.recipient.parentPayerQuestion}
          required
          className="w-full max-w-xl"
        >
          <NativeComboboxSelect
            id="lead-request-payer_kind"
            className={selectClass}
            value={chosen}
            onChange={(event) => {
              const parent = parents.find((person) => person.id === event.target.value) ?? null;
              editsRef.current.made += 1;
              setDraft(parent ? withPayerChoice(unansweredPayerDraft(request.payer), "other_parent", null, parent) : unansweredPayerDraft(request.payer));
            }}
          >
            <option value="">{text.choose}</option>
            {parents.map((person) => <option key={person.id} value={person.id}>{[person.first_name, person.last_name].filter(Boolean).join(" ")}</option>)}
          </NativeComboboxSelect>
        </LabeledField>
      </div>
    </Section>
  );
});

const RecipientPayer = memo(function RecipientPayer({
  request,
  text,
  lang,
  recipient,
  memo,
  onMemoChange,
  editsRef,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  recipient: RecipientDraft;
  memo: RecipientPayerMemo | null;
  onMemoChange: (memo: RecipientPayerMemo) => void;
  editsRef: PayerEdits;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}) {
  const guardian = request.access_kind === "guardian";
  const template = guardian ? (request.payer_self_template ?? null) : null;
  const fits = payerFitsFlow(
    { recipient: "third_party", isPayer: "yes" },
    request.payer,
    recipient,
    payerAnswer(request.payer, template) === "guardian",
    request.representation?.representatives,
  );
  const [base] = useState<PayerDraft>(() => fits ? draftFromPayer(request.payer) : unansweredPayerDraft(request.payer));
  const [replacementConfirmed, setReplacementConfirmed] = useState(false);
  const [replacementDeclined, setReplacementDeclined] = useState(false);
  const organisation = recipient.type === "organisation";
  const recipientName = organisation ? recipient.organisation_name : [recipient.first_name, recipient.last_name].join(" ");
  const [kept] = useState<RecipientPayerMemo | null>(() =>
    !fits && memo && memo.organisation === organisation && nameCorrected(memo.name, recipientName) ? memo : null,
  );
  const [extras, setExtras] = useState<RecipientPayerExtras>(() => kept
    ? { ...kept.extras, citizenships: [...kept.extras.citizenships], contact_consent: false }
    : recipientPayerExtras(fits ? request.payer : null));
  const [consentAskedAgain, setConsentAskedAgain] = useState(
    () => Boolean(kept && (kept.consentAskedAgain || kept.extras.contact_consent || request.payer?.cost_estimate_consent_at)),
  );
  const incomingExtras = useMemo(() => recipientPayerExtras(fits ? request.payer : null), [fits, request.payer]);
  const savedExtrasRef = useRef<RecipientPayerExtras>(incomingExtras);
  const queuedExtrasRef = useRef<RecipientPayerExtras>(incomingExtras);
  useServerDraftSync({
    incoming: incomingExtras,
    draft: extras,
    savedRef: savedExtrasRef,
    queuedDraftRef: queuedExtrasRef,
    setDraft: setExtras,
    idOf: (field) => `lead-request-payer_${field}`,
    enabled: fits,
  });
  const [messengerSameAsPhone, setMessengerSameAsPhone] = useState(
    () => Boolean(extras.messenger) && extras.messenger === recipient.phone,
  );
  const draft = useMemo(
    () =>
      payerDraftFromRecipient(base, recipient, {
        ...extras,
        messenger: messengerSameAsPhone ? recipient.phone : extras.messenger,
      }),
    [base, extras, messengerSameAsPhone, recipient],
  );
  const replacementPending = Boolean(request.payer) && request.payer?.payer_kind !== "self" && !fits && !replacementConfirmed;
  const readyToReplace = recipientPayerReady(recipient);
  const sameIdentity = fits && payerIdentityKey(draftFromPayer(request.payer)) === payerIdentityKey(draft);
  const { fieldError, fieldErrorCode } = usePayerAutosave({ request, draft, editsRef, enqueue, onChange, onSaveState, enabled: !replacementPending && (fits || readyToReplace), text, replacementConfirmed });
  const payerType = organisation ? "organisation" : "person";
  const errorFor = (field: string) => (fieldError === field
    ? field === "payer_date_of_birth" && fieldErrorCode === PAYER_BORN_AFTER_PATIENT ? text.payerBornAfterPatient : text.invalidField
    : undefined);
  const today = appDateKey();
  const payerBirthLimits = useMemo(() => ({ min: "1900-01-01", max: today }), [today]);
  const payerBirth = useDateRefusal(lang, extras.date_of_birth, payerBirthLimits);
  const set = <K extends keyof RecipientPayerExtras>(field: K, value: RecipientPayerExtras[K]) => {
    editsRef.current.made += 1;
    const birthChanged = field === "date_of_birth" && value !== extras.date_of_birth;
    const nextConsentAskedAgain = birthChanged && (extras.contact_consent || (sameIdentity && request.payer?.cost_estimate_consent_at))
      ? true
      : field === "contact_consent" && value === true
        ? false
        : consentAskedAgain;
    if (nextConsentAskedAgain !== consentAskedAgain) setConsentAskedAgain(nextConsentAskedAgain);
    const nextExtras: RecipientPayerExtras = {
      ...extras,
      [field]: value,
      ...(birthChanged ? { contact_consent: false } : {}),
    };
    setExtras(nextExtras);
    onMemoChange({ name: recipientName, organisation, extras: nextExtras, consentAskedAgain: nextConsentAskedAgain });
  };

  return (
    <Section icon={ListPlus} title={text.recipient.payerExtrasBlock}>
      <div className="space-y-3" data-testid="lead-request-recipient-payer">
        {replacementPending ? <div className="space-y-3" data-testid="lead-request-payer-replacement">
          <StatusChip tone="warning" className="flex items-start rounded-lg whitespace-normal px-3 py-2 text-left leading-5">{kept ? text.payerRenamedHint : text.recipient.replacePayerHint}</StatusChip>
          <Button
            type="button"
            className="h-auto min-h-11 w-full whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:w-auto sm:py-1.5"
            disabled={!readyToReplace}
            aria-describedby={readyToReplace ? undefined : "lead-request-payer-replacement-needs"}
            onClick={() => {
              if (request.payer?.payer_kind === "third_party"
                && !window.confirm(text.recipient.payerReplaceConfirm(payerOnFileName(request.payer)))) {
                setReplacementDeclined(true);
                return;
              }
              setReplacementDeclined(false);
              editsRef.current.made += 1;
              setReplacementConfirmed(true);
            }}
          >
            {text.recipient.confirmPayerChange}
          </Button>
          {!readyToReplace ? <StatusChip id="lead-request-payer-replacement-needs" data-testid="lead-request-payer-replacement-needs" role="status" tone="warning" className="flex items-start rounded-lg whitespace-normal px-3 py-2 text-left leading-5"><CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" /><span className="min-w-0 break-words">{text.recipient.confirmPayerNeedsFields}</span></StatusChip> : null}
          {replacementDeclined ? <PayerKeptNotice text={text} /> : null}
        </div> : null}
        <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
          {organisation ? (
            <LabeledField
              id="lead-request-payer_register_number"
              label={payerFieldLabel(text, "payer_register_number", guardian, payerType)}
              error={errorFor("payer_register_number")}
            >
              <Input
                id="lead-request-payer_register_number"
                className={inputClass}
                autoComplete="off"
                maxLength={60}
                value={extras.register_number}
                onChange={(event) => set("register_number", event.target.value)}
              />
            </LabeledField>
          ) : (
            <>
              <LabeledField
                id="lead-request-payer_citizenships"
                label={payerFieldLabel(text, "payer_citizenships", guardian, payerType)}
                error={errorFor("payer_citizenships")}
                required
              >
                <CitizenshipMultiSelect
                  id="lead-request-payer_citizenships"
                  value={extras.citizenships}
                  lang={lang}
                  placeholder={text.citizenshipsPlaceholder}
                  invalid={Boolean(errorFor("payer_citizenships"))}
                  onChange={(next) => set("citizenships", next)}
                />
              </LabeledField>
              <LabeledField
                id="lead-request-payer_date_of_birth"
                label={payerFieldLabel(text, "payer_date_of_birth", guardian, payerType)}
                error={payerBirth.message ?? errorFor("payer_date_of_birth")}
              >
                {payerBirth.wrap(<Input
                  key={`payer_date_of_birth-${lang}`}
                  id="lead-request-payer_date_of_birth"
                  className={inputClass}
                  type="date"
                  autoComplete="off"
                  pickerLang={asLeadCabinetLang(lang) ?? undefined}
                  min="1900-01-01"
                  max={appDateKey()}
                  onPickerValidation={payerBirth.onPickerValidation}
                  aria-invalid={Boolean(errorFor("payer_date_of_birth")) || undefined}
                  value={extras.date_of_birth}
                  onChange={(event) => set("date_of_birth", event.target.value)}
                />)}
              </LabeledField>
              <MessengerField
                text={text}
                label={payerFieldLabel(text, "payer_messenger", guardian, payerType)}
                value={messengerSameAsPhone ? recipient.phone : extras.messenger}
                sameAsPhone={messengerSameAsPhone}
                invalid={Boolean(errorFor("payer_messenger"))}
                onSameAsPhone={(same) => {
                  editsRef.current.made += 1;
                  setMessengerSameAsPhone(same);
                  if (!same) set("messenger", recipient.phone);
                }}
                onChange={(messenger) => set("messenger", messenger)}
              />
            </>
          )}
        </div>
        {consentAskedAgain ? <ConsentNeededNote>{text.payerConsentAskedAgain}</ConsentNeededNote> : null}
        <PayerContactConsent
          text={text}
          guardian={guardian}
          checked={extras.contact_consent}
          consentAt={sameIdentity ? request.payer?.contact_consent_at ?? null : null}
          error={errorFor("payer_contact_consent")}
          onChange={(checked) => set("contact_consent", checked)}
        />
        {sameIdentity && costEstimateConsentAsked(request, false) ? (
          <CostEstimateConsent request={request} text={text} lang={lang} enqueue={enqueue} onChange={onChange} onSaveState={onSaveState} />
        ) : null}
        {fieldError === "payer" ? (
          <p role="alert" className="text-xs text-destructive">
            {fieldErrorCode === PAYER_REPLACEMENT_UNCONFIRMED ? text.recipient.payerReplaceKept : text.notSaved}
          </p>
        ) : null}
      </div>
    </Section>
  );
});
