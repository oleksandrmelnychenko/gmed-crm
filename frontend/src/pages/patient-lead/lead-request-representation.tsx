import { SectionHeading } from "@/components/ui/section-heading";
import { useCabinetStaffMode } from "./lead-request-staff-mode";
import { useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import { CircleAlert, ContactRound, LoaderCircle, Scale, Trash2, Upload, UsersRound } from "lucide-react";

import { Button } from "@/components/ui/button";
import { CitizenshipMultiSelect } from "@/components/ui/citizenship-multi-select";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import { nameNeedsLatinSpelling, suggestPassportSpelling } from "./name-transliteration";
import { inputClass, selectClass } from "@/components/record-workspace/primitives/design-tokens";
import { appDateKey } from "@/lib/app-time-zone";
import { useDateRefusal } from "./lead-request-date-refusal";
import { cn } from "@/lib/utils";
import { ApiRequestError } from "@/lib/api";
import { EmailDomainWarning, emailDomainWarningText } from "@/components/email-domain-warning";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { isKnownNoMailEmail } from "@/lib/email-domain-check";

import {
  INQUIRY_CONSENT,
  PARENT_RELATIONS,
  removeLeadRepresentative,
  saveLeadRepresentation,
  saveLeadRepresentative,
  uploadLeadRepresentativeDocument,
  withdrawLeadDocument,
  type Custody,
  type LeadRequest,
  type LeadRequestPersonalData,
  type LeadRequestDocument,
  type LeadRequestRepresentative,
  type ParentRelation,
  type RepresentativeSlot,
  type RepresentativeUploadKind,
} from "./lead-request-api";
import { mergeSavedDraft, queuedDraftFields, scopedDraftPatch } from "./lead-request-autosave";
import {
  LEAD_UPLOAD_ACCEPT,
  MAX_UPLOAD_BYTES,
  combinedSaveState,
  consentGiven,
  identityDocumentsInStep,
  isReusedIdentityDocument,
  uploadLimitReached,
  type SaveState,
} from "./lead-request-model";
import {
  CabinetSection as Section,
  CabinetHint,
  ConsentNeededNote,
  ConsentNoteAboveContext,
  IdentityDocumentReusedNotice,
  LabeledField,
  MissingShownContext,
  RequiredMark,
  UploadedFileList,
  YesNoSelect,
  errorBody,
  errorMessage,
  useAutosave,
  runDraftSave,
  type RequestQueue,
} from "./lead-request-parts";
import {
  BASE_REPRESENTATIVE_FIELDS,
  CUSTODIES,
  REPRESENTATIVE_FIELDS,
  ROLE_OF_SLOT,
  asksGuardianshipQuestion,
  asksRepresentativeField,
  authorityProofOf,
  draftFromRepresentation,
  draftFromRepresentative,
  hasChildAddress,
  hasRepresentativeEntries,
  newRepresentativeId,
  refusedRepresentativeField,
  removedByAnswers,
  representationPatch,
  representativeInSlot,
  representativeName,
  representativePatch,
  representativeSubmitPart,
  representativeValue,
  representativesOnFile,
  requiresRepresentativeField,
  shownSlots,
  stillRejectedRepresentative,
  withChildAddress,
  withRejectedRepresentative,
  withRepresentativeAnswer,
  type RejectedRepresentative,
  type RepresentationDraft,
  type RepresentativeDraft,
  type RepresentativeField,
} from "./lead-request-representation-model";
import { RepresentativeIdentityData } from "./lead-request-representative-identity-data";
import { RepresentativePepQuestions } from "./lead-request-representative-questions";
import {
  asLeadCabinetLang,
  representativeFieldLabel,
  representativeHeading,
  representativeOnFileNote,
  representativeUploadLabel,
  type LeadRequestText,
} from "./lead-request-text";
import { useServerDraftSync } from "./lead-request-server-sync";
import { PERSON_CITY_MAX } from "@/lib/person-fields";

// Who acts for the lead (owner spec "Patientenformular", section 3). An adult
// says whether somebody acts for him and whether he is under legal
// guardianship; each "yes" names one person. For a minor the parent says who
// has custody and names the legal representatives. Every person has a form of
// its own that saves on its own, with identity document and uploads.

/** The save state of the answers; a person's form reports under its slot. */
const ANSWERS = "answers";
/** The server's refusal of a custody GMED staff stated (owner decision 2026-10-22). */
const CUSTODY_SET_BY_STAFF = "custody_set_by_staff";
const CUSTODY_ENDS_OWN_ACCESS = "custody_ends_own_access";
/** The other parent holds an access: only GMED ends it, on proof (CAB-08). */
const CUSTODY_OTHER_PARENT_ACTIVE = "custody_other_parent_active";
/** The parent who would lose the custody pays or receives the invoices (owner 2026-11-30). */
const CUSTODY_CHANGE_PAYER_ROLE = "custody_change_payer_role";
const RELATION_GUARDIAN_NEEDS_CUSTODY = "relation_guardian_needs_custody";

/**
 * The persons of whom the missing keys name more than the first step's names
 * and contacts (`<slot>_<part>`, the uploads included).
 */
function slotsBeyondBase(missing: readonly string[]): Set<RepresentativeSlot> {
  const slots = new Set<RepresentativeSlot>();
  for (const key of missing) {
    const part = representativeSubmitPart(key);
    if (part && !(BASE_REPRESENTATIVE_FIELDS as readonly string[]).includes(part.part)) slots.add(part.slot);
  }
  return slots;
}

/**
 * Whether the stored person holds more than names and contacts (date and
 * place of birth, citizenship, address, an uploaded scan): such a person's
 * form stays whole after a reload, so the data stay visible and editable
 * (QA 2026-10-10: a parent's card collapsed to name / e-mail / phone).
 */
function storedBeyondBase(person: LeadRequestRepresentative | null | undefined): boolean {
  if (!person) return false;
  const draft = draftFromRepresentative(person);
  const beyond = REPRESENTATIVE_FIELDS.filter((field) => !(BASE_REPRESENTATIVE_FIELDS as readonly string[]).includes(field));
  return beyond.some((field) => {
    const value = draft[field];
    return Array.isArray(value) ? value.length > 0 : String(value).trim() !== "";
  })
    || person.identity_documents.length > 0
    || person.authority_documents.length > 0;
}

/** The form of one person as typed, with what the server refused. */
type RepresentativeForm = {
  draft: RepresentativeDraft;
  set: <Field extends RepresentativeField>(field: Field, value: RepresentativeDraft[Field]) => void;
  update: (change: (draft: RepresentativeDraft) => RepresentativeDraft) => void;
  errorFor: (field: RepresentativeField) => string | undefined;
  /** What the server refused about the person as a whole. */
  problem: string | undefined;
  /** While the person is being removed nothing of the form is saved. */
  setRemoved: (removed: boolean) => void;
};

type RefusedValues = { values: RejectedRepresentative; codes: Partial<Record<RepresentativeField, string>> };

/** The latest date of birth of a person of full age today (`YYYY-MM-DD`); 29 February falls back to the 28th. */
function adultBirthDateLimit(): string {
  const today = appDateKey();
  const monthDay = today.slice(5) === "02-29" ? "02-28" : today.slice(5);
  return `${Number(today.slice(0, 4)) - 18}-${monthDay}`;
}

// The client-side refusal of an address whose domain receives no mail.
const EMAIL_DOMAIN_NO_MAIL = "email_domain_no_mail";

function refusalText(text: LeadRequestText, code: string | undefined): string {
  switch (code) {
    case "id_document_expired":
      return text.idDocumentExpired;
    case "representative_not_yours":
      return text.representativeIdentityLocked;
    case "representative_email_is_login":
      return text.representativeEmailLocked;
    case "representative_email_staff":
      return text.representativeEmailStaff;
    case "representative_email_duplicate":
      return text.representativeEmailDuplicate;
    case "email_invalid":
      return text.invalidEmail;
    default:
      return text.invalidField;
  }
}

function problemText(text: LeadRequestText, code: string): string | undefined {
  if (!code) return undefined;
  if (code === "representative_limit") return text.representativeLimit;
  return code === "representative_in_use" ? text.representativeInUse : text.notSaved;
}

/**
 * Autosave of one person, like the statements for the identification: only
 * what changed, after the draft has rested; a refused value stays out until
 * it is changed and does not hold back the other fields. A person the server
 * does not know yet is created by the first save, with an id made here, once
 * the last name is there.
 */
function useRepresentativeForm({
  request,
  slot,
  person,
  text,
  lang,
  enqueue,
  onChange,
  onSaveState,
  isShown,
}: {
  request: LeadRequest;
  slot: RepresentativeSlot;
  person: LeadRequestRepresentative | null;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
  /** Whether the answers still ask for this person; a form that was taken away saves nothing. */
  isShown: (slot: RepresentativeSlot) => boolean;
}): RepresentativeForm {
  const [draft, setDraft] = useState<RepresentativeDraft>(() => draftFromRepresentative(person));
  const savedRef = useRef<RepresentativeDraft>(draftFromRepresentative(person));
  const queuedDraftRef = useRef<RepresentativeDraft>(draftFromRepresentative(person));
  // The id the person has on the server, or the one made for the first save.
  const idRef = useRef<string | null>(person?.id ?? null);
  const existsRef = useRef(Boolean(person));
  const lockedRef = useRef(Boolean(person?.email_locked));
  const refusedRef = useRef<RefusedValues>({ values: {}, codes: {} });
  const failedRef = useRef(false);
  const removedRef = useRef(false);
  const [refused, setRefused] = useState<RefusedValues>(refusedRef.current);
  const [problem, setProblem] = useState("");
  const missingShown = useContext(MissingShownContext);

  useEffect(() => {
    lockedRef.current = Boolean(person?.email_locked);
  }, [person?.email_locked]);

  const save = useCallback(
    (snapshot: RepresentativeDraft) => {
      if (removedRef.current || !isShown(slot)) return true;
      const options = { create: existsRef.current ? null : ROLE_OF_SLOT[slot], emailLocked: lockedRef.current };
      const fields = queuedDraftFields(
        representativePatch(savedRef.current, snapshot, options) ?? {},
        representativePatch(queuedDraftRef.current, snapshot, options) ?? {},
      );
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        if (removedRef.current) return true;
        let saved = false;
        let refusedAsWhole = "";
        let anotherId = false;
        let rejected = stillRejectedRepresentative(refusedRef.current.values, snapshot);
        const codes = { ...refusedRef.current.codes };
        // Each round either saves or sets one more refused field aside.
        for (;;) {
          const candidate = representativePatch(savedRef.current, snapshot, {
            rejected,
            create: existsRef.current ? null : ROLE_OF_SLOT[slot],
            emailLocked: lockedRef.current,
          });
          if (!candidate) break;
          const patch = scopedDraftPatch(candidate, fields);
          if (Object.keys(patch).length === 0) break;
          // An address the server would refuse is set aside here, like a refusal of the server.
          if (typeof patch.email === "string" && patch.email.trim() && !isValidEmailAddress(patch.email)) {
            rejected = withRejectedRepresentative(rejected, "email", snapshot);
            codes.email = "email_invalid";
            continue;
          }
          // So is one whose domain is known to receive no mail (the server refuses it too).
          if (typeof patch.email === "string" && isKnownNoMailEmail(patch.email)) {
            rejected = withRejectedRepresentative(rejected, "email", snapshot);
            codes.email = EMAIL_DOMAIN_NO_MAIL;
            continue;
          }
          onSaveState("saving");
          const id = (idRef.current ??= newRepresentativeId());
          try {
            const baseline = savedRef.current;
            const next = await saveLeadRepresentative(request.lead_id, id, patch);
            const stored = next.representation?.representatives.find((item) => item.id === id);
            if (stored) {
              const fresh = draftFromRepresentative(stored);
              savedRef.current = fresh;
              queuedDraftRef.current = mergeSavedDraft(queuedDraftRef.current, snapshot, fresh, baseline, Object.keys(patch), fields);
              setDraft((current) => mergeSavedDraft(current, snapshot, fresh, baseline, Object.keys(patch), fields));
            }
            existsRef.current = true;
            saved = true;
            onChange(next);
            break;
          } catch (cause) {
            const body = errorBody(cause);
            const code = typeof body?.code === "string" ? body.code : "";
            // The id made here is somebody else's on the server: another one, once.
            if (code === "representative_id_taken" && !existsRef.current && !anotherId) {
              idRef.current = null;
              anotherId = true;
              continue;
            }
            const field = refusedRepresentativeField(code, body?.field);
            if (!field || !(field in patch)) {
              refusedAsWhole = code || "failed";
              break;
            }
            rejected = withRejectedRepresentative(rejected, field, snapshot);
            codes[field] = code;
          }
        }
        refusedRef.current = { values: rejected, codes };
        setRefused(refusedRef.current);
        setProblem(refusedAsWhole);
        const wasFailed = failedRef.current;
        const incompleteName = !snapshot.last_name.trim() && JSON.stringify(snapshot) !== JSON.stringify(savedRef.current);
        failedRef.current = Boolean(refusedAsWhole) || Object.keys(rejected).length > 0 || incompleteName;
        if (failedRef.current) onSaveState("error");
        else if (saved || wasFailed) onSaveState("saved");
        return !failedRef.current;
      });
    },
    [enqueue, isShown, onChange, onSaveState, request.lead_id, slot],
  );

  useAutosave(draft, save);
  // The other parent saved this person meanwhile (the request was re-read):
  // a person entered there is this form's from now on, untouched fields follow.
  const serverId = person?.id ?? null;
  useLayoutEffect(() => {
    if (serverId && !existsRef.current && idRef.current === null) {
      idRef.current = serverId;
      existsRef.current = true;
    }
  }, [serverId]);
  useServerDraftSync({
    incoming: draftFromRepresentative(person),
    draft,
    savedRef,
    queuedDraftRef,
    setDraft,
    idOf: (field) => `lead-request-${slot}_${field}`,
    enabled: Boolean(serverId) && (idRef.current ?? serverId) === serverId && !removedRef.current,
  });

  return {
    draft,
    set: (field, value) => setDraft((current) => ({ ...current, [field]: value })),
    update: (change) => setDraft(change),
    errorFor: (field) => {
      // A representative born after the adult limit: said at once (QA 2026-10-10: the
      // date picker's limit dropped the value without a word).
      if (field === "date_of_birth" && draft.date_of_birth && draft.date_of_birth > adultBirthDateLimit()) {
        return text.representativeMinor;
      }
      // The message belongs to the refused value: it goes as soon as the value is changed.
      const value = refused.values[field];
      if (value !== undefined && value === representativeValue(field, draft)) {
        // A representative born after the adult limit: say why, not only "check this field".
        if (field === "date_of_birth" && draft.date_of_birth && draft.date_of_birth > adultBirthDateLimit()) return text.representativeMinor;
        if (refused.codes[field] === EMAIL_DOMAIN_NO_MAIL) return emailDomainWarningText(draft.email, lang);
        // Say what a phone number needs, as at the payer's phone (live check 2026-10-24).
        if (field === "phone" && refused.codes[field] === "invalid_field") return text.invalidPhone;
        return refusalText(text, refused.codes[field]);
      }
      // Nothing about a person is saved before the last name is there: said once "next" (or
      // "send") of the step was pressed, not while the person is still typing (QA 2026-10-10).
      if (field === "last_name" && missingShown && !representativeValue(field, draft) && hasRepresentativeEntries(draft)) {
        return text.required;
      }
      return undefined;
    },
    problem: problemText(text, problem),
    setRemoved: (removed) => {
      removedRef.current = removed;
    },
  };
}

