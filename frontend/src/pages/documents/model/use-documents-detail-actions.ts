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
import { runWithErrorHandling } from "./async-runner";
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

const EMPTY_ORDERS: OrderOption[] = [];
const EMPTY_APPOINTMENTS: AppointmentOption[] = [];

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
  const [documentPreviewState, setDocumentPreviewState] = useState<{
    ownerKey: string;
    preview: DocumentPreviewData | null;
    error: string;
  }>({ ownerKey: activeDocumentDetailId, preview: null, error: "" });
  const [documentPreviewBusy, setDocumentPreviewBusy] = useState(false);
  const documentPreviewUrlRef = useRef<string | null>(null);

  const [editPreviewState, setEditPreviewState] = useState<{
    key: string | null;
    preview: DocumentPreviewData | null;
    error: string;
    settledKey: string | null;
  }>({ key: null, preview: null, error: "", settledKey: null });
  const editPreviewUrlRef = useRef<string | null>(null);

  const [detailContext, setDetailContext] = useState<{
    patientId: string;
    orders: OrderOption[];
    appointments: AppointmentOption[];
  } | null>(null);
  const [saveBusy, setSaveBusy] = useState(false);
  const [saveError, setSaveError] = useState("");

  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const [deleteReason, setDeleteReason] = useState("");

  const failedOpenPreviewTextRef = useRef(t.documents_failed_open_preview);
  useEffect(() => {
    failedOpenPreviewTextRef.current = t.documents_failed_open_preview;
  }, [t.documents_failed_open_preview]);

  const documentPreview =
    documentPreviewState.ownerKey === activeDocumentDetailId
      ? documentPreviewState.preview
      : null;
  const documentPreviewError =
    documentPreviewState.ownerKey === activeDocumentDetailId
      ? documentPreviewState.error
      : "";

  const editPreviewRequestKey =
    metadataEditOpen && detail?.has_stored_file ? detail.id : null;
  const editPreview =
    editPreviewRequestKey &&
    editPreviewState.key === editPreviewRequestKey &&
    editPreviewState.preview
      ? {
          ...editPreviewState.preview,
          title:
            detail?.original_filename ??
            detail?.auto_name ??
            editPreviewState.preview.title,
        }
      : null;
  const editPreviewError =
    editPreviewRequestKey && editPreviewState.key === editPreviewRequestKey
      ? editPreviewState.error
      : "";
  const editPreviewBusy = Boolean(
    editPreviewRequestKey &&
      editPreviewState.settledKey !== editPreviewRequestKey,
  );

  const detailContextPatientId =
    detail && canManage && editForm?.patientId ? editForm.patientId : null;
  const detailOrders =
    detailContextPatientId && detailContext?.patientId === detailContextPatientId
      ? detailContext.orders
      : EMPTY_ORDERS;
  const detailAppointments =
    detailContextPatientId && detailContext?.patientId === detailContextPatientId
      ? detailContext.appointments
      : EMPTY_APPOINTMENTS;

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
    setDocumentPreviewState({
      ownerKey: activeDocumentDetailId,
      preview: nextPreview,
      error: "",
    });
  }

  function setDocumentPreviewError(message: string) {
    setDocumentPreviewState((current) => ({
      ownerKey: activeDocumentDetailId,
      preview:
        current.ownerKey === activeDocumentDetailId ? current.preview : null,
      error: message,
    }));
  }

  useEffect(() => {
    return () => {
      if (documentPreviewUrlRef.current) {
        revokeDocumentPreviewObjectUrl(documentPreviewUrlRef.current);
        documentPreviewUrlRef.current = null;
      }
    };
  }, [activeDocumentDetailId]);

  useEffect(() => {
    if (!editPreviewRequestKey) return;
    const documentId = editPreviewRequestKey;
    const controller = new AbortController();
    let active = true;

    void createDocumentPreviewObjectUrl(documentId, controller.signal)
      .then((preview) => {
        if (!active) {
          revokeDocumentPreviewObjectUrl(preview.url);
          return;
        }
        const currentUrl = editPreviewUrlRef.current;
        if (currentUrl && currentUrl !== preview.url) {
          revokeDocumentPreviewObjectUrl(currentUrl);
        }
        editPreviewUrlRef.current = preview.url;
        setEditPreviewState({
          key: documentId,
          preview: {
            ...preview,
            id: documentId,
            title: "",
          },
          error: "",
          settledKey: documentId,
        });
      })
      .catch((nextError) => {
        if (!active || controller.signal.aborted) return;
        setEditPreviewState({
          key: documentId,
          preview: null,
          error:
            nextError instanceof Error
              ? nextError.message
              : failedOpenPreviewTextRef.current,
          settledKey: documentId,
        });
      });

    return () => {
      active = false;
      controller.abort();
      if (editPreviewUrlRef.current) {
        revokeDocumentPreviewObjectUrl(editPreviewUrlRef.current);
        editPreviewUrlRef.current = null;
      }
    };
  }, [editPreviewRequestKey]);

  useEffect(() => {
    if (!detailContextPatientId) return;
    const patientId = detailContextPatientId;
    const controller = new AbortController();
    let active = true;
    async function loadDetailContext() {
      await runWithErrorHandling(
        async () => {
          const { orders: orderRows, appointments: appointmentRows } =
            await fetchPatientDocumentContext(patientId, controller.signal);
          if (!active) return;
          setDetailContext({
            patientId,
            orders: orderRows,
            appointments: appointmentRows,
          });
        },
        () => undefined,
      );
    }
    void loadDetailContext();
    return () => {
      active = false;
      controller.abort();
    };
  }, [detailContextPatientId]);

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
    await runWithErrorHandling(
      async () => {
        const preview = await createDocumentPreviewObjectUrl(detail.id);
        replaceDocumentPreview({
          ...preview,
          id: detail.id,
          title: detail.original_filename ?? detail.auto_name,
        });
        setNotice(t.documents_preview_opened);
      },
      (nextError) => {
        setDocumentPreviewError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_open_preview,
        );
      },
      () => {
        setDocumentPreviewBusy(false);
      },
    );
  }

  async function handleGridDocumentPreview(id: string, title: string) {
    setDocumentPreviewBusy(true);
    setDocumentPreviewError("");
    setError("");
    await runWithErrorHandling(
      async () => {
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
      },
      (nextError) => {
        const message =
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_open_preview;
        setDocumentPreviewError(message);
        setError(message);
      },
      () => {
        setDocumentPreviewBusy(false);
      },
    );
  }

  async function handleRenderTranslationPdf(documentId: string) {
    setDocumentPreviewBusy(true);
    setDocumentPreviewError("");
    await runWithErrorHandling(
      async () => {
        const rendered = await renderDocumentTranslationPdf(documentId);
        clearApiCache("/documents");
        setVersion((current) => current + 1);
        await handleGridDocumentPreview(rendered.id, rendered.original_filename);
      },
      (nextError) => {
        const message =
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_open_preview;
        setDocumentPreviewError(message);
        setError(message);
      },
      () => {
        setDocumentPreviewBusy(false);
      },
    );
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
    await runWithErrorHandling(
      async () => {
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
              // An empty date is not sent while the file is being read: the reading fills it.
              ...(editForm.documentDate || !detail.date_reading
                ? { document_date: editForm.documentDate || null }
                : {}),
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
        await runWithErrorHandling(
          async () => {
            const fresh = await fetchDocument(detail.id);
            setDetail(fresh);
            setEditForm(detailToEditForm(fresh));
          },
          (refetchError) => {
            if (
              !canManage &&
              refetchError instanceof ApiRequestError &&
              refetchError.status === 403
            ) {
              staffGo("/documents/intake");
            } else {
              setSaveError(
                refetchError instanceof Error
                  ? refetchError.message
                  : t.documents_failed_save,
              );
            }
          },
        );
      },
      (nextError) => {
        setSaveError(
          nextError instanceof Error ? nextError.message : t.documents_failed_save,
        );
      },
      () => {
        setSaveBusy(false);
      },
    );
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
    await runWithErrorHandling(
      async () => {
        const response = await deleteStoredDocumentFile(
          targetId,
          deleteReason.trim(),
        );
        const deletedDocumentId = response.document.id;

        const [freshShares, freshVersions] = await Promise.all([
          canManage && detail?.id === deletedDocumentId
            ? fetchDocumentShares(deletedDocumentId).catch(() => [])
            : Promise.resolve([]),
          detail?.id === deletedDocumentId
            ? fetchDocumentVersions(deletedDocumentId).catch(() => [])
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
      },
      async (nextError) => {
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
      },
      () => {
        setDeleteBusy(false);
      },
    );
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
