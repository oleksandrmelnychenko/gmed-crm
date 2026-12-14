import { Wallet, UserRound, Phone, MapPin, ShieldCheck } from "lucide-react";
import { memo, useCallback, useLayoutEffect, useMemo, useRef, useState, type MutableRefObject } from "react";

import { CitizenshipMultiSelect } from "@/components/ui/citizenship-multi-select";
import { useCabinetStaffMode } from "./lead-request-staff-mode";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import {
  checkboxClass,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/record-workspace/primitives/design-tokens";
import { appDateKey } from "@/lib/app-time-zone";
import { formatPortalTimestamp } from "@/lib/portal-datetime";
import { cn } from "@/lib/utils";
import { ApiRequestError } from "@/lib/api";
import { EmailDomainWarning, emailDomainWarningText } from "@/components/email-domain-warning";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { isKnownNoMailEmail } from "@/lib/email-domain-check";
import { payerPhoneAcceptable } from "@/lib/payer-phone";

const EMAIL_DOMAIN_NO_MAIL = "email_domain_no_mail";
const PAYER_EMAIL_DOMAIN_NO_MAIL = "payer_email_domain_no_mail";
import { PERSON_CITY_MAX, PERSON_NAME_MAX } from "@/lib/person-fields";

import {
  NO_THIRD_PARTY_PAYER,
  PAYER_ANSWERED_BY_PAYER,
  PAYER_REPLACEMENT_UNCONFIRMED,
  fetchMyLeadRequest,
  rememberPayerContactConsentRecord,
  saveLeadPayer,
  saveLeadPayerCostEstimateConsent,
  type LeadRequest,
  type StaffConsentRecord,
} from "./lead-request-api";
import { StaffConsentRecordFields } from "./lead-request-staff-consent";
import {
  IdentificationTextArea,
  type IdentificationForm,
} from "./lead-request-identification";
import {
  PAYER_BORN_AFTER_PATIENT,
  PAYER_FIELDS,
  RELATIONSHIP_KINDS,
  costEstimateConsentAsked,
  draftFromPayer,
  knowsOrganisationMask,
  knowsPayerType,
  otherParentOf,
  payerAnswer,
  payerAnswerSavable,
  payerBornAfterPatient,
  payerChoiceOf,
  payerFieldOfDraft,
  payerIdentityKey,
  payerInput,
  payerTypeOf,
  payerContactRequired,
  unansweredPayerDraft,
  withPayerChoice,
  withPayerField,
  withRelationshipKind,
  type PayerDraft,
  type PayerField,
  type SaveState,
} from "./lead-request-model";
import {
  CabinetSection as Section,
  CabinetHint,
  ConsentGivenChip,
  ConsentNeededNote,
  LabeledField,
  RequiredMark,
  YesNoSelect,
  errorBody,
  runWithCleanup,
  useAutosave,
  runDraftSave,
  type RequestQueue,
} from "./lead-request-parts";
import {
  payerFitsFlow,
  payerOnFileName,
  replacesThirdPartyPayer,
  thirdPartyPayerOnFile,
  type PayerChoice,
  type RecipientDraft,
  type RecipientFlow,
} from "./lead-request-recipient-model";
import { useServerDraftSync } from "./lead-request-server-sync";
import { useDateRefusal } from "./lead-request-date-refusal";
import { SummaryRows } from "./lead-request-summary-rows";
import { answeredPayerRows, payerAnsweredByPayer } from "./lead-request-summary";
import { LEAD_CABINET_LANGS, asLeadCabinetLang, leadRequestText, payerFieldLabel, type LeadRequestText } from "./lead-request-text";

export type PayerEdits = MutableRefObject<{ made: number; handled: number }>;

export function usePayerEdits(): PayerEdits {
  return useRef({ made: 0, handled: 0 });
}

const DEFAULT_PAYER_CHOICES: readonly PayerChoice[] = ["person", "organisation"];

async function saveLeadPayerWithConfirm(
  leadId: string,
  input: Parameters<typeof saveLeadPayer>[1],
  confirmed: boolean,
  askReplacement: () => boolean,
): Promise<{ status: "saved"; request: LeadRequest } | { status: "declined" }> {
  try {
    return { status: "saved", request: await saveLeadPayer(leadId, input, confirmed) };
  } catch (refusal) {
    if (confirmed || errorBody(refusal)?.code !== PAYER_REPLACEMENT_UNCONFIRMED) throw refusal;
    if (!askReplacement()) return { status: "declined" };
    return { status: "saved", request: await saveLeadPayer(leadId, input, true) };
  }
}

export function usePayerAutosave({
  request,
  draft,
  editsRef,
  enqueue,
  onChange,
  onSaveState,
  enabled: enabledProp,
  ownAccountOnly: ownAccountOnlyProp,
  text,
  replacementConfirmed: replacementConfirmedProp,
}: {
  request: LeadRequest;
  draft: PayerDraft;
  editsRef: PayerEdits;
  enabled?: boolean;
  text?: LeadRequestText;
  replacementConfirmed?: boolean;
  ownAccountOnly?: boolean;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}): {
  fieldError: string | null;
  fieldErrorCode: string | null;
  savedRef: MutableRefObject<PayerDraft>;
  queuedDraftRef: MutableRefObject<PayerDraft>;
} {
  const enabled = enabledProp ?? true;
  const ownAccountOnly = ownAccountOnlyProp ?? false;
  const replacementConfirmed = replacementConfirmedProp ?? false;
  const typed = knowsPayerType(request);
  const answered = payerAnsweredByPayer(request);
  const answeredRef = useRef(answered);
  const initialSaved = useMemo(() => draftFromPayer(request.payer), [request.payer]);
  const savedRef = useRef<PayerDraft>(initialSaved);
  const queuedDraftRef = useRef<PayerDraft>(initialSaved);
  const rejectedRef = useRef<string | null>(null);
  const patientBirth = request.personal_data.date_of_birth;
  const patientBirthRef = useRef(patientBirth);
  const [fieldError, setFieldError] = useState<string | null>(null);
  const [fieldErrorCode, setFieldErrorCode] = useState<string | null>(null);
  const serverAsksConsent = request.progress.missing_for_submit.includes("payer_contact_consent");
  const parentPaying = request.payer?.payer_kind === "representative";
  const requestPayer = request.payer;
  const payerRef = useRef(requestPayer);
  const parents = request.representation?.representatives;
  const parentsRef = useRef(parents);
  const template = request.access_kind === "guardian" ? request.payer_self_template ?? null : null;
  const templateRef = useRef(template);
  const confirmedRef = useRef(replacementConfirmed);
  const textRef = useRef(text);
  useLayoutEffect(() => {
    answeredRef.current = answered;
    patientBirthRef.current = patientBirth;
    payerRef.current = requestPayer;
    parentsRef.current = parents;
    templateRef.current = template;
    confirmedRef.current = replacementConfirmed;
    textRef.current = text;
  }, [answered, patientBirth, requestPayer, parents, template, replacementConfirmed, text]);

  const save = useCallback(
    (snapshot: PayerDraft) => {
      const withConsent = (!snapshot.guardian_pays && !parentPaying) || serverAsksConsent;
      const keyOf = (value: PayerDraft) => JSON.stringify(payerInput(value, typed, withConsent));
      const edited = () => editsRef.current.made !== editsRef.current.handled;
      const fields = new Set(!edited() || (keyOf(snapshot) === keyOf(savedRef.current) && keyOf(snapshot) === keyOf(queuedDraftRef.current)) ? [] : ["payer"]);
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        if (!enabled || (answeredRef.current && !ownAccountOnly) || !edited()) return true;
        const edition = editsRef.current.made;
        const withConsent = (!snapshot.guardian_pays && !parentPaying) || serverAsksConsent;
        const input = payerInput(snapshot, typed, withConsent);
        const key = JSON.stringify(input);
        if (key === JSON.stringify(payerInput(savedRef.current, typed, withConsent))) {
          editsRef.current.handled = edition;
          if (rejectedRef.current !== null) {
            rejectedRef.current = null;
            setFieldError(null);
            onSaveState("saved");
          }
          return true;
        }
        if (!input) return false;
        if (key === rejectedRef.current) return false;
        if (!payerAnswerSavable(savedRef.current, snapshot, typed)) return false;
        if (input.email && !isValidEmailAddress(input.email)) {
          rejectedRef.current = key;
          setFieldError("payer_email");
          onSaveState("error");
          return false;
        }
        if (!payerPhoneAcceptable(input.phone, savedRef.current.phone)) {
          rejectedRef.current = key;
          setFieldError("payer_phone");
          onSaveState("error");
          return false;
        }
        if (input.email && isKnownNoMailEmail(input.email)) {
          rejectedRef.current = key;
          onSaveState("error");
          return false;
        }
        if (payerBornAfterPatient(snapshot, patientBirthRef.current)) {
          rejectedRef.current = key;
          setFieldError("payer_date_of_birth");
          setFieldErrorCode(PAYER_BORN_AFTER_PATIENT);
          onSaveState("error");
          return false;
        }
        const askReplacement = () => {
          const words = textRef.current;
          return Boolean(words) && window.confirm(words!.recipient.payerReplaceConfirm(payerOnFileName(payerRef.current)));
        };
        const keptPayer = () => {
          rejectedRef.current = key;
          setFieldError("payer");
          setFieldErrorCode(PAYER_REPLACEMENT_UNCONFIRMED);
          onSaveState("error");
          return false;
        };
        let confirmed = confirmedRef.current;
        const parentPays = payerAnswer(payerRef.current, templateRef.current) === "guardian";
        if (!confirmed && replacesThirdPartyPayer(thirdPartyPayerOnFile(payerRef.current, parentPays, parentsRef.current), input)) {
          if (!askReplacement()) return keptPayer();
          confirmed = true;
        }
        onSaveState("saving");
        try {
          const outcome = await saveLeadPayerWithConfirm(request.lead_id, input, confirmed, askReplacement);
          if (outcome.status === "declined") return keptPayer();
          const next = outcome.request;
          savedRef.current = draftFromPayer(next.payer);
          editsRef.current.handled = edition;
          rejectedRef.current = null;
          setFieldError(null);
          onSaveState("saved");
          onChange(next);
          return true;
        } catch (cause) {
          rejectedRef.current = cause instanceof ApiRequestError && cause.status === 422 ? key : null;
          const body = errorBody(cause);
          if (body?.code === PAYER_ANSWERED_BY_PAYER) {
            answeredRef.current = true;
            try {
              const fresh = await fetchMyLeadRequest(request.lead_id);
              if (fresh) {
                onChange(fresh);
                onSaveState("saved");
                return true;
              }
            } catch {
              void 0;
            }
            onSaveState("error");
            return false;
          }
          const field = body?.field;
          setFieldError(PAYER_FIELDS.includes(field as PayerField) ? (field as PayerField) : "payer");
          setFieldErrorCode(typeof body?.code === "string" ? body.code : null);
          onSaveState("error");
          return false;
        }
      });
    },
    [editsRef, enabled, enqueue, onChange, onSaveState, ownAccountOnly, parentPaying, request.lead_id, serverAsksConsent, typed],
  );

  useAutosave(draft, save);
  return { fieldError, fieldErrorCode: fieldError ? fieldErrorCode : null, savedRef, queuedDraftRef };
}

