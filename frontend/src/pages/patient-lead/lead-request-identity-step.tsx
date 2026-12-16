import { memo } from "react";
import { IdCard } from "lucide-react";

import { INQUIRY_CONSENT, type LeadRequest } from "./lead-request-api";
import { staffForChild } from "./lead-request-access";
import { IdentityDocumentDataFields, IdentityDocumentSection, useIdentificationForm } from "./lead-request-identification";
import { LeadRequestIdentityRecognition } from "./lead-request-identity-recognition";
import { consentGiven, identityDocumentsInStep, type SaveState } from "./lead-request-model";
import {
  CabinetSection as Section,
  ConsentNeededNote,
  ConsentNoteAboveContext,
  GoToSectionButton,
  IdentityDocumentStatusChip,
  SECTION_ANCHORS,
  type RequestQueue,
} from "./lead-request-parts";
import { RepresentativeUpload } from "./lead-request-representation";
import { authorityProofOf } from "./lead-request-representation-model";
import { useCabinetStaffMode } from "./lead-request-staff-mode";
import { StepFrame, usePartStates, type StepProps } from "./lead-request-step-frame";
import { refusedIdentityUploadKeys } from "./lead-request-steps";
import { actsAsVormund, type LeadRequestText } from "./lead-request-text";

const StaffIdentityDataSection = memo(function StaffIdentityDataSection({
  request,
  text,
  lang,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}) {
  const identification = useIdentificationForm({ request, text, enqueue, onChange, onSaveState });
  return (
    <>
      <LeadRequestIdentityRecognition
        leadId={request.lead_id}
        documents={request.identity_documents ?? []}
        draft={identification.draft}
        onTake={(field, value) => identification.set(field, value)}
        text={text}
        lang={lang}
      />
      <IdentityDocumentDataFields form={identification} text={text} lang={lang} />
    </>
  );
});

export function IdentityStep({ request, text, lang, enqueue, onChange, missing, nav }: StepProps) {
  const parts = usePartStates();
  const parentOfMinor = request.access_kind === "guardian" && request.minor && Boolean(request.representation);
  const staffParentSlots = staffForChild(request) && request.representation ? parentDocumentSlots(request) : [];
  const forChild = parentOfMinor || staffParentSlots.length > 0;
  const staffMode = useCabinetStaffMode();
  const consentNoteAbove = forChild && !consentGiven(request, INQUIRY_CONSENT);
  return (
    <StepFrame testId="lead-request-step-identity" step="identity" request={request} text={text} missing={missing} nav={nav} saveState={parts.state} lockExempt={refusedIdentityUploadKeys(request).length > 0}>
      <ConsentNoteAboveContext.Provider value={consentNoteAbove}>
        {consentNoteAbove ? <ConsentNeededNote>{text.identityUploadNeedsConsent}</ConsentNeededNote> : null}
        {request.identification !== undefined ? (
          <div data-testid="lead-request-identity">
            <IdentityDocumentSection
              request={request}
              text={text}
              enqueue={enqueue}
              onChange={onChange}
              title={forChild ? text.childDocumentTitle : undefined}
            >
              {staffMode ? (
                <StaffIdentityDataSection
                  request={request}
                  text={text}
                  lang={lang}
                  enqueue={enqueue}
                  onChange={onChange}
                  onSaveState={parts.on("identification")}
                />
              ) : null}
            </IdentityDocumentSection>
          </div>
        ) : null}
        {parentOfMinor ? (
          <OwnRepresentativeDocumentSection request={request} text={text} lang={lang} enqueue={enqueue} onChange={onChange} />
        ) : null}
        {parentOfMinor ? (
          <OtherParentDocumentSection request={request} text={text} lang={lang} enqueue={enqueue} onChange={onChange} />
        ) : null}
        {staffParentSlots.map((slot) => (
          <OtherParentDocumentSection key={slot} request={request} text={text} lang={lang} enqueue={enqueue} onChange={onChange} slot={slot} />
        ))}
      </ConsentNoteAboveContext.Provider>
    </StepFrame>
  );
}

