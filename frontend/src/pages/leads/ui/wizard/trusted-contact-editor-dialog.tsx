import type { FormEvent, ReactNode } from "react";
import { ContactRound, FolderOpen, ListFilter } from "lucide-react";

import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { SheetFormFooter } from "@/components/admin-page-patterns";
import { EmailDomainWarning } from "@/components/email-domain-warning";
import { inputClass, selectClass } from "@/components/ui-shell";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { countryLabel } from "@/components/ui/country-select";
import { Dialog } from "@/components/ui/dialog";
import { InfoHint } from "@/components/ui/info-hint";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import {
  CONSENT_RECIPIENT_SCOPES,
  checkedScopeCodes,
  scopeOptionLabel,
  toggleScopeCode,
} from "@/lib/consent-recipient-scope";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { blankRecipient } from "@/pages/patient-lead/lead-trusted-persons-model";

import type { LeadCustody, LeadRepresentation, LeadRepresentative } from "../../data/lead-portal-intake-api";
import type { RepresentativeDetails } from "../../data/lead-representation-api";
import type { RepresentativeUploadKind } from "../../data/lead-risk-api";
import type { ContactEmailLoginOwner, LeadGuardianCandidate } from "../../data/leads-api";
import { idDocumentTypeLabel } from "../../model/lead-gwg-statements";
import { actsForLeadRelation } from "../../model/lead-staff-trusted-person";
import {
  TRUSTED_CONTACT_RELATIONS,
  contactEmailLoginWarning,
  guardianRelationOptionLabel,
  representativeCabinetAddress,
  trustedContactRelationLabel,
} from "../../model/lead-trusted-contacts";
import {
  EARLIEST_BIRTH_DATE,
  type Draft,
  type GuardianCandidatePrefill,
  type TrustedContactDraft,
  type Tx,
} from "../../model/lead-wizard-types";
import { isMinor } from "../../model/lead-wizard.model";
import {
  PARENT_BILLING_ROLES,
  isParentBillingRole,
  parentBillingRoleLabel,
  type ParentBillingRole,
} from "../../model/parent-billing-role";
import { LeadRepresentativeDetailsForm, PendingRepresentativeDetailsForm } from "../lead-representative-details";
import { LeadRepresentativeUploads } from "../lead-representative-uploads";
import { ReceivesInformationToggle, type StaffTrustedPersonTarget } from "../lead-staff-trusted-person-dialog";
import { Field, ToggleRow } from "./wizard-form-controls";

export type TrustedContactEditorDialogProps = {
  trustedContactEditor: TrustedContactDraft;
  editingTrustedContact: boolean;
  trustedContactEditorGuardian: boolean;
  trustedContactFromPeople: boolean;
  leadId: string | null;
  draft: Draft | null;
  lang: Lang;
  tx: Tx;
  isBusy: boolean;
  newLeadCustody: LeadCustody | "";
  portalRepresentation: LeadRepresentation | null;
  guardianPatients: LeadGuardianCandidate[];
  guardianPatientsError: string;
  guardianPatientsLoading: boolean;
  selectedGuardianCandidate: string;
  trustedContactEditorError: string;
  trustedContactEmailError: string;
  trustedContactPhoneError: string;
  trustedContactRelationError: string;
  trustedContactBirthDateError: string;
  trustedContactBillingRole: ParentBillingRole | "";
  trustedContactBillingRoleError: string;
  trustedContactLoginOwner: ContactEmailLoginOwner | null;
  trustedContactCandidatePrefill: GuardianCandidatePrefill | null;
  trustedContactPendingDetails: RepresentativeDetails;
  guardianCandidateLabel: (candidate: LeadGuardianCandidate) => string;
  representativeFileRows: (person: LeadRepresentative, kind: RepresentativeUploadKind) => ReactNode;
  onClose: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onPatchField: <K extends keyof TrustedContactDraft>(key: K, value: TrustedContactDraft[K]) => void;
  onChangeGuardianPatient: (value: string) => void;
  onGuardianSearchChange: (value: string) => void;
  onChangeBillingRole: (role: ParentBillingRole | "") => void;
  onClearBillingRoleError: () => void;
  onSwitchToStaffTrustedPerson: (target: StaffTrustedPersonTarget & { fromContact?: TrustedContactDraft }) => void;
  onPendingDetailsChange: (details: RepresentativeDetails) => void;
  onRepresentativeDetailsDraftChange: (contactId: string, details: RepresentativeDetails, loaded: RepresentativeDetails) => void;
  onAfterRepresentativeUpload: () => void;
};

