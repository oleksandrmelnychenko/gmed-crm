import type { Dispatch, FormEvent, MutableRefObject, SetStateAction } from "react";

import type { LeadDetail } from "@/lib/api/types";
import {
  createDocumentPreviewObjectUrl,
  deleteStoredDocumentFile,
  downloadDocumentFile,
  fetchDocuments,
  generateDocument,
  markDocumentSigned,
  uploadDocument,
  type DocumentComplianceKind,
} from "@/pages/documents/data/document-api";
import { signatureGateErrorText } from "@/pages/documents/data/document-signature-api";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { OrderSummary } from "@/pages/orders/model/types";

import { updateLeadWizard } from "../data/leads-api";
import { gwgSheetBusyKey } from "../ui/lead-gwg-sheet-actions";
import { sortWizardDocumentsNewestFirst } from "../ui/lead-wizard-document-metadata";
import type { WizardDocumentRowErrorState } from "../ui/wizard-document-row-error";
import { takePreviewList } from "../ui/wizard/document-preview-list";
import {
  currentGwgSheet,
  gwgSheetRequest,
  isGwgPayerSheetIncomplete,
  type GwgSheetButton,
} from "./gwg-identification";
import { PAYER_SECTION_ID } from "./lead-payer";
import {
  gwgSheetSignatureNotice,
  representativeDocumentFocus,
  representativeDocumentSlot,
} from "./lead-risk-assessment";
import type { LEAD_SELF_DISCLOSURE_TEMPLATE } from "./lead-self-disclosure";
import {
  errorText,
  riskGateRefusal,
  wizardDocumentFilename,
  wizardDocumentPreviewKind,
} from "./lead-wizard-helpers";
import {
  AUTHORITY_JUMP,
  DELETE_REASON_MIN_CHARS,
  MAX_DOCUMENT_FILE_SIZE,
  PREVIEW_JUMP_PAYER,
  PREVIEW_JUMP_RISK,
  RISK_ASSESSMENT_SECTION_ID,
  type Draft,
  type StepId,
  type Tx,
  type ValidationContext,
  type ValidationIssue,
  type WizardDocumentKind,
  type WizardDocumentPreview,
} from "./lead-wizard-types";
import { isMinor } from "./lead-wizard.model";
import { leadErrorBlockingReasons } from "./leads-model";
import { uploadEach } from "./upload-each";
import type { useLeadStep1Portal } from "./use-lead-step1-portal";
import {
  isReplaceableFormVersion,
  leadConsentFormTemplate,
  shouldReloadDocumentsAfterGenerationError,
} from "./wizard-document-signing";

export interface LeadWizardDocumentActionsContext {
  leadId: string | null;
  lastPersistedLeadIdRef: MutableRefObject<string | null>;
  lead: LeadDetail | null;
  draft: Draft | null;
  order: OrderSummary | null;
  tx: Tx;
  goToPayerLabel: string;
  step1Portal: ReturnType<typeof useLeadStep1Portal>;
  wizardDocuments: Record<WizardDocumentKind, DocumentItem[]>;
  amlDocumentRiskTier: string;
  amlTriggeredCountries: string[];
  deleteDocument: DocumentItem | null;
  deleteReason: string;
  documentGenerationRef: MutableRefObject<boolean>;
  lastWizardErrorRef: MutableRefObject<string>;
  flushPayerAutosave: () => Promise<boolean>;
  save: (target?: StepId, trackBusy?: boolean, draftOverride?: Draft) => Promise<boolean>;
  refreshDocumentsState: () => Promise<void>;
  refreshLeadState: () => Promise<LeadDetail | null>;
  replaceDocumentPreview: (nextPreview: WizardDocumentPreview | null) => void;
  openValidationIssue: (issue: ValidationIssue) => void;
  openRepresentativeIdData: (representativeId: string, focus?: "identity" | "authority" | null) => void;
  showWizardError: (nextError: unknown) => void;
  setBusy: Dispatch<SetStateAction<string | null>>;
  setError: Dispatch<SetStateAction<string>>;
  setDocuments: Dispatch<SetStateAction<DocumentItem[]>>;
  setPreviewList: Dispatch<SetStateAction<readonly DocumentItem[] | null>>;
  setValidationContext: Dispatch<SetStateAction<ValidationContext | null>>;
  setDocumentPreviewError: Dispatch<SetStateAction<string>>;
  setDocumentPreviewJump: Dispatch<SetStateAction<string | null>>;
  setDocumentRowError: Dispatch<SetStateAction<WizardDocumentRowErrorState>>;
  setDeleteDocument: Dispatch<SetStateAction<DocumentItem | null>>;
  setDeleteReason: Dispatch<SetStateAction<string>>;
  setDeleteError: Dispatch<SetStateAction<string>>;
  setAmlSheetError: Dispatch<SetStateAction<string>>;
  setAmlSheetOpen: Dispatch<SetStateAction<boolean>>;
}

