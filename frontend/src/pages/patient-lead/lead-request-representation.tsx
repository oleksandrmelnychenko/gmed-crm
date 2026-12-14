import { SectionHeading } from "@/components/ui/section-heading";
import { useCabinetStaffMode } from "./lead-request-staff-mode";
import { memo, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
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
  runWithCleanup,
  useAutosave,
  runDraftSave,
  type RequestQueue,
} from "./lead-request-parts";
import {
  BASE_REPRESENTATIVE_FIELD_SET,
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

const ANSWERS = "answers";
const CUSTODY_SET_BY_STAFF = "custody_set_by_staff";
const CUSTODY_ENDS_OWN_ACCESS = "custody_ends_own_access";
const CUSTODY_OTHER_PARENT_ACTIVE = "custody_other_parent_active";
const CUSTODY_CHANGE_PAYER_ROLE = "custody_change_payer_role";
const RELATION_GUARDIAN_NEEDS_CUSTODY = "relation_guardian_needs_custody";

const ALL_REPRESENTATIVE_FIELDS_SET: ReadonlySet<RepresentativeField> = new Set(REPRESENTATIVE_FIELDS);
const EMPTY_REPRESENTATIVE_FIELDS_SET: ReadonlySet<RepresentativeField> = new Set();
const EMPTY_STEP_MISSING: readonly string[] = [];
const IDENTITY_LOCKED_FIELDS: ReadonlySet<RepresentativeField> = new Set(["first_name", "last_name", "date_of_birth"]);
const ADDRESS_MINOR_OPTIONAL_FIELDS: ReadonlySet<RepresentativeField> = new Set(["street", "zip", "city"]);

export type ChildAddress = Pick<LeadRequestPersonalData, "address_supplement" | "street_address" | "zip_code" | "city" | "country">;

function slotsBeyondBase(missing: readonly string[]): Set<RepresentativeSlot> {
  const slots = new Set<RepresentativeSlot>();
  for (const key of missing) {
    const part = representativeSubmitPart(key);
    if (part && !BASE_REPRESENTATIVE_FIELD_SET.has(part.part as RepresentativeField)) slots.add(part.slot);
  }
  return slots;
}

function storedBeyondBase(person: LeadRequestRepresentative | null | undefined): boolean {
  if (!person) return false;
  const draft = draftFromRepresentative(person);
  return REPRESENTATIVE_FIELDS.some((field) => {
    if (BASE_REPRESENTATIVE_FIELD_SET.has(field)) return false;
    const value = draft[field];
    return Array.isArray(value) ? value.length > 0 : String(value).trim() !== "";
  })
    || person.identity_documents.length > 0
    || person.authority_documents.length > 0;
}

type RepresentativeForm = {
  draft: RepresentativeDraft;
  set: <Field extends RepresentativeField>(field: Field, value: RepresentativeDraft[Field]) => void;
  update: (change: (draft: RepresentativeDraft) => RepresentativeDraft) => void;
  errorFor: (field: RepresentativeField) => string | undefined;
  problem: string | undefined;
  setRemoved: (removed: boolean) => void;
};

type RefusedValues = { values: RejectedRepresentative; codes: Partial<Record<RepresentativeField, string>> };

function adultBirthDateLimit(): string {
  const today = appDateKey();
  const monthDay = today.slice(5) === "02-29" ? "02-28" : today.slice(5);
  return `${Number(today.slice(0, 4)) - 18}-${monthDay}`;
}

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
  isShown: (slot: RepresentativeSlot) => boolean;
}): RepresentativeForm {
  const incoming = useMemo(() => draftFromRepresentative(person), [person]);
  const [draft, setDraft] = useState<RepresentativeDraft>(incoming);
  const savedRef = useRef<RepresentativeDraft>(draft);
  const queuedDraftRef = useRef<RepresentativeDraft>(draft);
  const idRef = useRef<string | null>(person?.id ?? null);
  const [activeId, setActiveId] = useState<string | null>(() => person?.id ?? null);
  const existsRef = useRef(Boolean(person));
  const lockedRef = useRef(Boolean(person?.email_locked));
  const refusedRef = useRef<RefusedValues>({ values: {}, codes: {} });
  const failedRef = useRef(false);
  const removedRef = useRef(false);
  const [removed, setRemovedState] = useState(false);
  const [refused, setRefused] = useState<RefusedValues>(() => ({ values: {}, codes: {} }));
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
        while (true) {
          const candidate = representativePatch(savedRef.current, snapshot, {
            rejected,
            create: existsRef.current ? null : ROLE_OF_SLOT[slot],
            emailLocked: lockedRef.current,
          });
          if (!candidate) break;
          const patch = scopedDraftPatch(candidate, fields);
          if (Object.keys(patch).length === 0) break;
          if (typeof patch.email === "string" && patch.email.trim() && !isValidEmailAddress(patch.email)) {
            rejected = withRejectedRepresentative(rejected, "email", snapshot);
            codes.email = "email_invalid";
            continue;
          }
          if (typeof patch.email === "string" && isKnownNoMailEmail(patch.email)) {
            rejected = withRejectedRepresentative(rejected, "email", snapshot);
            codes.email = EMAIL_DOMAIN_NO_MAIL;
            continue;
          }
          onSaveState("saving");
          if (!idRef.current) {
            const generated = newRepresentativeId();
            idRef.current = generated;
            setActiveId(generated);
          }
          const id = idRef.current;
          try {
            const baseline = savedRef.current;
            const next = await saveLeadRepresentative(request.lead_id, id, patch);
            let stored: LeadRequestRepresentative | undefined;
            if (next.representation) {
              stored = next.representation.representatives.find((item) => item.id === id);
            }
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
            if (code === "representative_id_taken" && !existsRef.current && !anotherId) {
              idRef.current = null;
              setActiveId(null);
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
  const serverId = person?.id ?? null;
  if (serverId && activeId === null) {
    setActiveId(serverId);
  }
  useLayoutEffect(() => {
    if (serverId && !existsRef.current && idRef.current === null) {
      idRef.current = serverId;
      existsRef.current = true;
    }
  }, [serverId]);
  useServerDraftSync({
    incoming,
    draft,
    savedRef,
    queuedDraftRef,
    setDraft,
    idOf: (field) => `lead-request-${slot}_${field}`,
    enabled: Boolean(serverId) && (activeId ?? serverId) === serverId && !removed,
  });

  return {
    draft,
    set: (field, value) => setDraft((current) => ({ ...current, [field]: value })),
    update: (change) => setDraft(change),
    errorFor: (field) => {
      if (field === "date_of_birth" && draft.date_of_birth && draft.date_of_birth > adultBirthDateLimit()) {
        return text.representativeMinor;
      }
      const value = refused.values[field];
      if (value !== undefined && value === representativeValue(field, draft)) {
        if (field === "date_of_birth" && draft.date_of_birth && draft.date_of_birth > adultBirthDateLimit()) return text.representativeMinor;
        if (refused.codes[field] === EMAIL_DOMAIN_NO_MAIL) return emailDomainWarningText(draft.email, lang);
        if (field === "phone" && refused.codes[field] === "invalid_field") return text.invalidPhone;
        return refusalText(text, refused.codes[field]);
      }
      if (field === "last_name" && missingShown && !representativeValue(field, draft) && hasRepresentativeEntries(draft)) {
        return text.required;
      }
      return undefined;
    },
    problem: problemText(text, problem),
    setRemoved: (nextRemoved) => {
      removedRef.current = nextRemoved;
      setRemovedState(nextRemoved);
    },
  };
}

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

export const RepresentativeUpload = memo(function RepresentativeUpload({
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
  person: LeadRequestRepresentative | null;
  documents: readonly LeadRequestDocument[];
  text: LeadRequestText;
  lang?: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
}) {
  const consentReady = consentGiven(request, INQUIRY_CONSENT);
  const consentNoteAbove = useContext(ConsentNoteAboveContext);
  const staffMode = useCabinetStaffMode();
  const full = uploadLimitReached(request);
  const ready = consentReady && person !== null && !full;
  const [uploading, setUploading] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const fileInput = useRef<HTMLInputElement | null>(null);
  const uploadRequestRef = useRef(0);
  const id = `lead-request-${slot}-${kind}`;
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
    const uploadRequest = ++uploadRequestRef.current;
    setUploading(true);
    const nextErrors: string[] = [];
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
    }).finally(() => {
      if (uploadRequestRef.current === uploadRequest) {
        setErrors(Array.from(new Set(nextErrors)));
        setUploading(false);
      }
    });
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
        own={Boolean(person?.mine) && !staffMode}
      />
      {kind === "identity" && person && lang && staffMode ? (
        <RepresentativeIdentityData request={request} slot={slot} person={person} text={text} lang={lang} enqueue={enqueue} onChange={onChange} />
      ) : null}
    </div>
  );
});

