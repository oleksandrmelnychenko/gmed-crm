import { memo, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { CircleAlert, MapPin, Phone, ShieldCheck, UserRound } from "lucide-react";

import { Button } from "@/components/ui/button";
import { CitizenshipMultiSelect } from "@/components/ui/citizenship-multi-select";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import { inputClass, selectClass } from "@/components/record-workspace/primitives/design-tokens";
import { appDateKey } from "@/lib/app-time-zone";

import { INQUIRY_CONSENT, type LeadRequest } from "./lead-request-api";
import { DateRefusal } from "./lead-request-date-refusal";
import { ContactChannelsField, IdentificationFormField, useIdentificationForm } from "./lead-request-identification";
import { consentText, languageName, type SaveState } from "./lead-request-model";
import { CabinetSection as Section, ConsentCheckbox, FormField, SECTION_ANCHORS, type RequestQueue } from "./lead-request-parts";
import { RepresentationSection, type ChildAddress } from "./lead-request-representation";
import { hasChildAddress } from "./lead-request-representation-model";
import { EMPTY_EXTRA_MISSING, GRID, StepFrame, cabinetLanguageOptions, usePartStates, usePersonalForm, type StepProps } from "./lead-request-step-frame";
import { inquiryConsentMissing } from "./lead-request-steps";
import { asLeadCabinetLang, childSectionTitle, type LeadRequestText } from "./lead-request-text";
import { nameNeedsLatinSpelling, suggestPassportSpelling } from "./name-transliteration";

const CYRILLIC_RE = /\p{Script=Cyrillic}/u;

type PersonCoreProps = {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onPersonalState: (state: SaveState) => void;
  onIdentificationState: (state: SaveState) => void;
  childAddressRef: RefObject<ChildAddress | null>;
  onChildAddressReady: (ready: boolean) => void;
};

function PersonCoreFields({
  request,
  text,
  lang,
  enqueue,
  onChange,
  onPersonalState,
  identification,
  childAddressRef,
  onChildAddressReady,
}: Omit<PersonCoreProps, "onIdentificationState"> & {
  identification: ReturnType<typeof useIdentificationForm> | null;
}) {
  const personal = usePersonalForm({ request, text, enqueue, onChange, onSaveState: onPersonalState });
  const { draft, set, errorFor, fieldProps } = personal;
  const addressReady = hasChildAddress(draft);
  const prevReadyRef = useRef(addressReady);
  useLayoutEffect(() => {
    childAddressRef.current = draft;
    if (prevReadyRef.current !== addressReady) {
      prevReadyRef.current = addressReady;
      onChildAddressReady(addressReady);
    }
  }, [addressReady, childAddressRef, draft, onChildAddressReady]);

  const withIdentification = identification !== null;
  const dobLocked = request.access_kind === "guardian" && Boolean(request.personal_data.date_of_birth);
  const showLatinNameHint = CYRILLIC_RE.test(draft.first_name) || CYRILLIC_RE.test(draft.last_name) || CYRILLIC_RE.test(draft.middle_name);
  const cabinetLang = asLeadCabinetLang(lang);
  const showNamePassportHint = showLatinNameHint || cabinetLang === "ru" || cabinetLang === "uk";
  const today = appDateKey();
  const birthDateLimits = useMemo(() => ({ min: "1900-01-01", max: today }), [today]);
  const languageOptions = useMemo(() => cabinetLanguageOptions(lang, draft.primary_language), [lang, draft.primary_language]);
  const nameNeedsLatin = (field: "first_name" | "last_name" | "middle_name") =>
    Boolean(draft[field].trim()) && nameNeedsLatinSpelling(draft[field]);
  const nameCorrection = (field: "first_name" | "last_name" | "middle_name") => {
    if (!nameNeedsLatin(field)) return null;
    const suggestion = suggestPassportSpelling(draft[field], cabinetLang);
    return (
      <span
        id={`lead-request-${field}-latin-hint`}
        role="status"
        className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs leading-5 text-amber-800 dark:text-amber-300"
      >
        <span>{text.namePassportCorrection}</span>
        {suggestion ? (
          <>
            <span>{text.namePassportSuggestion.replace("{name}", suggestion)}</span>
            <Button
              type="button"
              size="xs"
              className="h-auto min-h-10 whitespace-normal px-3 py-1.5 sm:h-6 sm:min-h-0 sm:px-2 sm:py-0.5"
              data-testid={`lead-request-${field}-latin-apply`}
              onClick={() => set(field, suggestion)}
            >
              {text.namePassportApply}
            </Button>
          </>
        ) : null}
      </span>
    );
  };
  const nameFieldProps = (field: "first_name" | "last_name" | "middle_name") => {
    const props = fieldProps(field);
    return {
      ...props,
      "aria-describedby": [props["aria-describedby"], showNamePassportHint ? "lead-request-name-passport-hint" : null, nameNeedsLatin(field) ? `lead-request-${field}-latin-hint` : null].filter(Boolean).join(" "),
    };
  };
  const dobProps = fieldProps("date_of_birth");
  return (
    <>
      <Section icon={UserRound} title={childSectionTitle(text, "person", request.minor)}>
        {showNamePassportHint ? (
          <StatusChip id="lead-request-name-passport-hint" tone="warning" className="flex items-start rounded-lg px-2.5 py-1.5">
            <CircleAlert aria-hidden="true" className="mt-[3px]" />
            <span>{text.namePassportHint}</span>
          </StatusChip>
        ) : null}
        <div className={GRID}>
          {identification && !request.minor ? (
            <IdentificationFormField form={identification} field="salutation" text={text}>
              <NativeComboboxSelect
                id="lead-request-salutation"
                className={selectClass}
                value={identification.draft.salutation}
                onChange={(event) => identification.set("salutation", event.target.value)}
              >
                <option value="">{text.choose}</option>
                {(Object.keys(text.salutationOptions) as Array<keyof LeadRequestText["salutationOptions"]>).map((value) => (
                  <option key={value} value={value}>
                    {text.salutationOptions[value]}
                  </option>
                ))}
              </NativeComboboxSelect>
            </IdentificationFormField>
          ) : null}
          <FormField
            field="first_name"
            text={text}
            error={errorFor("first_name")}
            required
            className={withIdentification ? "sm:col-start-1 lg:col-start-auto" : undefined}
          >
            <Input
              {...nameFieldProps("first_name")}
              className={inputClass}
              autoComplete="given-name"
              maxLength={100}
              value={draft.first_name}
              onChange={(event) => set("first_name", event.target.value)}
            />
            {nameCorrection("first_name")}
          </FormField>
          <FormField field="last_name" text={text} error={errorFor("last_name")} required>
            <Input
              {...nameFieldProps("last_name")}
              className={inputClass}
              autoComplete="family-name"
              maxLength={100}
              value={draft.last_name}
              onChange={(event) => set("last_name", event.target.value)}
            />
            {nameCorrection("last_name")}
          </FormField>
          <FormField field="middle_name" text={text} error={errorFor("middle_name")}>
            <Input
              {...nameFieldProps("middle_name")}
              className={inputClass}
              autoComplete="additional-name"
              maxLength={100}
              value={draft.middle_name}
              onChange={(event) => set("middle_name", event.target.value)}
            />
            {nameCorrection("middle_name")}
          </FormField>
          <DateRefusal lang={lang} value={draft.date_of_birth} limits={birthDateLimits}>{(birthDate) => {
            const describedParts: string[] = [];
            if (dobProps["aria-describedby"]) describedParts.push(dobProps["aria-describedby"]);
            if (birthDate.message) describedParts.push("lead-request-date_of_birth-error");
            if (dobLocked) describedParts.push("lead-request-date_of_birth-locked");
            const dobDescribedBy = describedParts.length > 0 ? describedParts.join(" ") : undefined;
            return (
              <FormField field="date_of_birth" text={text} error={birthDate.message ?? errorFor("date_of_birth")} required>
                {birthDate.wrap(<Input
                  key={`date_of_birth-${lang}`}
                  {...dobProps}
                  className={inputClass}
                  type="date"
                  autoComplete="bday"
                  pickerLang={cabinetLang ?? undefined}
                  max={today}
                  min="1900-01-01"
                  onPickerValidation={birthDate.onPickerValidation}
                  disabled={dobLocked}
                  aria-describedby={dobDescribedBy}
                  value={draft.date_of_birth}
                  onChange={(event) => set("date_of_birth", event.target.value)}
                />)}
                {dobLocked ? (
                  <StatusChip id="lead-request-date_of_birth-locked" data-testid="lead-request-date_of_birth-locked" role="status" tone="warning" className="mt-2 flex items-start rounded-lg whitespace-normal px-2.5 py-1.5 text-left"><CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" /><span className="min-w-0 break-words">
                    {text.dobStaffOnly}
                  </span></StatusChip>
                ) : null}
              </FormField>
            );
          }}</DateRefusal>
          <FormField field="legal_sex" text={text} error={errorFor("legal_sex")} required>
            <NativeComboboxSelect
              {...fieldProps("legal_sex")}
              className={selectClass}
              value={draft.legal_sex}
              onChange={(event) => set("legal_sex", event.target.value)}
            >
              <option value="">{text.choose}</option>
              {(Object.keys(text.legalSexOptions) as Array<keyof LeadRequestText["legalSexOptions"]>).map((value) => (
                <option key={value} value={value}>
                  {text.legalSexOptions[value]}
                </option>
              ))}
            </NativeComboboxSelect>
          </FormField>
          <FormField field="citizenships" text={text} error={errorFor("citizenships")} required className="sm:col-span-2">
            <CitizenshipMultiSelect
              id="lead-request-citizenships"
              maxItems={5}
              value={draft.citizenships}
              lang={lang}
              placeholder={text.citizenshipsPlaceholder}
              invalid={Boolean(errorFor("citizenships"))}
              onChange={(next) => set("citizenships", next)}
            />
          </FormField>
        </div>
      </Section>

      <Section icon={MapPin} title={childSectionTitle(text, "address", request.minor)}>
        <div className={GRID}>
          <FormField field="address_supplement" text={text} error={errorFor("address_supplement")} className="sm:col-span-2">
            <Input
              {...fieldProps("address_supplement")}
              className={inputClass}
              autoComplete="address-line2"
              maxLength={200}
              value={draft.address_supplement}
              onChange={(event) => set("address_supplement", event.target.value)}
            />
          </FormField>
          <FormField field="street_address" text={text} error={errorFor("street_address")} required className="sm:col-span-2">
            <Input
              {...fieldProps("street_address")}
              className={inputClass}
              autoComplete="street-address"
              maxLength={200}
              value={draft.street_address}
              onChange={(event) => set("street_address", event.target.value)}
            />
          </FormField>
          <FormField field="zip_code" text={text} error={errorFor("zip_code")} required>
            <Input
              {...fieldProps("zip_code")}
              className={inputClass}
              autoComplete="postal-code"
              maxLength={20}
              value={draft.zip_code}
              onChange={(event) => set("zip_code", event.target.value)}
            />
          </FormField>
          <FormField field="city" text={text} error={errorFor("city")} required>
            <Input
              {...fieldProps("city")}
              className={inputClass}
              autoComplete="address-level2"
              maxLength={120}
              value={draft.city}
              onChange={(event) => set("city", event.target.value)}
            />
          </FormField>
          <FormField field="country" text={text} error={errorFor("country")} required>
            <CountrySelect
              value={draft.country || null}
              lang={lang}
              className={selectClass}
              aria-label={text.fields.country}
              onChange={(code) => set("country", code ?? "")}
            />
          </FormField>
        </div>
      </Section>
      <Section icon={Phone} title={childSectionTitle(text, "contact", request.minor)}>
        <div className={GRID}>
          <FormField
            field="phone"
            text={text}
            error={errorFor("phone")}
            required={!request.minor}
            label={request.minor ? text.childPhone : undefined}
          >
            <Input
              {...fieldProps("phone")}
              className={inputClass}
              type="tel"
              autoComplete="tel"
              value={draft.phone}
              onChange={(event) => set("phone", event.target.value)}
            />
          </FormField>
          <FormField field="primary_language" text={text} error={errorFor("primary_language")}>
            <NativeComboboxSelect
              {...fieldProps("primary_language")}
              className={selectClass}
              value={draft.primary_language}
              onChange={(event) => set("primary_language", event.target.value)}
            >
              <option value="">{text.choose}</option>
              {languageOptions.map((option) => (
                <option key={option.value} value={option.value}>
                  {languageName(option.value, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
          </FormField>
        </div>
        {identification ? <ContactChannelsField form={identification} text={text} /> : null}
      </Section>
    </>
  );
}

const PersonCoreWithIdentification = memo(function PersonCoreWithIdentification({
  request,
  text,
  lang,
  enqueue,
  onChange,
  onPersonalState,
  onIdentificationState,
  childAddressRef,
  onChildAddressReady,
}: PersonCoreProps) {
  const identification = useIdentificationForm({ request, text, enqueue, onChange, onSaveState: onIdentificationState });
  return (
    <PersonCoreFields
      request={request}
      text={text}
      lang={lang}
      enqueue={enqueue}
      onChange={onChange}
      onPersonalState={onPersonalState}
      identification={identification}
      childAddressRef={childAddressRef}
      onChildAddressReady={onChildAddressReady}
    />
  );
});

const PersonCoreWithoutIdentification = memo(function PersonCoreWithoutIdentification({
  request,
  text,
  lang,
  enqueue,
  onChange,
  onPersonalState,
  childAddressRef,
  onChildAddressReady,
}: Omit<PersonCoreProps, "onIdentificationState">) {
  return (
    <PersonCoreFields
      request={request}
      text={text}
      lang={lang}
      enqueue={enqueue}
      onChange={onChange}
      onPersonalState={onPersonalState}
      identification={null}
      childAddressRef={childAddressRef}
      onChildAddressReady={onChildAddressReady}
    />
  );
});

export function PersonStep({ request, text, lang, enqueue, onChange, missing, nav }: StepProps) {
  const parts = usePartStates();
  const childAddressRef = useRef<ChildAddress | null>(null);
  const [childAddressReady, setChildAddressReady] = useState(() => hasChildAddress(request.personal_data));
  const consentMissing = useMemo(
    () => (inquiryConsentMissing(request) ? [{ label: text.sectionConsent, field: "inquiry_consent" }] : EMPTY_EXTRA_MISSING),
    [request, text.sectionConsent],
  );
  const sent = Boolean(request.submitted_at);
  const consentSection = (
    <Section icon={ShieldCheck} title={text.sectionConsent} compact>
      <ConsentCheckbox
        request={request}
        purpose={INQUIRY_CONSENT}
        text={text}
        lang={lang}
        enqueue={enqueue}
        onChange={onChange}
        label={consentText(request, INQUIRY_CONSENT, lang) || text.inquiryConsentLabel}
        testId="lead-request-inquiry-consent"
        privacyLink
        invalidText={nav.missingShown && inquiryConsentMissing(request) ? text.inquiryConsentRequired : null}
      />
    </Section>
  );
  return (
    <StepFrame
      testId="lead-request-step-person"
      step="person"
      request={request}
      text={text}
      missing={missing}
      extraMissing={consentMissing}
      nav={nav}
      saveState={parts.state}
      open={sent ? consentSection : undefined}
    >
      {request.identification !== undefined ? (
        <PersonCoreWithIdentification
          request={request}
          text={text}
          lang={lang}
          enqueue={enqueue}
          onChange={onChange}
          onPersonalState={parts.on("personal")}
          onIdentificationState={parts.on("identification")}
          childAddressRef={childAddressRef}
          onChildAddressReady={setChildAddressReady}
        />
      ) : (
        <PersonCoreWithoutIdentification
          request={request}
          text={text}
          lang={lang}
          enqueue={enqueue}
          onChange={onChange}
          onPersonalState={parts.on("personal")}
          childAddressRef={childAddressRef}
          onChildAddressReady={setChildAddressReady}
        />
      )}

      {request.representation ? (
        <div id={SECTION_ANCHORS.representatives} className="scroll-mt-4 space-y-3">
          <RepresentationSection
            childAddressRef={childAddressRef}
            childAddressReady={childAddressReady}
            key={request.minor ? "minor" : "adult"}
            request={request}
            text={text}
            lang={lang}
            enqueue={enqueue}
            onChange={onChange}
            onSaveState={parts.on("representation")}
            mode="base"
            stepMissing={missing}
          />
        </div>
      ) : null}
      {sent ? null : consentSection}
    </StepFrame>
  );
}

const ContactChannelsSection = memo(function ContactChannelsSection({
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
  const identification = useIdentificationForm({ request, text, enqueue, onChange, onSaveState });
  return <ContactChannelsField form={identification} text={text} />;
});

export function ContactStep({ request, text, lang, enqueue, onChange, missing, nav }: StepProps) {
  const parts = usePartStates();
  const { draft, set, errorFor, fieldProps } = usePersonalForm({
    request,
    text,
    enqueue,
    onChange,
    onSaveState: parts.on("personal"),
  });
  const withIdentification = request.identification !== undefined;
  const languageOptions = useMemo(
    () => cabinetLanguageOptions(lang, draft.primary_language),
    [lang, draft.primary_language],
  );

  return (
    <StepFrame testId="lead-request-step-contact" step="contact" request={request} text={text} missing={missing} nav={nav} saveState={parts.state}>
      <Section icon={MapPin} title={childSectionTitle(text, "address", request.minor)}>
        <div className={GRID}>
          <FormField field="address_supplement" text={text} error={errorFor("address_supplement")} className="sm:col-span-2">
            <Input
              {...fieldProps("address_supplement")}
              className={inputClass}
              autoComplete="address-line2"
              maxLength={200}
              value={draft.address_supplement}
              onChange={(event) => set("address_supplement", event.target.value)}
            />
          </FormField>
          <FormField field="street_address" text={text} error={errorFor("street_address")} required className="sm:col-span-2">
            <Input
              {...fieldProps("street_address")}
              className={inputClass}
              autoComplete="street-address"
              value={draft.street_address}
              onChange={(event) => set("street_address", event.target.value)}
            />
          </FormField>
          <FormField field="zip_code" text={text} error={errorFor("zip_code")} required>
            <Input
              {...fieldProps("zip_code")}
              className={inputClass}
              autoComplete="postal-code"
              value={draft.zip_code}
              onChange={(event) => set("zip_code", event.target.value)}
            />
          </FormField>
          <FormField field="city" text={text} error={errorFor("city")} required>
            <Input
              {...fieldProps("city")}
              className={inputClass}
              autoComplete="address-level2"
              value={draft.city}
              onChange={(event) => set("city", event.target.value)}
            />
          </FormField>
          <FormField field="country" text={text} error={errorFor("country")} required>
            <CountrySelect
              value={draft.country || null}
              lang={lang}
              className={selectClass}
              aria-label={text.fields.country}
              onChange={(code) => set("country", code ?? "")}
            />
          </FormField>
        </div>
      </Section>
      <Section icon={Phone} title={childSectionTitle(text, "contact", request.minor)}>
        <div className={GRID}>
          <FormField field="phone" text={text} error={errorFor("phone")}>
            <Input
              {...fieldProps("phone")}
              className={inputClass}
              type="tel"
              autoComplete="tel"
              value={draft.phone}
              onChange={(event) => set("phone", event.target.value)}
            />
          </FormField>
          <FormField field="primary_language" text={text} error={errorFor("primary_language")}>
            <NativeComboboxSelect
              {...fieldProps("primary_language")}
              className={selectClass}
              value={draft.primary_language}
              onChange={(event) => set("primary_language", event.target.value)}
            >
              <option value="">{text.choose}</option>
              {languageOptions.map((option) => (
                <option key={option.value} value={option.value}>
                  {languageName(option.value, lang)}
                </option>
              ))}
            </NativeComboboxSelect>
          </FormField>
        </div>
        {withIdentification ? (
          <ContactChannelsSection
            request={request}
            text={text}
            enqueue={enqueue}
            onChange={onChange}
            onSaveState={parts.on("identification")}
          />
        ) : null}
      </Section>
    </StepFrame>
  );
}