/**
 * Whether a minor's parent is the mother or the father (owner 2026-10-30): a
 * parent entered here was "parent, role not stated" for staff, who had to set
 * it by hand. Saved at once, on its own, for a person the server knows.
 */
function ParentRelationField({
  request,
  person,
  slot,
  disabled,
  text,
  enqueue,
  onChange,
  onSaveState,
}: {
  request: LeadRequest;
  person: LeadRequestRepresentative;
  slot: RepresentativeSlot;
  disabled: boolean;
  text: LeadRequestText;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
}) {
  const stored = PARENT_RELATIONS.find((relation) => relation === person.relation) ?? "";
  const [value, setValue] = useState<ParentRelation | "">(stored);
  const [error, setError] = useState("");
  // Another tab or staff set it meanwhile: the stored answer counts.
  const [seen, setSeen] = useState(stored);
  if (seen !== stored) {
    setSeen(stored);
    setValue(stored);
  }
  const id = `lead-request-${slot}_relation`;
  async function choose(next: ParentRelation) {
    setValue(next);
    setError("");
    onSaveState("saving");
    try {
      onChange(await enqueue(() => saveLeadRepresentative(request.lead_id, person.id, { relation: next })));
      onSaveState("saved");
    } catch (cause) {
      setValue(stored);
      setError(errorMessage(cause, text));
      onSaveState("error");
    }
  }
  return (
    <LabeledField id={id} label={text.parentRelationLabel} error={error || undefined}>
      <NativeComboboxSelect
        id={id}
        className={selectClass}
        value={value}
        disabled={disabled}
        onChange={(event) => {
          const next = PARENT_RELATIONS.find((relation) => relation === event.target.value);
          if (next) void choose(next);
        }}
      >
        <option value="" disabled>{text.choose}</option>
        {PARENT_RELATIONS.map((relation) => <option key={relation} value={relation}>{text.parentRelationOptions[relation]}</option>)}
      </NativeComboboxSelect>
    </LabeledField>
  );
}