export const OwnRepresentativeDocumentSection = memo(function OwnRepresentativeDocumentSection({
  request,
  text,
  lang,
  enqueue,
  onChange,
}: Pick<StepProps, "request" | "text" | "enqueue" | "onChange"> & { lang?: string }) {
  const me = request.representation?.representatives.find((person) => person.mine && person.slot !== null) ?? null;
  const slot = me?.slot ?? null;
  const required = slot !== null && (
    request.representation?.document_stage === true || request.progress.missing_for_submit.includes(`${slot}_id_upload`)
  );
  const shown = me ? identityDocumentsInStep(request, me.identity_documents, me.id) : null;
  return (
    <div id={SECTION_ANCHORS.ownDocument} className="scroll-mt-4" data-testid="lead-request-own-document">
      <Section
        compact
        icon={IdCard}
        title={actsAsVormund(request) ? text.ownRepresentativeDocumentTitleVormund : text.ownRepresentativeDocumentTitle}
        accessory={shown && slot ? (
          <IdentityDocumentStatusChip
            documents={shown.current}
            refusedCount={shown.refused.length}
            required={required}
            text={text}
            testId="lead-request-own-document-status"
          />
        ) : undefined}
      >
        {me && slot ? (
          <div className="space-y-2">
            <RepresentativeUpload
              request={request}
              slot={slot}
              kind="identity"
              label={text.identityFiles}
              required={required}
              person={me}
              documents={me.identity_documents}
              text={text}
              lang={lang}
              enqueue={enqueue}
              onChange={onChange}
            />
          </div>
        ) : (
          <div
            role="note"
            className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 text-sm leading-6 text-muted-foreground [&_button]:mt-0"
            data-testid="lead-request-own-document-needs-person"
          >
            <p>{text.ownRepresentativeDocumentNeedsPerson(text.sectionLegalRepresentatives)}</p>
            <GoToSectionButton
              step="person"
              anchor={SECTION_ANCHORS.representatives}
              label={text.goToSection(text.sectionLegalRepresentatives)}
              testId="lead-request-own-document-go"
            />
          </div>
        )}
      </Section>
    </div>
  );
});

export const OtherParentDocumentSection = memo(function OtherParentDocumentSection({
  request,
  text,
  lang,
  enqueue,
  onChange,
  slot: givenSlot,
}: Pick<StepProps, "request" | "text" | "enqueue" | "onChange"> & {
  lang?: string;
  slot?: "rep1" | "rep2";
}) {
  const representation = request.representation;
  const mine = representation?.representatives.find((person) => person.mine && person.slot !== null)?.slot ?? null;
  const slot = givenSlot ?? (mine === "rep2" ? "rep1" : mine === "rep1" && representation?.custody === "joint" ? "rep2" : null);
  if (!slot) return null;
  const person = representation?.representatives.find((item) => item.slot === slot) ?? null;
  const required = representation?.document_stage === true || request.progress.missing_for_submit.includes(`${slot}_id_upload`);
  const name = person ? [person.first_name, person.last_name].filter(Boolean).join(" ") : "";
  const byStaff = givenSlot !== undefined;
  const vormund = byStaff && representation?.custody === "guardian";
  const proof = vormund ? authorityProofOf(slot, "guardian") : null;
  const shown = person ? identityDocumentsInStep(request, person.identity_documents, person.id) : null;
  return (
    <div className="scroll-mt-4" data-testid={byStaff ? `lead-request-parent-document-${slot}` : "lead-request-other-parent-document"}>
      <Section
        compact
        icon={IdCard}
        title={vormund ? [text.representativeGuardianOfChild, name].filter(Boolean).join(": ") : byStaff ? text.parentDocumentTitle(name) : text.otherParentDocumentTitle(name)}
        accessory={shown ? (
          <IdentityDocumentStatusChip
            documents={shown.current}
            refusedCount={shown.refused.length}
            required={required}
            text={text}
            testId={byStaff ? `lead-request-parent-document-${slot}-status` : "lead-request-other-parent-document-status"}
          />
        ) : undefined}
      >
        {person ? (
          <div className="space-y-2">
            <RepresentativeUpload
              request={request}
              slot={slot}
              kind="identity"
              label={text.identityFiles}
              required={required}
              person={person}
              documents={person.identity_documents}
              text={text}
              lang={lang}
              enqueue={enqueue}
              onChange={onChange}
            />
            {proof ? (
              <RepresentativeUpload
                request={request}
                slot={slot}
                kind="authority"
                label={text.representativeAuthority[proof.proof]}
                required={proof.required && (required || request.progress.missing_for_submit.includes(`${slot}_authority_upload`))}
                person={person}
                documents={person.authority_documents}
                text={text}
                lang={lang}
                enqueue={enqueue}
                onChange={onChange}
              />
            ) : null}
          </div>
        ) : (
          <div
            role="note"
            className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200"
            data-testid="lead-request-other-parent-document-needs-person"
          >
            <p>{(byStaff ? text.parentDocumentNeedsPerson : text.otherParentDocumentNeedsPerson)(text.sectionLegalRepresentatives)}</p>
            <GoToSectionButton
              step="person"
              anchor={SECTION_ANCHORS.representatives}
              label={text.goToSection(text.sectionLegalRepresentatives)}
              testId="lead-request-other-parent-document-go"
            />
          </div>
        )}
      </Section>
    </div>
  );
});

export function parentDocumentSlots(request: Pick<LeadRequest, "representation">): ("rep1" | "rep2")[] {
  const custody = request.representation?.custody;
  if (custody === "joint") return ["rep1", "rep2"];
  return custody === "sole_parent" || custody === "guardian" ? ["rep1"] : [];
}
