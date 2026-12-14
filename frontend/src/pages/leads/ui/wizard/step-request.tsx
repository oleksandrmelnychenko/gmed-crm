import { Suspense, lazy } from "react";
import {
  CalendarDays,
  ConciergeBell,
  FolderHeart,
  LoaderCircle,
  MessageSquareText,
  Upload,
  X,
} from "lucide-react";

import {
  Banner,
  CountBadge,
  checkboxClass,
  inputClass,
  selectClass,
  textareaClass,
  tokens,
} from "@/components/ui-shell";
import { buttonVariants } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import type { LeadDetail } from "@/lib/api/types";
import { appDateKey } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { DocumentItem } from "@/pages/documents/model/types";
import { germanDateLabel } from "@/pages/orders/model/order-service-presentation";
import { LEAD_UPLOAD_ACCEPT } from "@/pages/patient-lead/lead-request-model";
import { ServiceInfo } from "@/pages/patient-lead/lead-request-services-step";
import { servicesText } from "@/pages/patient-lead/lead-request-services-text";
import type { AllDoctorOption } from "@/pages/patients/data/patient-clinical";
import type { ProviderSummary, SpecializationItem } from "@/pages/providers/model/types";

import type { LeadPortalIntake } from "../../data/lead-portal-intake-api";
import { downloadLeadAttachment, type LeadAttachmentImportRefusal } from "../../data/leads-api";
import { patientDataPendingFields } from "../../model/lead-portal-intake";
import { specializationValue } from "../../model/lead-wizard-commercial-helpers";
import { saveBlobAs, serviceNeedLabel, yesNoValue } from "../../model/lead-wizard-helpers";
import {
  EARLIEST_BIRTH_DATE,
  MEDICAL_ANAMNESE_ID,
  ORDER_DATE_FROM_ID,
  SERVICES_INTERNAL_NOTE_ID,
  SERVICE_CONCERN_ID,
  SERVICE_NOTES_ID,
  SERVICE_SPECIALTIES_ID,
  WIZARD_DOCUMENT_SECTION_CLASS,
  type Draft,
  type LeadClinicalDraftSection,
  type MasterFieldKey,
  type StepId,
  type Tx,
  type ValidationIssue,
} from "../../model/lead-wizard-types";
import {
  LEAD_WIZARD_SERVICE_OPTIONS,
  normalizeLeadServiceValue,
  useLeadLabels,
} from "../../model/leads-model";
import type { PreviousRequest } from "../../model/use-previous-requests";
import { LeadAttachmentImportNotice } from "../lead-attachment-import-notice";
import { ClientFormEditButton } from "../lead-client-form-dialog";
import { LeadPatientConcern } from "../lead-patient-concern";
import { LeadQuestionnaireFacts } from "../lead-questionnaire-facts";
import { PatientDataPendingNotice, portalUploadsTitle } from "../lead-wizard-portal-intake";
import { ClientVisibleNote, ServicesInternalNoteField } from "../lead-wizard-visibility";
import { PreviousRequestsPanel } from "../previous-requests-panel";
import { WizardCollapsibleCard } from "./wizard-collapsible-card";
import { WizardDocumentRows } from "./wizard-document-rows";
import { Field, Section } from "./wizard-form-controls";

const LeadMedicalIntakeForm = lazy(() =>
  import("../lead-medical-intake-form").then((module) => ({
    default: module.LeadMedicalIntakeForm,
  })),
);