export const PayerSection = memo(function PayerSection({
  request,
  text,
  lang,
  identification,
  enqueue,
  onChange,
  onSaveState,
  ownAccountOnly: ownAccountOnlyProp,
  choices: choicesProp,
  flow: flowProp,
  recipient: recipientProp,
  question,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  identification?: IdentificationForm;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
  ownAccountOnly?: boolean;
  choices?: readonly PayerChoice[];
  flow?: RecipientFlow | null;
  recipient?: RecipientDraft | null;
  question?: string;
}) {
  const ownAccountOnly = ownAccountOnlyProp ?? false;
  const choices = choicesProp ?? DEFAULT_PAYER_CHOICES;
  const flow = flowProp ?? null;
  const recipient = recipientProp ?? null;
  const guardian = request.access_kind === "guardian";
  const typed = knowsPayerType(request);
  const template = guardian && typed ? (request.payer_self_template ?? null) : null;
  const otherParent = typed && choices.includes("other_parent") ? otherParentOf(request, recipient?.representative_id) : null;
  const answered = payerAnsweredByPayer(request);
  const [draft, setDraftState] = useState<PayerDraft>(() => {
    const parentPays = payerAnswer(request.payer, template) === "guardian";
    const fits = !flow || !recipient || payerFitsFlow(flow, request.payer, recipient, parentPays, request.representation?.representatives);
    const stored = fits ? draftFromPayer(request.payer, template) : unansweredPayerDraft(request.payer);
    const choice = payerChoiceOf(stored);
    return ownAccountOnly || !choice || choices.includes(choice) ? stored : unansweredPayerDraft(request.payer);
  });
  const editsRef = usePayerEdits();
  const setDraft = (change: (current: PayerDraft) => PayerDraft) => {
    editsRef.current.made += 1;
    setDraftState(change);
  };
  const { fieldError, fieldErrorCode, savedRef, queuedDraftRef } = usePayerAutosave({ request, draft, editsRef, enqueue, onChange, onSaveState, ownAccountOnly, text });
  const incomingPayer = useMemo(() => draftFromPayer(request.payer), [request.payer]);
  useServerDraftSync({
    incoming: incomingPayer,
    draft,
    savedRef,
    queuedDraftRef,
    setDraft: setDraftState,
    idOf: (field) => `lead-request-${payerFieldOfDraft(field)}`,
    enabled: !answered,
  });
  const contactRequired = (name: "payer_email" | "payer_phone" | "payer_country" | "payer_city") =>
    payerContactRequired(draft, request, name);
  const [messengerSameAsPhone, setMessengerSameAsPhone] = useState(
    () => Boolean(draft.messenger) && draft.messenger === draft.phone,
  );
  const serverAsksConsent = request.progress.missing_for_submit.includes("payer_contact_consent");
  const consentAsked = typed
    && ((!draft.guardian_pays && !(draft.representative_id && payerTypeOf(draft) === "person")
      && request.payer?.payer_kind !== "representative") || serverAsksConsent);
  const costConsent = { request, text, lang, enqueue, onChange, onSaveState };
  const today = appDateKey();
  const payerBirthLimits = useMemo(() => ({ min: "1900-01-01", max: today }), [today]);
  const payerBirth = useDateRefusal(lang, draft.date_of_birth, payerBirthLimits);
  const [consentAskedAgain, setConsentAskedAgain] = useState(false);

  if (answered && !ownAccountOnly) {
    const parentPays = payerAnswer(request.payer, template) === "guardian";
    return (
      <Section icon={Wallet} title={text.sectionPayer}>
        <div className="space-y-3" data-testid="lead-request-payer">
          <CabinetHint testId="lead-request-payer-answered">
            {text.payerAnsweredByPayer}
          </CabinetHint>
          <div data-testid="lead-request-payer-readonly">
            <SummaryRows rows={answeredPayerRows(request, text)} />
          </div>
          {costEstimateConsentAsked(request, parentPays) ? <CostEstimateConsent {...costConsent} /> : null}
        </div>
      </Section>
    );
  }

  const set = <K extends keyof PayerDraft>(field: K, value: PayerDraft[K]) => {
    const identityChanged = payerIdentityKey(withPayerField(draft, field, value)) !== payerIdentityKey(draft);
    if (identityChanged && (draft.contact_consent || request.payer?.cost_estimate_consent_at)) setConsentAskedAgain(true);
    else if (field === "contact_consent" && value === true) setConsentAskedAgain(false);
    setDraft((current) => withPayerField(current, field, value));
  };
  const choice = payerChoiceOf(draft);
  const choose = (next: string) => {
    if (next === choice) return;
    setDraft((current) => withPayerChoice(current, next, template, otherParent));
    if (identification?.draft.payment_background) identification.set("payment_background", "");
  };
  const thirdParty = draft.payer_kind === "third_party" && choice !== "other_parent";
  const payerType = typed ? payerTypeOf(draft) : "person";
  const organisation = payerType !== "person";
  const orgMask = typed && knowsOrganisationMask(request);
  const consentAt = request.payer?.contact_consent_at ?? null;
  const errorFor = (field: PayerField) =>
    fieldError === field
      ? field === "payer_email"
        ? fieldErrorCode === EMAIL_DOMAIN_NO_MAIL || fieldErrorCode === PAYER_EMAIL_DOMAIN_NO_MAIL
          ? emailDomainWarningText(draft.email, lang)
          : text.invalidEmail
        : field === "payer_phone"
          ? text.invalidPhone
          : field === "payer_date_of_birth" && fieldErrorCode === PAYER_BORN_AFTER_PATIENT
            ? text.payerBornAfterPatient
            : text.invalidField
      : undefined;
  const fieldProps = (field: PayerField) => ({
    id: `lead-request-${field}`,
    "aria-invalid": Boolean(errorFor(field)) || undefined,
    "aria-describedby": errorFor(field) ? `lead-request-${field}-error` : undefined,
  });
  const field = (name: PayerField, required = false, className?: string) => ({
    id: `lead-request-${name}`,
    label: payerFieldLabel(text, name, guardian, payerType),
    error: errorFor(name),
    required,
    className,
  });
  const otherParentName = otherParent ? [otherParent.first_name, otherParent.last_name].filter(Boolean).join(" ") : "";
  const choiceLabel = (value: PayerChoice) =>
    value === "self" && guardian
      ? text.recipient.payerSelfGuardian
      : value === "other_parent" && otherParentName
        ? `${text.recipient.payerOptions.other_parent} (${otherParentName})`
        : text.recipient.payerOptions[value];

  if (ownAccountOnly) {
    return (
      <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3" data-testid="lead-request-payer-own-account">
        {identification && draft.payer_kind ? (
          <>
            <LabeledField {...field("payer_own_account", true, "sm:col-span-2 lg:col-span-3")}>
              <YesNoSelect
                id="lead-request-payer_own_account"
                className="sm:max-w-[calc(50%-0.5rem)]"
                value={draft.acts_on_own_account}
                text={text}
                keepAnswer
                invalid={Boolean(errorFor("payer_own_account"))}
                onChange={(ownAccount) => set("acts_on_own_account", ownAccount)}
              />
            </LabeledField>
            {draft.acts_on_own_account === "no" ? (
              <LabeledField {...field("payer_beneficial_owner", true, "sm:col-span-2 lg:col-span-3")}>
                <textarea
                  {...fieldProps("payer_beneficial_owner")}
                  className={cn(textareaClass, "text-base md:text-sm")}
                  rows={3}
                  maxLength={2000}
                  autoComplete="off"
                  value={draft.beneficial_owner}
                  onChange={(event) => set("beneficial_owner", event.target.value)}
                />
              </LabeledField>
            ) : null}
          </>
        ) : null}
        {fieldError === "payer" ? (
          <p role="alert" className="text-xs text-destructive sm:col-span-2 lg:col-span-3">
            {text.notSaved}
          </p>
        ) : null}
      </div>
    );
  }

  return (
    <div className="space-y-3" data-testid="lead-request-payer">
      <Section icon={Wallet} title={text.recipient.payerSection}>
        <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
          <LabeledField
            {...field("payer_kind", true, "w-full max-w-xl sm:col-span-2 lg:col-span-3")}
            label={question ?? payerFieldLabel(text, "payer_kind", guardian, payerType)}
          >
            <NativeComboboxSelect
              {...fieldProps("payer_kind")}
              className={selectClass}
              value={choice}
              onChange={(event) => choose(event.target.value)}
            >
              <option value="">{text.choose}</option>
              {choices.map((value) => (
                <option key={value} value={value}>
                  {choiceLabel(value)}
                </option>
              ))}
            </NativeComboboxSelect>
          </LabeledField>
          {fieldError === "payer" ? (
            <p role="alert" className="text-xs text-destructive sm:col-span-2 lg:col-span-3" data-testid="lead-request-payer-not-saved">
              {fieldErrorCode === PAYER_REPLACEMENT_UNCONFIRMED ? text.recipient.payerReplaceKept : text.notSaved}
            </p>
          ) : null}
        </div>
      </Section>
      {thirdParty ? (
        <>
          <Section icon={UserRound} title={text.payerBlockPerson}>
            <div className={cn("grid gap-x-3 gap-y-2.5 sm:grid-cols-2 lg:grid-cols-3", !organisation && "2xl:grid-cols-4")}>
              {organisation ? (
                <>
                  <LabeledField {...field("payer_organisation_name", true, "sm:col-span-2")}>
                    <Input
                      {...fieldProps("payer_organisation_name")}
                      className={inputClass}
                      autoComplete="off"
                      maxLength={200}
                      value={draft.organisation_name}
                      onChange={(event) => set("organisation_name", event.target.value)}
                    />
                  </LabeledField>
                  {orgMask ? (
                    <>
                      <LabeledField {...field("payer_legal_form")}>
                        <Input
                          {...fieldProps("payer_legal_form")}
                          className={inputClass}
                          autoComplete="off"
                          maxLength={100}
                          value={draft.organisation_legal_form}
                          onChange={(event) => set("organisation_legal_form", event.target.value)}
                        />
                      </LabeledField>
                      <LabeledField {...field("payer_register_number")}>
                        <Input
                          {...fieldProps("payer_register_number")}
                          className={inputClass}
                          autoComplete="off"
                          maxLength={60}
                          value={draft.organisation_register_number}
                          onChange={(event) => set("organisation_register_number", event.target.value)}
                        />
                      </LabeledField>
                      <LabeledField {...field("payer_contact_name")}>
                        <Input
                          {...fieldProps("payer_contact_name")}
                          className={inputClass}
                          autoComplete="off"
                          maxLength={200}
                          value={draft.organisation_contact_name}
                          onChange={(event) => set("organisation_contact_name", event.target.value)}
                        />
                      </LabeledField>
                    </>
                  ) : null}
                  {identification ? (
                    <PaymentReasonField identification={identification} text={text} />
                  ) : null}
                </>
              ) : (
                <>
                  <LabeledField {...field("payer_first_name", true)}>
                    <Input
                      {...fieldProps("payer_first_name")}
                      className={inputClass}
                      autoComplete="off"
                      maxLength={PERSON_NAME_MAX}
                      value={draft.first_name}
                      onChange={(event) => set("first_name", event.target.value)}
                    />
                  </LabeledField>
                  <LabeledField {...field("payer_last_name", true)}>
                    <Input
                      {...fieldProps("payer_last_name")}
                      className={inputClass}
                      autoComplete="off"
                      maxLength={PERSON_NAME_MAX}
                      value={draft.last_name}
                      onChange={(event) => set("last_name", event.target.value)}
                    />
                  </LabeledField>
                  <LabeledField {...field("payer_citizenships", true)}>
                    <CitizenshipMultiSelect
                      id="lead-request-payer_citizenships"
                      value={draft.citizenships}
                      lang={lang}
                      placeholder={text.citizenshipsPlaceholder}
                      invalid={Boolean(errorFor("payer_citizenships"))}
                      onChange={(next) => set("citizenships", next)}
                    />
                  </LabeledField>
                  <LabeledField {...field("payer_date_of_birth")} error={payerBirth.message ?? errorFor("payer_date_of_birth")}>
                    {payerBirth.wrap(<Input
                      key={`payer_date_of_birth-${lang}`}
                      {...fieldProps("payer_date_of_birth")}
                      className={inputClass}
                      type="date"
                      autoComplete="off"
                      pickerLang={asLeadCabinetLang(lang) ?? undefined}
                      min="1900-01-01"
                      max={appDateKey()}
                      onPickerValidation={payerBirth.onPickerValidation}
                      value={draft.date_of_birth}
                      onChange={(event) => set("date_of_birth", event.target.value)}
                    />)}
                  </LabeledField>
                  {!typed ? (
                    <LabeledField {...field("payer_relationship", false, "sm:col-span-2 lg:col-span-3 2xl:col-span-4")}>
                      <Input
                        {...fieldProps("payer_relationship")}
                        className={inputClass}
                        autoComplete="off"
                        value={draft.relationship}
                        onChange={(event) => set("relationship", event.target.value)}
                      />
                    </LabeledField>
                  ) : draft.guardian_pays ? null : (
                    <>
                      <LabeledField {...field("payer_relationship_kind", true)}>
                        <NativeComboboxSelect
                          {...fieldProps("payer_relationship_kind")}
                          className={selectClass}
                          value={draft.relationship_kind}
                          onChange={(event) => setDraft((current) => withRelationshipKind(current, event.target.value))}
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
                          id="lead-request-payer_relationship"
                          label={guardian ? text.payerRelationshipOther : text.payerRelationshipOtherToYou}
                          error={errorFor("payer_relationship")}
                          required
                        >
                          <Input
                            {...fieldProps("payer_relationship")}
                            className={inputClass}
                            autoComplete="off"
                            value={draft.relationship}
                            onChange={(event) => set("relationship", event.target.value)}
                          />
                        </LabeledField>
                      ) : null}
                    </>
                  )}
                </>
              )}
            </div>
          </Section>
          <Section icon={Phone} title={text.payerBlockContact}>
            <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
              <LabeledField {...field("payer_email", organisation ? orgMask : contactRequired("payer_email"))}>
                <Input
                  {...fieldProps("payer_email")}
                  className={inputClass}
                  type="email"
                  autoComplete="off"
                  value={draft.email}
                  onChange={(event) => set("email", event.target.value)}
                />
                {errorFor("payer_email") ? null : <EmailDomainWarning email={draft.email} lang={lang} />}
              </LabeledField>
              <LabeledField {...field("payer_phone", !organisation && contactRequired("payer_phone"))}>
                <Input
                  {...fieldProps("payer_phone")}
                  className={inputClass}
                  type="tel"
                  autoComplete="off"
                  value={draft.phone}
                  onChange={(event) => {
                    const phone = event.target.value;
                    setDraft((current) => ({
                      ...current,
                      phone,
                      messenger: messengerSameAsPhone ? phone : current.messenger,
                    }));
                  }}
                />
              </LabeledField>
              {typed ? (
                <MessengerField
                  text={text}
                  label={payerFieldLabel(text, "payer_messenger", guardian, payerType)}
                  value={draft.messenger}
                  sameAsPhone={messengerSameAsPhone}
                  invalid={Boolean(errorFor("payer_messenger"))}
                  onSameAsPhone={(same) => {
                    setMessengerSameAsPhone(same);
                    if (same) setDraft((current) => ({ ...current, messenger: current.phone }));
                  }}
                  onChange={(messenger) => set("messenger", messenger)}
                />
              ) : null}
            </div>
          </Section>
          <Section icon={MapPin} title={organisation ? text.payerSeat : text.payerResidence}>
            <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
              <LabeledField {...field("payer_country", organisation || contactRequired("payer_country"))}>
                <CountrySelect
                  value={draft.country || null}
                  lang={lang}
                  className={selectClass}
                  aria-label={payerFieldLabel(text, "payer_country", guardian, payerType)}
                  onChange={(code) => set("country", code ?? "")}
                />
              </LabeledField>
              <LabeledField {...field("payer_city", !organisation && contactRequired("payer_city"))}>
                <Input
                  {...fieldProps("payer_city")}
                  className={inputClass}
                  autoComplete="off"
                  maxLength={PERSON_CITY_MAX}
                  value={draft.city}
                  onChange={(event) => set("city", event.target.value)}
                />
              </LabeledField>
              <LabeledField {...field("payer_address_supplement")}>
                <Input
                  {...fieldProps("payer_address_supplement")}
                  className={inputClass}
                  autoComplete="off"
                  maxLength={200}
                  value={draft.address_supplement}
                  onChange={(event) => set("address_supplement", event.target.value)}
                />
              </LabeledField>
              <LabeledField {...field("payer_street")}>
                <Input
                  {...fieldProps("payer_street")}
                  className={inputClass}
                  autoComplete="off"
                  value={draft.street}
                  onChange={(event) => set("street", event.target.value)}
                />
              </LabeledField>
              <LabeledField {...field("payer_zip")}>
                <Input
                  {...fieldProps("payer_zip")}
                  className={inputClass}
                  autoComplete="off"
                  value={draft.zip}
                  onChange={(event) => set("zip", event.target.value)}
                />
              </LabeledField>
            </div>
          </Section>
          {consentAsked || costEstimateConsentAsked(request, draft.guardian_pays) ? (
            <Section icon={ShieldCheck} title={text.payerBlockConsent}>
              <div className="space-y-3">
                {consentAskedAgain ? (
                  <ConsentNeededNote>{text.payerConsentAskedAgain}</ConsentNeededNote>
                ) : null}
                {consentAsked ? (
                  <PayerContactConsent
                    text={text}
                    guardian={guardian}
                    checked={draft.contact_consent}
                    consentAt={consentAt}
                    error={errorFor("payer_contact_consent")}
                    onChange={(checked) => set("contact_consent", checked)}
                  />
                ) : null}
                {costEstimateConsentAsked(request, draft.guardian_pays) ? <CostEstimateConsent {...costConsent} /> : null}
              </div>
            </Section>
          ) : null}
        </>
      ) : null}
    </div>
  );
});