const RepresentativeBlock = memo(function RepresentativeBlock({
  request,
  childAddress,
  childAddressRef,
  childAddressReady,
  slot,
  person,
  custody,
  fields,
  uploads,
  uploadsRequired: uploadsRequiredProp,
  identityUpload,
  text,
  lang,
  enqueue,
  onChange,
  onPartState,
  entriesRef,
  onRemoved,
  isShown,
  hintsAbove: hintsAboveProp,
}: {
  request: LeadRequest;
  hintsAbove?: boolean;
  childAddress?: ChildAddress;
  childAddressRef?: RefObject<ChildAddress | null>;
  childAddressReady?: boolean;
  slot: RepresentativeSlot;
  person: LeadRequestRepresentative | null;
  custody: Custody | null;
  fields: ReadonlySet<RepresentativeField>;
  uploads: boolean;
  uploadsRequired?: boolean;
  identityUpload: boolean;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onPartState: (part: string, state: SaveState) => void;
  entriesRef: RefObject<Partial<Record<RepresentativeSlot, boolean>>>;
  onRemoved: (slot: RepresentativeSlot) => void;
  isShown: (slot: RepresentativeSlot) => boolean;
}) {
  const uploadsRequired = uploadsRequiredProp ?? uploads;
  const hintsAbove = hintsAboveProp ?? false;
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
  const today = appDateKey();
  const birthLimits = useMemo(() => ({ min: "1900-01-01", max: today }), [today]);
  const birthRefusal = useDateRefusal(lang, form.draft.date_of_birth, birthLimits);
  const [removing, setRemoving] = useState(false);
  const [removeError, setRemoveError] = useState("");
  const entries = hasRepresentativeEntries(form.draft);
  useLayoutEffect(() => {
    entriesRef.current[slot] = entries;
  }, [entries, entriesRef, slot]);

  const minor = slot === "rep1" || slot === "rep2";
  const pickerLang = asLeadCabinetLang(lang) ?? undefined;
  const heading = representativeHeading(text, slot, Boolean(person?.mine), custody);
  const locked = Boolean(person?.email_locked);
  const staffEmail = person?.email_locked_reason === "staff";
  const proof = authorityProofOf(slot, custody);
  const fieldId = (field: RepresentativeField) => `lead-request-${slot}_${field}`;
  const identityLocked = request.access_kind === "guardian" && Boolean(person) && !person?.mine && (person?.identity_locked ?? true);
  const control = (field: RepresentativeField) => {
    const invalid = Boolean(form.errorFor(field));
    return {
      id: fieldId(field),
      disabled: identityLocked && IDENTITY_LOCKED_FIELDS.has(field),
      "aria-invalid": invalid || undefined,
      "aria-describedby": invalid ? `${fieldId(field)}-error` : undefined,
    };
  };
  const labeled = (field: RepresentativeField, className?: string) => ({
    id: fieldId(field),
    label: representativeFieldLabel(text, field),
    error: form.errorFor(field),
    required: requiresRepresentativeField(slot, field) && (
      uploadsRequired || !minor || !ADDRESS_MINOR_OPTIONAL_FIELDS.has(field)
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
      min="1900-01-01"
      max={today}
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
  const emailDescribedBy = form.errorFor("email") ? `${fieldId("email")}-error` : undefined;

  async function remove() {
    if (!person) return;
    if (!window.confirm(text.representativeRemoveConfirm(representativeName(person) || heading))) return;
    setRemoving(true);
    setRemoveError("");
    form.setRemoved(true);
    await runWithCleanup(async () => {
      try {
        onChange(await enqueue(() => removeLeadRepresentative(request.lead_id, person.id)));
        onRemoved(slot);
      } catch (cause) {
        form.setRemoved(false);
        setRemoveError(errorBody(cause)?.code === "representative_in_use" ? text.representativeInUse : errorMessage(cause, text));
      }
    }, () => {
      setRemoving(false);
    });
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
            if (!nameNeedsLatinSpelling(form.draft[field])) return null;
            const suggestion = suggestPassportSpelling(form.draft[field], lang);
            return (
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
            );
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
        {minor && asked("street") ? (
          <div className="sm:col-span-2 lg:col-span-3">
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-auto min-h-11 w-full justify-center whitespace-normal py-2 text-center leading-snug sm:min-h-8 sm:w-auto sm:justify-start sm:py-1.5 sm:text-left"
              disabled={!(childAddressReady ?? hasChildAddress(childAddress ?? request.personal_data))}
              onClick={() => form.update((current) => withChildAddress(current, childAddressRef?.current ?? childAddress ?? request.personal_data))}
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
});

export const RepresentationSection = memo(function RepresentationSection({
  request,
  childAddress,
  childAddressRef,
  childAddressReady,
  text,
  lang,
  enqueue,
  onChange,
  onSaveState,
  mode,
  stepMissing: stepMissingProp,
}: {
  request: LeadRequest;
  childAddress?: ChildAddress;
  childAddressRef?: RefObject<ChildAddress | null>;
  childAddressReady?: boolean;
  text: LeadRequestText;
  lang: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  onSaveState: (state: SaveState) => void;
  mode: "base" | "follow_up";
  stepMissing?: readonly string[];
}) {
  const stepMissing = stepMissingProp ?? EMPTY_STEP_MISSING;
  const representation = request.representation;
  const minor = request.minor;
  const incomingRepresentation = useMemo(() => draftFromRepresentation(representation), [representation]);
  const [draft, setDraft] = useState<RepresentationDraft>(incomingRepresentation);
  const savedRef = useRef<RepresentationDraft>(draft);
  const queuedDraftRef = useRef<RepresentationDraft>(draft);
  useServerDraftSync({
    incoming: incomingRepresentation,
    draft,
    savedRef,
    queuedDraftRef,
    setDraft,
    idOf: (field) => `lead-request-${field}`,
  });
  const refusedRef = useRef<string | null>(null);
  const failedRef = useRef(false);
  const [problem, setProblem] = useState<"in_use" | "failed" | "by_staff" | "guardian_contact" | "own_access" | "other_parent" | "payer_role" | null>(null);
  const [generations, setGenerations] = useState<Partial<Record<RepresentativeSlot, number>>>({});
  const statesRef = useRef<Record<string, SaveState>>({});
  const staffMode = useCabinetStaffMode();
  const [detailsAsked, setShowDocumentDetails] = useState(false);
  const showDocumentDetails = detailsAsked || Boolean(request.submitted_at && staffMode);
  const stored = new Set(shownSlots(minor, incomingRepresentation, representation));
  const answered = shownSlots(minor, draft, representation).filter((slot) => stored.has(slot));
  const [missingAtStart] = useState(() => slotsBeyondBase(stepMissing));
  const missingNow = useMemo(() => slotsBeyondBase(stepMissing), [stepMissing]);
  const whole = (slot: RepresentativeSlot) => mode === "follow_up" || !minor || showDocumentDetails || representation?.document_stage === true
    || (representation?.document_stage === undefined && (missingAtStart.has(slot) || missingNow.has(slot)
      || storedBeyondBase(representativeInSlot(representation, slot))));
  const fieldsOf = (slot: RepresentativeSlot): ReadonlySet<RepresentativeField> =>
    whole(slot) ? ALL_REPRESENTATIVE_FIELDS_SET : minor ? BASE_REPRESENTATIVE_FIELD_SET : EMPTY_REPRESENTATIVE_FIELDS_SET;
  const shown = answered.filter((slot) => minor || whole(slot));
  const shownRef = useRef(shown);
  const entriesRef = useRef<Partial<Record<RepresentativeSlot, boolean>>>({});

  useLayoutEffect(() => {
    shownRef.current = shown;
  }, [shown]);
  const isShown = useCallback((slot: RepresentativeSlot) => shownRef.current.includes(slot), []);
  const onRemoved = useCallback((slot: RepresentativeSlot) => {
    setGenerations((current) => ({ ...current, [slot]: (current[slot] ?? 0) + 1 }));
  }, []);

  const setPartState = useCallback((part: string, state: SaveState) => {
    if (statesRef.current[part] === state) return;
    statesRef.current[part] = state;
    onSaveState(combinedSaveState(Object.values(statesRef.current)));
  }, [onSaveState]);

  const save = useCallback(
    (snapshot: RepresentationDraft) => {
      const fields = queuedDraftFields(representationPatch(savedRef.current, snapshot, minor), representationPatch(queuedDraftRef.current, snapshot, minor));
      queuedDraftRef.current = snapshot;
      return runDraftSave(enqueue, fields, async () => {
        const patch = representationPatch(savedRef.current, snapshot, minor);
        const key = JSON.stringify(patch);
        if (Object.keys(patch).length === 0) {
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
            const stored = savedRef.current;
            setProblem(code === "representative_in_use" ? "in_use" : code === CUSTODY_ENDS_OWN_ACCESS ? "own_access" : code === CUSTODY_OTHER_PARENT_ACTIVE ? "other_parent" : code === CUSTODY_CHANGE_PAYER_ROLE ? "payer_role" : "guardian_contact");
            setDraft((current) => ({
              has_representative: "has_representative" in patch ? stored.has_representative : current.has_representative,
              under_guardianship: "under_guardianship" in patch ? stored.under_guardianship : current.under_guardianship,
              custody: "custody" in patch ? stored.custody : current.custody,
            }));
          } else if (code === CUSTODY_SET_BY_STAFF) {
            refusedRef.current = key;
            setProblem("by_staff");
          } else {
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
  const custodyByStaff = minor && representation.custody_set_by_staff === true;

  const change = (next: RepresentationDraft) => {
    const stays = new Set(shownSlots(minor, next));
    const hidden = shown.filter((slot) => !stays.has(slot));
    const removed = removedByAnswers(representation, minor, next);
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
    save(next);
  };

  const block = (slot: RepresentativeSlot) => (
    <RepresentativeBlock
      key={`${slot}-${generations[slot] ?? 0}`}
      request={request}
      childAddress={childAddress}
      childAddressRef={childAddressRef}
      childAddressReady={childAddressReady}
      slot={slot}
      person={representativeInSlot(representation, slot)}
      custody={minor ? draft.custody || null : null}
      fields={fieldsOf(slot)}
      uploads={whole(slot) || (minor && mode !== "base" && draft.custody === "guardian")}
      uploadsRequired={whole(slot) && !(minor && mode === "base" && representation?.document_stage === false)}
      identityUpload={minor ? mode !== "base" : whole(slot)}
      text={text}
      lang={lang}
      enqueue={enqueue}
      onChange={onChange}
      onPartState={setPartState}
      entriesRef={entriesRef}
      onRemoved={onRemoved}
      isShown={isShown}
      hintsAbove={minor && mode !== "follow_up"}
    />
  );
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
    return (
      <div className="space-y-3" data-testid="lead-request-representation-follow-up">
        {problems}
        {shown.map(block)}
      </div>
    );
  }

  if (minor) {
    return (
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
});