export type StepRequestProps = {
  lead: LeadDetail;
  leadId: string | null;
  draft: Draft;
  step: StepId;
  tx: Tx;
  busy: string | null;
  isBusy: boolean;
  isQuestionnaireLead: boolean;
  clinicalLoadFailed: boolean;
  clinicalAccessDenied: boolean;
  waitingForPatientData: boolean;
  medicalLookupsLoading: boolean;
  commercialLookupsLoading: boolean;
  specialties: SpecializationItem[];
  selectedSpecializationItems: SpecializationItem[];
  clinicalProviders: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  previousRequests: PreviousRequest[];
  portalIntake: LeadPortalIntake | null;
  portalMode: "staff" | "patient";
  refusedAttachments: LeadAttachmentImportRefusal[];
  hasMedicalRecords: boolean;
  medicalDocuments: DocumentItem[];
  nonMedicalPatientUploads: DocumentItem[];
  serviceOptionValues: readonly string[];
  birthDateError: string | undefined;
  orderFieldError: (key: string) => string | undefined;
  specialtyLabel: (value: string) => string;
  onPatch: <K extends keyof Draft>(key: K, value: Draft[K]) => void;
  onRemoveSpecialization: (value: string) => void;
  onOpenStep1: () => void;
  onTouchMasterField: (field: MasterFieldKey) => void;
  onSaveDraft: (nextDraft: Draft) => void;
  onSetBirthDateEntryError: (error: string | null) => void;
  onSaveClinicalDraftChange: <S extends LeadClinicalDraftSection>(section: S, nextDraft: Draft) => Promise<NonNullable<Draft[S]>>;
  onSetHasMedicalRecords: (checked: boolean) => void;
  onUploadMedical: (files: File[]) => void;
  onOpenDocument: (document: DocumentItem) => void;
  onDownloadDocument: (document: DocumentItem) => void;
  onDeleteDocument: (document: DocumentItem) => void;
  onRefreshDocuments: () => void;
  onOpenValidationIssue: (issue: ValidationIssue) => void;
  onToggleServiceNeed: (value: string, checked: boolean) => void;
  onPatchServiceComment: (value: string, comment: string) => void;
  onShowError: (error: unknown) => void;
};

