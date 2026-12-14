import { hasFormChanges } from "@/lib/form-changes";
import {
  memo,
  useCallback,
  useEffect,
  useRef,
  useState,
  type FormEvent,
} from "react";
import { LoaderCircle, Save, UserRoundPen } from "lucide-react";

import { parseFunctionalLabels } from "../shared/patient-form-primitives";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { apiFetch, clearApiCache } from "@/lib/api";
import type { RecognitionScan } from "@/pages/leads/ui/lead-identity-recognition";

import type { DocumentItem } from "../../model/detail-tab-types";
import { isPatientIdentityDocument } from "../../model/patient-identity-documents";
import { updatePatient } from "../../data/patient-mutations";
import {
  deletePatientRelation,
  fetchPatientRelations,
  PATIENT_RELATIONS_UPDATED_EVENT,
  uploadPatientDocument,
  upsertPatientRelation,
} from "../../data/patient-detail-mutations";
import {
  computeAge,
  parseLanguages,
  patientContactFormsToPayload,
  patientTrustedContactIdentityPayload,
  patientTrustedContactsFromRelations,
  type PatientContactFormState,
  type PatientDetail,
  type PatientTrustedContactFormState,
} from "../../model/list-model";
import type { ProfileEditorFocus } from "../../model/profile-validation";
import {
  buildPatientIdentityDocumentUploadFormData,
  patientToEditForm,
  type PatientEditFormState,
} from "../../model/sheet-forms";
import {
  complianceRevocationNote,
  serializePatientLegalStatus,
  type ComplianceRevocationNote,
  type PatientLegalStatus,
} from "../../model/legal-status";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

import {
  ensurePatientEditFormContacts,
  normalizeMinorGuardianRelation,
  patientEditFormContacts,
  patientProfileFieldErrors,
  profileFieldDomId,
  revealProfileEditorFocus,
  trustedContactsFromDetail,
  type PatientProfileDictionary,
} from "./profile-editor/profile-editor-helpers";
import {
  PatientProfileIdentitySection,
  PatientProfileInsuranceSection,
} from "./profile-editor/profile-identity-and-insurance-sections";
import {
  PatientProfileLegalStatusSection,
  PatientProfileNotesSections,
} from "./profile-editor/profile-legal-and-notes-sections";
import {
  PatientProfileAddressSection,
  PatientProfileContactsSection,
  PatientProfilePersonalSection,
} from "./profile-editor/profile-personal-and-contacts-sections";
import { PatientProfileTrustedContactsSection } from "./profile-editor/profile-trusted-contacts-section";

type PatientProfileEditorSheetProps = {
  open: boolean;
  patientId: string | undefined;
  detail: PatientDetail | null;
  dictionary: PatientProfileDictionary;
  lang: string;
  statusLabel: (status: string) => string;
  onOpenChange: (open: boolean) => void;
  onSaved: () => void;
  onError: (message: string) => void;
  initialFocus?: ProfileEditorFocus | null;
};

type PatientProfileEditorFormSectionsProps = {
  dictionary: PatientProfileDictionary;
  lang: string;
  form: PatientEditFormState;
  fieldErrors: Record<string, string>;
  trustedContacts: PatientTrustedContactFormState[];
  trustedContactsLoading: boolean;
  statusLabel: (status: string) => string;
  updateField: <K extends keyof PatientEditFormState>(field: K, value: PatientEditFormState[K]) => void;
  updateContacts: (contacts: PatientContactFormState[]) => void;
  updateTrustedContacts: (contacts: PatientTrustedContactFormState[]) => void;
  updateLegalStatusField: <K extends keyof PatientLegalStatus>(field: K, value: PatientLegalStatus[K]) => void;
  complianceNote: ComplianceRevocationNote | null;
  idDocumentType?: string | null;
  identityScans?: readonly RecognitionScan[];
  onUploadIdentityScans?: (files: FileList) => void;
  uploadingIdentityScan?: boolean;
  identityScanUploadError?: string;
};

function PatientProfileEditorSheet(props: PatientProfileEditorSheetProps) {
  return (
    <PatientProfileEditorSheetContent
      key={`${props.open ? "open" : "closed"}:${props.detail?.id ?? "none"}`}
      {...props}
    />
  );
}