/**
 * An upload of a person: a copy of the identity document, or the proof of
 * authority. Also on step "Document" for a parent's own copy (owner report 2026-10-21).
 */
export function RepresentativeUpload({
  request,
  slot,
  kind,
  label,
  required,
  person,
  documents,
  text,
  lang,
  enqueue,
  onChange,
}: {
  request: LeadRequest;
  slot: RepresentativeSlot;
  kind: RepresentativeUploadKind;
  label: string;
  required: boolean;
  /** `null` until the first save has created the person: there is nobody to upload for yet. */
  person: LeadRequestRepresentative | null;
  documents: readonly LeadRequestDocument[];
  text: LeadRequestText;
  /** With the language, the fields of the identity document show under its copies. */
  lang?: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
}) {
  const consentReady = consentGiven(request, INQUIRY_CONSENT);
  const consentNoteAbove = useContext(ConsentNoteAboveContext);
  // The client only uploads the copy (owner 2026-11-21): the document's data are staff's,
  // typed here only by staff filling in the form for the client.
  const staffMode = useCabinetStaffMode();
  // A representative's files count to the request's file limit like the medical documents.
  const full = uploadLimitReached(request);
  const ready = consentReady && person !== null && !full;
  const [uploading, setUploading] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const fileInput = useRef<HTMLInputElement | null>(null);
  const id = `lead-request-${slot}-${kind}`;
  // A copy of this person's identity document GMED could not use shows under the person,
  // with its reason, until a new one replaces it (QA 2026-10-25, G F-G4).
  const shown = kind === "identity" && person
    ? identityDocumentsInStep(request, documents, person.id)
    : { current: documents, refused: [] };
  const hasCurrent = shown.current.length > 0;
  const allReused = kind === "identity" && hasCurrent && shown.current.every(isReusedIdentityDocument);
  const secondaryAction = hasCurrent || (!required && shown.refused.length === 0);
  const buttonText = uploading
    ? text.uploading
    : allReused
      ? text.identityDocumentReplaceButton
      : hasCurrent
        ? text.identityDocumentAddFileButton
        : text.uploadButton;

  async function uploadFiles(files: File[]) {
    if (files.length === 0 || !person) return;
    setUploading(true);
    const nextErrors: string[] = [];
    // The parent step may unmount while the selection is still uploading.
    await enqueue(async () => {
      for (const file of files) {
        if (file.size === 0) {
          nextErrors.push(text.fileEmpty(file.name));
          continue;
        }
        if (file.size > MAX_UPLOAD_BYTES) {
          nextErrors.push(text.fileTooLarge(file.name));
          continue;
        }
        try {
          onChange(await uploadLeadRepresentativeDocument(request.lead_id, person.id, kind, file));
        } catch (cause) {
          nextErrors.push(
            errorBody(cause)?.code === "inquiry_consent_required"
              ? text.identityUploadNeedsConsent
              : `${file.name}: ${errorMessage(cause, text)}`,
          );
        }
      }
    });
    setErrors(Array.from(new Set(nextErrors)));
    setUploading(false);
  }

  async function remove(documentId: string) {
    setErrors([]);
    try {
      onChange(await enqueue(() => withdrawLeadDocument(request.lead_id, documentId)));
    } catch (cause) {
      setErrors([errorMessage(cause, text)]);
    }
  }

  return (
    <div className="space-y-2.5" data-testid={`${id}-upload`}>
      <input
        ref={fileInput}
        id={`${id}-files`}
        type="file"
        multiple
        accept={LEAD_UPLOAD_ACCEPT}
        className="sr-only"
        aria-labelledby={`${id}-label`}
        disabled={!ready || uploading}
        onChange={(event) => {
          const files = Array.from(event.currentTarget.files ?? []);
          event.currentTarget.value = "";
          void uploadFiles(files);
        }}
      />
      {allReused ? (
        <IdentityDocumentReusedNotice
          own={Boolean(person?.mine) && !staffMode}
          text={text}
          testId={`${id}-reused-note`}
        />
      ) : null}
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <div className="min-w-0 space-y-0.5">
          <p id={`${id}-label`} className="font-mono text-xs font-medium leading-5 text-foreground/75">
            {label}
            {required ? <RequiredMark /> : null}
          </p>
          {consentReady && person ? <p className="text-xs leading-5 text-muted-foreground">{text.identityUploadHint}</p> : null}
        </div>
        <Button
          type="button"
          variant={secondaryAction ? "outline" : "default"}
          className="h-auto min-h-11 w-full justify-center gap-2 whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:w-auto sm:justify-start sm:py-1.5 sm:text-left"
          // Several uploads share the wording of the button: each is named with what it is for.
          aria-label={`${label}: ${text.uploadButton}`}
          disabled={!ready || uploading}
          onClick={() => fileInput.current?.click()}
        >
          {uploading ? <LoaderCircle aria-hidden="true" className="size-4 shrink-0 animate-spin" /> : <Upload aria-hidden="true" className="size-4 shrink-0" />}
          {buttonText}
        </Button>
      </div>
      {!consentReady ? (
        consentNoteAbove ? null : <ConsentNeededNote>{text.identityUploadNeedsConsent}</ConsentNeededNote>
      ) : !person ? <ConsentNeededNote>{text.representativeUploadNeedsPerson}</ConsentNeededNote> : null}
      {full ? <p className="text-xs text-muted-foreground">{text.tooManyDocuments(request.max_documents)}</p> : null}
      {errors.map((message) => (
        <p key={message} role="alert" className="text-xs text-destructive">
          {message}
        </p>
      ))}
      <UploadedFileList
        documents={shown.current}
        refused={shown.refused}
        text={text}
        emptyText={kind === "identity" ? text.noIdentityDocuments : text.noAuthorityDocuments}
        testId={`${id}-list`}
        onRemove={(documentId) => void remove(documentId)}
        // The other parent's document comes from that parent's own request (QA 2026-12-08, T9-07).
        own={Boolean(person?.mine) && !staffMode}
      />
      {kind === "identity" && person && lang && staffMode ? (
        <RepresentativeIdentityData request={request} slot={slot} person={person} text={text} lang={lang} enqueue={enqueue} onChange={onChange} />
      ) : null}
    </div>
  );
}

