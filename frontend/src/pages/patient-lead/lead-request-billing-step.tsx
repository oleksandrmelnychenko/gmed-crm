import { Suspense, lazy, memo, useMemo } from "react";
import { LoaderCircle, ShieldPlus } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { inputClass, selectClass } from "@/components/record-workspace/primitives/design-tokens";

import type { LeadRequest } from "./lead-request-api";
import { BillingSections } from "./lead-request-billing";
import { useIdentificationForm } from "./lead-request-identification";
import { InvoiceRecipientSection } from "./lead-request-invoice-recipient";
import { payerAnswer, withInsuranceAnswer, type SaveState } from "./lead-request-model";
import { CabinetSection as Section, FormField, LabeledField, SECTION_ANCHORS, type RequestQueue } from "./lead-request-parts";
import { PayerSection } from "./lead-request-payer-section";
import { draftFromRecipient, flowOf, knowsRecipient, payerChoices, payerFitsFlow } from "./lead-request-recipient-model";
import { StepFrame, usePartStates, usePersonalForm, type StepProps } from "./lead-request-step-frame";
import { childSectionTitle, hasInsuranceLabel, type LeadRequestText } from "./lead-request-text";

const LazyPayerQuestionnaireSection = lazy(() =>
  import("./lead-request-payer-questionnaire").then((module) => ({
    default: module.PayerQuestionnaireSection,
  })),
);

