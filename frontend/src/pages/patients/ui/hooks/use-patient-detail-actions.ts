import {
  useCallback,
  useRef,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";

import { toast } from "@/components/ui/toast";
import { downloadBlob } from "@/lib/api";
import { berlinLocalInputToIso } from "@/lib/app-time-zone";
import type { Lang, Translations } from "@/lib/i18n";

import {
  completePatientWorkflowChecklistItem,
  createPatientWorkflowChecklistItem,
  deletePatientRelation,
  exportPatientComplianceArchive,
  fetchPatientLabelPdf,
  linkPatientRelation,
  revokePatientAssignment,
} from "../../data/patient-detail-mutations";
import {
  assignPatient,
  togglePatientActivation,
} from "../../data/patient-mutations";
import { runWithFinally } from "../../model/async-task";

function openPdfInTab(tab: Window, pdf: Blob): boolean {
  const url = URL.createObjectURL(pdf);
  try {
    tab.location.replace(url);
    return true;
  } catch {
    URL.revokeObjectURL(url);
    tab.close();
    return false;
  } finally {
    window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
  }
}

async function deliverPatientLabelPdf(
  patientId: string,
  chosenFormat: PatientLabelFormatId,
  tab: Window | null,
  openedMessage: string,
) {
  const { blob, filename } = await fetchPatientLabelPdf(patientId, chosenFormat);
  const pdf =
    blob.type === "application/pdf"
      ? blob
      : new Blob([blob], { type: "application/pdf" });
  if (tab && !tab.closed) {
    if (openPdfInTab(tab, pdf)) {
      toast.info(openedMessage);
    } else {
      downloadBlob(pdf, filename || `etikett-${chosenFormat}.pdf`);
    }
  } else {
    downloadBlob(pdf, filename || `etikett-${chosenFormat}.pdf`);
  }
}
import {
  DEFAULT_PATIENT_LABEL_FORMAT_ID,
  type PatientLabelFormatId,
} from "../../model/detail-model";
import {
  blankWorkflowChecklistForm,
  toOptional,
  type WorkflowChecklistFormState,
} from "../../model/detail-page-helpers";
import type { RelationItem } from "../../model/detail-tab-types";
import type { PatientAssignment, PatientDetail } from "../../model/list-model";
import type { ProfileEditorFocus } from "../../model/profile-validation";
import type { DocumentUploadFormState } from "../../model/sheet-forms";

type UsePatientDetailActionsParams = {
  id: string | undefined;
  detail: PatientDetail | null;
  lang: Lang;
  t: Translations;
  l: (key: string) => string;
  selectedAssignee: string;
  workflowBusy: boolean;
  workflowForm: WorkflowChecklistFormState;
  preloadOverlayLayers: () => void;
  reload: () => void;
  setActionErrorState: (value: SetStateAction<{ patientId: string; message: string }>) => void;
  setSelectedAssignee: (value: SetStateAction<string>) => void;
  setAssignBusy: (value: SetStateAction<boolean>) => void;
  setTabActionError: (value: SetStateAction<string>) => void;
  setProfileEditorOpen: (value: SetStateAction<boolean>) => void;
  setRelationEditorOpen: (value: SetStateAction<boolean>) => void;
  setEditingRelation: (value: SetStateAction<RelationItem | null>) => void;
  setDocumentUploadOpen: (value: SetStateAction<boolean>) => void;
  setComplianceExportBusy: (value: SetStateAction<boolean>) => void;
  setPatientLabelBusy: (value: SetStateAction<boolean>) => void;
  setWorkflowBusy: (value: SetStateAction<boolean>) => void;
  setWorkflowForm: (value: SetStateAction<WorkflowChecklistFormState>) => void;
};

export function usePatientDetailActions({
  id,
  detail,
  lang,
  t,
  l,
  selectedAssignee,
  workflowBusy,
  workflowForm,
  preloadOverlayLayers,
  reload,
  setActionErrorState,
  setSelectedAssignee,
  setAssignBusy,
  setTabActionError,
  setProfileEditorOpen,
  setRelationEditorOpen,
  setEditingRelation,
  setDocumentUploadOpen,
  setComplianceExportBusy,
  setPatientLabelBusy,
  setWorkflowBusy,
  setWorkflowForm,
}: UsePatientDetailActionsParams) {
  const [documentUploadInitialForm, setDocumentUploadInitialForm] =
    useState<DocumentUploadFormState | null>(null);
  const [profileEditorFocus, setProfileEditorFocus] = useState<ProfileEditorFocus | null>(null);
  const patientLabelFormatRef = useRef<PatientLabelFormatId>(DEFAULT_PATIENT_LABEL_FORMAT_ID);
  const workflowAddInFlightRef = useRef(false);

  const handleAssign = async () => {
    if (!id || !selectedAssignee) return;
    setAssignBusy(true);
    setActionErrorState({ patientId: id, message: "" });
    await runWithFinally(
      async () => {
        try {
          await assignPatient(id, selectedAssignee);
          setSelectedAssignee("");
          reload();
        } catch (error) {
          setActionErrorState({
            patientId: id,
            message: error instanceof Error ? error.message : String(error),
          });
        }
      },
      () => {
        setAssignBusy(false);
      },
    );
  };

  async function handleAddWorkflowItem(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (workflowBusy || workflowAddInFlightRef.current) return;
    if (!id || !workflowForm.itemText.trim()) {
      setTabActionError(t.common_failed_create);
      return;
    }

    workflowAddInFlightRef.current = true;
    setWorkflowBusy(true);
    setTabActionError("");
    await runWithFinally(
      async () => {
        try {
          await createPatientWorkflowChecklistItem(id, {
            item_text: workflowForm.itemText.trim(),
            owner_user_id: toOptional(workflowForm.ownerUserId),
            priority: workflowForm.priority,
            due_date: berlinLocalInputToIso(workflowForm.dueDate),
          });
          toast.success(t.common_active);
          setWorkflowForm((current) => ({
            ...blankWorkflowChecklistForm(),
            ownerUserId: current.ownerUserId,
          }));
          reload();
        } catch (error) {
          setTabActionError(error instanceof Error ? error.message : t.common_failed_create);
        }
      },
      () => {
        workflowAddInFlightRef.current = false;
        setWorkflowBusy(false);
      },
    );
  }

  async function handleCompleteWorkflowItem(itemId: string) {
    if (!id) return;
    setWorkflowBusy(true);
    setTabActionError("");
    await runWithFinally(
      async () => {
        try {
          await completePatientWorkflowChecklistItem(id, itemId);
          toast.success(t.common_active);
          reload();
        } catch (error) {
          setTabActionError(error instanceof Error ? error.message : t.common_failed_update);
        }
      },
      () => {
        setWorkflowBusy(false);
      },
    );
  }

  const handleProfileEditorOpenChange = useCallback(
    (open: boolean) => {
      if (open) preloadOverlayLayers();
      else setProfileEditorFocus(null);
      setProfileEditorOpen(open);
    },
    [preloadOverlayLayers, setProfileEditorOpen],
  );

  const handleRelationEditorOpenChange = useCallback(
    (open: boolean) => {
      if (open) preloadOverlayLayers();
      setRelationEditorOpen(open);
      if (!open) {
        setEditingRelation(null);
      }
    },
    [preloadOverlayLayers, setEditingRelation, setRelationEditorOpen],
  );

  const handleDocumentUploadOpenChange = useCallback(
    (open: boolean) => {
      if (open) preloadOverlayLayers();
      else setDocumentUploadInitialForm(null);
      setDocumentUploadOpen(open);
    },
    [preloadOverlayLayers, setDocumentUploadOpen],
  );

  const openProfileEditor = useCallback(
    (focus?: ProfileEditorFocus) => {
      if (!detail) return;
      preloadOverlayLayers();
      setProfileEditorFocus(focus ?? null);
      setProfileEditorOpen(true);
    },
    [detail, preloadOverlayLayers, setProfileEditorOpen],
  );

  function openCreateRelation() {
    preloadOverlayLayers();
    setEditingRelation(null);
    setRelationEditorOpen(true);
  }

  function openEditRelation(relation: RelationItem) {
    preloadOverlayLayers();
    setEditingRelation(relation);
    setRelationEditorOpen(true);
  }

  async function handleDeleteRelation(relationId: string) {
    if (!id) return;
    const deletedMessage = lang === "de" ? "Verbindung gelöscht" : "Связь удалена";
    setTabActionError("");
    try {
      await deletePatientRelation(id, relationId);
      toast.success(deletedMessage);
      reload();
    } catch (error) {
      setTabActionError(error instanceof Error ? error.message : t.common_failed_update);
    }
  }

  async function handleLinkRelation(relation: RelationItem) {
    const suggestion = relation.link_suggestion;
    if (!id || !suggestion) return;
    const name = relation.related_display_name || relation.related_name;
    const question =
      lang === "de"
        ? `«${name}» mit der Patientenakte ${suggestion.patient_pid ?? ""} (${suggestion.name}) verknüpfen?`
        : `Привязать «${name}» к карточке пациента ${suggestion.patient_pid ?? ""} (${suggestion.name})?`;
    if (!window.confirm(question)) return;
    setTabActionError("");
    try {
      await linkPatientRelation(id, relation.id, suggestion.patient_id);
      toast.success(t.common_active);
      reload();
    } catch (error) {
      setTabActionError(error instanceof Error ? error.message : t.common_failed_update);
    }
  }

  function openDocumentUpload(initialForm?: DocumentUploadFormState) {
    preloadOverlayLayers();
    setDocumentUploadInitialForm(initialForm ?? null);
    setDocumentUploadOpen(true);
  }

  async function handleExportPatientCompliance() {
    if (!id) return;
    const archiveFilename = `${detail?.patient_id ?? "patient"}-dsgvo-export.zip`;
    const exportedMessage = l("patients_dsgvo_export_downloaded");
    setComplianceExportBusy(true);
    setTabActionError("");

    await runWithFinally(
      async () => {
        try {
          await exportPatientComplianceArchive(id, archiveFilename);
          toast.success(exportedMessage);
        } catch (error) {
          setTabActionError(error instanceof Error ? error.message : t.common_failed_create);
        }
      },
      () => {
        setComplianceExportBusy(false);
      },
    );
  }

  async function handlePrintPatientLabel(format?: PatientLabelFormatId) {
    if (!id) return;
    const chosenFormat = format ?? patientLabelFormatRef.current;
    const openedMessage = l("patients_label_opened");

    const isStandalonePwa =
      (typeof window.matchMedia === "function" &&
        window.matchMedia("(display-mode: standalone)").matches) ||
      Boolean((window.navigator as Navigator & { standalone?: boolean }).standalone);
    const tab = isStandalonePwa ? null : window.open("", "_blank");
    if (tab) tab.opener = null;

    setPatientLabelBusy(true);
    setTabActionError("");

    await runWithFinally(
      async () => {
        try {
          await deliverPatientLabelPdf(id, chosenFormat, tab, openedMessage);
        } catch (error) {
          tab?.close();
          setTabActionError(error instanceof Error ? error.message : t.common_failed_create);
        }
      },
      () => {
        setPatientLabelBusy(false);
      },
    );
  }

  function handlePatientLabelSelect(format: PatientLabelFormatId) {
    patientLabelFormatRef.current = format;
    void handlePrintPatientLabel(format);
  }

  async function handleTogglePatientActivation() {
    if (!detail) return;
    const targetId = id ?? "";
    try {
      await togglePatientActivation(targetId, detail.is_active);
    } catch (error) {
      setActionErrorState({
        patientId: targetId,
        message: error instanceof Error ? error.message : String(error),
      });
    }
    reload();
  }

  function handleRevokeAssignment(item: PatientAssignment) {
    const confirmed = window.confirm(
      l("patients_revoke_assignment_confirm").replace("{name}", item.user_name),
    );
    if (!confirmed) return;
    void revokePatientAssignment(id ?? "", item.user_id)
      .catch((error: unknown) => {
        setActionErrorState({
          patientId: id ?? "",
          message: error instanceof Error ? error.message : String(error),
        });
      })
      .finally(() => {
        reload();
      });
  }

  return {
    documentUploadInitialForm,
    profileEditorFocus,
    handleAssign,
    handleAddWorkflowItem,
    handleCompleteWorkflowItem,
    handleProfileEditorOpenChange,
    handleRelationEditorOpenChange,
    handleDocumentUploadOpenChange,
    openProfileEditor,
    openCreateRelation,
    openEditRelation,
    handleDeleteRelation,
    handleLinkRelation,
    openDocumentUpload,
    handleExportPatientCompliance,
    handlePatientLabelSelect,
    handleTogglePatientActivation,
    handleRevokeAssignment,
  };
}