export function TrustedContactEditorDialog({
  trustedContactEditor,
  editingTrustedContact,
  trustedContactEditorGuardian,
  trustedContactFromPeople,
  leadId,
  draft,
  lang,
  tx,
  isBusy,
  newLeadCustody,
  portalRepresentation,
  guardianPatients,
  guardianPatientsError,
  guardianPatientsLoading,
  selectedGuardianCandidate,
  trustedContactEditorError,
  trustedContactEmailError,
  trustedContactPhoneError,
  trustedContactRelationError,
  trustedContactBirthDateError,
  trustedContactBillingRole,
  trustedContactBillingRoleError,
  trustedContactLoginOwner,
  trustedContactCandidatePrefill,
  trustedContactPendingDetails,
  guardianCandidateLabel,
  representativeFileRows,
  onClose,
  onSubmit,
  onPatchField,
  onChangeGuardianPatient,
  onGuardianSearchChange,
  onChangeBillingRole,
  onClearBillingRoleError,
  onSwitchToStaffTrustedPerson,
  onPendingDetailsChange,
  onRepresentativeDetailsDraftChange,
  onAfterRepresentativeUpload,
}: TrustedContactEditorDialogProps) {
  const pickedLeadId = selectedGuardianCandidate.startsWith("lead:")
    ? selectedGuardianCandidate.slice("lead:".length)
    : null;
  const emailLoginWarning = trustedContactEmailError
    ? null
    : contactEmailLoginWarning(trustedContactLoginOwner, tx, pickedLeadId);

  const onFile = leadId && editingTrustedContact
    ? portalRepresentation?.representatives.find((item) => item.id === trustedContactEditor.id)
    : undefined;
  const cabinetAddress = onFile
    ? representativeCabinetAddress(onFile, (code) => countryLabel(code, lang))
    : null;
  const fromCabinet = Boolean(onFile && (onFile.has_login || onFile.contact_origin === "portal"));
  const showAddressField = Boolean(cabinetAddress) || (!onFile && !trustedContactEditorGuardian);

  const prefill = trustedContactCandidatePrefill;
  const prefillDocument = prefill?.document
    && (!onFile?.id_document_number || onFile.id_document_number === prefill.document.number)
    ? prefill.document
    : null;
  const prefillNote = prefill && (prefill.hasDetails || prefillDocument) ? (
    <div className="mb-3 space-y-1 text-[11.5px] leading-tight text-muted-foreground" role="status" data-testid="trusted-contact-candidate-prefill">
      {prefill.hasDetails ? (
        <p>
          {prefill.source === "patient"
            ? tx(`Данные из карточки пациента ${prefill.displayId ?? ""}`.trim(), `Daten aus der Patientenakte ${prefill.displayId ?? ""}`.trim())
            : tx("Данные из лида", "Daten aus dem Lead")}
          {tx(" — подставлены в пустые поля.", " – in leere Felder übernommen.")}
        </p>
      ) : null}
      {prefillDocument ? (
        <p data-testid="trusted-contact-candidate-document">
          {prefill.source === "contact"
            ? tx("Документ из другой заявки", "Ausweis aus einer anderen Anfrage")
            : tx("Документ из карточки пациента", "Ausweis aus der Patientenakte")}
          {": "}
          {[
            prefillDocument.type ? idDocumentTypeLabel(prefillDocument.type, tx) : null,
            prefillDocument.number ? `№ ${prefillDocument.number}` : null,
            prefillDocument.validUntil
              ? tx(`действителен до ${formatAppDate(prefillDocument.validUntil)}`, `gültig bis ${formatAppDate(prefillDocument.validUntil)}`)
              : null,
          ].filter(Boolean).join(" · ")}
          {tx(
            ". После сохранения он будет в данных документа представителя.",
            ". Nach dem Speichern steht er in den Ausweisdaten der Vertretung.",
          )}
        </p>
      ) : null}
    </div>
  ) : null;

  const childAddress = draft
    ? {
        address_supplement: draft.addressSupplement,
        street: draft.street,
        zip: draft.zip,
        city: draft.city,
        country: draft.country,
      }
    : undefined;

  return (
    <Dialog
      open
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <AdminDialogScaffold
        testId="trusted-contact-editor"
        maxWidthClassName="sm:max-w-[860px]"
        bodyClassName="trusted-contact-editor-body"
        onSubmit={onSubmit}
        noValidate
        title={trustedContactEditorGuardian
          ? (editingTrustedContact
              ? tx("Редактировать родителя или законного представителя", "Elternteil oder gesetzlichen Vertreter bearbeiten")
              : tx("Добавить родителя или законного представителя", "Elternteil oder gesetzlichen Vertreter hinzufügen"))
          : editingTrustedContact
            ? tx("Редактировать контакт или представителя", "Kontakt oder Vertretung bearbeiten")
            : tx("Добавить контакт или представителя", "Kontakt oder Vertretung hinzufügen")}
        footer={(
          <SheetFormFooter
            cancelLabel={tx("Отмена", "Abbrechen")}
            submitLabel={editingTrustedContact ? tx("Сохранить", "Speichern") : tx("Добавить", "Hinzufügen")}
            onCancel={onClose}
          />
        )}
      >
        {trustedContactFromPeople && !editingTrustedContact && !trustedContactEditorGuardian && leadId ? (
          <ReceivesInformationToggle
            tx={tx}
            checked={false}
            onChange={() => {
              const typed = trustedContactEditor;
              onClose();
              onSwitchToStaffTrustedPerson({
                kind: "add",
                draft: { ...blankRecipient(), name: typed.name, phone: typed.phone, birthDate: typed.birthDate },
              });
            }}
          />
        ) : null}
        <AdminFormSection icon={ContactRound} title={tx("Данные представителя", "Angaben zur Person")} className="trusted-contact-person-section">
          <div className="grid gap-x-3 gap-y-2 sm:grid-cols-2 [&>div]:min-w-0">
            <Field
              className="min-w-0"
              label={tx("Выбрать из пациентов или лидов", "Aus Patienten oder Leads auswählen")}
              htmlFor="trusted-contact-candidate"
            >
              <NativeComboboxSelect
                id="trusted-contact-candidate"
                value={selectedGuardianCandidate || (trustedContactEditor.relatedPatientId ? `patient:${trustedContactEditor.relatedPatientId}` : "")}
                className={selectClass}
                searchPlaceholder={tx("Найти по имени, e-mail или PID", "Nach Name, E-Mail oder PID suchen")}
                onSearchChange={onGuardianSearchChange}
                missingValueLabel={() => trustedContactEditor.relatedPatientLabel || trustedContactEditor.relatedPatientId}
                onChange={(event) => onChangeGuardianPatient(event.target.value)}
              >
                <option value="">{tx("Внести данные вручную", "Daten manuell eingeben")}</option>
                {guardianPatients.map((patient) => (
                  <option key={`${patient.source}:${patient.id}`} value={`${patient.source}:${patient.id}`} data-search-text={`${guardianCandidateLabel(patient)} ${patient.phone ?? ""}`}>
                    {guardianCandidateLabel(patient)}
                  </option>
                ))}
              </NativeComboboxSelect>
              {guardianPatientsError || guardianPatientsLoading ? (
                <p role="status" className={cn("text-xs", guardianPatientsError ? "text-destructive" : "text-muted-foreground")}>
                  {guardianPatientsError || tx("Загрузка представителей…", "Vertreter werden geladen…")}
                </p>
              ) : null}
            </Field>
            <Field
              required
              className="min-w-0"
              label={tx("Имя и фамилия", "Vor- und Nachname")}
              error={trustedContactEditorError || undefined}
              errorId="trusted-contact-name-error"
              htmlFor="trusted-contact-name"
            >
              <Input
                id="trusted-contact-name"
                name="name"
                autoComplete="off"
                className={inputClass}
                autoFocus
                required
                value={trustedContactEditor.name}
                aria-invalid={Boolean(trustedContactEditorError)}
                aria-describedby={trustedContactEditorError ? "trusted-contact-name-error" : undefined}
                onChange={(event) => onPatchField("name", event.target.value)}
              />
            </Field>
            <Field label="E-Mail" error={trustedContactEmailError || undefined} errorId="trusted-contact-email-error" htmlFor="trusted-contact-email">
              <Input
                id="trusted-contact-email"
                name="email"
                className={inputClass}
                type="email"
                value={trustedContactEditor.email}
                aria-invalid={Boolean(trustedContactEmailError)}
                aria-describedby={trustedContactEmailError ? "trusted-contact-email-error" : undefined}
                onChange={(event) => onPatchField("email", event.target.value)}
              />
              {trustedContactEmailError ? null : <EmailDomainWarning email={trustedContactEditor.email} lang={lang} />}
              {emailLoginWarning ? (
                <span
                  role="status"
                  data-testid="trusted-contact-email-login-warning"
                  className="mt-1 block text-xs font-normal leading-5 text-amber-800 dark:text-amber-200"
                >
                  {emailLoginWarning}
                </span>
              ) : null}
            </Field>
            <Field label={tx("Телефон", "Telefon")} error={trustedContactPhoneError || undefined} errorId="trusted-contact-phone-error" htmlFor="trusted-contact-phone">
              <Input
                id="trusted-contact-phone"
                name="phone"
                className={inputClass}
                type="tel"
                value={trustedContactEditor.phone}
                aria-invalid={Boolean(trustedContactPhoneError)}
                aria-describedby={trustedContactPhoneError ? "trusted-contact-phone-error" : undefined}
                onChange={(event) => onPatchField("phone", event.target.value)}
              />
            </Field>
            <Field
              className="min-w-0"
              label={trustedContactEditorGuardian ? tx("Кем приходится ребёнку", "Beziehung zum Kind") : tx("Кем приходится клиенту", "Beziehung zur Person")}
              required={trustedContactEditorGuardian}
              error={trustedContactRelationError || undefined}
              errorId="trusted-contact-relation-error"
              htmlFor="trusted-contact-relation"
              note={trustedContactEditorGuardian ? (
                <InfoHint label={tx("Как выбрать роль представителя", "Rolle der Vertretung wählen")}>
                  <span data-testid="trusted-contact-relation-hint">
                    {tx(
                      "Для родителя выберите «Мать» или «Отец» — и тогда, когда ребёнка воспитывает один родитель (это указывается в поле «Кто представляет ребёнка»). «Опекун» — только человек, назначенный судом вместо родителей.",
                      "Für einen Elternteil „Mutter“ oder „Vater“ wählen – auch wenn ein Elternteil allein sorgeberechtigt ist (das steht im Feld „Wer vertritt das Kind“). „Vormund“ nur für eine vom Gericht bestellte Person anstelle der Eltern.",
                    )}
                  </span>
                </InfoHint>
              ) : undefined}
            >
              <NativeComboboxSelect
                id="trusted-contact-relation"
                className={selectClass}
                value={trustedContactEditor.relation}
                aria-invalid={Boolean(trustedContactRelationError)}
                aria-describedby={trustedContactRelationError ? "trusted-contact-relation-error" : undefined}
                onChange={(event) => onPatchField("relation", event.target.value)}
              >
                <option value="">{tx("Выберите", "Auswählen")}</option>
                {trustedContactEditor.relation && !(TRUSTED_CONTACT_RELATIONS as readonly string[]).includes(trustedContactEditor.relation) ? (
                  <option value={trustedContactEditor.relation}>{trustedContactRelationLabel(trustedContactEditor.relation, tx)}</option>
                ) : null}
                {TRUSTED_CONTACT_RELATIONS.filter((relation) => (
                  (!trustedContactEditorGuardian
                    || relation === "mother"
                    || relation === "father"
                    || relation === "guardian"
                    || relation === trustedContactEditor.relation)
                  && (editingTrustedContact || actsForLeadRelation(relation) || relation === trustedContactEditor.relation)
                )).map((relation) => (
                  <option key={relation} value={relation}>
                    {guardianRelationOptionLabel(relation, tx, trustedContactEditorGuardian || isMinor(draft?.birthDate ?? "", new Date()))}
                  </option>
                ))}
              </NativeComboboxSelect>
              {trustedContactEditorGuardian
                && trustedContactEditor.relation === "guardian"
                && !(leadId
                  ? portalRepresentation?.custody_stated && portalRepresentation.custody === "guardian"
                  : newLeadCustody === "guardian") ? (
                <p role="status" className="mt-1.5 text-[11.5px] leading-tight text-amber-700 dark:text-amber-300" data-testid="trusted-contact-guardian-warning">
                  {tx(
                    "В поле «Кто представляет ребёнка» не указан опекун — в документах человек будет назван опекуном (Vormund). Если это мать или отец, выберите «Мать» или «Отец».",
                    "Im Feld „Wer vertritt das Kind“ ist kein Vormund angegeben – in den Unterlagen wird die Person als Vormund bezeichnet. Handelt es sich um Mutter oder Vater, bitte „Mutter“ oder „Vater“ wählen.",
                  )}
                </p>
              ) : null}
            </Field>
            {trustedContactEditorGuardian && leadId ? (
              <Field
                className="sm:col-span-2"
                label={tx("Роль в оплате заявки", "Rolle bei der Bezahlung")}
                error={trustedContactBillingRoleError || undefined}
                errorId="trusted-contact-billing-role-error"
                htmlFor="trusted-contact-billing-role"
              >
                <NativeComboboxSelect
                  id="trusted-contact-billing-role"
                  className={selectClass}
                  value={trustedContactBillingRole}
                  data-testid="trusted-contact-billing-role"
                  aria-invalid={Boolean(trustedContactBillingRoleError)}
                  aria-describedby={trustedContactBillingRoleError ? "trusted-contact-billing-role-error" : undefined}
                  onChange={(event) => {
                    onClearBillingRoleError();
                    onChangeBillingRole(isParentBillingRole(event.target.value) ? event.target.value : "");
                  }}
                >
                  <option value="">{tx("Не указано", "Nicht angegeben")}</option>
                  {PARENT_BILLING_ROLES.map((role) => (
                    <option key={role} value={role}>{parentBillingRoleLabel(role, tx)}</option>
                  ))}
                </NativeComboboxSelect>
              </Field>
            ) : null}
            <Field label={tx("Дата рождения", "Geburtsdatum")} error={trustedContactBirthDateError || undefined} errorId="trusted-contact-birth-date-error" htmlFor="trusted-contact-birth-date">
              <Input
                id="trusted-contact-birth-date"
                name="birthDate"
                className={inputClass}
                type="date"
                min={EARLIEST_BIRTH_DATE}
                max={appDateKey()}
                aria-invalid={Boolean(trustedContactBirthDateError)}
                aria-describedby={trustedContactBirthDateError ? "trusted-contact-birth-date-error" : undefined}
                value={trustedContactEditor.birthDate}
                onChange={(event) => onPatchField("birthDate", event.target.value)}
              />
            </Field>
            {showAddressField ? (
              <Field className="sm:col-span-2" label={tx("Адрес", "Adresse")} htmlFor="trusted-contact-address">
                <Input
                  id="trusted-contact-address"
                  name="address"
                  className={cn(inputClass, cabinetAddress && "bg-muted/40 text-muted-foreground")}
                  value={cabinetAddress ?? trustedContactEditor.address}
                  readOnly={Boolean(cabinetAddress)}
                  aria-describedby={cabinetAddress ? "trusted-contact-address-cabinet" : undefined}
                  onChange={(event) => onPatchField("address", event.target.value)}
                />
                {cabinetAddress ? (
                  <p id="trusted-contact-address-cabinet" className="mt-1.5 text-[11.5px] leading-tight text-muted-foreground" data-testid="trusted-contact-address-cabinet">
                    {fromCabinet
                      ? tx(
                          "Из кабинета. Исправить можно в блоке «Адрес и данные для анкеты GwG» ниже.",
                          "Aus dem Kundenkabinett. Korrigieren unten unter „Anschrift und Angaben für den GwG-Bogen“.",
                        )
                      : tx(
                          "Внесено сотрудниками GMED. Исправить можно в блоке «Адрес и данные для анкеты GwG» ниже.",
                          "Von GMED erfasst. Korrigieren unten unter „Anschrift und Angaben für den GwG-Bogen“.",
                        )}
                  </p>
                ) : null}
              </Field>
            ) : null}
          </div>
        </AdminFormSection>
        <AdminFormSection icon={ListFilter} title={tx("Объём информации", "Umfang der Auskunft")} className="trusted-contact-scope-section">
          <fieldset className="min-w-0" data-testid="trusted-contact-scope">
            <legend className="sr-only">
              {tx("Объём информации (для формы согласия)", "Umfang der Auskunft (für die Einverständniserklärung)")}
            </legend>
            <div className="grid gap-x-3 sm:grid-cols-2">
              {CONSENT_RECIPIENT_SCOPES.map((code) => (
                <ToggleRow
                  key={code}
                  id={`trusted-contact-scope-${code}`}
                  withDivider={false}
                  label={scopeOptionLabel(code, lang === "de" ? "de" : "ru")}
                  checked={checkedScopeCodes(trustedContactEditor.scopeCodes ?? []).includes(code)}
                  onChange={() => onPatchField("scopeCodes", toggleScopeCode(trustedContactEditor.scopeCodes ?? [], code))}
                />
              ))}
            </div>
          </fieldset>
        </AdminFormSection>
        <div className="trusted-contact-details-section">
          {!leadId || !onFile ? (
            trustedContactEditorGuardian ? (
              <div className="mt-4 border-t border-border/70 pt-3">
                {prefillNote}
                <PendingRepresentativeDetailsForm
                  value={trustedContactPendingDetails}
                  childAddress={childAddress}
                  tx={tx}
                  lang={lang}
                  disabled={isBusy}
                  onChange={onPendingDetailsChange}
                />
              </div>
            ) : null
          ) : (
            <>
              <div className="mt-4 border-t border-border/70 pt-3">
                {prefillNote}
                <LeadRepresentativeDetailsForm
                  person={onFile}
                  childAddress={childAddress}
                  tx={tx}
                  lang={lang}
                  disabled={isBusy}
                  prefill={prefill}
                  onDraftChange={(details, loaded) => {
                    onRepresentativeDetailsDraftChange(onFile.id, details, loaded);
                  }}
                />
              </div>
              <div className="mt-4 space-y-2 border-t border-border/70 pt-3" data-testid="trusted-contact-representative-uploads">
                <h4><SectionHeading icon={FolderOpen}>{tx("Документы представителя", "Unterlagen des Vertreters")}</SectionHeading></h4>
                <LeadRepresentativeUploads
                  leadId={leadId}
                  person={onFile}
                  custody={portalRepresentation?.custody}
                  tx={tx}
                  disabled={isBusy}
                  renderFiles={representativeFileRows}
                  onUploaded={onAfterRepresentativeUpload}
                />
              </div>
            </>
          )}
        </div>
      </AdminDialogScaffold>
    </Dialog>
  );
}