/**
 * One person who acts for the lead: who that is and the uploads of the
 * identity document and of the authority. `fields` are the fields asked in
 * this step (a minor's parents give names and contacts in the first step,
 * the rest in block G); `uploads` whether the uploads are asked here;
 * `uploadsRequired` whether they (and the address) are needed for sending now.
 * In the first-request stage of a minor the details for the contract can be
 * shown, but the server asks them only at the document stage: they carry no
 * star there unless the server lists them (QA 2026-10-25, M F-10: step 1
 * read "complete" while the starred deed was empty).
 */
function RepresentativeBlock({
  request,
  childAddress,
  slot,
  person,
  custody,
  fields,
  uploads,
  uploadsRequired = uploads,
  identityUpload,
  text,
  lang,
  enqueue,
  onChange,
  onPartState,
  onEntries,
  onRemoved,
  isShown,
  hintsAbove = false,
}: {
  request: LeadRequest;
  /**
   * The section above says once what is greyed out and how names are written (labels audit
   * 2026-10-26, B5/B6): the block repeats neither.
   */
  hintsAbove?: boolean;
  childAddress?: Pick<LeadRequestPersonalData, "address_supplement" | "street_address" | "zip_code" | "city" | "country">;
  slot: RepresentativeSlot;
  /** The person on the server; `null` until the first save of this form has created it. */
  person: LeadRequestRepresentative | null;
  /** A minor's custody as chosen in the form; `null` for an adult. */
  custody: Custody | null;
  fields: ReadonlySet<RepresentativeField>;
  uploads: boolean;
  /** The uploads and the address are needed for sending now (default: when asked). */
  uploadsRequired?: boolean;
  /** The identity document copy is asked here (a minor's parent: as soon as the person exists). */
  identityUpload: boolean;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onPartState: (part: string, state: SaveState) => void;
  /** Tells the block whether anything is typed here, so that hiding the form can ask first. */
  onEntries: (slot: RepresentativeSlot, entries: boolean) => void;
  onRemoved: (slot: RepresentativeSlot) => void;
  isShown: (slot: RepresentativeSlot) => boolean;
}) {
  // A save that answers after the form is gone must not leave its state behind.
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      onPartState(slot, "idle");
    };
  }, [onPartState, slot]);
  const onSaveState = useCallback(
    (state: SaveState) => {
      if (mounted.current) onPartState(slot, state);
    },
    [onPartState, slot],
  );
  const onPepState = useCallback(
    (state: SaveState) => {
      if (mounted.current) onPartState(`${slot}_pep`, state);
    },
    [onPartState, slot],
  );

  const form = useRepresentativeForm({ request, slot, person, text, lang, enqueue, onChange, onSaveState, isShown });
  const birthRefusal = useDateRefusal(lang, form.draft.date_of_birth, { min: "1900-01-01", max: appDateKey() });
  const [removing, setRemoving] = useState(false);
  const [removeError, setRemoveError] = useState("");
  const entries = hasRepresentativeEntries(form.draft);
  useEffect(() => {
    onEntries(slot, entries);
  }, [entries, onEntries, slot]);

  const minor = slot === "rep1" || slot === "rep2";
  const pickerLang = asLeadCabinetLang(lang) ?? undefined;
  const heading = representativeHeading(text, slot, Boolean(person?.mine), custody);
  const locked = Boolean(person?.email_locked);
  // GMED entered the other parent's address: GMED changes it (owner 2026-10-23).
  const staffEmail = person?.email_locked_reason === "staff";
  const proof = authorityProofOf(slot, custody);
  const fieldId = (field: RepresentativeField) => `lead-request-${slot}_${field}`;
  // The other parent this login entered stays editable (QA 2026-10-23: the date of birth locked after the first save).
  const identityLocked = request.access_kind === "guardian" && Boolean(person) && !person?.mine && (person?.identity_locked ?? true);
  const control = (field: RepresentativeField) => {
    const invalid = Boolean(form.errorFor(field));
    return {
      id: fieldId(field),
      disabled: identityLocked && ["first_name", "last_name", "date_of_birth"].includes(field),
      "aria-invalid": invalid || undefined,
      "aria-describedby": invalid ? `${fieldId(field)}-error` : undefined,
    };
  };
  const labeled = (field: RepresentativeField, className?: string) => ({
    id: fieldId(field),
    label: representativeFieldLabel(text, field),
    error: form.errorFor(field),
    required: requiresRepresentativeField(slot, field) && (
      uploadsRequired || !minor || !["street", "zip", "city"].includes(field)
      || request.progress.missing_for_submit.includes(`${slot}_${field}`)
    ),
    className,
  });
  const textInput = (
    field: Exclude<RepresentativeField, "citizenships">,
    maxLength: number,
    type: "text" | "tel" = "text",
  ) => (
    <Input
      {...control(field)}
      className={inputClass}
      type={type}
      autoComplete="off"
      maxLength={maxLength}
      value={form.draft[field]}
      onChange={(event) => form.set(field, event.target.value)}
    />
  );
  const asked = (field: RepresentativeField) => fields.has(field) && asksRepresentativeField(slot, field);
  const dateInput = (field: "date_of_birth") => birthRefusal.wrap(
    <Input
      key={`${fieldId(field)}-${lang}`}
      {...control(field)}
      className={inputClass}
      type="date"
      autoComplete="off"
      pickerLang={pickerLang}
      // A person's date of birth is no day in the future (QA 2026-11-10, finding 4).
      min="1900-01-01"
      max={appDateKey()}
      onPickerValidation={birthRefusal.onPickerValidation}
      value={form.draft[field]}
      onChange={(event) => form.set(field, event.target.value)}
    />,
  );
  const countrySelect = (field: "birth_country" | "country") => (
    <CountrySelect
      value={form.draft[field] || null}
      lang={lang}
      className={selectClass}
      aria-label={representativeFieldLabel(text, field)}
      onChange={(code) => form.set(field, code ?? "")}
    />
  );
  // No hint label under the e-mail (QA 2026-10-10: filler); a sign-in address is read-only.
  const emailDescribedBy = form.errorFor("email") ? `${fieldId("email")}-error` : undefined;

  async function remove() {
    if (!person) return;
    if (!window.confirm(text.representativeRemoveConfirm(representativeName(person) || heading))) return;
    setRemoving(true);
    setRemoveError("");
    // What is still unsaved in this form goes with the person.
    form.setRemoved(true);
    try {
      onChange(await enqueue(() => removeLeadRepresentative(request.lead_id, person.id)));
      onRemoved(slot);
    } catch (cause) {
      form.setRemoved(false);
      setRemoveError(errorBody(cause)?.code === "representative_in_use" ? text.representativeInUse : errorMessage(cause, text));
    } finally {
      setRemoving(false);
    }
  }

  return (
    <div
      role="group"
      aria-labelledby={`lead-request-representative-${slot}-title`}
      className="space-y-3 rounded-xl border border-border bg-card p-2.5 sm:p-3"
      data-testid={`lead-request-representative-${slot}`}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 id={`lead-request-representative-${slot}-title`} className="flex min-w-0 items-center gap-2 break-words text-sm font-semibold">
          <SectionHeading icon={ContactRound}>{heading}</SectionHeading>
        </h4>
        {person?.can_remove ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-auto min-h-10 gap-1.5 px-2.5 py-1.5 text-xs sm:h-8 sm:min-h-0 sm:py-0"
            // The uploads below have a "remove" of their own: this one names the person.
            aria-label={`${heading}: ${text.representativeRemove}`}
            disabled={removing}
            onClick={() => void remove()}
          >
            <Trash2 aria-hidden="true" className="size-3.5 shrink-0" />
            {text.representativeRemove}
          </Button>
        ) : null}
      </div>
      <div className="grid gap-x-4 gap-y-3 sm:grid-cols-2 lg:grid-cols-3">
        <div className="sm:col-span-2 lg:col-span-3">
          {identityLocked && !hintsAbove ? (
            <CabinetHint className="mb-2" testId={`lead-request-${slot}-identity-locked`}>
              {text.representativeIdentityLocked}
            </CabinetHint>
          ) : null}
          {hintsAbove ? null : (
            <StatusChip tone="warning" className="items-start whitespace-normal rounded-lg px-2.5 py-1.5 text-left">
              <CircleAlert aria-hidden="true" className="mt-[3px]" />
              <span>{text.namePassportHint}</span>
            </StatusChip>
          )}
          {(["first_name", "last_name"] as const).map((field) => {
            const suggestion = suggestPassportSpelling(form.draft[field], lang);
            return nameNeedsLatinSpelling(form.draft[field]) ? (
              <div key={field} className="mt-2 flex flex-wrap items-center gap-2 text-xs text-amber-900 dark:text-amber-200">
                <span>{text.namePassportCorrection}</span>
                {suggestion && !control(field).disabled ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-auto min-h-10 max-w-full whitespace-normal px-3 py-1.5 text-left [overflow-wrap:anywhere] sm:min-h-7 sm:py-1"
                    onClick={() => form.set(field, suggestion)}
                  >
                    {suggestion}
                  </Button>
                ) : null}
              </div>
            ) : null;
          })}
        </div>
        {minor && custody !== "guardian" && person ? (
          <ParentRelationField request={request} person={person} slot={slot} disabled={identityLocked} text={text} enqueue={enqueue} onChange={onChange} onSaveState={onSaveState} />
        ) : null}
        {asked("first_name") ? <LabeledField {...labeled("first_name")}>{textInput("first_name", 100)}</LabeledField> : null}
        {asked("last_name") ? <LabeledField {...labeled("last_name")}>{textInput("last_name", 100)}</LabeledField> : null}
        {asked("date_of_birth") ? (
          <LabeledField {...labeled("date_of_birth")} error={birthRefusal.message ?? form.errorFor("date_of_birth")}>{dateInput("date_of_birth")}</LabeledField>
        ) : null}
        {asked("birth_place") ? <LabeledField {...labeled("birth_place")}>{textInput("birth_place", 200)}</LabeledField> : null}
        {asked("birth_country") ? (
          <LabeledField {...labeled("birth_country")}>{countrySelect("birth_country")}</LabeledField>
        ) : null}
        {asked("citizenships") ? (
          <LabeledField {...labeled("citizenships")}>
            <CitizenshipMultiSelect
              id={fieldId("citizenships")}
              maxItems={5}
              value={form.draft.citizenships}
              lang={lang}
              placeholder={text.citizenshipsPlaceholder}
              invalid={Boolean(form.errorFor("citizenships"))}
              onChange={(next) => form.set("citizenships", next)}
            />
          </LabeledField>
        ) : null}
        {/* A parent usually lives with the child: the address need not be typed twice. */}
        {minor && asked("street") ? (
          <div className="sm:col-span-2 lg:col-span-3">
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-auto min-h-11 w-full justify-center whitespace-normal py-2 text-center leading-snug sm:min-h-8 sm:w-auto sm:justify-start sm:py-1.5 sm:text-left"
              disabled={!hasChildAddress(childAddress ?? request.personal_data)}
              onClick={() => form.update((current) => withChildAddress(current, childAddress ?? request.personal_data))}
            >
              {text.copyChildAddress}
            </Button>
          </div>
        ) : null}
        {asked("address_supplement") ? (
          <LabeledField {...labeled("address_supplement", "sm:col-span-2 lg:col-span-3")}>{textInput("address_supplement", 200)}</LabeledField>
        ) : null}
        {asked("street") ? (
          <LabeledField {...labeled("street", "sm:col-span-2 lg:col-span-3")}>{textInput("street", 200)}</LabeledField>
        ) : null}
        {asked("zip") ? <LabeledField {...labeled("zip")}>{textInput("zip", 20)}</LabeledField> : null}
        {asked("city") ? <LabeledField {...labeled("city")}>{textInput("city", PERSON_CITY_MAX)}</LabeledField> : null}
        {asked("country") ? <LabeledField {...labeled("country")}>{countrySelect("country")}</LabeledField> : null}
        {asked("email") ? (
          <LabeledField {...labeled("email", "sm:col-start-1")}>
            <Input
              {...control("email")}
              aria-describedby={emailDescribedBy}
              className={cn(inputClass, locked && "bg-muted/40 text-muted-foreground")}
              type="email"
              autoComplete="off"
              maxLength={254}
              // A sign-in address is changed by staff only.
              readOnly={locked}
              value={form.draft.email}
              onChange={(event) => form.set("email", event.target.value)}
            />
            {form.errorFor("email") ? null : <EmailDomainWarning email={form.draft.email} lang={lang} enabled={!locked} />}
            {staffEmail && !hintsAbove && !form.errorFor("email") ? (
              <CabinetHint testId={`lead-request-${slot}-email-staff`}>
                {text.representativeEmailStaff}
              </CabinetHint>
            ) : null}
          </LabeledField>
        ) : null}
        {asked("phone") ? <LabeledField {...labeled("phone")}>{textInput("phone", 50, "tel")}</LabeledField> : null}
      </div>

      {/* Every legal representative answers PEP and sanctions for themselves (owner 2026-11-03). */}
      {person ? (
        <RepresentativePepQuestions
          request={request}
          person={person}
          text={text}
          lang={lang}
          enqueue={enqueue}
          onChange={onChange}
          onSaveState={onPepState}
        />
      ) : null}
      {/* The identity document: the copy and, optional, its data (owner 2026-11-10). */}
      {identityUpload ? (
        <RepresentativeUpload
          request={request}
          slot={slot}
          kind="identity"
          label={representativeUploadLabel(text, slot, "identity")}
          required={uploadsRequired || request.progress.missing_for_submit.includes(`${slot}_id_upload`)}
          person={person}
          documents={person?.identity_documents ?? []}
          text={text}
          lang={lang}
          enqueue={enqueue}
          onChange={onChange}
        />
      ) : null}
      {uploads && proof ? (
        <RepresentativeUpload
          request={request}
          slot={slot}
          kind="authority"
          label={text.representativeAuthority[proof.proof]}
          required={proof.required && (uploadsRequired || request.progress.missing_for_submit.includes(`${slot}_authority_upload`))}
          person={person}
          documents={person?.authority_documents ?? []}
          text={text}
          enqueue={enqueue}
          onChange={onChange}
        />
      ) : null}
      {[form.problem, removeError].filter(Boolean).map((message) => (
        <p key={message} role="alert" className="text-xs text-destructive">
          {message}
        </p>
      ))}
    </div>
  );
}