export function PaymentReasonField({ identification, text }: { identification: IdentificationForm; text: LeadRequestText }) {
  const error = identification.errorFor("payment_background");
  return (
    <LabeledField
      id="lead-request-payment_background"
      label={text.recipient.paymentReason}
      error={error}
      className="sm:col-span-2 lg:col-span-3"
    >
      <IdentificationTextArea form={identification} field="payment_background" maxLength={2000} rows={3} />
    </LabeledField>
  );
}

export function MessengerField({
  text,
  label,
  value,
  sameAsPhone,
  invalid,
  onSameAsPhone,
  onChange,
}: {
  text: LeadRequestText;
  label: string;
  value: string;
  sameAsPhone: boolean;
  invalid: boolean;
  onSameAsPhone: (same: boolean) => void;
  onChange: (value: string) => void;
}) {
  return (
    <LabeledField
      id="lead-request-payer_messenger"
      label={label}
      error={invalid ? text.invalidField : undefined}
      aside={
        <label className="inline-flex min-h-10 cursor-pointer items-center gap-2 py-1 text-xs text-muted-foreground sm:min-h-0 sm:gap-1.5 sm:py-0">
          <input
            type="checkbox"
            aria-label={text.payerMessengerSameAsPhone}
            className={checkboxClass}
            checked={sameAsPhone}
            data-testid="lead-request-payer-messenger-same"
            onChange={(event) => onSameAsPhone(event.target.checked)}
          />
          {text.payerMessengerSameAsPhone}
        </label>
      }
    >
      <Input
        id="lead-request-payer_messenger"
        aria-invalid={invalid || undefined}
        className={inputClass}
        type="tel"
        autoComplete="off"
        maxLength={60}
        disabled={sameAsPhone}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
    </LabeledField>
  );
}