export function StepRequest({
  lead,
  leadId,
  draft,
  tx,
  busy,
  isBusy,
  isQuestionnaireLead,
  clinicalLoadFailed,
  clinicalAccessDenied,
  waitingForPatientData,
  medicalLookupsLoading,
  commercialLookupsLoading,
  specialties,
  selectedSpecializationItems,
  clinicalProviders,
  allDoctors,
  previousRequests,
  portalIntake,
  portalMode,
  refusedAttachments,
  hasMedicalRecords,
  medicalDocuments,
  nonMedicalPatientUploads,
  serviceOptionValues,
  birthDateError,
  orderFieldError,
  specialtyLabel,
  onPatch,
  onRemoveSpecialization,
  onOpenStep1,
  onTouchMasterField,
  onSaveDraft,
  onSetBirthDateEntryError,
  onSaveClinicalDraftChange,
  onSetHasMedicalRecords,
  onUploadMedical,
  onOpenDocument,
  onDownloadDocument,
  onDeleteDocument,
  onRefreshDocuments,
  onOpenValidationIssue,
  onToggleServiceNeed,
  onPatchServiceComment,
  onShowError,
}: StepRequestProps) {
  const { lang, t } = useLang();
  const {
    knownLeadProgramServiceLabel,
    leadLocationDetailedLabel,
    leadLocationLabel,
    leadPreferredLocationLabel,
    leadProgramServiceLabel,
    leadVisitTimingLabel,
  } = useLeadLabels();
  const serviceWording = servicesText(lang === "de" ? "de" : "ru");
  const clientVisibleNote = <ClientVisibleNote tx={tx} />;
  const selectedServiceNeeds = new Set(draft.serviceNeeds);

  return (
    <section className="min-w-0 space-y-2.5">
      {clinicalLoadFailed ? (
        <Banner tone="error" data-testid="lead-wizard-clinical-load-failed">
          {tx(
            "Медицинская карта пациента не загрузилась: изменения в ней сейчас не сохраняются. Нажмите «Обновить» вверху окна.",
            "Die Patientenakte wurde nicht geladen: Änderungen daran werden gerade nicht gespeichert. Klicken Sie oben auf „Aktualisieren“.",
          )}
        </Banner>
      ) : null}
      <Section icon={MessageSquareText} title={tx("Обращение и специализация", "Anliegen & Fachrichtung")}>
        <div className="wizard-form-grid grid gap-x-3 gap-y-2 md:grid-cols-2">
          <Field
            label={tx("Специализации", "Fachrichtungen")}
            required
            error={orderFieldError("specialties")}
            errorId={`${SERVICE_SPECIALTIES_ID}-error`}
          >
            <NativeComboboxSelect
              id={SERVICE_SPECIALTIES_ID}
              aria-label={tx("Добавить специализацию", "Fachrichtung hinzufügen")}
              aria-invalid={Boolean(orderFieldError("specialties"))}
              aria-describedby={orderFieldError("specialties") ? `${SERVICE_SPECIALTIES_ID}-error` : undefined}
              name="specialty"
              value=""
              selectedValues={selectedSpecializationItems.map((item) => item.id)}
              showValueIndicator={false}
              hidePlaceholderOption
              selectedLabel={
                draft.specialties.length > 0
                  ? `${tx("Выбрано", "Ausgewählt")}: ${draft.specialties.map((value) => specialtyLabel(value)).join(", ")}`
                  : undefined
              }
              title={draft.specialties.map((value) => specialtyLabel(value)).join(", ") || undefined}
              onChange={(event) => {
                const selected = specialties.find((item) => item.id === event.target.value);
                if (!selected) return;
                const value = specializationValue(selected);
                if (draft.specialties.includes(value)) onRemoveSpecialization(value);
                else onPatch("specialties", [...draft.specialties, value]);
              }}
              className={cn(selectClass, orderFieldError("specialties") && "border-destructive")}
            >
              <option value="">{tx("Добавить специализацию", "Fachrichtung hinzufügen")}</option>
              {specialties.map((item) => (
                <option key={item.id} value={item.id}>
                  {lang === "de" ? item.name_de || item.name_en : item.name_ru || item.name_de || item.name_en}
                </option>
              ))}
            </NativeComboboxSelect>
            {draft.specialties.length > 0 ? (
              <div className="mt-2 flex flex-wrap gap-1.5" data-testid="lead-wizard-selected-specialties">
                {draft.specialties.map((value) => (
                  <span
                    key={value}
                    className="inline-flex items-center gap-1 rounded-full border border-border/70 bg-muted/50 px-2.5 py-0.5 text-xs font-medium text-foreground"
                  >
                    <span>{specialtyLabel(value)}</span>
                    <button
                      type="button"
                      className="rounded-full p-0.5 text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      aria-label={`${tx("Удалить специализацию", "Fachrichtung entfernen")}: ${specialtyLabel(value)}`}
                      onClick={() => onRemoveSpecialization(value)}
                    >
                      <X aria-hidden="true" className="size-3" />
                    </button>
                  </span>
                ))}
              </div>
            ) : null}
          </Field>
          <Field label={tx("Направивший врач", "Zuweisender Arzt")}>
            <Input className={inputClass} value={draft.referrer} onChange={(event) => onPatch("referrer", event.target.value)} />
          </Field>
        </div>
        <PreviousRequestsPanel
          requests={previousRequests}
          currentConcern={draft.concern}
          tx={tx}
          specialtyLabel={specialtyLabel}
          onUse={(concern) => onPatch("concern", concern)}
        />
        <LeadPatientConcern
          reason={portalIntake?.request_reason}
          documents={[]}
          currentConcern={draft.concern}
          onTransfer={(text) => onPatch("concern", text)}
          onOpen={onOpenDocument}
          onDownload={onDownloadDocument}
          tx={tx}
          disabled={isBusy}
        />
        <Field label={tx("Причина обращения", "Anliegen")}>
          <textarea
            id={SERVICE_CONCERN_ID}
            className={cn(textareaClass, "min-h-20 resize-y bg-card")}
            value={draft.concern}
            onChange={(event) => onPatch("concern", event.target.value)}
          />
        </Field>
      </Section>
      {medicalLookupsLoading || commercialLookupsLoading ? (
        <div
          role="status"
          className={cn("flex items-center gap-2 rounded-lg px-3 py-2 text-xs text-muted-foreground", tokens.surface.mutedCard)}
        >
          <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
          {tx("Загружаются справочники врачей, клиник и специализаций…", "Kataloge für Ärzte, Kliniken und Fachrichtungen werden geladen…")}
        </div>
      ) : null}
      <Suspense
        fallback={(
          <div role="status" className="flex items-center gap-2 py-8 text-sm text-muted-foreground">
            <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
            {tx("Загрузка медицинской формы…", "Medizinisches Formular wird geladen…")}
          </div>
        )}
      >
        {clinicalAccessDenied ? (
          <Banner tone="warning">
            {tx(
              "У вашей роли нет доступа к медицинской карте. Медицинскую часть заполняет уполномоченный сотрудник; остальные этапы обращения доступны.",
              "Ihre Rolle hat keinen Zugriff auf die Patientenakte. Den medizinischen Teil bearbeitet eine berechtigte Person; die übrigen Schritte bleiben verfügbar.",
            )}
          </Banner>
        ) : waitingForPatientData ? (
          <PatientDataPendingNotice
            onOpenStep1={onOpenStep1}
            tx={tx}
            missing={patientDataPendingFields(draft)}
            patientCanFill={portalMode === "patient"}
            disabled={isBusy}
            legalSex={draft.legalSex}
            onLegalSexChange={(value) => {
              onTouchMasterField("legalSex");
              onPatch("legalSex", value);
              onSaveDraft({ ...draft, legalSex: value });
            }}
            birthDate={draft.birthDate}
            onBirthDateChange={(value) => {
              onPatch("birthDate", value);
              onSaveDraft({ ...draft, birthDate: value });
            }}
            onBirthDateBlur={() => onTouchMasterField("birthDate")}
            onBirthDatePickerValidation={onSetBirthDateEntryError}
            birthDateError={birthDateError}
            birthDateMin={EARLIEST_BIRTH_DATE}
            birthDateMax={appDateKey()}
          />
        ) : (
          <LeadMedicalIntakeForm
            lead={lead}
            tx={tx}
            lang={lang}
            anamneseId={MEDICAL_ANAMNESE_ID}
            narrative={draft.narrative}
            diagnoses={draft.diagnoses}
            medications={draft.medications}
            allergies={draft.allergies}
            caves={draft.caves}
            providers={clinicalProviders}
            allDoctors={allDoctors}
            specializations={specialties}
            onNarrativeChange={(value) => onSaveClinicalDraftChange("narrative", {
              ...draft,
              narrative: value,
              anamnese: value.anamnese_aktuelle ?? "",
            })}
            onDiagnosesChange={(value) => onSaveClinicalDraftChange("diagnoses", { ...draft, diagnoses: value })}
            onMedicationsChange={(value) => onSaveClinicalDraftChange("medications", { ...draft, medications: value })}
            onAllergiesChange={(value) => onSaveClinicalDraftChange("allergies", { ...draft, allergies: value })}
            onCavesChange={(value) => onSaveClinicalDraftChange("caves", { ...draft, caves: value })}
          />
        )}
      </Suspense>
      <LeadAttachmentImportNotice
        refused={refusedAttachments}
        tx={tx}
        canDownload={Boolean(leadId) && lead.medical_fields_hidden !== true}
        onDownload={(file) => {
          if (!leadId) return;
          void downloadLeadAttachment(leadId, file.id)
            .then((blob) => saveBlobAs(blob, file.file_name))
            .catch(onShowError);
        }}
      />
      {leadId && !clinicalAccessDenied ? (
        <Section
          icon={FolderHeart}
          className={WIZARD_DOCUMENT_SECTION_CLASS}
          title={tx("Медицинские документы", "Medizinische Unterlagen")}
          accessory={hasMedicalRecords ? (
            <span className="inline-flex flex-wrap items-center justify-end gap-2">
              <span className="text-[11px] text-muted-foreground">
                {tx("PDF, JPG или PNG · до 25 МБ · можно выбрать несколько файлов", "PDF, JPG oder PNG · bis 25 MB · mehrere Dateien möglich")}
              </span>
              <input
                id="lead-file-medical"
                type="file"
                multiple
                className="peer sr-only"
                accept={LEAD_UPLOAD_ACCEPT}
                disabled={isBusy}
                onChange={(event) => {
                  const files = Array.from(event.currentTarget.files ?? []);
                  event.currentTarget.value = "";
                  onUploadMedical(files);
                }}
              />
              <label
                htmlFor="lead-file-medical"
                className={cn(
                  buttonVariants({ variant: medicalDocuments.length === 0 ? "default" : "outline", size: "sm" }),
                  "h-8 rounded-lg peer-focus-visible:ring-2 peer-focus-visible:ring-ring",
                  isBusy && "pointer-events-none opacity-50",
                )}
              >
                {busy === "upload-medical" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Upload aria-hidden="true" className="size-3.5" />}
                {busy === "upload-medical" ? tx("Загрузка…", "Wird hochgeladen…") : tx("Загрузить файлы", "Dateien hochladen")}
              </label>
            </span>
          ) : undefined}
        >
          <label className="flex items-center gap-2 text-sm text-foreground">
            <input
              type="checkbox"
              name="has_medical_records"
              className="size-4 rounded border-border accent-orange-500"
              checked={hasMedicalRecords}
              disabled={isBusy || medicalDocuments.length > 0}
              onChange={(event) => onSetHasMedicalRecords(event.target.checked)}
            />
            {tx("У клиента есть медицинские документы", "Der Kunde hat medizinische Unterlagen")}
          </label>
          {hasMedicalRecords ? (
            <WizardDocumentRows
              documents={medicalDocuments}
              selectable
              emptyLabel={tx("Файлы не загружены", "Keine Dateien hochgeladen")}
              lang={lang}
              busy={busy}
              disabled={isBusy}
              tx={tx}
              onOpen={onOpenDocument}
              onDownload={onDownloadDocument}
              onDelete={onDeleteDocument}
              onChanged={onRefreshDocuments}
            />
          ) : null}
          {nonMedicalPatientUploads.length > 0 ? (
            <div className="space-y-2 border-t border-border/50 pt-3">
              <p className="text-xs font-medium text-muted-foreground">
                {portalUploadsTitle(portalIntake?.uploads ?? [], nonMedicalPatientUploads.map((item) => item.id), tx)}
              </p>
              <WizardDocumentRows
                documents={nonMedicalPatientUploads}
                emptyLabel=""
                lang={lang}
                busy={busy}
                disabled={isBusy}
                tx={tx}
                onOpen={onOpenDocument}
                onDownload={onDownloadDocument}
                onDelete={onDeleteDocument}
                onChanged={onRefreshDocuments}
              />
            </div>
          ) : null}
        </Section>
      ) : nonMedicalPatientUploads.length > 0 ? (
        <Section icon={FolderHeart} className={WIZARD_DOCUMENT_SECTION_CLASS} title={portalUploadsTitle(portalIntake?.uploads ?? [], nonMedicalPatientUploads.map((item) => item.id), tx)}>
          <WizardDocumentRows
            documents={nonMedicalPatientUploads}
            emptyLabel=""
            lang={lang}
            busy={busy}
            disabled={isBusy}
            tx={tx}
            onOpen={onOpenDocument}
            onDownload={onDownloadDocument}
            onDelete={onDeleteDocument}
            onChanged={onRefreshDocuments}
          />
        </Section>
      ) : null}
      <Section
        icon={ConciergeBell}
        title={serviceWording.services}
        accessory={(
          <div className="flex items-center gap-2">
            <ClientFormEditButton section="services" />
            <CountBadge>{draft.serviceNeeds.length}</CountBadge>
          </div>
        )}
      >
        {(draft.programDateFrom || draft.programDateTo) ? (
          <div
            className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 bg-muted/35 px-3 py-2 text-xs"
            data-testid="lead-wizard-wished-period-hint"
          >
            <span className="inline-flex items-center gap-2 text-foreground">
              <CalendarDays aria-hidden="true" className="size-3.5 text-muted-foreground" />
              <span>
                <span className="text-muted-foreground">{serviceWording.period}:</span>{" "}
                <span className="font-mono font-medium">
                  {draft.programDateFrom ? germanDateLabel(draft.programDateFrom) : "—"}
                  {draft.programDateTo ? ` — ${germanDateLabel(draft.programDateTo)}` : ""}
                </span>
              </span>
            </span>
            <button
              type="button"
              className="text-xs font-medium text-[var(--brand)] underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              onClick={() => onOpenValidationIssue({
                key: "program-date-from",
                step: "order_docs",
                subtab: "services",
                message: "",
                fieldId: ORDER_DATE_FROM_ID,
              })}
            >
              {tx("Подтвердить период в заказе →", "Zeitraum im Auftrag bestätigen →")}
            </button>
          </div>
        ) : null}
        <div className="wizard-service-grid">
          {serviceOptionValues.map((value, index) => {
            const checked = selectedServiceNeeds.has(value);
            const known = (serviceWording.options as Record<string, string>)[value];
            const label = known ?? knownLeadProgramServiceLabel(value, t) ?? serviceNeedLabel(value, tx);
            const description = (serviceWording.descriptions as Record<string, string>)[value];
            const fieldKey = `${index}-${value.replace(/[^a-z0-9_-]/gi, "-")}`;
            const checkboxId = `lead-service-${fieldKey}`;
            const commentId = `lead-service-comment-${fieldKey}`;
            const commentLabel = tx("Комментарий к услуге", "Kommentar zur Leistung");
            return (
              <div
                key={value}
                className={cn(
                  "overflow-hidden rounded-lg border bg-card",
                  checked ? "border-primary/40" : "border-border/50",
                )}
              >
                <div className="flex items-start gap-1 pr-1">
                  <label
                    htmlFor={checkboxId}
                    className="flex min-h-10 min-w-0 flex-1 cursor-pointer items-center gap-2 px-2.5 py-1.5"
                  >
                    <input
                      id={checkboxId}
                      type="checkbox"
                      className={checkboxClass}
                      checked={checked}
                      onChange={(event) => onToggleServiceNeed(value, event.target.checked)}
                    />
                    <span className="min-w-0 break-words text-sm text-foreground">{label}</span>
                  </label>
                  {description ? (
                    <ServiceInfo title={label} text={description} more={serviceWording.more} close={serviceWording.close} />
                  ) : null}
                </div>
                {checked ? (
                  <div className="space-y-1 border-t border-border px-2.5 py-2">
                    <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                      <label
                        htmlFor={commentId}
                        className={cn(tokens.text.label, "block font-mono")}
                      >
                        {commentLabel}
                      </label>
                      {(LEAD_WIZARD_SERVICE_OPTIONS as readonly string[]).includes(normalizeLeadServiceValue(value)) ? (
                        <ClientVisibleNote tx={tx} className="ml-auto" />
                      ) : null}
                    </span>
                    <textarea
                      id={commentId}
                      aria-label={`${commentLabel}: ${label}`}
                      rows={2}
                      className={cn(textareaClass, "min-h-16 resize-y bg-card")}
                      value={draft.serviceComments[value] ?? ""}
                      onChange={(event) => onPatchServiceComment(value, event.target.value)}
                      placeholder={tx("Детали по этой услуге", "Details zu dieser Leistung")}
                    />
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
        <div className="wizard-form-grid grid items-start gap-3 lg:grid-cols-2">
          <Field label={serviceWording.notes} note={clientVisibleNote} htmlFor={SERVICE_NOTES_ID}>
            <textarea
              id={SERVICE_NOTES_ID}
              rows={3}
              className={cn(textareaClass, "min-h-20 resize-y bg-card")}
              value={draft.serviceNotes}
              onChange={(event) => onPatch("serviceNotes", event.target.value)}
            />
          </Field>
          <ServicesInternalNoteField
            id={SERVICES_INTERNAL_NOTE_ID}
            value={draft.servicesInternalNote}
            onChange={(value) => onPatch("servicesInternalNote", value)}
            tx={tx}
            labelClassName={cn(tokens.text.label, "font-mono")}
            textareaClassName={cn(textareaClass, "min-h-20 resize-y bg-card")}
          />
        </div>
      </Section>
      {isQuestionnaireLead ? (
        <WizardCollapsibleCard
          testId="lead-wizard-questionnaire-travel"
          title={tx("Данные опросника по поездке", "Reiseangaben aus dem Fragebogen")}
          summary={[
            lead.visit_timing ? leadVisitTimingLabel(lead.visit_timing, t) : null,
            lead.preferred_location ? leadPreferredLocationLabel(lead.preferred_location, t) : null,
          ].filter(Boolean).join(" · ")}
          defaultOpen={false}
        >
          <LeadQuestionnaireFacts
            items={[
              { label: tx("Нужен переводчик", "Dolmetscher benötigt"), value: yesNoValue(draft.serviceNeeds.includes("interpreter_support"), tx) },
              { label: tx("Может приехать", "Kann anreisen"), value: yesNoValue(lead.can_travel, tx) },
              { label: tx("Есть проездные документы", "Reisedokumente vorhanden"), value: yesNoValue(lead.has_travel_documents, tx) },
              { label: tx("Регион нахождения", "Aufenthaltsregion"), value: lead.location ? leadLocationLabel(lead.location, t) : tx("Не указано", "Nicht angegeben") },
              { label: tx("Детальная локация", "Detaillierter Standort"), value: lead.location_detailed ? leadLocationDetailedLabel(lead.location_detailed, t) : tx("Не указано", "Nicht angegeben") },
              { label: tx("Предпочитаемое место лечения", "Bevorzugter Behandlungsort"), value: lead.preferred_location ? leadPreferredLocationLabel(lead.preferred_location, t) : tx("Не указано", "Nicht angegeben") },
              { label: tx("Желаемый срок", "Gewünschter Zeitraum"), value: lead.visit_timing ? leadVisitTimingLabel(lead.visit_timing, t) : tx("Не указано", "Nicht angegeben") },
              { label: tx("Интерес к программе", "Interesse an einem Programm"), value: yesNoValue(lead.wants_membership, tx) },
              { label: tx("Выбранная программа", "Gewähltes Programm"), value: lead.selected_program ? leadProgramServiceLabel(lead.selected_program, t) : tx("Не указано", "Nicht angegeben") },
            ]}
          />
        </WizardCollapsibleCard>
      ) : null}
    </section>
  );
}