/**
 * Who acts for the lead (trigger flow 2026-10-07). `mode="base"` is the part
 * of step "Einwilligung & Person": an adult's two yes/no questions, or a
 * minor's custody with the names and contacts of the parents (they consent
 * and sign). `mode="follow_up"` is block G: the persons named by those
 * answers with the rest of their data and the uploads. A key the server
 * still lists as missing in the step (`stepMissing`) is asked there in any
 * case. `request.minor` says which questions are asked.
 */
export function RepresentationSection({
  request,
  childAddress,
  text,
  lang,
  enqueue,
  onChange,
  onSaveState,
  mode,
  stepMissing = [],
}: {
  request: LeadRequest;
  childAddress?: Pick<LeadRequestPersonalData, "address_supplement" | "street_address" | "zip_code" | "city" | "country">;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
  mode: "base" | "follow_up";
  stepMissing?: readonly string[];
}) {
  const representation = request.representation;
  const minor = request.minor;
  const [draft, setDraft] = useState<RepresentationDraft>(() => draftFromRepresentation(representation));
  const savedRef = useRef<RepresentationDraft>(draftFromRepresentation(representation));
  const queuedDraftRef = useRef(savedRef.current);
  // The other parent's answer arrives with a re-read: untouched answers follow it, and the saved
  // state is the server's, so choosing the shown answer again is saved (QA 2026-10-30).
  useServerDraftSync({
    incoming: draftFromRepresentation(representation),
    draft,
    savedRef,
    queuedDraftRef,
    setDraft,
    idOf: (field) => `lead-request-${field}`,
  });
  const refusedRef = useRef<string | null>(null);
  const failedRef = useRef(false);
  // "in_use": the server keeps a person, so the answer went back. "failed": the answers are not saved.
  // "by_staff": GMED staff stated the custody, the cabinet may not change it (owner 2026-10-22).
  // "guardian_contact": a contact GMED marked as guardian keeps the custody "guardian".
  // "own_access": the answer would end this parent's own access: only GMED states that (QA 2026-10-31, B-1).
  // "payer_role": the parent who would lose the custody pays or receives the invoices (owner 2026-11-30).
  const [problem, setProblem] = useState<"in_use" | "failed" | "by_staff" | "guardian_contact" | "own_access" | "other_parent" | "payer_role" | null>(null);
  // A person removed with "remove" leaves an empty form in its place.
  const [generations, setGenerations] = useState<Partial<Record<RepresentativeSlot, number>>>({});
  const [states, setStates] = useState<Record<string, SaveState>>({});
  const staffMode = useCabinetStaffMode();
  const [detailsAsked, setShowDocumentDetails] = useState(false);
  const showDocumentDetails = detailsAsked || Boolean(request.submitted_at && staffMode);
  // A person's form opens once the server has the answer that asks for it (it
  // then knows whom it holds for that place), and closes with the answer.
  const stored = shownSlots(minor, draftFromRepresentation(representation), representation);
  const answered = shownSlots(minor, draft, representation).filter((slot) => stored.includes(slot));
  // What the step asks of each person: everything in block G; in the first step
  // an adult's representative or guardian whole (owner 2026-10-07: identified
  // before sending), a minor's parents names and contacts. A server that lists
  // more of a parent as missing in the first step gets the whole person there —
  // from the visit's start on, so the form does not lose a field the moment it
  // is saved.
  const [missingAtStart] = useState(() => slotsBeyondBase(stepMissing));
  const missingNow = slotsBeyondBase(stepMissing);
  // A parent who already gave more than names and contacts keeps the whole form.
  const whole = (slot: RepresentativeSlot) => mode === "follow_up" || !minor || showDocumentDetails || representation?.document_stage === true
    || (representation?.document_stage === undefined && (missingAtStart.has(slot) || missingNow.has(slot)
      || storedBeyondBase(representativeInSlot(representation, slot))));
  const fieldsOf = (slot: RepresentativeSlot): ReadonlySet<RepresentativeField> =>
    new Set(whole(slot) ? REPRESENTATIVE_FIELDS : minor ? BASE_REPRESENTATIVE_FIELDS : []);
  const shown = answered.filter((slot) => minor || whole(slot));
  const shownRef = useRef(shown);
  const entriesRef = useRef<Partial<Record<RepresentativeSlot, boolean>>>({});

  // In the layout phase, so before a form that was taken away is asked for its last save.
  useLayoutEffect(() => {
    shownRef.current = shown;
  });
  const isShown = useCallback((slot: RepresentativeSlot) => shownRef.current.includes(slot), []);
  const onEntries = useCallback((slot: RepresentativeSlot, entries: boolean) => {
    entriesRef.current[slot] = entries;
  }, []);
  const onRemoved = useCallback((slot: RepresentativeSlot) => {
    setGenerations((current) => ({ ...current, [slot]: (current[slot] ?? 0) + 1 }));
  }, []);

  // The footer shows one state for the answers and every person.
  const setPartState = useCallback((part: string, state: SaveState) => {
    setStates((current) => (current[part] === state ? current : { ...current, [part]: state }));
  }, []);
  useEffect(() => {
    onSaveState(combinedSaveState(Object.values(states)));
  }, [onSaveState, states]);

  const save = useCallback(
    (snapshot: RepresentationDraft) => {
      const fields = queuedDraftFields(representationPatch(savedRef.current, snapshot, minor), representationPatch(queuedDraftRef.current, snapshot, minor));
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        const patch = representationPatch(savedRef.current, snapshot, minor);
        const key = JSON.stringify(patch);
        if (Object.keys(patch).length === 0) {
          // Back at the saved answers: what the server refused in between is no error any more.
          if (failedRef.current) {
            failedRef.current = false;
            refusedRef.current = null;
            setProblem((current) => (current === "failed" ? null : current));
            setPartState(ANSWERS, "saved");
          }
          return true;
        }
        if (key === refusedRef.current) return false;
        setPartState(ANSWERS, "saving");
        try {
          const next = await saveLeadRepresentation(request.lead_id, patch);
          savedRef.current = draftFromRepresentation(next.representation);
          refusedRef.current = null;
          failedRef.current = false;
          setProblem(null);
          setPartState(ANSWERS, "saved");
          onChange(next);
        } catch (cause) {
          failedRef.current = true;
          setPartState(ANSWERS, "error");
          const code = errorBody(cause)?.code;
          if (code === "representative_in_use" || code === RELATION_GUARDIAN_NEEDS_CUSTODY || code === CUSTODY_ENDS_OWN_ACCESS || code === CUSTODY_OTHER_PARENT_ACTIVE || code === CUSTODY_CHANGE_PAYER_ROLE) {
            // Nothing was saved and the person stays: the form shows the stored answers again.
            const stored = savedRef.current;
            setProblem(code === "representative_in_use" ? "in_use" : code === CUSTODY_ENDS_OWN_ACCESS ? "own_access" : code === CUSTODY_OTHER_PARENT_ACTIVE ? "other_parent" : code === CUSTODY_CHANGE_PAYER_ROLE ? "payer_role" : "guardian_contact");
            setDraft((current) => ({
              has_representative: "has_representative" in patch ? stored.has_representative : current.has_representative,
              under_guardianship: "under_guardianship" in patch ? stored.under_guardianship : current.under_guardianship,
              custody: "custody" in patch ? stored.custody : current.custody,
            }));
          } else if (code === CUSTODY_SET_BY_STAFF) {
            // GMED staff stated the custody meanwhile: it is not repeated; the parent writes to GMED.
            refusedRef.current = key;
            setProblem("by_staff");
          } else {
            // The refused answers are not repeated until they are changed.
            refusedRef.current = cause instanceof ApiRequestError && cause.status === 422 ? key : null;
            setProblem("failed");
          }
        }
        return !failedRef.current;
      });
    },
    [enqueue, minor, onChange, request.lead_id, setPartState],
  );

  useAutosave(draft, save);

  if (!representation) return null;
  // The custody GMED staff stated is shown as text (owner decision 2026-10-22).
  const custodyByStaff = minor && representation.custody_set_by_staff === true;

  /** Takes over new answers; asks first when they take a person away. */
  const change = (next: RepresentationDraft) => {
    const stays = shownSlots(minor, next);
    const hidden = shown.filter((slot) => !stays.includes(slot));
    const removed = removedByAnswers(representation, minor, next);
    // A person typed in, but not saved yet, goes with the form.
    const typed = hidden.filter((slot) => !representativeInSlot(representation, slot) && entriesRef.current[slot]);
    if (removed.length > 0 || typed.length > 0) {
      const who = [
        ...removed.map((person) => representativeName(person) || text.representativeCaptions[person.slot ?? "rep2"]),
        ...typed.map((slot) => text.representativeCaptions[slot]),
      ].join(", ");
      if (!window.confirm(text.representativeRemoveConfirm(who))) return;
    }
    setProblem((current) => (current === "in_use" || current === "guardian_contact" || current === "own_access" || current === "other_parent" || current === "payer_role" ? null : current));
    setDraft(next);
    // An answer is a choice, not typing: it is saved at once, and the form it asks for opens with the reply.
    save(next);
  };

  const block = (slot: RepresentativeSlot) => (
    <RepresentativeBlock
      key={`${slot}-${generations[slot] ?? 0}`}
      request={request}
      childAddress={childAddress}
      slot={slot}
      person={representativeInSlot(representation, slot)}
      custody={minor ? draft.custody || null : null}
      fields={fieldsOf(slot)}
      // A Vormund shows the appointment certificate with the identity copy, also before
      // the document stage (QA 2026-10-31, R2-E): nothing else proves the authority.
      uploads={whole(slot) || (minor && mode !== "base" && draft.custody === "guardian")}
      uploadsRequired={whole(slot) && !(minor && mode === "base" && representation?.document_stage === false)}
      // A parent uploads the identity document copy as soon as the person
      // exists, not only at the document stage (owner report 2026-10-19).
      identityUpload={minor ? mode !== "base" : whole(slot)}
      text={text}
      lang={lang}
      enqueue={enqueue}
      onChange={onChange}
      onPartState={setPartState}
      onEntries={onEntries}
      onRemoved={onRemoved}
      isShown={isShown}
      hintsAbove={minor && mode !== "follow_up"}
    />
  );
  // Name and date of birth of another login, the address GMED entered and the custody GMED stated
  // are greyed out: one line says so for the whole section instead of one note per field (B6).
  const lockedByGmed = custodyByStaff || shown.some((slot) => {
    const person = representativeInSlot(representation, slot);
    return Boolean(person) && (
      person?.email_locked_reason === "staff"
      || (request.access_kind === "guardian" && !person?.mine && (person?.identity_locked ?? true))
    );
  });
  const problems =
    problem === null ? null : (
      <p role="alert" className="text-xs text-destructive" data-testid="lead-request-representation-problem">
        {problem === "in_use"
          ? text.representativeInUse
          : problem === "by_staff"
            ? text.custodySetByStaffHint
            : problem === "guardian_contact"
              ? text.custodyGuardianContact
              : problem === "own_access"
                ? text.custodyEndsOwnAccess
                : problem === "other_parent"
                  ? text.custodyOtherParentActive
                  : problem === "payer_role"
                    ? text.custodyChangePayerRole
                    : text.notSaved}
      </p>
    );

  if (mode === "follow_up") {
    // Block G: the persons the answers of the first step name, with the rest of their data and the uploads.
    return (
      <div className="space-y-3" data-testid="lead-request-representation-follow-up">
        {problems}
        {shown.map(block)}
      </div>
    );
  }

  if (minor) {
    return (
      // Nothing opens in a sent, read-only form: staff see the details at once (QA 2026-10-31, B-6).
      <Section icon={UsersRound} title={text.sectionLegalRepresentatives} accessory={representation.document_stage === false && !request.submitted_at ? (
        <Button type="button" variant="outline" size="sm" className="h-auto min-h-10 max-w-full whitespace-normal py-1.5 text-left sm:min-h-8" onClick={() => setShowDocumentDetails((value) => !value)} data-testid="lead-request-parent-document-details">
          {showDocumentDetails ? text.parentShortForm : text.parentDocumentDetails}
        </Button>
      ) : undefined}>
        <div className="space-y-3" data-testid="lead-request-representation">
          {lockedByGmed ? <CabinetHint testId="lead-request-representation-locked">{text.representativeLockedByGmed}</CabinetHint> : null}
          <StatusChip tone="warning" className="items-start whitespace-normal rounded-lg px-2.5 py-1.5" data-testid="lead-request-representation-name-hint">
            <CircleAlert aria-hidden="true" className="mt-[3px]" />
            <span>{text.namePassportHint}</span>
          </StatusChip>
          {/* The server lists `custody` as missing until it is stated. Staff's statement is read-only
              here (owner decision 2026-10-22): the parent writes to GMED instead. */}
          {custodyByStaff ? (
            <div className="space-y-1" data-testid="lead-request-custody-by-staff">
              <p className="font-mono text-xs font-medium leading-5 text-foreground/75">{text.custodyQuestion}</p>
              <p className="text-sm text-foreground" data-testid="lead-request-custody-value">
                {text.custodyOptions[representation.custody ?? "joint"]}
              </p>
            </div>
          ) : (
          <LabeledField id="lead-request-custody" label={text.custodyQuestion} required>
            <NativeComboboxSelect
              id="lead-request-custody"
              className={selectClass}
              value={draft.custody}
              onChange={(event) => {
                const custody = CUSTODIES.find((value) => value === event.target.value);
                if (custody && custody !== draft.custody) change({ ...draft, custody });
              }}
            >
              <option value="">{text.choose}</option>
              {CUSTODIES.map((value) => (
                <option key={value} value={value}>
                  {text.custodyOptions[value]}
                </option>
              ))}
            </NativeComboboxSelect>
          </LabeledField>
          )}
          {problems}
          {/* Somebody with custody whom staff entered and the form does not ask for. */}
          {representativesOnFile(representation).map((person) => (
            <p
              key={person.id}
              role="note"
              className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200"
              data-testid="lead-request-representative-on-file"
            >
              {representativeOnFileNote(text, representativeName(person) || "—", draft.custody || null)}
            </p>
          ))}
          {shown.map(block)}
        </div>
      </Section>
    );
  }

  // The questions in their card, each person's details as a card of their own below it (owner 2026-10-09).
  // "Does somebody act on your behalf?" first; only its "yes" asks whether that is a court-appointed
  // representative (owner 2026-10-11), and that answer decides whose details the form asks.
  return (
    <div className="space-y-3" data-testid="lead-request-representation">
      <Section icon={Scale} title={text.sectionRepresentation}>
        <div className="space-y-3">
          <LabeledField id="lead-request-has_representative" label={text.hasRepresentativeQuestion} required question>
            <YesNoSelect
              id="lead-request-has_representative"
              className="sm:max-w-[calc(50%-0.5rem)]"
              value={draft.has_representative}
              text={text}
              onChange={(answer) => {
                if (answer !== draft.has_representative) change(withRepresentativeAnswer(draft, answer));
              }}
            />
          </LabeledField>
          {asksGuardianshipQuestion(draft) ? (
            <LabeledField id="lead-request-under_guardianship" label={text.underGuardianshipQuestion} required question>
              <YesNoSelect
                id="lead-request-under_guardianship"
                className="sm:max-w-[calc(50%-0.5rem)]"
                value={draft.under_guardianship}
                text={text}
                onChange={(answer) => {
                  if (answer !== draft.under_guardianship) change({ ...draft, under_guardianship: answer });
                }}
              />
            </LabeledField>
          ) : null}
          {problems}
        </div>
      </Section>
      {shown.includes("agent") ? block("agent") : null}
      {shown.includes("guardian") ? block("guardian") : null}
    </div>
  );
}