export function PayerContactConsent({
  text,
  guardian,
  checked,
  consentAt,
  error,
  onChange,
}: {
  text: LeadRequestText;
  guardian: boolean;
  checked: boolean;
  consentAt: string | null;
  error?: string;
  onChange: (checked: boolean) => void;
}) {
  const staffMode = useCabinetStaffMode();
  const [recordOpen, setRecordOpen] = useState(false);
  const change = (next: boolean) => {
    if (staffMode && next) {
      setRecordOpen(true);
      return;
    }
    if (staffMode) rememberPayerContactConsentRecord(null);
    setRecordOpen(false);
    onChange(next);
  };
  return (
    <div className="space-y-2 rounded-lg bg-card py-1 sm:py-2" data-testid="lead-request-payer-consent">
      <label className="flex min-h-11 cursor-pointer items-start gap-3 rounded-lg border border-border/60 bg-muted/20 p-3 text-sm transition-colors hover:bg-muted/35 sm:min-h-0 sm:border-transparent sm:bg-transparent sm:p-0 sm:hover:bg-transparent">
        <input
          type="checkbox"
          id="lead-request-payer_contact_consent"
          aria-label={payerFieldLabel(text, "payer_contact_consent", guardian)}
          className={cn(checkboxClass, "mt-0.5")}
          checked={checked}
          aria-invalid={Boolean(error) || undefined}
          aria-describedby={error ? "lead-request-payer_contact_consent-error" : undefined}
          onChange={(event) => change(event.target.checked)}
        />
        <span className="min-w-0 leading-snug">
          {payerFieldLabel(text, "payer_contact_consent", guardian)}
          <RequiredMark />
        </span>
      </label>
      <div className="space-y-1 pl-7 text-xs text-muted-foreground">
        {checked && consentAt ? (
          <p>
            <ConsentGivenChip>{text.consentGivenAt(formatPortalTimestamp(consentAt))}</ConsentGivenChip>
          </p>
        ) : null}
      </div>
      {staffMode && recordOpen && !checked ? (
        <StaffConsentRecordFields
          lang={LEAD_CABINET_LANGS.find((option) => leadRequestText(option.value) === text)?.value ?? "ru"}
          testId="lead-request-payer-consent"
          onRecord={(recorded) => {
            rememberPayerContactConsentRecord(recorded);
            setRecordOpen(false);
            onChange(true);
          }}
          onCancel={() => setRecordOpen(false)}
        />
      ) : null}
      {error ? (
        <p id="lead-request-payer_contact_consent-error" role="alert" className="text-xs text-destructive">
          {error}
        </p>
      ) : null}
    </div>
  );
}

