import type { Dispatch, FormEvent, MutableRefObject, SetStateAction } from "react";

import { knownNoMailEmailError } from "@/components/email-domain-warning";
import { toast } from "@/components/ui/toast";
import { appDateKey } from "@/lib/app-time-zone";
import { isValidEmailAddress } from "@/lib/contact-validation";
import type { Lang } from "@/lib/i18n";
import { personPhoneAcceptable } from "@/lib/person-fields";
import { nameNeedsLatinSpelling } from "@/pages/patient-lead/name-transliteration";

import type { LeadCustody } from "../data/lead-portal-intake-api";
import {
  removeLeadRepresentativeData,
  removeLeadTrustedContact,
  updateLeadRepresentativeDetails,
  type RepresentativeDetails,
} from "../data/lead-representation-api";
import type { IdentityDocumentDataInput } from "../data/lead-risk-api";
import type { LeadGuardianCandidate } from "../data/leads-api";
import {
  EMPTY_REPRESENTATIVE_DETAILS,
  fillEmptyRepresentativeDetails,
  guardianCandidateDetails,
  representativeDetailsChanged,
  representativeDetailsErrors,
} from "./lead-representative-details";
import {
  changedRepresentativeDetails,
  duplicateTrustedContact,
  emailChangedOnSave,
  isLegalGuardianRelation,
  representativeMinorOnSave,
  type TrustedContactPayload,
} from "./lead-trusted-contacts";
import { autosaveSnapshotSignature, emptyTrustedContact, errorText } from "./lead-wizard-helpers";
import {
  EARLIEST_BIRTH_DATE,
  type AutosaveSnapshot,
  type Draft,
  type GuardianCandidatePrefill,
  type TrustedContactDraft,
  type Tx,
} from "./lead-wizard-types";
import { isMinor } from "./lead-wizard.model";
import { passportNameRuleText } from "./leads-model";
import { parentBillingRole, type ParentBillingRole } from "./parent-billing-role";
import type { useLeadPayerDeclaration } from "./use-lead-payer-declaration";
import type { useLeadStep1Portal } from "./use-lead-step1-portal";

export interface LeadWizardTrustedContactActionsContext {
  leadId: string | null;
  draft: Draft | null;
  lang: Lang;
  tx: Tx;
  step1Portal: ReturnType<typeof useLeadStep1Portal>;
  payer: ReturnType<typeof useLeadPayerDeclaration>;
  newLeadCustody: LeadCustody | "";
  guardianPatients: LeadGuardianCandidate[];
  trustedContactEditor: TrustedContactDraft | null;
  trustedContactEditorError: string;
  trustedContactEditorGuardian: boolean;
  trustedContactPendingDetails: RepresentativeDetails;
  trustedContactCandidatePrefill: GuardianCandidatePrefill | null;
  trustedContactBillingRole: ParentBillingRole | "";
  autosaveSnapshot: AutosaveSnapshot | null;
  trustedContactDetailsDraftRef: MutableRefObject<{
    contactId: string;
    draft: RepresentativeDetails;
    loaded: RepresentativeDetails;
  } | null>;
  pendingRepresentativeDetailsRef: MutableRefObject<Map<string, RepresentativeDetails>>;
  pendingRepresentativeDocumentsRef: MutableRefObject<Map<string, IdentityDocumentDataInput>>;
  pendingBillingRolesRef: MutableRefObject<Map<string, ParentBillingRole>>;
  trustedContactsBaseRef: MutableRefObject<TrustedContactPayload[]>;
  lastSentTrustedContactsRef: MutableRefObject<TrustedContactPayload[] | null>;
  currentAutosaveSignatureRef: MutableRefObject<string>;
  lastSavedAutosaveSignatureRef: MutableRefObject<string>;
  saveQueueRef: MutableRefObject<Promise<void>>;
  applyParentBillingRole: (contactId: string, role: ParentBillingRole) => Promise<void>;
  clearServerValidation: () => void;
  showWizardError: (nextError: unknown) => void;
  setBusy: Dispatch<SetStateAction<string | null>>;
  setDraft: Dispatch<SetStateAction<Draft | null>>;
  setError: Dispatch<SetStateAction<string>>;
  setGuardianSearch: Dispatch<SetStateAction<string>>;
  setGwgDataRemoval: Dispatch<SetStateAction<TrustedContactDraft | null>>;
  setPendingBillingRolesVersion: Dispatch<SetStateAction<number>>;
  setPendingRepresentativeCitizenships: Dispatch<SetStateAction<Map<string, readonly string[]>>>;
  setPendingRepresentativeDetailsVersion: Dispatch<SetStateAction<number>>;
  setRepresentationVersion: Dispatch<SetStateAction<number>>;
  setSelectedGuardianCandidate: Dispatch<SetStateAction<string>>;
  setServerContactError: Dispatch<SetStateAction<{ contactId: string; message: string } | null>>;
  setTrustedContactBillingRole: Dispatch<SetStateAction<ParentBillingRole | "">>;
  setTrustedContactBillingRoleError: Dispatch<SetStateAction<string>>;
  setTrustedContactBirthDateError: Dispatch<SetStateAction<string>>;
  setTrustedContactCandidatePrefill: Dispatch<SetStateAction<GuardianCandidatePrefill | null>>;
  setTrustedContactEditor: Dispatch<SetStateAction<TrustedContactDraft | null>>;
  setTrustedContactEditorError: Dispatch<SetStateAction<string>>;
  setTrustedContactEditorGuardian: Dispatch<SetStateAction<boolean>>;
  setTrustedContactEmailError: Dispatch<SetStateAction<string>>;
  setTrustedContactFromPeople: Dispatch<SetStateAction<boolean>>;
  setTrustedContactPendingDetails: Dispatch<SetStateAction<RepresentativeDetails>>;
  setTrustedContactPhoneError: Dispatch<SetStateAction<string>>;
  setTrustedContactRelationError: Dispatch<SetStateAction<string>>;
  setTrustedContactRemoval: Dispatch<SetStateAction<TrustedContactDraft | null>>;
  setTrustedContactsBase: Dispatch<SetStateAction<TrustedContactPayload[]>>;
}

