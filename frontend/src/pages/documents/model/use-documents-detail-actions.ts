import {
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";

import { ApiRequestError, clearApiCache } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import {
  createDocumentPreviewObjectUrl,
  deleteStoredDocumentFile,
  fetchDocument,
  fetchDocumentBlob,
  fetchDocumentShares,
  fetchDocumentVersions,
  fetchPatientDocumentContext,
  renderDocumentTranslationPdf,
  revokeDocumentPreviewObjectUrl,
  updateDocument,
} from "../data/document-api";
import {
  detailToEditForm,
  isMedicalDocumentClassification,
} from "./document-model";
import type {
  DocumentPreviewData,
  DocumentsPageMetaText,
  DocumentsPageTranslations,
  TranslationDialogTarget,
} from "./document-page-helpers";
import type {
  AppointmentOption,
  CategoryOption,
  DocumentItem,
  DocumentShare,
  DocumentTextExtraction,
  EditFormState,
  OrderOption,
} from "./types";

export type DeleteDocumentTarget = {
  fromIntake: boolean;
  id: string;
  name: string;
};

export type UseDocumentsDetailActionsParams = {
  activeDocumentDetailId: string;
  detail: DocumentItem | null;
  setDetail: Dispatch<SetStateAction<DocumentItem | null>>;
  setDetailVersions: Dispatch<SetStateAction<DocumentItem[]>>;
  editForm: EditFormState | null;
  setEditForm: Dispatch<SetStateAction<EditFormState | null>>;
  setShares: Dispatch<SetStateAction<DocumentShare[]>>;
  setTextExtraction: Dispatch<SetStateAction<DocumentTextExtraction | null>>;
  setTranslationDialog: Dispatch<SetStateAction<TranslationDialogTarget | null>>;
  metadataEditOpen: boolean;
  setMetadataEditOpen: Dispatch<SetStateAction<boolean>>;
  setDeleteOpen: Dispatch<SetStateAction<boolean>>;
  deleteTarget: DeleteDocumentTarget | null;
  setDeleteTarget: Dispatch<SetStateAction<DeleteDocumentTarget | null>>;
  setSelectedId: Dispatch<SetStateAction<string>>;
  documents: DocumentItem[];
  categories: CategoryOption[];
  canManage: boolean;
  canUpdateTranslation: boolean;
  canReviewSelectedDocument: boolean;
  setError: Dispatch<SetStateAction<string>>;
  setNotice: Dispatch<SetStateAction<string>>;
  setVersion: Dispatch<SetStateAction<number>>;
  refresh: () => void;
  staffGo: (to: string) => void;
  lang: Lang;
  t: DocumentsPageTranslations;
  metaText: DocumentsPageMetaText;
};

export function useDocumentsDetailActions({
  activeDocumentDetailId,
  detail,
  setDetail,
  setDetailVersions,
  editForm,
  setEditForm,
  setShares,
  setTextExtraction,
  setTranslationDialog,
  metadataEditOpen,
  setMetadataEditOpen,
  setDeleteOpen,
  deleteTarget,
  setDeleteTarget,
  setSelectedId,
  documents,
  categories,
  canManage,
  canUpdateTranslation,
  canReviewSelectedDocument,
  setError,
  setNotice,
  setVersion,
  refresh,
  staffGo,
  lang,
  t,
  metaText,
}: UseDocumentsDetailActionsParams) {
  const [documentPreview, setDocumentPreview] =
    useState<DocumentPreviewData | null>(null);
  const [documentPreviewBusy, setDocumentPreviewBusy] = useState(false);
  const [documentPreviewError, setDocumentPreviewError] = useState("");
  const documentPreviewUrlRef = useRef<string | null>(null);

  const [editPreview, setEditPreview] = useState<DocumentPreviewData | null>(
    null,
  );
  const [editPreviewBusy, setEditPreviewBusy] = useState(false);
  const [editPreviewError, setEditPreviewError] = useState("");
  const editPreviewUrlRef = useRef<string | null>(null);

  const [detailOrders, setDetailOrders] = useState<OrderOption[]>([]);
  const [detailAppointments, setDetailAppointments] = useState<
    AppointmentOption[]
  >([]);
  const [saveBusy, setSaveBusy] = useState(false);
  const [saveError, setSaveError] = useState("");

  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const [deleteReason, setDeleteReason] = useState("");

  const editMedicalLocked = editForm
    ? isMedicalDocumentClassification(
        editForm.category,
        editForm.art,
        categories,
      )
    : false;

  function replaceDocumentPreview(nextPreview: DocumentPreviewData | null) {
    const currentUrl = documentPreviewUrlRef.current;
    if (currentUrl && currentUrl !== nextPreview?.url) {
      revokeDocumentPreviewObjectUrl(currentUrl);
    }
    documentPreviewUrlRef.current = nextPreview?.url ?? null;
    setDocumentPreview(nextPreview);
  }

  function replaceEditPreview(nextPreview: DocumentPreviewData | null) {
    const currentUrl = editPreviewUrlRef.current;
    if (currentUrl && currentUrl !== nextPreview?.url) {
      revokeDocumentPreviewObjectUrl(currentUrl);
    }
    editPreviewUrlRef.current = nextPreview?.url ?? null;
    setEditPreview(nextPreview);
  }

  useEffect(
    () => () => {
      if (documentPreviewUrlRef.current) {
        revokeDocumentPreviewObjectUrl(documentPreviewUrlRef.current);
        documentPreviewUrlRef.current = null;
      }
    },
    [],
  );

  useEffect(
    () => () => {
      if (editPreviewUrlRef.current) {
        revokeDocumentPreviewObjectUrl(editPreviewUrlRef.current);
        editPreviewUrlRef.current = null;
      }
    },
    [],
  );

  useEffect(() => {
    if (documentPreviewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(documentPreviewUrlRef.current);
      documentPreviewUrlRef.current = null;
    }
    setDocumentPreview(null);
    setDocumentPreviewError("");
  }, [activeDocumentDetailId]);

  useEffect(() => {
    if (!metadataEditOpen || !detail?.has_stored_file) {
      replaceEditPreview(null);
      setEditPreviewBusy(false);
      setEditPreviewError("");
      return;
    }

    let active = true;
    setEditPreviewBusy(true);
    setEditPreviewError("");
    void createDocumentPreviewObjectUrl(detail.id)
      .then((preview) => {
        if (!active) {
          revokeDocumentPreviewObjectUrl(preview.url);
          return;
        }
        replaceEditPreview({
          ...preview,
          id: detail.id,
          title: detail.original_filename ?? detail.auto_name,
        });
      })
      .catch((nextError) => {
        if (!active) return;
        setEditPreviewError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_open_preview,
        );
      })
      .finally(() => {
        if (active) setEditPreviewBusy(false);
      });

    return () => {
      active = false;
    };
  }, [
    detail?.auto_name,
    detail?.has_stored_file,
    detail?.id,
    detail?.original_filename,
    metadataEditOpen,
    t.documents_failed_open_preview,
  ]);

  useEffect(() => {
    if (!detail || !editForm?.patientId || !canManage) {
      setDetailOrders([]);
      setDetailAppointments([]);
      return;
    }
    const patientId = editForm.patientId;
    let active = true;
    async function loadDetailContext() {
      const { orders: orderRows, appointments: appointmentRows } =
        await fetchPatientDocumentContext(patientId);
      if (!active) return;
      setDetailOrders(orderRows);
      setDetailAppointments(appointmentRows);
    }
    void loadDetailContext();
    return () => {
      active = false;
    };
  }, [canManage, detail, editForm?.patientId]);

  function requestDocumentDeletion(
    document: Pick<
      DocumentItem,
      "id" | "auto_name" | "original_filename" | "deletion_protected"
    >,
    fromIntake = false,
  ) {
    if (document.deletion_protected) return;
    setDeleteError("");
    setDeleteReason("");
    setDeleteTarget({
      fromIntake,
      id: document.id,
      name: document.original_filename ?? document.auto_name,
    });
    setDeleteOpen(true);
  }

  async function handleOpenPreview() {
    if (!detail) return;
    if (detail.ursprung === "manual_intake" && canManage) {
      replaceDocumentPreview(null);
      setSaveError("");
      setMetadataEditOpen(true);
      return;
    }
    setDocumentPreviewBusy(true);
    setDocumentPreviewError("");
    try {
      const preview = await createDocumentPreviewObjectUrl(detail.id);
      replaceDocumentPreview({
        ...preview,
        id: detail.id,
        title: detail.original_filename ?? detail.auto_name,
      });
      setNotice(t.documents_preview_opened);
    } catch (nextError) {
      setDocumentPreviewError(
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_open_preview,
      );
    } finally {
      setDocumentPreviewBusy(false);
    }
  }

  async function handleGridDocumentPreview(id: string, title: string) {
    setDocumentPreviewBusy(true);
    setDocumentPreviewError("");
    setError("");
    try {
      const translatedItem =
        documents.find((item) => item.id === id) ??
        (detail?.id === id ? detail : null);
      if (
        canUpdateTranslation &&
        translatedItem?.translation_source_document_id
      ) {
        let initialText = translatedItem.generated_manual_text ?? "";
        if (!initialText.trim()) {
          const { blob, contentType } = await fetchDocumentBlob(id, true);
          if (
            contentType.split(";", 1)[0]?.trim().toLowerCase() === "text/plain"
          ) {
            initialText = await blob.text();
          }
        }
        setTranslationDialog({
          id: translatedItem.translation_source_document_id,
          title,
          language: null,
          editing: {
            translatedDocumentId: id,
            initialText,
            targetLanguage: translatedItem.document_language ?? "ru",
            sourceLanguage: null,
          },
        });
        return;
      }
      const preview = await createDocumentPreviewObjectUrl(id);
      replaceDocumentPreview({
        ...preview,
        id,
        title,
      });
      setNotice(t.documents_preview_opened);
    } catch (nextError) {
      const message =
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_open_preview;
      setDocumentPreviewError(message);
      setError(message);
    } finally {
      setDocumentPreviewBusy(false);
    }
  }

  async function handleRenderTranslationPdf(documentId: string) {
    setDocumentPreviewBusy(true);
    setDocumentPreviewError("");
    try {
      const rendered = await renderDocumentTranslationPdf(documentId);
      clearApiCache("/documents");
      setVersion((current) => current + 1);
      await handleGridDocumentPreview(rendered.id, rendered.original_filename);
    } catch (nextError) {
      const message =
        nextError instanceof Error
          ? nextError.message
          : t.documents_failed_open_preview;
      setDocumentPreviewError(message);
      setError(message);
    } finally {
      setDocumentPreviewBusy(false);
    }
  }

  async function handleSave(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!detail || !editForm) {
      setSaveError(t.documents_save_data_unavailable);
      return;
    }
    if (canManage && (!editForm.autoName.trim() || !editForm.art.trim())) {
      setSaveError(t.documents_save_name_type_required);
      return;
    }
    if (!canManage && !canReviewSelectedDocument) {
      setSaveError(t.documents_save_forbidden);
      return;
    }
    if (!editForm.art.trim()) {
      setSaveError(t.documents_save_type_required);
      return;
    }
    const isManualIntakeReview = detail.ursprung === "manual_intake";
    if (
      isManualIntakeReview &&
      (!editForm.patientId || !editForm.art.trim() || !editForm.category)
    ) {
      setSaveError(metaText.intakeReviewRequired);
      return;
    }
    setSaveBusy(true);
    setSaveError("");
    try {
      const payload = canManage
        ? {
            patient_id: editForm.patientId || null,
            order_id: editForm.orderId || null,
            appointment_id: editForm.appointmentId || null,
            auto_name: editForm.autoName.trim(),
            art: editForm.art.trim(),
            category: editForm.category || null,
            medical_specialty: editForm.medicalSpecialty || null,
            status: isManualIntakeReview ? "active" : editForm.status,
            visibility: editForm.visibility,
            is_medical: editForm.isMedical || editMedicalLocked,
            klinik: editForm.klinik.trim() || null,
            ursprung: editForm.ursprung.trim() || null,
            document_direction: editForm.documentDirection,
            document_variant: editForm.documentVariant,
            document_language: editForm.documentLanguage.trim() || null,
            access_category: editForm.accessCategory,
            document_date: editForm.documentDate || null,
            source_person: editForm.sourcePerson.trim() || null,
            source_provider_id: editForm.sourceProviderId.trim() || null,
            source_institution: editForm.sourceInstitution.trim() || null,
            addressee_person: editForm.addresseePerson.trim() || null,
            addressee_institution: editForm.addresseeInstitution.trim() || null,
            financial_status: editForm.financialStatus || null,
            payment_due_date: editForm.paymentDueDate || null,
            payment_date: editForm.paymentDate || null,
            payment_method: editForm.paymentMethod || null,
            notes: editForm.notes.trim() || null,
            valid_until: editForm.validUntil || null,
          }
        : {
            art: editForm.art.trim(),
            category: editForm.category || null,
            medical_specialty: editForm.medicalSpecialty || null,
            is_medical: editForm.isMedical || editMedicalLocked,
            status: "active",
            notes: editForm.notes.trim() || null,
          };
      await updateDocument(detail.id, payload);
      setNotice(
        canManage
          ? t.documents_metadata_updated_notice
          : t.documents_review_released_notice,
      );
      if (canManage) setMetadataEditOpen(false);
      refresh();
      try {
        const fresh = await fetchDocument(detail.id);
        setDetail(fresh);
        setEditForm(detailToEditForm(fresh));
      } catch (refetchError) {
        if (
          !canManage &&
          refetchError instanceof ApiRequestError &&
          refetchError.status === 403
        ) {
          staffGo("/documents/intake");
        } else {
          throw refetchError;
        }
      }
    } catch (nextError) {
      setSaveError(
        nextError instanceof Error ? nextError.message : t.documents_failed_save,
      );
    } finally {
      setSaveBusy(false);
    }
  }

  async function handleDeleteStoredFile() {
    const targetId = deleteTarget?.id ?? detail?.id;
    if (!targetId) return;
    if (!deleteReason.trim()) {
      setDeleteError(t.documents_delete_file_reason_required);
      return;
    }

    setDeleteBusy(true);
    setDeleteError("");
    try {
      const response = await deleteStoredDocumentFile(
        targetId,
        deleteReason.trim(),
      );

      const [freshShares, freshVersions] = await Promise.all([
        canManage && detail?.id === targetId
          ? fetchDocumentShares(targetId).catch(() => [])
          : Promise.resolve([]),
        detail?.id === targetId
          ? fetchDocumentVersions(targetId).catch(() => [])
          : Promise.resolve([]),
      ]);

      if (detail?.id === targetId) {
        setDetail(response.document);
        setEditForm(detailToEditForm(response.document));
        setShares(freshShares);
        setDetailVersions(freshVersions);
        setTextExtraction(null);
      }
      if (deleteTarget?.fromIntake) {
        setMetadataEditOpen(false);
        setSelectedId("");
      }
      setDeleteOpen(false);
      setDeleteTarget(null);
      setDeleteReason("");
      setNotice(t.documents_file_deleted_notice);
      refresh();
    } catch (nextError) {
      const fresh = await fetchDocument(targetId).catch(() => null);
      if (fresh && !fresh.has_stored_file) {
        if (detail?.id === targetId) {
          setDetail(fresh);
          setEditForm(detailToEditForm(fresh));
          setTextExtraction(null);
        }
        if (deleteTarget?.fromIntake) {
          setMetadataEditOpen(false);
          setSelectedId("");
        }
        setDeleteOpen(false);
        setDeleteTarget(null);
        setDeleteReason("");
        setNotice(t.documents_file_deleted_notice);
        refresh();
      } else {
        setDeleteError(
          nextError instanceof ApiRequestError &&
            [
              "document_signature_file_protected",
              "document_delivery_protected",
            ].includes(String(nextError.body?.error))
            ? lang === "de"
              ? "Diese Datei wurde bereits versendet oder unterschrieben (auch elektronisch) und kann nicht gelöscht werden."
              : "Этот файл уже отправлялся или подписывался (в том числе электронно) и не может быть удалён."
            : nextError instanceof Error
              ? nextError.message
              : t.documents_failed_delete_file,
        );
      }
    } finally {
      setDeleteBusy(false);
    }
  }

  return {
    documentPreview,
    documentPreviewBusy,
    documentPreviewError,
    editPreview,
    editPreviewBusy,
    editPreviewError,
    detailOrders,
    detailAppointments,
    saveBusy,
    saveError,
    setSaveError,
    deleteBusy,
    deleteError,
    setDeleteError,
    deleteReason,
    setDeleteReason,
    editMedicalLocked,
    replaceDocumentPreview,
    requestDocumentDeletion,
    handleOpenPreview,
    handleGridDocumentPreview,
    handleRenderTranslationPdf,
    handleSave,
    handleDeleteStoredFile,
  };
}