export const CostEstimateConsent = memo(function CostEstimateConsent({
  request,
  text,
  lang,
  enqueue,
  onChange,
  onSaveState,
  className,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
  className?: string;
}) {
  const [pending, setPending] = useState<boolean | null>(null);
  const [failed, setFailed] = useState(false);
  const leadId = request.lead_id;
  const givenAt = request.payer?.cost_estimate_consent_at ?? null;
  const checked = pending ?? Boolean(givenAt);
  const id = "lead-request-payer_cost_estimate_consent";
  const staffMode = useCabinetStaffMode();
  const [recordOpen, setRecordOpen] = useState(false);

  async function change(consent: boolean, recorded: StaffConsentRecord | null = null) {
    if (staffMode && consent && !recorded) {
      setRecordOpen(true);
      return;
    }
    setPending(consent);
    setFailed(false);
    onSaveState("saving");
    await runWithCleanup(async () => {
      try {
        onChange(await enqueue(() => saveLeadPayerCostEstimateConsent(leadId, consent, recorded)));
        setRecordOpen(false);
        onSaveState("saved");
      } catch (cause) {
        setFailed(true);
        onSaveState("error");
        if (errorBody(cause)?.code === NO_THIRD_PARTY_PAYER) {
          try {
            const fresh = await fetchMyLeadRequest(leadId);
            if (fresh) onChange(fresh);
          } catch {
            void 0;
          }
        }
      }
    }, () => {
      setPending(null);
    });
  }

  return (
    <div
      className={cn("space-y-2 rounded-lg bg-card py-1 sm:py-2", className)}
      data-testid="lead-request-payer-cost-estimate-consent"
    >
      <label className="flex min-h-11 cursor-pointer items-start gap-3 rounded-lg border border-border/60 bg-muted/20 p-3 text-sm transition-colors hover:bg-muted/35 sm:min-h-0 sm:border-transparent sm:bg-transparent sm:p-0 sm:hover:bg-transparent">
        <input
          type="checkbox"
          id={id}
          aria-label={text.payerCostEstimateConsentLabel}
          className={cn(checkboxClass, "mt-0.5")}
          checked={checked}
          disabled={pending !== null}
          aria-invalid={failed || undefined}
          aria-describedby={failed ? `${id}-error` : undefined}
          onChange={(event) => void change(event.target.checked)}
        />
        <span className="min-w-0 leading-snug">
          {text.payerCostEstimateConsentLabel}
          <RequiredMark />
        </span>
      </label>
      {checked && givenAt ? (
        <div className="pl-7 text-xs text-muted-foreground">
          <ConsentGivenChip>{text.consentGivenAt(formatPortalTimestamp(givenAt))}</ConsentGivenChip>
        </div>
      ) : null}
      {staffMode && recordOpen && !checked ? (
        <StaffConsentRecordFields lang={lang} testId="lead-request-payer-cost-estimate-consent" busy={pending !== null}
          onRecord={(recorded) => void change(true, recorded)} onCancel={() => setRecordOpen(false)} />
      ) : null}
      {failed ? (
        <p id={`${id}-error`} role="alert" className="text-xs text-destructive">
          {text.notSaved}
        </p>
      ) : null}
    </div>
  );
});