export function useLeadWizardTrustedContactActions(ctx: LeadWizardTrustedContactActionsContext) {
  const {
    leadId,
    draft,
    lang,
    tx,
    step1Portal,
    payer,
    newLeadCustody,
    guardianPatients,
    trustedContactEditor,
    trustedContactEditorError,
    trustedContactEditorGuardian,
    trustedContactPendingDetails,
    trustedContactCandidatePrefill,
    trustedContactBillingRole,
    autosaveSnapshot,
    trustedContactDetailsDraftRef,
    pendingRepresentativeDetailsRef,
    pendingRepresentativeDocumentsRef,
    pendingBillingRolesRef,
    trustedContactsBaseRef,
    lastSentTrustedContactsRef,
    currentAutosaveSignatureRef,
    lastSavedAutosaveSignatureRef,
    saveQueueRef,
    applyParentBillingRole,
    clearServerValidation,
    showWizardError,
    setBusy,
    setDraft,
    setError,
    setGuardianSearch,
    setGwgDataRemoval,
    setPendingBillingRolesVersion,
    setPendingRepresentativeCitizenships,
    setPendingRepresentativeDetailsVersion,
    setRepresentationVersion,
    setSelectedGuardianCandidate,
    setServerContactError,
    setTrustedContactBillingRole,
    setTrustedContactBillingRoleError,
    setTrustedContactBirthDateError,
    setTrustedContactCandidatePrefill,
    setTrustedContactEditor,
    setTrustedContactEditorError,
    setTrustedContactEditorGuardian,
    setTrustedContactEmailError,
    setTrustedContactFromPeople,
    setTrustedContactPendingDetails,
    setTrustedContactPhoneError,
    setTrustedContactRelationError,
    setTrustedContactRemoval,
    setTrustedContactsBase,
  } = ctx;

  const openNewTrustedContact = (guardian = false) => {
    setTrustedContactEditorError("");
    setTrustedContactRelationError("");
    setTrustedContactEmailError("");
    setTrustedContactPhoneError("");
    setTrustedContactBirthDateError("");
    setGuardianSearch("");
    setTrustedContactEditorGuardian(guardian);
    setTrustedContactFromPeople(false);
    setTrustedContactPendingDetails(EMPTY_REPRESENTATIVE_DETAILS);
    setTrustedContactCandidatePrefill(null);
    setTrustedContactBillingRole("");
    setTrustedContactBillingRoleError("");
    setTrustedContactEditor(emptyTrustedContact());
  };

  const storedParentBillingRole = (contactId: string) => {
    const intake = step1Portal.intake && step1Portal.intake.lead_id === leadId ? step1Portal.intake : null;
    return parentBillingRole(
      contactId,
      intake ? intake.billing ?? null : undefined,
      payer.data ? payer.data.declaration ?? null : undefined,
      intake?.representation?.representatives.find((person) => person.id === contactId),
    );
  };
  const parentBillingRoleOfContact = (contactId: string) =>
    pendingBillingRolesRef.current.get(contactId) ?? storedParentBillingRole(contactId);

  const openTrustedContact = (contact: TrustedContactDraft, guardian = false) => {
    setTrustedContactEditorError("");
    setTrustedContactRelationError("");
    setTrustedContactEmailError("");
    setTrustedContactPhoneError("");
    setTrustedContactBirthDateError("");
    setGuardianSearch("");
    setTrustedContactEditorGuardian(guardian);
    setTrustedContactPendingDetails(pendingRepresentativeDetailsRef.current.get(contact.id) ?? EMPTY_REPRESENTATIVE_DETAILS);
    setTrustedContactCandidatePrefill(null);
    setTrustedContactBillingRole(guardian ? parentBillingRoleOfContact(contact.id) ?? "" : "");
    setTrustedContactBillingRoleError("");
    setTrustedContactEditor({ ...contact });
  };

  const representativeOnFile = (contactId: string) => Boolean(
    leadId
    && step1Portal.intake?.lead_id === leadId
    && step1Portal.intake.representation?.representatives.some((person) => person.id === contactId),
  );

  const closeTrustedContactEditor = () => {
    trustedContactDetailsDraftRef.current = null;
    setTrustedContactCandidatePrefill(null);
    setTrustedContactEditor(null);
    setTrustedContactEditorError("");
    setTrustedContactRelationError("");
    setTrustedContactEmailError("");
    setTrustedContactPhoneError("");
    setTrustedContactBirthDateError("");
  };

  const patchTrustedContactEditor = <K extends keyof TrustedContactDraft>(
    key: K,
    value: TrustedContactDraft[K],
  ) => {
    if (key === "name" && trustedContactEditorError) setTrustedContactEditorError("");
    if (key === "relation") setTrustedContactRelationError("");
    if (key === "email") setTrustedContactEmailError("");
    if (key === "phone" || key === "email") setTrustedContactPhoneError("");
    if (key === "birthDate") setTrustedContactBirthDateError("");
    setTrustedContactEditor((current) => current ? { ...current, [key]: value } : current);
  };

  const guardianCandidateLabel = (candidate: LeadGuardianCandidate) => [
    candidate.source === "lead"
      ? tx("Лид", "Lead")
      : candidate.source === "contact"
        ? tx("Представитель из другой заявки", "Vertreter aus einer anderen Anfrage")
        : candidate.display_id,
    [candidate.first_name, candidate.last_name].filter(Boolean).join(" "),
    candidate.email,
  ].filter(Boolean).join(" · ");

  const changeGuardianPatient = (candidateId: string) => {
    const selected = guardianPatients.find((patient) => `${patient.source}:${patient.id}` === candidateId);
    setSelectedGuardianCandidate(candidateId);
    const details = selected ? guardianCandidateDetails(selected) : null;
    const idDocument = (selected?.source === "patient" || selected?.source === "contact") && !selected.contact_hidden && (selected.id_document_number || selected.id_document_type)
      ? {
          type: selected.id_document_type ?? null,
          number: selected.id_document_number ?? null,
          validUntil: selected.id_valid_until ?? null,
          issuingAuthority: selected.id_issuing_authority ?? null,
          issuingCountry: selected.id_issuing_country ?? null,
          issuedOn: selected.id_issued_on ?? null,
        }
      : null;
    const previous = trustedContactCandidatePrefill?.values ?? null;
    if (details || previous) {
      setTrustedContactPendingDetails((current) => (
        fillEmptyRepresentativeDetails(current, details ?? EMPTY_REPRESENTATIVE_DETAILS, previous).details
      ));
    }
    setTrustedContactCandidatePrefill(selected && (details || idDocument || previous) ? {
      key: candidateId,
      values: details ?? EMPTY_REPRESENTATIVE_DETAILS,
      hasDetails: Boolean(details),
      source: selected.source,
      displayId: selected.display_id,
      document: idDocument,
    } : null);
    setTrustedContactEditor((current) => current ? {
      ...current,
      relatedPatientId: selected?.patient_record_id ?? "",
      relatedPatientLabel: selected ? guardianCandidateLabel(selected) : "",
      ...(selected ? {
        name: [selected.first_name, selected.last_name].filter(Boolean).join(" "),
      } : {}),
      ...(selected && !selected.contact_hidden ? {
        email: selected.email ?? "",
        phone: selected.phone ?? "",
        birthDate: selected.birth_date ?? "",
        address: selected.address ?? "",
      } : {}),
    } : current);
  };

  const saveTrustedContact = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!trustedContactEditor) return;
    const name = trustedContactEditor.name.trim();
    if (!name) {
      setTrustedContactEditorError(tx("Укажите имя контактного лица", "Name der Kontaktperson angeben"));
      return;
    }
    if (nameNeedsLatinSpelling(name)) {
      setTrustedContactEditorError(passportNameRuleText(tx));
      return;
    }
    const twin = duplicateTrustedContact({ ...trustedContactEditor, name }, draft?.trustedContacts ?? []);
    if (twin) {
      setTrustedContactEditorError(tx(
        `${twin.name} уже есть в списке — откройте эту запись вместо новой`,
        `${twin.name} ist bereits in der Liste — bitte diesen Eintrag öffnen statt einen neuen anzulegen`,
      ));
      return;
    }
    if (trustedContactEditorGuardian && !["mother", "father", "guardian"].includes(trustedContactEditor.relation)) {
      setTrustedContactRelationError(tx("Укажите, кто представляет ребёнка: мать, отец или опекун", "Bitte Mutter, Vater oder Vormund auswählen"));
      return;
    }
    const storedContact = trustedContactsBaseRef.current.find((contact) => contact.id === trustedContactEditor.id);
    if (trustedContactEditor.email.trim() && !isValidEmailAddress(trustedContactEditor.email)) {
      setTrustedContactEmailError(tx("Введите корректный адрес электронной почты", "Gültige E-Mail-Adresse eingeben"));
      return;
    }
    const trustedContactNoMail = emailChangedOnSave(trustedContactEditor.email, storedContact?.email)
      ? knownNoMailEmailError(trustedContactEditor.email, lang)
      : null;
    if (trustedContactNoMail) {
      setTrustedContactEmailError(trustedContactNoMail);
      return;
    }
    const contactPhone = trustedContactEditor.phone.trim();
    if (!personPhoneAcceptable(contactPhone, storedContact?.phone)) {
      setTrustedContactPhoneError(tx(
        "Введите корректный номер телефона: не менее 6 цифр, только цифры, +, пробелы, ( ) - / .",
        "Gültige Telefonnummer eingeben: mindestens 6 Ziffern, nur Ziffern, +, Leerzeichen, ( ) - / .",
      ));
      return;
    }
    if (trustedContactEditorGuardian && !contactPhone && !trustedContactEditor.email.trim()) {
      setTrustedContactPhoneError(tx("Укажите e-mail или телефон представителя", "E-Mail oder Telefonnummer der Vertretung angeben"));
      return;
    }
    const contactBirthDate = trustedContactEditor.birthDate;
    if (contactBirthDate && (contactBirthDate > appDateKey() || contactBirthDate < EARLIEST_BIRTH_DATE)) {
      setTrustedContactBirthDateError(tx(
        "Дата рождения не может быть в будущем или раньше 01.01.1900",
        "Das Geburtsdatum darf nicht in der Zukunft oder vor dem 01.01.1900 liegen",
      ));
      return;
    }
    if (representativeMinorOnSave(
      trustedContactEditor,
      storedContact ? { relation: storedContact.relation ?? "", birthDate: storedContact.birth_date ?? "" } : undefined,
      appDateKey(),
    )) {
      setTrustedContactBirthDateError(tx(
        "Родитель или представитель должен быть совершеннолетним (18+)",
        "Ein Elternteil oder eine Vertretung muss volljährig sein (18+)",
      ));
      return;
    }
    const knownCustody = leadId ? step1Portal.intake?.representation?.custody : newLeadCustody;
    if (
      draft
      && isMinor(draft.birthDate, new Date())
      && isLegalGuardianRelation(trustedContactEditor.relation)
      && !isLegalGuardianRelation(storedContact?.relation ?? "")
      && (!leadId || step1Portal.intake?.representation != null)
      && knownCustody !== "guardian"
    ) {
      setTrustedContactRelationError(tx(
        "Опекун возможен только при опеке по решению суда; для родителя выберите Мать или Отец",
        "Vormund ist nur bei gerichtlich angeordneter Vormundschaft möglich; für einen Elternteil Mutter oder Vater wählen",
      ));
      return;
    }
    const storedBillingRole = trustedContactEditorGuardian ? storedParentBillingRole(trustedContactEditor.id) : null;
    if (
      trustedContactBillingRole
      && (storedBillingRole === "recipient_and_payer" || storedBillingRole === "payer")
      && trustedContactBillingRole !== "recipient_and_payer"
      && trustedContactBillingRole !== "payer"
    ) {
      setTrustedContactBillingRoleError(tx(
        "Этот родитель сейчас плательщик. Сначала назначьте плательщиком другого родителя или третье лицо.",
        "Dieser Elternteil ist derzeit Zahler. Bitte zuerst den anderen Elternteil oder eine dritte Person als Zahler festlegen.",
      ));
      return;
    }

    const detailsDraft = leadId && trustedContactDetailsDraftRef.current?.contactId === trustedContactEditor.id
      ? trustedContactDetailsDraftRef.current
      : null;
    if (detailsDraft && Object.keys(representativeDetailsErrors(detailsDraft.draft, detailsDraft.loaded)).length > 0) {
      toast.error(tx(
        "Исправьте отмеченные поля в блоке «Адрес и данные для анкеты GwG»",
        "Bitte die markierten Felder unter „Anschrift und Angaben für den GwG-Bogen“ korrigieren",
      ));
      return;
    }
    const changedDetails = detailsDraft ? changedRepresentativeDetails(detailsDraft.draft, detailsDraft.loaded) : undefined;
    const normalizedContact: TrustedContactDraft = {
      ...trustedContactEditor,
      name,
      phone: trustedContactEditor.phone.trim(),
      email: trustedContactEditor.email.trim(),
      relation: trustedContactEditor.relation.trim(),
      address: trustedContactEditor.address.trim(),
      ...(changedDetails
        ? { representativeDetails: { ...trustedContactEditor.representativeDetails, ...changedDetails } }
        : {}),
    };
    if (leadId && detailsDraft) {
      const { draft: typed, loaded } = detailsDraft;
      const addressChanged = (["address_supplement", "street", "zip", "city", "country"] as const)
        .some((key) => (typed[key] ?? "").trim() !== (loaded[key] ?? "").trim());
      if (addressChanged) {
        const addressOnly: RepresentativeDetails = {
          ...loaded,
          address_supplement: typed.address_supplement ?? "",
          street: typed.street,
          zip: typed.zip,
          city: typed.city,
          country: typed.country,
        };
        try {
          const representation = await updateLeadRepresentativeDetails(leadId, trustedContactEditor.id, addressOnly, loaded);
          if (representation) step1Portal.applyRepresentation(representation);
        } catch (cause: unknown) {
          setServerContactError({ contactId: trustedContactEditor.id, message: errorText(cause, tx) });
        }
      }
    }
    if (trustedContactEditorGuardian && !representativeOnFile(normalizedContact.id)) {
      if (representativeDetailsChanged(trustedContactPendingDetails, EMPTY_REPRESENTATIVE_DETAILS)) {
        pendingRepresentativeDetailsRef.current.set(normalizedContact.id, trustedContactPendingDetails);
      } else {
        pendingRepresentativeDetailsRef.current.delete(normalizedContact.id);
      }
      setPendingRepresentativeCitizenships(new Map(
        Array.from(pendingRepresentativeDetailsRef.current.entries(), ([id, details]) => [id, details.citizenships]),
      ));
      setPendingRepresentativeDetailsVersion((version) => version + 1);
    }
    const pickedDocument = trustedContactCandidatePrefill?.source === "contact"
      ? trustedContactCandidatePrefill.document
      : null;
    if (trustedContactEditorGuardian && pickedDocument && !representativeOnFile(normalizedContact.id)) {
      pendingRepresentativeDocumentsRef.current.set(normalizedContact.id, {
        id_document_type: pickedDocument.type,
        id_document_number: pickedDocument.number,
        id_issuing_authority: pickedDocument.issuingAuthority ?? null,
        id_issuing_country: pickedDocument.issuingCountry ?? null,
        id_issued_on: pickedDocument.issuedOn ?? null,
        id_valid_until: pickedDocument.validUntil,
        id_document_unreadable: false,
      });
      setPendingBillingRolesVersion((version) => version + 1);
    }
    if (
      trustedContactEditorGuardian
      && leadId
      && trustedContactBillingRole
      && trustedContactBillingRole !== storedParentBillingRole(normalizedContact.id)
    ) {
      if (representativeOnFile(normalizedContact.id)) {
        pendingBillingRolesRef.current.delete(normalizedContact.id);
        void applyParentBillingRole(normalizedContact.id, trustedContactBillingRole);
      } else {
        pendingBillingRolesRef.current.set(normalizedContact.id, trustedContactBillingRole);
        setPendingBillingRolesVersion((version) => version + 1);
      }
    }
    setError("");
    clearServerValidation();
    setServerContactError((current) => current?.contactId === normalizedContact.id ? null : current);
    setDraft((current) => {
      if (!current) return current;
      const exists = current.trustedContacts.some((contact) => contact.id === normalizedContact.id);
      return {
        ...current,
        trustedContacts: exists
          ? current.trustedContacts.map((contact) => (
              contact.id === normalizedContact.id ? normalizedContact : contact
            ))
          : [...current.trustedContacts, normalizedContact],
      };
    });
    closeTrustedContactEditor();
  };

  const removeTrustedContact = async (contact: TrustedContactDraft) => {
    setBusy(`remove-contact-${contact.id}`);
    setError("");
    clearServerValidation();
    try {
      const run = async () => {
        const stored = lastSentTrustedContactsRef.current ?? trustedContactsBaseRef.current;
        if (leadId && stored.some((item) => item.id === contact.id)) {
          step1Portal.applyRepresentation(await removeLeadTrustedContact(leadId, contact.id));
        }
        const remaining = (autosaveSnapshot?.draft.trustedContacts ?? [])
          .filter((item) => item.id !== contact.id);
        const baseline = stored.filter((item) => item.id !== contact.id);
        trustedContactsBaseRef.current = baseline;
        lastSentTrustedContactsRef.current = baseline;
        setTrustedContactsBase(baseline);
        if (autosaveSnapshot) {
          const signature = autosaveSnapshotSignature({
            ...autosaveSnapshot,
            draft: { ...autosaveSnapshot.draft, trustedContacts: remaining },
          });
          currentAutosaveSignatureRef.current = signature;
          if (leadId && lastSavedAutosaveSignatureRef.current === autosaveSnapshotSignature(autosaveSnapshot)) {
            lastSavedAutosaveSignatureRef.current = signature;
          }
        }
        setDraft((current) => current ? {
          ...current,
          trustedContacts: current.trustedContacts.filter((item) => item.id !== contact.id),
        } : current);
        setRepresentationVersion((version) => version + 1);
        setTrustedContactRemoval(null);
        toast.success(tx(`Контакт «${contact.name}» удалён из обращения`, `Kontakt „${contact.name}“ aus der Anfrage entfernt`));
      };
      const queued = saveQueueRef.current.then(run, run);
      saveQueueRef.current = queued.then(() => undefined, () => undefined);
      await queued;
    } catch (nextError) {
      setTrustedContactRemoval(null);
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  };

  const removeRepresentativeGwgData = async (contact: TrustedContactDraft) => {
    if (!leadId) return;
    setBusy(`remove-gwg-data-${contact.id}`);
    setError("");
    try {
      step1Portal.applyRepresentation(await removeLeadRepresentativeData(leadId, contact.id));
      setRepresentationVersion((version) => version + 1);
      setGwgDataRemoval(null);
      toast.success(tx(`Данные GwG у контакта «${contact.name}» удалены`, `GwG-Angaben von „${contact.name}“ entfernt`));
    } catch (nextError) {
      setGwgDataRemoval(null);
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  };

  return {
    openNewTrustedContact,
    storedParentBillingRole,
    parentBillingRoleOfContact,
    openTrustedContact,
    representativeOnFile,
    closeTrustedContactEditor,
    patchTrustedContactEditor,
    guardianCandidateLabel,
    changeGuardianPatient,
    saveTrustedContact,
    removeTrustedContact,
    removeRepresentativeGwgData,
  };
}

export { useLeadWizardTrustedContactActions as createLeadWizardTrustedContactActions };
