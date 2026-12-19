import {
  useEffect,
  useState,
  type ChangeEvent,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";

import type { Lang } from "@/lib/i18n";
import {
  fetchDocumentListPage,
  fetchPatientDocumentContext,
  updateDocument,
  uploadDocument,
} from "../data/document-api";
import {
  ScanBridgeError,
  fetchScanBridgeStatus,
  scanBridgeErrorMessage,
  scanViaBridge,
} from "../data/scan-bridge";
import { runWithErrorHandling, runWithFinally } from "./async-runner";
import {
  buildStandardDocumentNameFromMetadata,
  emptyUploadForm,
  formatDocumentUploadError,
  isMedicalDocumentClassification,
  patientDocumentAddresseeLabel,
  patientOptionLabel,
} from "./document-model";
import {
  MAX_DOCUMENT_UPLOAD_BYTES,
  NO_UPLOAD_DUPLICATES,
  type DocumentsPageMetaText,
  type DocumentsPageTranslations,
  type IntakeUploadItem,
  type UploadDuplicates,
} from "./document-page-helpers";
import type {
  AppointmentOption,
  CategoryOption,
  DocumentItem,
  OrderOption,
  PatientOption,
  UploadFormState,
} from "./types";

const EMPTY_ORDERS: OrderOption[] = [];
const EMPTY_APPOINTMENTS: AppointmentOption[] = [];

async function fileSha256(file: File): Promise<string | null> {
  try {
    if (!globalThis.crypto?.subtle) return null;
    const digest = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
    return Array.from(new Uint8Array(digest), (byte) =>
      byte.toString(16).padStart(2, "0"),
    ).join("");
  } catch {
    return null;
  }
}

function duplicateLabel(document: DocumentItem): string {
  return (
    [document.document_number, document.patient_name].filter(Boolean).join(" · ") ||
    document.auto_name
  );
}

/**
 * The same content anywhere in the archive, whatever its name (owner
 * 2026-12-13); otherwise the same file name, which may be a new version
 * (client 2026-12-12). Both are warnings, never a refusal.
 */
export async function documentsLikeFile(file: File): Promise<UploadDuplicates> {
  try {
    const sha256 = await fileSha256(file);
    if (sha256) {
      const page = await fetchDocumentListPage(
        `/documents?${new URLSearchParams({ content_sha256: sha256 }).toString()}`,
        0,
      );
      if (page.items.length > 0) {
        return {
          labels: page.items.slice(0, 3).map(duplicateLabel),
          sameContent: true,
        };
      }
    }
    const name = file.name.trim();
    if (!name) return NO_UPLOAD_DUPLICATES;
    const page = await fetchDocumentListPage(
      `/documents?${new URLSearchParams({ search: name }).toString()}`,
      0,
    );
    const labels = page.items
      .filter(
        (document) =>
          document.original_filename?.trim().toLowerCase() === name.toLowerCase(),
      )
      .slice(0, 3)
      .map(duplicateLabel);
    return { labels, sameContent: false };
  } catch {
    return NO_UPLOAD_DUPLICATES;
  }
}

export type UseDocumentsUploadAndIntakeParams = {
  searchParams: URLSearchParams;
  canManage: boolean;
  userRole: string | undefined;
  categories: CategoryOption[];
  patients: PatientOption[];
  documents: DocumentItem[];
  selectedDocumentIds: string[];
  setSelectedDocumentIds: Dispatch<SetStateAction<string[]>>;
  uploadOpen: boolean;
  setUploadOpen: Dispatch<SetStateAction<boolean>>;
  intakeUploadOpen: boolean;
  setNotice: Dispatch<SetStateAction<string>>;
  setError: Dispatch<SetStateAction<string>>;
  refresh: () => void;
  openDocument: (id: string) => void;
  lang: Lang;
  t: DocumentsPageTranslations;
  metaText: DocumentsPageMetaText;
};

export function useDocumentsUploadAndIntake({
  searchParams,
  canManage,
  userRole,
  categories,
  patients,
  documents,
  selectedDocumentIds,
  setSelectedDocumentIds,
  uploadOpen,
  setUploadOpen,
  intakeUploadOpen,
  setNotice,
  setError,
  refresh,
  openDocument,
  lang,
  t,
  metaText,
}: UseDocumentsUploadAndIntakeParams) {
  const [uploadForm, setUploadForm] = useState<UploadFormState>(() => ({
    ...emptyUploadForm(searchParams.get("patient") ?? ""),
    orderId: searchParams.get("patient")
      ? (searchParams.get("order") ?? searchParams.get("order_id") ?? "")
      : "",
  }));
  const [uploadContext, setUploadContext] = useState<{
    patientId: string;
    orders: OrderOption[];
    appointments: AppointmentOption[];
  } | null>(null);
  const [uploadBusy, setUploadBusy] = useState(false);
  const [uploadError, setUploadError] = useState("");
  const [uploadDuplicates, setUploadDuplicates] = useState<UploadDuplicates>(
    NO_UPLOAD_DUPLICATES,
  );

  const [intakeUploadItems, setIntakeUploadItems] = useState<IntakeUploadItem[]>(
    [],
  );
  const [intakeUploadBusy, setIntakeUploadBusy] = useState(false);
  const [intakeUploadError, setIntakeUploadError] = useState("");
  const [intakeScanBusy, setIntakeScanBusy] = useState(false);
  const [scanBridgeReady, setScanBridgeReady] = useState(false);
  const [intakeActionId, setIntakeActionId] = useState("");

  const [assignPatientOpen, setAssignPatientOpen] = useState(false);
  const [assignPatientId, setAssignPatientId] = useState("");
  const [assignPatientBusy, setAssignPatientBusy] = useState(false);
  const [assignPatientError, setAssignPatientError] = useState("");

  const activeUploadPatientId =
    uploadOpen && uploadForm.patientId ? uploadForm.patientId : null;
  const uploadOrders =
    activeUploadPatientId && uploadContext?.patientId === activeUploadPatientId
      ? uploadContext.orders
      : EMPTY_ORDERS;
  // The server refuses a document on a restricted medical appointment.
  const uploadAppointments =
    activeUploadPatientId && uploadContext?.patientId === activeUploadPatientId
      ? uploadContext.appointments.filter(
          (appointment) =>
            !(appointment.type === "medical" && appointment.is_blocked),
        )
      : EMPTY_APPOINTMENTS;

  const uploadMedicalLocked = isMedicalDocumentClassification(
    uploadForm.category,
    uploadForm.art,
    categories,
  );

  useEffect(() => {
    if (!intakeUploadOpen) return;
    let cancelled = false;
    void fetchScanBridgeStatus().then((status) => {
      if (!cancelled) setScanBridgeReady(Boolean(status?.scanner));
    });
    return () => {
      cancelled = true;
    };
  }, [intakeUploadOpen]);

  useEffect(() => {
    if (!activeUploadPatientId) return;
    const patientId = activeUploadPatientId;
    const controller = new AbortController();
    let active = true;
    async function loadUploadContext() {
      await runWithErrorHandling(
        async () => {
          const { orders: orderRows, appointments: appointmentRows } =
            await fetchPatientDocumentContext(patientId, controller.signal);
          if (!active) return;
          setUploadContext({
            patientId,
            orders: orderRows,
            appointments: appointmentRows,
          });
        },
        () => undefined,
      );
    }
    void loadUploadContext();
    return () => {
      active = false;
      controller.abort();
    };
  }, [activeUploadPatientId]);

  async function findIntakeDuplicates(items: IntakeUploadItem[]) {
    await Promise.all(
      items.map(async (item) => {
        const duplicates = await documentsLikeFile(item.file);
        if (duplicates.labels.length === 0) return;
        setIntakeUploadItems((current) =>
          current.map((entry) =>
            entry.id === item.id ? { ...entry, duplicates } : entry,
          ),
        );
      }),
    );
  }

  function addIntakeUploadFiles(files: Iterable<File>) {
    const incoming = Array.from(files);
    if (incoming.length === 0) return;

    setIntakeUploadError("");
    const existing = new Set(
      intakeUploadItems.map(
        (item) =>
          `${item.file.name}:${item.file.size}:${item.file.lastModified}`,
      ),
    );
    const additions: IntakeUploadItem[] = [];
    for (const file of incoming) {
      const fingerprint = `${file.name}:${file.size}:${file.lastModified}`;
      if (existing.has(fingerprint)) continue;
      existing.add(fingerprint);
      additions.push({
        id: `${fingerprint}:${crypto.randomUUID()}`,
        file,
        status: file.size > MAX_DOCUMENT_UPLOAD_BYTES ? "error" : "queued",
        error:
          file.size > MAX_DOCUMENT_UPLOAD_BYTES
            ? metaText.intakeTooLarge(file.name)
            : "",
      });
    }
    if (additions.length === 0) return;
    setIntakeUploadItems((current) => {
      const currentFingerprints = new Set(
        current.map(
          (item) =>
            `${item.file.name}:${item.file.size}:${item.file.lastModified}`,
        ),
      );
      const nextAdditions = additions.filter(
        (item) =>
          !currentFingerprints.has(
            `${item.file.name}:${item.file.size}:${item.file.lastModified}`,
          ),
      );
      return nextAdditions.length === 0 ? current : [...current, ...nextAdditions];
    });
    void findIntakeDuplicates(additions);
  }

  async function handleIntakeScan() {
    if (intakeScanBusy || intakeUploadBusy) return;
    setIntakeScanBusy(true);
    setIntakeUploadError("");
    await runWithErrorHandling(
      async () => {
        const status = await fetchScanBridgeStatus();
        setScanBridgeReady(Boolean(status?.scanner));
        if (!status) {
          setIntakeUploadError(
            scanBridgeErrorMessage(new ScanBridgeError("unreachable", ""), lang),
          );
          return;
        }
        if (!status.scanner) {
          setIntakeUploadError(
            scanBridgeErrorMessage(new ScanBridgeError("no_scanner", ""), lang),
          );
          return;
        }
        if (status.busy) {
          setIntakeUploadError(
            scanBridgeErrorMessage(new ScanBridgeError("busy", ""), lang),
          );
          return;
        }
        addIntakeUploadFiles([await scanViaBridge()]);
      },
      (scanError) => {
        setIntakeUploadError(scanBridgeErrorMessage(scanError, lang));
      },
      () => {
        setIntakeScanBusy(false);
      },
    );
  }

  async function handleIntakeBatchUpload(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const uploadable = intakeUploadItems.filter(
      (item) =>
        item.status === "queued" ||
        (item.status === "error" && item.file.size <= MAX_DOCUMENT_UPLOAD_BYTES),
    );
    if (uploadable.length === 0) {
      setIntakeUploadError(metaText.intakeNoFiles);
      return;
    }

    setIntakeUploadBusy(true);
    setIntakeUploadError("");
    let cursor = 0;
    let completed = 0;
    let failed = 0;
    const failureMessages = new Set<string>();
    const worker = async () => {
      while (cursor < uploadable.length) {
        const item = uploadable[cursor];
        cursor += 1;
        setIntakeUploadItems((current) =>
          current.map((candidate) =>
            candidate.id === item.id
              ? { ...candidate, status: "uploading", error: "" }
              : candidate,
          ),
        );
        await runWithErrorHandling(
          async () => {
            const formData = new FormData();
            formData.append("file", item.file);
            formData.append("manual_intake", "true");
            await uploadDocument(formData);
            completed += 1;
            setIntakeUploadItems((current) =>
              current.map((candidate) =>
                candidate.id === item.id
                  ? { ...candidate, status: "uploaded", error: "" }
                  : candidate,
              ),
            );
          },
          (nextError) => {
            failed += 1;
            const failureMessage =
              nextError instanceof Error
                ? nextError.message
                : t.documents_failed_upload;
            failureMessages.add(failureMessage);
            setIntakeUploadItems((current) =>
              current.map((candidate) =>
                candidate.id === item.id
                  ? {
                      ...candidate,
                      status: "error",
                      error: failureMessage,
                    }
                  : candidate,
              ),
            );
          },
        );
      }
    };

    await runWithFinally(
      async () => {
        await Promise.all(
          Array.from(
            { length: Math.min(3, uploadable.length) },
            () => worker(),
          ),
        );
        if (completed > 0) {
          setNotice(metaText.intakeUploadedNotice(completed));
          refresh();
        }
        if (failed > 0) {
          setIntakeUploadError(
            metaText.intakeUploadFailedNotice(
              failed,
              Array.from(failureMessages).join(" "),
            ),
          );
        }
      },
      () => {
        setIntakeUploadBusy(false);
      },
    );
  }

  function handleUploadFileChange(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0] ?? null;
    setUploadForm((current) => ({
      ...current,
      file,
    }));
    setUploadDuplicates(NO_UPLOAD_DUPLICATES);
    if (file) {
      void documentsLikeFile(file).then((duplicates) => {
        setUploadDuplicates((current) =>
          duplicates.labels.length > 0 ? duplicates : current,
        );
      });
    }
  }

  async function handleUpload(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!uploadForm.file) {
      setUploadError(t.documents_file_required);
      return;
    }
    const constrainedUpload = !canManage;
    const isInterpreterRole =
      userRole === "interpreter" || userRole === "teamlead_interpreter";
    if (constrainedUpload && isInterpreterRole && !uploadForm.patientId) {
      setUploadError(
        lang === "de"
          ? "Bitte wählen Sie zuerst einen zugewiesenen Patienten aus, bevor Sie das Dokument hochladen."
          : "Выберите привязанного пациента перед загрузкой документа.",
      );
      return;
    }
    if (
      !uploadForm.patientId &&
      !uploadForm.orderId &&
      !uploadForm.appointmentId
    ) {
      setUploadError(t.documents_link_context_required);
      return;
    }
    const selectedFile = uploadForm.file;
    setUploadBusy(true);
    setUploadError("");
    await runWithErrorHandling(
      async () => {
        const formData = new FormData();
        formData.append("file", selectedFile);
        if (uploadForm.patientId)
          formData.append("patient_id", uploadForm.patientId);
        if (uploadForm.orderId) formData.append("order_id", uploadForm.orderId);
        if (uploadForm.appointmentId)
          formData.append("appointment_id", uploadForm.appointmentId);
        const uploadAutoName =
          uploadForm.autoName.trim() ||
          buildStandardDocumentNameFromMetadata({
            category: uploadForm.category,
            medicalSpecialty: uploadForm.medicalSpecialty,
            art: uploadForm.art,
            isMedical: uploadForm.isMedical,
            documentDate: uploadForm.documentDate,
            fallbackDocumentDate: new Date(),
            sourcePerson: uploadForm.sourcePerson,
            sourceInstitution: uploadForm.sourceInstitution,
            legacySource: uploadForm.ursprung,
            legacySourceInstitution: uploadForm.klinik,
            addresseePerson: uploadForm.addresseePerson,
            addresseeInstitution: uploadForm.addresseeInstitution,
            patientAddressee: patientDocumentAddresseeLabel(
              uploadForm.patientId,
              patients,
            ),
          });
        if (uploadAutoName) formData.append("auto_name", uploadAutoName);
        if (!uploadForm.autoName.trim()) {
          formData.append("auto_name_generated", "true");
        }
        if (uploadForm.art.trim()) formData.append("art", uploadForm.art.trim());
        if (uploadForm.category) formData.append("category", uploadForm.category);
        if (uploadForm.medicalSpecialty) {
          formData.append("medical_specialty", uploadForm.medicalSpecialty);
        }
        formData.append(
          "status",
          constrainedUpload && userRole === "interpreter"
            ? "draft"
            : uploadForm.status,
        );
        formData.append(
          "visibility",
          constrainedUpload ? "internal" : uploadForm.visibility,
        );
        if (uploadForm.isMedical || uploadMedicalLocked)
          formData.append("is_medical", "true");
        if (uploadForm.klinik.trim())
          formData.append("klinik", uploadForm.klinik.trim());
        if (!constrainedUpload && uploadForm.ursprung.trim())
          formData.append("ursprung", uploadForm.ursprung.trim());
        formData.append("document_direction", uploadForm.documentDirection);
        formData.append("document_variant", uploadForm.documentVariant);
        if (uploadForm.documentLanguage.trim())
          formData.append("document_language", uploadForm.documentLanguage.trim());
        formData.append("access_category", uploadForm.accessCategory);
        if (uploadForm.documentDate)
          formData.append("document_date", uploadForm.documentDate);
        if (uploadForm.sourcePerson.trim())
          formData.append("source_person", uploadForm.sourcePerson.trim());
        if (uploadForm.sourceProviderId.trim())
          formData.append("source_provider_id", uploadForm.sourceProviderId.trim());
        if (uploadForm.sourceInstitution.trim())
          formData.append(
            "source_institution",
            uploadForm.sourceInstitution.trim(),
          );
        if (uploadForm.addresseePerson.trim())
          formData.append("addressee_person", uploadForm.addresseePerson.trim());
        if (uploadForm.addresseeInstitution.trim())
          formData.append(
            "addressee_institution",
            uploadForm.addresseeInstitution.trim(),
          );
        if (!constrainedUpload && uploadForm.financialStatus)
          formData.append("financial_status", uploadForm.financialStatus);
        if (!constrainedUpload && uploadForm.paymentDueDate)
          formData.append("payment_due_date", uploadForm.paymentDueDate);
        if (!constrainedUpload && uploadForm.paymentDate)
          formData.append("payment_date", uploadForm.paymentDate);
        if (!constrainedUpload && uploadForm.paymentMethod)
          formData.append("payment_method", uploadForm.paymentMethod);
        if (uploadForm.notes.trim())
          formData.append("notes", uploadForm.notes.trim());
        if (uploadForm.validUntil)
          formData.append("valid_until", uploadForm.validUntil);
        if (uploadForm.replacesDocumentId)
          formData.append("replaces_document_id", uploadForm.replacesDocumentId);
        const response = await uploadDocument(formData);
        const constrainedMedicalUpload =
          constrainedUpload && (uploadForm.isMedical || uploadMedicalLocked);
        setNotice(
          constrainedMedicalUpload
            ? lang === "de"
              ? "Das Dokument wurde als Entwurf zur Prüfung an Teamlead / Manager hochgeladen."
              : "Документ загружен в черновик на проверку тимлиду / менеджеру."
            : constrainedUpload
              ? t.documents_uploaded_internal_review
              : response.needs_categorization
                ? t.documents_uploaded_to_intake
                : t.documents_uploaded,
        );
        setUploadOpen(false);
        refresh();
        if (response.auto_naming_status === "queued") {
          window.setTimeout(refresh, 3_500);
          window.setTimeout(refresh, 10_000);
        }
        if (response.id && !constrainedMedicalUpload) openDocument(response.id);
      },
      (nextError) => {
        setUploadError(
          formatDocumentUploadError(nextError, lang, t.documents_failed_upload),
        );
      },
      () => {
        setUploadBusy(false);
      },
    );
  }

  async function handleAssignSelectedToPatient(
    event: FormEvent<HTMLFormElement>,
  ) {
    event.preventDefault();
    if (!assignPatientId || assignPatientBusy || selectedDocumentIds.length === 0)
      return;
    const selectedSet = new Set(selectedDocumentIds);
    const unfiledIds = documents
      .filter(
        (item) => selectedSet.has(item.id) && !item.patient_id && !item.lead_id,
      )
      .map((item) => item.id);
    const skipped = selectedDocumentIds.length - unfiledIds.length;
    setAssignPatientBusy(true);
    setAssignPatientError("");
    await runWithFinally(
      async () => {
        const results = await Promise.allSettled(
          unfiledIds.map((documentId) =>
            updateDocument(documentId, { patient_id: assignPatientId }),
          ),
        );
        const failedIds: string[] = [];
        let firstError = "";
        let filed = 0;
        results.forEach((result, index) => {
          if (result.status === "fulfilled") {
            filed += 1;
            return;
          }
          failedIds.push(unfiledIds[index]);
          if (!firstError) {
            firstError =
              result.reason instanceof Error
                ? result.reason.message
                : String(result.reason);
          }
        });
        setSelectedDocumentIds(failedIds);
        refresh();
        const patient = patients.find((item) => item.id === assignPatientId);
        const patientName = patient ? patientOptionLabel(patient) : "";
        const skippedText =
          skipped > 0
            ? lang === "de"
              ? ` Übersprungen (schon zugeordnet): ${skipped}.`
              : ` Пропущено (уже привязаны): ${skipped}.`
            : "";
        if (failedIds.length === 0) {
          setAssignPatientOpen(false);
          setAssignPatientId("");
          setNotice(
            (lang === "de"
              ? `${filed} Dokumente ${patientName} zugeordnet.`
              : `Привязано к пациенту ${patientName}: ${filed}.`) + skippedText,
          );
          return;
        }
        setAssignPatientError(
          (lang === "de"
            ? `Zugeordnet: ${filed}, nicht zugeordnet: ${failedIds.length}. ${firstError}`
            : `Привязано: ${filed}, не привязано: ${failedIds.length}. ${firstError}`) +
            skippedText,
        );
      },
      () => {
        setAssignPatientBusy(false);
      },
    );
  }

  async function handleApplyClassificationSuggestion(item: DocumentItem) {
    if (!item.classification_suggestion) return;
    const suggestion = item.classification_suggestion;
    setIntakeActionId(item.id);
    setNotice("");
    setError("");
    await runWithErrorHandling(
      async () => {
        await updateDocument(item.id, {
          art: suggestion.art,
          category: suggestion.category,
          is_medical: suggestion.is_medical,
          status:
            item.ursprung === "interpreter_upload" && item.status === "draft"
              ? "active"
              : undefined,
        });
        setNotice(
          item.ursprung === "interpreter_upload" && item.status === "draft"
            ? t.documents_classification_applied_released
            : t.documents_classification_applied,
        );
        refresh();
      },
      (nextError) => {
        setError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_apply_classification,
        );
      },
      () => {
        setIntakeActionId("");
      },
    );
  }

  function openUploadNewVersion(doc: DocumentItem) {
    setUploadForm({
      ...emptyUploadForm(doc.patient_id ?? ""),
      orderId: doc.order_id ?? "",
      appointmentId: doc.appointment_id ?? "",
      art: doc.art,
      category: doc.category ?? "",
      isMedical: Boolean(doc.is_medical),
      visibility: (doc.visibility as UploadFormState["visibility"]) ?? "internal",
      sourceProviderId: doc.source_provider_id ?? "",
      sourceInstitution: doc.source_institution ?? doc.source_provider_name ?? "",
      replacesDocumentId: doc.id,
      replacesDocumentName: doc.original_filename || doc.auto_name,
    });
    setUploadOpen(true);
  }

  return {
    uploadForm,
    setUploadForm,
    uploadOrders,
    uploadAppointments,
    uploadBusy,
    uploadError,
    uploadDuplicates,
    uploadMedicalLocked,
    intakeUploadItems,
    setIntakeUploadItems,
    intakeUploadBusy,
    intakeUploadError,
    setIntakeUploadError,
    intakeScanBusy,
    scanBridgeReady,
    intakeActionId,
    setIntakeActionId,
    assignPatientOpen,
    setAssignPatientOpen,
    assignPatientId,
    setAssignPatientId,
    assignPatientBusy,
    assignPatientError,
    setAssignPatientError,
    addIntakeUploadFiles,
    handleIntakeScan,
    handleIntakeBatchUpload,
    handleUploadFileChange,
    handleUpload,
    handleAssignSelectedToPatient,
    handleApplyClassificationSuggestion,
    openUploadNewVersion,
  };
}