export function usePatientIdentityScans(
  open: boolean,
  patientId: string | undefined,
  revision = 0,
): RecognitionScan[] {
  const [scans, setScans] = useState<RecognitionScan[]>([]);
  useEffect(() => {
    if (!open || !patientId) {
      setScans([]);
      return;
    }
    let active = true;
    apiFetch<DocumentItem[]>(`/patients/${encodeURIComponent(patientId)}/documents`)
      .then((documents) => {
        if (!active) return;
        setScans(
          (Array.isArray(documents) ? documents : [])
            .filter(isPatientIdentityDocument)
            .map((document) => ({ id: document.id, name: document.filename || document.auto_name || "" })),
        );
      })
      .catch(() => {
        if (active) setScans([]);
      });
    return () => {
      active = false;
    };
  }, [open, patientId, revision]);
  return scans;
}

function PatientProfileEditorFormSections({
  dictionary,
  lang,
  idDocumentType,
  identityScans = [],
  onUploadIdentityScans,
  uploadingIdentityScan = false,
  identityScanUploadError = "",
  form,
  fieldErrors,
  trustedContacts,
  trustedContactsLoading,
  statusLabel,
  updateField,
  updateContacts,
  updateTrustedContacts,
  updateLegalStatusField,
  complianceNote,
}: PatientProfileEditorFormSectionsProps) {
  const age = computeAge(form.birthDate);
  const isMinor = age !== null && age < 18;

  return (
    <div className="space-y-4">
      <PatientProfilePersonalSection
        dictionary={dictionary}
        lang={lang}
        form={form}
        fieldErrors={fieldErrors}
        isMinor={isMinor}
        updateField={updateField}
      />
      <PatientProfileContactsSection
        dictionary={dictionary}
        lang={lang}
        form={form}
        fieldErrors={fieldErrors}
        updateContacts={updateContacts}
      />
      <PatientProfileAddressSection
        dictionary={dictionary}
        lang={lang}
        form={form}
        updateField={updateField}
      />
      <PatientProfileIdentitySection
        dictionary={dictionary}
        lang={lang}
        idDocumentType={idDocumentType}
        identityScans={identityScans}
        onUploadIdentityScans={onUploadIdentityScans}
        uploadingIdentityScan={uploadingIdentityScan}
        identityScanUploadError={identityScanUploadError}
        form={form}
        updateField={updateField}
      />
      <PatientProfileInsuranceSection
        dictionary={dictionary}
        form={form}
        updateField={updateField}
      />
      <PatientProfileTrustedContactsSection
        dictionary={dictionary}
        lang={lang}
        isMinor={isMinor}
        fieldErrors={fieldErrors}
        trustedContacts={trustedContacts}
        trustedContactsLoading={trustedContactsLoading}
        updateTrustedContacts={updateTrustedContacts}
      />
      <PatientProfileLegalStatusSection
        dictionary={dictionary}
        lang={lang}
        form={form}
        statusLabel={statusLabel}
        updateLegalStatusField={updateLegalStatusField}
        complianceNote={complianceNote}
      />
      <PatientProfileNotesSections
        dictionary={dictionary}
        form={form}
        updateField={updateField}
      />
    </div>
  );
}