const InsuranceSection = memo(function InsuranceSection({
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
  const { draft, set, setDraft, errorFor, fieldProps } = usePersonalForm({
    request,
    text,
    enqueue,
    onChange,
    onSaveState,
  });
  return (
    <Section icon={ShieldPlus} title={childSectionTitle(text, "insurance", request.minor)}>
      <div className="grid gap-x-3 gap-y-2.5 sm:grid-cols-2 cabinet-form-grid" data-testid="lead-request-insurance">
        <LabeledField
          id="lead-request-has_insurance"
          label={hasInsuranceLabel(text, request)}
          error={errorFor("has_insurance")}
          question
          className="w-full max-w-xl"
        >
          <NativeComboboxSelect
            {...fieldProps("has_insurance")}
            className={selectClass}
            value={draft.has_insurance}
            onChange={(event) => setDraft((current) => withInsuranceAnswer(current, event.target.value))}
          >
            <option value="">{text.choose}</option>
            <option value="yes">{text.insuranceAnswerOptions.yes}</option>
            <option value="no">{text.insuranceAnswerOptions.no}</option>
          </NativeComboboxSelect>
        </LabeledField>
        {draft.has_insurance === "yes" ? (
          <>
            <FormField field="insurance_type" text={text} error={errorFor("insurance_type")} required>
              <NativeComboboxSelect
                {...fieldProps("insurance_type")}
                className={selectClass}
                value={draft.insurance_type}
                onChange={(event) => set("insurance_type", event.target.value)}
              >
                <option value="">{text.choose}</option>
                {(Object.keys(text.insuranceTypeOptions) as Array<keyof LeadRequestText["insuranceTypeOptions"]>).map((value) => (
                  <option key={value} value={value}>
                    {text.insuranceTypeOptions[value]}
                  </option>
                ))}
                {draft.insurance_type === "self_pay" ? <option value="self_pay">{text.insuranceTypeSelfPay}</option> : null}
              </NativeComboboxSelect>
            </FormField>
            <FormField field="insurance_provider" text={text} error={errorFor("insurance_provider")} required={draft.insurance_type !== "self_pay"}>
              <Input
                {...fieldProps("insurance_provider")}
                className={inputClass}
                autoComplete="off"
                value={draft.insurance_provider}
                onChange={(event) => set("insurance_provider", event.target.value)}
              />
            </FormField>
            <FormField field="insurance_number" text={text} error={errorFor("insurance_number")} required={draft.insurance_type !== "self_pay"}>
              <Input
                {...fieldProps("insurance_number")}
                className={inputClass}
                autoComplete="off"
                value={draft.insurance_number}
                onChange={(event) => set("insurance_number", event.target.value)}
              />
            </FormField>
            <FormField field="insurance_covers_germany" text={text} error={errorFor("insurance_covers_germany")}>
              <NativeComboboxSelect
                {...fieldProps("insurance_covers_germany")}
                className={selectClass}
                value={draft.insurance_covers_germany}
                onChange={(event) => set("insurance_covers_germany", event.target.value)}
              >
                <option value="">{text.notStated}</option>
                {(Object.keys(text.insuranceCoverageOptions) as Array<keyof LeadRequestText["insuranceCoverageOptions"]>).map((value) => (
                  <option key={value} value={value}>
                    {text.insuranceCoverageOptions[value]}
                  </option>
                ))}
              </NativeComboboxSelect>
            </FormField>
          </>
        ) : null}
      </div>
    </Section>
  );
});

const THIRD_PARTY_NON_PAYER_FLOW = { recipient: "third_party", isPayer: "no" } as const;

type BillingPayerBlockProps = {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  partState: (part: string) => (state: SaveState) => void;
  flowKnown: boolean;
  guardian: boolean;
};

function BillingPayerBlockContent({
  request,
  text,
  lang,
  enqueue,
  onChange,
  partState,
  flowKnown,
  guardian,
  identification,
}: BillingPayerBlockProps & { identification?: ReturnType<typeof useIdentificationForm> }) {
  const legacyPayerChoices = useMemo(
    () => (
      !flowKnown && request.payer !== undefined
        ? payerChoices(
          THIRD_PARTY_NON_PAYER_FLOW,
          request,
          guardian ? (request.payer_self_template ?? null) : null,
        )
        : undefined
    ),
    [flowKnown, guardian, request],
  );
  if (request.billing && flowKnown && request.payer !== undefined) {
    return (
      <div id={SECTION_ANCHORS.payer} className="scroll-mt-4 space-y-3">
        <InvoiceRecipientSection
          request={request}
          text={text}
          lang={lang}
          identification={identification}
          enqueue={enqueue}
          onChange={onChange}
          partState={partState}
        />
      </div>
    );
  }
  if (!flowKnown && request.payer !== undefined) {
    return (
      <div id={SECTION_ANCHORS.payer} className="scroll-mt-4 space-y-3">
        <PayerSection
          key={request.payer?.answered_by_payer ? "payer-answered" : "payer"}
          request={request}
          text={text}
          lang={lang}
          identification={identification}
          enqueue={enqueue}
          onChange={onChange}
          onSaveState={partState("payer")}
          choices={legacyPayerChoices}
        />
      </div>
    );
  }
  return null;
}

const BillingPayerBlockWithIdentification = memo(function BillingPayerBlockWithIdentification(props: BillingPayerBlockProps) {
  const identification = useIdentificationForm({
    request: props.request,
    text: props.text,
    enqueue: props.enqueue,
    onChange: props.onChange,
    onSaveState: props.partState("identification"),
  });
  return <BillingPayerBlockContent {...props} identification={identification} />;
});

const BillingPayerBlockWithoutIdentification = memo(function BillingPayerBlockWithoutIdentification(props: BillingPayerBlockProps) {
  return <BillingPayerBlockContent {...props} />;
});

export function BillingStep({ request, text, enqueue, onChange, lang, missing, nav }: StepProps) {
  const parts = usePartStates();
  const withIdentification = request.identification !== undefined;
  const guardian = request.access_kind === "guardian";
  const flowKnown = knowsRecipient(request);
  const recipient = draftFromRecipient(request.billing);
  const payerNamed = Boolean(request.payer) && (!flowKnown || payerFitsFlow(flowOf(recipient), request.payer, recipient,
    payerAnswer(request.payer, request.payer_self_template) === "guardian" || request.billing?.payment_route_by === "guardian", request.representation?.representatives));
  const ownRouteAfterSend = Boolean(request.submitted_at) && request.billing?.payment_route_by === "guardian";
  const paymentRoute = request.billing ? (
    <div id={SECTION_ANCHORS.paymentRoute} className="scroll-mt-4 space-y-3">
      <BillingSections
        request={request}
        billing={request.billing}
        text={text}
        lang={lang}
        enqueue={enqueue}
        onChange={onChange}
        onSaveState={parts.on("billing")}
        part="method"
      />
    </div>
  ) : null;
  const payerQuestionnaire = request.payer_questionnaire ? (
    <Suspense
      fallback={
        <div role="status" data-lead-step-loading="true" className="flex items-center gap-2 rounded-xl border border-border/60 bg-card p-4 text-sm text-muted-foreground">
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
        </div>
      }
    >
      <LazyPayerQuestionnaireSection
        request={request}
        text={text}
        lang={lang}
        enqueue={enqueue}
        onChange={onChange}
        onSaveState={parts.on("payerQuestionnaire")}
      />
    </Suspense>
  ) : null;
  return (
    <StepFrame
      testId="lead-request-step-billing"
      step="billing"
      request={request}
      text={text}
      missing={missing}
      nav={nav}
      saveState={parts.state}
      open={request.submitted_at && (request.payer_questionnaire || ownRouteAfterSend) ? <>{ownRouteAfterSend ? paymentRoute : null}{request.payer_questionnaire ? payerQuestionnaire : null}</> : undefined}
    >
      <InsuranceSection
        request={request}
        text={text}
        enqueue={enqueue}
        onChange={onChange}
        onSaveState={parts.on("personal")}
      />
      {request.payer !== undefined ? (
        withIdentification ? (
          <BillingPayerBlockWithIdentification
            request={request}
            text={text}
            lang={lang}
            enqueue={enqueue}
            onChange={onChange}
            partState={parts.on}
            flowKnown={flowKnown}
            guardian={guardian}
          />
        ) : (
          <BillingPayerBlockWithoutIdentification
            request={request}
            text={text}
            lang={lang}
            enqueue={enqueue}
            onChange={onChange}
            partState={parts.on}
            flowKnown={flowKnown}
            guardian={guardian}
          />
        )
      ) : null}
      {request.billing && !flowKnown ? (
        <BillingSections
          request={request}
          billing={request.billing}
          text={text}
          lang={lang}
          enqueue={enqueue}
          onChange={onChange}
          onSaveState={parts.on("billing")}
          part="invoice"
        />
      ) : null}
      {request.billing && flowKnown && payerNamed && request.follow_up !== undefined && !ownRouteAfterSend ? (
        <div id={SECTION_ANCHORS.paymentRoute} className="scroll-mt-4 space-y-3">
          <BillingSections
            request={request}
            billing={request.billing}
            text={text}
            lang={lang}
            enqueue={enqueue}
            onChange={onChange}
            onSaveState={parts.on("billing")}
            part="method"
          />
        </div>
      ) : null}
      {request.payer_questionnaire && !request.submitted_at ? payerQuestionnaire : null}
      {request.billing && request.follow_up === undefined ? (
        <div id={SECTION_ANCHORS.paymentRoute} className="scroll-mt-4 space-y-3">
          <BillingSections
            request={request}
            billing={request.billing}
            text={text}
            lang={lang}
            enqueue={enqueue}
            onChange={onChange}
            onSaveState={parts.on("route")}
            part="route"
          />
        </div>
      ) : null}
    </StepFrame>
  );
}