export function useLeadWizardDocumentActions(ctx: LeadWizardDocumentActionsContext) {
  const {
    leadId,
    lastPersistedLeadIdRef,
    lead,
    draft,
    order,
    tx,
    goToPayerLabel,
    step1Portal,
    wizardDocuments,
    amlDocumentRiskTier,
    amlTriggeredCountries,
    deleteDocument,
    deleteReason,
    documentGenerationRef,
    lastWizardErrorRef,
    flushPayerAutosave,
    save,
    refreshDocumentsState,
    refreshLeadState,
    replaceDocumentPreview,
    openValidationIssue,
    openRepresentativeIdData,
    showWizardError,
    setBusy,
    setError,
    setDocuments,
    setPreviewList,
    setValidationContext,
    setDocumentPreviewError,
    setDocumentPreviewJump,
    setDocumentRowError,
    setDeleteDocument,
    setDeleteReason,
    setDeleteError,
    setAmlSheetError,
    setAmlSheetOpen,
  } = ctx;

  async function upload(kind: "identity" | "medical", files: File[]) {
    if (!leadId || files.length === 0) return;
    setBusy("upload-" + kind);
    setError("");
    try {
      const result = await uploadEach(files, async (file) => {
        const form = new FormData();
        form.set("lead_id", leadId);
        form.set("file", file);
        if (kind === "identity") {
          form.set("auto_name", "Ausweisdokument");
          form.set("art", "identity");
          form.set("category", "identity");
        } else {
          form.set("auto_name", file.name);
          form.set("art", "medical_report");
          form.set("category", "medical_report");
          form.set("is_medical", "true");
        }
        await uploadDocument(form);
      }, MAX_DOCUMENT_FILE_SIZE);
      if (result.uploaded.length > 0) {
        if (kind === "medical" && lead?.has_medical_records !== "yes") {
          await updateLeadWizard(leadId, { has_medical_records: "yes" });
        }
        await refreshDocumentsState();
      }
      const firstFailure = result.failed[0];
      if (result.uploaded.length === 0 && result.tooLarge.length === 0 && result.failed.length === 1 && firstFailure) {
        showWizardError(firstFailure.error);
      } else if (result.tooLarge.length > 0 || result.failed.length > 0) {
        setError([
          ...result.tooLarge.map((file) => `${file.name}: ${tx("размер файла не должен превышать 25 МБ", "die Datei darf höchstens 25 MB groß sein")}`),
          ...result.failed.map(({ file, error }) => `${file.name}: ${errorText(error, tx)}`),
        ].join(" · "));
      }
    } catch (nextError) {
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  async function setHasMedicalRecords(value: boolean) {
    if (!leadId) return;
    setBusy("medical-records");
    setError("");
    try {
      await updateLeadWizard(leadId, { has_medical_records: value ? "yes" : "no" });
      await refreshLeadState();
    } catch (nextError) {
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  async function downloadDocument(document: DocumentItem, fromPreview = false) {
    setBusy(`download-${document.id}`);
    setError("");
    if (fromPreview) setDocumentPreviewError("");
    try {
      await downloadDocumentFile(
        document.id,
        wizardDocumentFilename(document),
      );
    } catch (nextError) {
      if (fromPreview) setDocumentPreviewError(errorText(nextError, tx));
      else showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  async function openOrDownloadDocument(
    document: DocumentItem,
    generatedNow = false,
    list: readonly DocumentItem[] | null = takePreviewList(),
  ) {
    const previewKind = wizardDocumentPreviewKind(document);
    const pageable = list?.filter((item) => wizardDocumentPreviewKind(item)) ?? [];
    setPreviewList(pageable.length > 1 && pageable.some((item) => item.id === document.id) ? pageable : null);
    if (!previewKind) {
      await downloadDocument(document);
      return;
    }

    setBusy(`preview-${document.id}`);
    setError("");
    try {
      const preview = await createDocumentPreviewObjectUrl(document.id);
      replaceDocumentPreview({
        ...preview,
        id: document.id,
        kind: previewKind,
        title: wizardDocumentFilename(document),
      });
    } catch {
      setValidationContext(null);
      setError(generatedNow
        ? tx(
            "Документ создан, но предпросмотр не открылся. Скачайте PDF из списка документов.",
            "Das Dokument wurde erstellt, die Vorschau konnte jedoch nicht geöffnet werden. Laden Sie die PDF-Datei aus der Dokumentenliste herunter.",
          )
        : tx(
            "Не удалось открыть предпросмотр. Скачайте PDF из списка документов.",
            "Die Vorschau konnte nicht geöffnet werden. Laden Sie die PDF-Datei aus der Dokumentenliste herunter.",
          ));
    } finally {
      setBusy(null);
    }
  }

  async function deleteWizardDocument() {
    if (!deleteDocument) return;
    const reason = deleteReason.trim();
    if (reason.length < DELETE_REASON_MIN_CHARS) {
      setDeleteError(tx(
        `Укажите причину удаления: минимум ${DELETE_REASON_MIN_CHARS} знаков`,
        `Löschgrund angeben: mindestens ${DELETE_REASON_MIN_CHARS} Zeichen`,
      ));
      return;
    }

    setBusy(`delete-${deleteDocument.id}`);
    setDeleteError("");
    try {
      await deleteStoredDocumentFile(deleteDocument.id, reason);
      setDeleteDocument(null);
      setDeleteReason("");
      await refreshDocumentsState();
    } catch (nextError) {
      setDeleteError(errorText(nextError, tx));
    } finally {
      setBusy(null);
    }
  }

  async function signDocument(id: string, kind: DocumentComplianceKind, fromPreview = false) {
    setBusy("sign-" + id);
    setError("");
    setDocumentRowError(null);
    if (fromPreview) setDocumentPreviewError("");
    try {
      await markDocumentSigned(id, kind);
      await refreshDocumentsState();
    } catch (nextError) {
      const gate = signatureGateErrorText(nextError, tx);
      const slot = representativeDocumentSlot(nextError);
      const focus = representativeDocumentFocus(nextError);
      const representativeId = slot
        ? step1Portal.intake?.representation?.representatives.find((person) => person.slot === slot)?.id ?? null
        : null;
      const payerSheet = isGwgPayerSheetIncomplete(nextError);
      if (fromPreview) {
        setDocumentPreviewError(gate ?? errorText(nextError, tx));
        setDocumentPreviewJump(riskGateRefusal(nextError)
          ? PREVIEW_JUMP_RISK
          : payerSheet ? PREVIEW_JUMP_PAYER : slot === "patient" ? "patient"
            : representativeId ? (focus === "authority" ? `${representativeId}${AUTHORITY_JUMP}` : representativeId) : null);
      } else if (gate || leadErrorBlockingReasons(nextError).length === 0) {
        setValidationContext(null);
        setDocumentRowError({
          documentId: id,
          text: gate ?? errorText(nextError, tx),
          action: riskGateRefusal(nextError)
            ? {
                label: tx("Перейти к оценке риска", "Zur Risikobewertung"),
                onClick: () => {
                  setDocumentRowError(null);
                  openValidationIssue({ key: "risk-assessment", step: "payer_compliance", message: "", fieldId: RISK_ASSESSMENT_SECTION_ID });
                },
              }
            : payerSheet
              ? {
                  label: goToPayerLabel,
                  onClick: () => {
                    setDocumentRowError(null);
                    openValidationIssue({ key: "payer-declaration", step: "payer_compliance", message: "", fieldId: PAYER_SECTION_ID });
                  },
                }
            : representativeId || slot === "patient"
              ? {
                  label: focus === "authority" && representativeId
                    ? tx("Загрузить подтверждение полномочий", "Vertretungsnachweis hochladen")
                    : tx("Перейти к данным документа", "Zu den Ausweisdaten"),
                  onClick: () => {
                    setDocumentRowError(null);
                    openRepresentativeIdData(representativeId ?? "patient", representativeId ? focus : null);
                  },
                }
              : null,
        });
      } else showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  async function generateGwgIdentificationSheet({ subject }: GwgSheetButton) {
    if (!draft) return;
    setBusy(gwgSheetBusyKey(subject));
    setError("");
    try {
      if (!(await save("order_docs", false))) return;
      const targetLeadId = leadId ?? lastPersistedLeadIdRef.current;
      if (!targetLeadId) return;
      const generated = await generateDocument(
        gwgSheetRequest({
          leadId: targetLeadId,
          subject,
          orderId: order?.id,
          orderNumber: order?.order_number,
          replaceDocument: currentGwgSheet(wizardDocuments.gwg_identification, subject),
        }),
      );
      const nextDocuments = await fetchDocuments(`/documents?lead_id=${encodeURIComponent(targetLeadId)}&include_archived_versions=true`);
      setDocuments(nextDocuments);
      const generatedDocument = nextDocuments.find((document) => document.id === generated.id);
      if (generatedDocument) await openOrDownloadDocument(generatedDocument, true);
      const notice = gwgSheetSignatureNotice(generated.signature_details, tx);
      if (notice) setError(notice);
    } catch (nextError) {
      showWizardError(nextError);
    } finally {
      setBusy(null);
    }
  }

  async function generateLeadComplianceDocument(
    templateId:
      | "confidentiality_release"
      | "privacy_information"
      | "privacy_consents"
      | "enhanced_due_diligence"
      | typeof LEAD_SELF_DISCLOSURE_TEMPLATE,
  ): Promise<boolean> {
    if (!draft) return false;
    if (documentGenerationRef.current) {
      lastWizardErrorRef.current = tx("Документ уже создаётся — дождитесь окончания", "Das Dokument wird bereits erstellt – bitte warten");
      return false;
    }
    documentGenerationRef.current = true;
    setBusy(`generate-${templateId}`);
    setError("");
    try {
      if (templateId === "enhanced_due_diligence" && !(await flushPayerAutosave())) return false;
      if (!(await save(templateId === "enhanced_due_diligence" ? "payer_compliance" : "order_docs", false))) {
        return false;
      }
      const targetLeadId = leadId ?? lastPersistedLeadIdRef.current;
      if (!targetLeadId) return false;
      const generatedTemplateId = templateId === "privacy_consents"
        ? leadConsentFormTemplate(
          isMinor(draft.birthDate, new Date()),
          step1Portal.intake?.representation?.custody,
        )
        : templateId;
      const replaced = sortWizardDocumentsNewestFirst(
        wizardDocuments[templateId].filter((document) => (
          document.lead_id === targetLeadId && isReplaceableFormVersion(document, generatedTemplateId)
        )),
      ).find((document) => document.is_latest_version);
      const patientSignsSelf = !isMinor(draft.birthDate, new Date())
        && !step1Portal.intake?.representation?.under_guardianship
        && !(step1Portal.intake?.representation?.representatives ?? []).some(
          (person) => person.role === "legal_guardian",
        );
      const generated = await generateDocument({
        template_id: generatedTemplateId,
        lead_id: targetLeadId,
        order_id: replaced ? replaced.order_id ?? undefined : order?.id,
        replace_document_id: replaced?.id,
        language: "de",
        document_language: "de",
        document_direction: "outgoing",
        document_variant: "original",
        access_category: "patient",
        status: "active",
        bindings: {
          order_number: order?.order_number,
          party_city: draft.city.trim() || undefined,
          party_sign_place: patientSignsSelf ? (draft.city.trim() || undefined) : undefined,
          ...(templateId === "enhanced_due_diligence"
            ? {
                aml_enhanced_due_diligence: {
                  ...draft.amlEnhancedDueDiligence,
                  riskTier: amlDocumentRiskTier,
                  triggeredCountries: amlTriggeredCountries,
                },
              }
            : {}),
        },
      });
      const nextDocuments = await fetchDocuments(`/documents?lead_id=${encodeURIComponent(targetLeadId)}&include_archived_versions=true`);
      setDocuments(nextDocuments);
      const generatedDocument = nextDocuments.find((document) => document.id === generated.id);
      if (generatedDocument) await openOrDownloadDocument(generatedDocument, true);
      return true;
    } catch (nextError) {
      showWizardError(nextError);
      if (shouldReloadDocumentsAfterGenerationError(nextError)) void refreshDocumentsState();
      return false;
    } finally {
      documentGenerationRef.current = false;
      setBusy(null);
    }
  }

  async function submitAmlEnhancedDueDiligence(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft) return;
    setAmlSheetError("");
    lastWizardErrorRef.current = "";
    const generated = await generateLeadComplianceDocument("enhanced_due_diligence");
    if (generated) {
      setAmlSheetOpen(false);
      await refreshLeadState();
    } else {
      const generic = tx(
        "Не удалось сохранить проверку и создать документ",
        "Prüfung konnte nicht gespeichert und das Dokument nicht erstellt werden",
      );
      setAmlSheetError(lastWizardErrorRef.current ? `${generic}: ${lastWizardErrorRef.current}` : generic);
    }
  }

  return {
    upload,
    setHasMedicalRecords,
    downloadDocument,
    openOrDownloadDocument,
    deleteWizardDocument,
    signDocument,
    generateGwgIdentificationSheet,
    generateLeadComplianceDocument,
    submitAmlEnhancedDueDiligence,
  };
}

export { useLeadWizardDocumentActions as createLeadWizardDocumentActions };