function PatientProfileEditorSheetContent({
  open,
  patientId,
  detail,
  dictionary,
  lang,
  statusLabel,
  onOpenChange,
  onSaved,
  onError,
  initialFocus = null,
}: PatientProfileEditorSheetProps) {
  useEffect(() => {
    if (!open || !initialFocus) return;
    let frames = 0;
    let frame = 0;
    let userActed = false;
    const stop = () => {
      userActed = true;
    };
    document.addEventListener("pointerdown", stop, true);
    document.addEventListener("keydown", stop, true);
    document.addEventListener("wheel", stop, { capture: true, passive: true });
    document.addEventListener("touchstart", stop, { capture: true, passive: true });
    const reveal = () => {
      if (userActed) return;
      const target = document.querySelector<HTMLElement>(`[data-profile-focus="${initialFocus}"]`);
      if (!target?.contains(document.activeElement)) revealProfileEditorFocus(initialFocus);
      if (++frames < 45) frame = window.requestAnimationFrame(reveal);
    };
    frame = window.requestAnimationFrame(reveal);
    return () => {
      window.cancelAnimationFrame(frame);
      document.removeEventListener("pointerdown", stop, true);
      document.removeEventListener("keydown", stop, true);
      document.removeEventListener("wheel", stop, true);
      document.removeEventListener("touchstart", stop, true);
    };
  }, [initialFocus, open]);

  const [form, setForm] = useState<PatientEditFormState | null>(() =>
    open && detail
      ? normalizeMinorGuardianRelation(
          ensurePatientEditFormContacts(patientToEditForm(detail)),
        )
      : null,
  );
  const [trustedContacts, setTrustedContacts] = useState<PatientTrustedContactFormState[]>(() =>
    open && detail ? trustedContactsFromDetail(detail) : [],
  );
  const [initialForm] = useState(form);
  const [initialTrustedContacts, setInitialTrustedContacts] = useState(trustedContacts);
  const dirty = hasFormChanges(form, initialForm) || hasFormChanges(trustedContacts, initialTrustedContacts);
  const initialTrustedContactIdsRef = useRef<Set<string> | null>(null);
  const [trustedContactsLoading, setTrustedContactsLoading] = useState(Boolean(open && patientId));
  const [busy, setBusy] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [scansRevision, setScansRevision] = useState(0);
  const [uploadingIdentityScan, setUploadingIdentityScan] = useState(false);
  const [identityScanUploadError, setIdentityScanUploadError] = useState("");
  const [validationAttempted, setValidationAttempted] = useState(false);
  const fieldErrors = validationAttempted && form
    ? patientProfileFieldErrors(form, trustedContacts, dictionary, lang)
    : {};
  const identityScans = usePatientIdentityScans(open, patientId, scansRevision);

  const handleUploadIdentityScans = useCallback(
    async (files: FileList) => {
      if (!patientId || uploadingIdentityScan) return;
      const list = Array.from(files);
      if (list.length === 0) return;
      setUploadingIdentityScan(true);
      setIdentityScanUploadError("");
      let uploadedCount = 0;
      const errors: string[] = [];
      try {
        for (const file of list) {
          if (file.size > 25 * 1024 * 1024) {
            errors.push(
              `${file.name}: ${lang === "de" ? "die Datei darf höchstens 25 MB groß sein" : "размер файла не должен превышать 25 МБ"}`,
            );
            continue;
          }
          try {
            const formData = buildPatientIdentityDocumentUploadFormData(patientId, file);
            await uploadPatientDocument(formData);
            uploadedCount += 1;
          } catch (error) {
            const message =
              error instanceof Error
                ? error.message
                : lang === "de"
                  ? "Scan konnte nicht hochgeladen werden"
                  : "Не удалось загрузить скан";
            errors.push(`${file.name}: ${message}`);
          }
        }
        if (uploadedCount > 0) {
          clearApiCache("/documents");
          clearApiCache(`/patients/${patientId}/documents`);
          setScansRevision((current) => current + 1);
          toast.success(
            lang === "de" ? "Ausweisscan hochgeladen" : "Скан документа загружен",
          );
          onSaved();
        }
        if (errors.length > 0) {
          setIdentityScanUploadError(errors.join("; "));
        }
      } finally {
        setUploadingIdentityScan(false);
      }
    },
    [lang, onSaved, patientId, uploadingIdentityScan],
  );

  useEffect(() => {
    if (!open || !patientId) {
      setTrustedContactsLoading(false);
      return;
    }
    let active = true;
    setTrustedContactsLoading(true);
    fetchPatientRelations(patientId)
      .then((relations) => {
        if (!active) return;
        const loadedContacts = patientTrustedContactsFromRelations(relations);
        if (loadedContacts.length > 0) {
          setTrustedContacts(loadedContacts);
          setInitialTrustedContacts(loadedContacts);
        }
        initialTrustedContactIdsRef.current = new Set(
          loadedContacts.flatMap((contact) => (
            contact.persistedId ? [contact.persistedId] : []
          )),
        );
      })
      .catch(() => undefined)
      .finally(() => {
        if (active) setTrustedContactsLoading(false);
      });
    return () => {
      active = false;
    };
  }, [open, patientId]);

  function updateField<K extends keyof PatientEditFormState>(
    field: K,
    value: PatientEditFormState[K],
  ) {
    setForm((current) => (current ? { ...current, [field]: value } : current));
  }

  function updateContacts(contacts: PatientContactFormState[]) {
    setForm((current) => (current ? { ...current, contacts } : current));
  }

  function updateLegalStatusField<K extends keyof PatientLegalStatus>(
    field: K,
    value: PatientLegalStatus[K],
  ) {
    setForm((current) =>
      current
        ? {
            ...current,
            legalStatus: { ...current.legalStatus, [field]: value },
          }
        : current,
    );
  }

  const handleSubmit = useCallback(
    async (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (!patientId || !form || !dirty || busy || trustedContactsLoading) return;
      const firstInvalidField = Object.keys(
        patientProfileFieldErrors(form, trustedContacts, dictionary, lang),
      )[0];
      if (firstInvalidField) {
        setValidationAttempted(true);
        setSaveError(dictionary.patient_profile_editor_check_fields);
        document.getElementById(profileFieldDomId(firstInvalidField))?.focus();
        return;
      }
      setBusy(true);
      setSaveError("");
      onError("");
      try {
        const normalizedTrustedContacts = trustedContacts.flatMap((contact) => {
          const name = contact.name.trim();
          const phone = contact.phone.trim();
          const email = contact.email.trim();
          const relation = contact.relation.trim() || "other";
          const notes = contact.notes.trim();
          if (!name && !phone && !email && !notes) return [];
          if (!name) {
            throw new Error(
              lang === "de"
                ? "Namen des Kontakts bzw. der Vertretung angeben"
                : "Укажите имя контакта или представителя",
            );
          }
          return [{ ...contact, name, phone, email, relation, notes }];
        });
        const patientAge = computeAge(form.birthDate);
        const isMinor = patientAge !== null && patientAge < 18;
        if (isMinor && normalizedTrustedContacts.length === 0) {
          throw new Error(
            lang === "de"
              ? "Für Minderjährige ist ein Elternteil oder Vormund erforderlich"
              : "Для несовершеннолетнего укажите родителя или опекуна",
          );
        }
        const primaryTrustedContact = normalizedTrustedContacts[0];
        const contactPayload = patientContactFormsToPayload(
          patientEditFormContacts(form),
        );
        await updatePatient(patientId, {
          title: form.title,
          first_name: form.firstName,
          last_name: form.lastName,
          birth_date: form.birthDate,
          gender: form.gender,
          phone_primary: contactPayload.phonePrimary,
          phone_secondary: contactPayload.phoneSecondary,
          email: contactPayload.email,
          contacts: contactPayload.contacts,
          nationality: form.citizenships[0] ?? form.nationality,
          citizenships: form.citizenships,
          residence_country: form.residenceCountry,
          languages: parseLanguages(form.languages),
          functional_labels: parseFunctionalLabels(form.functionalLabels),
          address_supplement: form.addressSupplement,
          address_street: form.addressStreet,
          address_city: form.addressCity,
          address_zip: form.addressZip,
          address_country: form.addressCountry,
          insurance_provider: form.insuranceProvider,
          insurance_number: form.insuranceNumber,
          insurance_type: form.insuranceType,
          emergency_contact_name: primaryTrustedContact?.name ?? "",
          emergency_contact_phone: primaryTrustedContact?.phone ?? "",
          emergency_contact_relation: primaryTrustedContact?.relation ?? "",
          passport_number: form.passportNumber,
          passport_expiry: form.passportExpiry,
          id_document_type: form.idDocumentType,
          id_issuing_authority: form.idIssuingAuthority,
          id_issuing_country: form.idIssuingCountry,
          id_issued_on: form.idIssuedOn,
          legal_status: serializePatientLegalStatus(form.legalStatus),
          clinical_warnings: form.clinicalWarnings,
          notes: form.notes,
        });
        const persistedTrustedContacts: PatientTrustedContactFormState[] = [];
        for (const contact of normalizedTrustedContacts) {
          const persisted = await upsertPatientRelation(
            patientId,
            {
              ...(contact.persistedId ? {} : { related_patient_id: contact.relatedPatientId }),
              related_name: contact.name,
              relation_type: contact.relation,
              is_emergency_contact: true,
              phone: contact.phone || null,
              email: contact.email,
              notes: contact.notes || null,
              ...patientTrustedContactIdentityPayload(contact),
            },
            contact.persistedId,
          );
          const persistedContact = {
            ...contact,
            id: persisted.id,
            persistedId: persisted.id,
          };
          persistedTrustedContacts.push(persistedContact);
          setTrustedContacts((current) => current.map((currentContact) => (
            currentContact.id === contact.id ? persistedContact : currentContact
          )));
          if (!initialTrustedContactIdsRef.current) {
            initialTrustedContactIdsRef.current = new Set();
          }
          initialTrustedContactIdsRef.current.add(persisted.id);
        }
        const retainedIds = new Set(persistedTrustedContacts.flatMap((contact) => (
          contact.persistedId ? [contact.persistedId] : []
        )));
        for (const relationId of initialTrustedContactIdsRef.current ?? []) {
          if (!retainedIds.has(relationId)) {
            await deletePatientRelation(patientId, relationId);
          }
        }
        window.dispatchEvent(new CustomEvent(PATIENT_RELATIONS_UPDATED_EVENT, {
          detail: { patientId },
        }));
        toast.success(dictionary.common_active);
        onOpenChange(false);
        onSaved();
      } catch (error) {
        const message = error instanceof Error ? error.message : dictionary.common_failed_update;
        setSaveError(message);
        onError(message);
      } finally {
        setBusy(false);
      }
    },
    [
      busy,
      dirty,
      trustedContactsLoading,
      dictionary,
      form,
      lang,
      onError,
      onOpenChange,
      onSaved,
      patientId,
      trustedContacts,
    ],
  );

  return (
    <PatientSheetScaffold
      icon={UserRoundPen}
      presentation="dialog"
      requireChanges
      dirty={dirty}
      open={open}
      onOpenChange={onOpenChange}
      width="detail-wide"
      onSubmit={handleSubmit}
      noValidate
      title={dictionary.patient_profile_editor_edit_patient_profile}
      description={detail ? (
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span className="font-medium text-foreground">{detail.first_name} {detail.last_name}</span>
          <span className="font-mono text-xs">{detail.patient_id}</span>
        </span>
      ) : undefined}
      headerClassName="border-b border-border"
      footerError={saveError ? <div className="max-h-24 overflow-y-auto break-words">{saveError}</div> : undefined}
      footer={
        form ? (
          <>
            <Button
              type="button"
              variant="outline"
              className="h-9 rounded-lg"
              onClick={() => onOpenChange(false)}
            >
              {dictionary.patient_profile_editor_cancel}
            </Button>
            <Button
              type="submit"
              className="h-9 rounded-lg gap-1.5 px-3.5"
              disabled={busy || trustedContactsLoading || !dirty}
            >
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : <Save className="size-4" />}
              {dictionary.patient_profile_editor_save_patient}
            </Button>
          </>
        ) : undefined
      }
    >
      {form ? (
        <fieldset disabled={busy} className="min-w-0">
          <PatientProfileEditorFormSections
            dictionary={dictionary}
            lang={lang}
            form={form}
            fieldErrors={fieldErrors}
            trustedContacts={trustedContacts}
            trustedContactsLoading={trustedContactsLoading}
            statusLabel={statusLabel}
            updateField={updateField}
            updateContacts={updateContacts}
            updateTrustedContacts={setTrustedContacts}
            updateLegalStatusField={updateLegalStatusField}
            complianceNote={detail ? complianceRevocationNote(detail.legal_status) : null}
            idDocumentType={detail?.id_document_type}
            identityScans={identityScans}
            onUploadIdentityScans={patientId ? handleUploadIdentityScans : undefined}
            uploadingIdentityScan={uploadingIdentityScan}
            identityScanUploadError={identityScanUploadError}
          />
        </fieldset>
      ) : null}
    </PatientSheetScaffold>
  );
}

export const MemoizedPatientProfileEditorSheet = memo(PatientProfileEditorSheet);
