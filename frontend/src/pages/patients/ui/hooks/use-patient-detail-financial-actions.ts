import {
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";

import { toast } from "@/components/ui/toast";
import { clearApiCache } from "@/lib/api";
import { berlinLocalInputToIso } from "@/lib/app-time-zone";
import type { Lang, Translations } from "@/lib/i18n";
import {
  contractActionErrorMessage,
  validateContractStatusForm,
  validateCreateContractForm,
} from "@/pages/contracts/model/contracts-model";
import {
  invoiceConfirmationField,
  localizeInvoiceError,
} from "@/pages/invoices/model/invoice-errors";
import {
  canPickInvoiceStatus,
  isInvoiceReleased,
  statusChangeReasonKind,
} from "@/pages/invoices/model/invoice-model";

import {
  createFrameworkContract,
  createInvoiceDunningEvent,
  markPatientDocumentSigned,
  updateFrameworkContractStatus,
  updateInvoiceStatus,
  uploadPatientDocument,
} from "../../data/patient-detail-mutations";
import {
  INVOICE_STATUS_OPTIONS,
  blankContractForm,
  contractToForm,
  invoiceToStatusForm,
  nextDunningLevel,
  toOptional,
  type ContractFormState,
  type InvoiceStatus,
  type InvoiceStatusFormState,
} from "../../model/detail-page-helpers";
import { buildContractValidationMessages } from "../../model/detail-page-state";
import type {
  ContractItem,
  DunningEvent,
  InvoiceItem,
} from "../../model/detail-tab-types";
import { buildPatientFrameworkContractUploadFormData } from "../../model/sheet-forms";
import {
  SignedContractScanUploadError,
  canImportSignedContractScan,
  createSignedContractScanSaver,
  isAcceptedSignedContractScan,
  isSignedAtInFuture,
  notLaterThanNow,
  signedContractScanContentMatches,
  signedContractScanRefusalText,
} from "../../model/signed-contract-scan";
import { runWithFinally } from "../../model/async-task";
import { patientInvoiceStatusReasonTooShort } from "../sheets/patient-financial-dialogs";

const EMPTY_INVOICE_STATUS_OPTIONS: InvoiceStatus[] = [];

async function saveInvoiceStatusWithConfirmations({
  invoiceManageId,
  invoiceStatusForm,
  managedInvoiceReleased,
  lang,
  failedUpdateLabel,
}: {
  invoiceManageId: string;
  invoiceStatusForm: InvoiceStatusFormState;
  managedInvoiceReleased: boolean;
  lang: Lang;
  failedUpdateLabel: string;
}) {
  const confirmed: Record<string, boolean> = {};
  while (true) {
    try {
      await updateInvoiceStatus(invoiceManageId, {
        status: invoiceStatusForm.status,
        due_date: toOptional(invoiceStatusForm.dueDate),
        ...(managedInvoiceReleased
          ? { reason: toOptional(invoiceStatusForm.notes) }
          : { notes: toOptional(invoiceStatusForm.notes) }),
        ...confirmed,
      });
      return;
    } catch (error) {
      const field = invoiceConfirmationField(error);
      if (
        !field ||
        confirmed[field] ||
        !window.confirm(localizeInvoiceError(error, lang, failedUpdateLabel))
      ) {
        throw error;
      }
      confirmed[field] = true;
    }
  }
}

async function persistFrameworkContractCreate({
  patientId,
  contractCreateForm,
  contractSignedScanFile,
  clientReference,
  draftIdRef,
  saveSignedContractScan,
}: {
  patientId: string;
  contractCreateForm: ContractFormState;
  contractSignedScanFile: File | null;
  clientReference: string;
  draftIdRef: { current: string | null };
  saveSignedContractScan: (patientId: string, file: File, signedAtIso: string | null) => Promise<unknown>;
}): Promise<"invalid_scan" | "ok"> {
  if (contractSignedScanFile) {
    if (!(await signedContractScanContentMatches(contractSignedScanFile))) {
      return "invalid_scan";
    }
    const signedAtIso =
      berlinLocalInputToIso(contractCreateForm.signedAt) ??
      notLaterThanNow(berlinLocalInputToIso(`${contractCreateForm.validFrom}T12:00`));
    const contractId =
      draftIdRef.current ??
      (
        await createFrameworkContract({
          patient_id: patientId,
          status: "draft",
          valid_from: contractCreateForm.validFrom,
          client_reference: clientReference,
        })
      ).id;
    draftIdRef.current = contractId;
    await saveSignedContractScan(patientId, contractSignedScanFile, signedAtIso);
    await updateFrameworkContractStatus(contractId, {
      status: "signed",
      signed_at: signedAtIso,
    });
    clearApiCache("/documents");
    clearApiCache(`/patients/${patientId}/documents`);
    clearApiCache(`/patients/${patientId}/framework-contracts`);
    return "ok";
  }
  await createFrameworkContract({
    patient_id: patientId,
    status: contractCreateForm.status,
    valid_from: contractCreateForm.validFrom,
    signed_at: berlinLocalInputToIso(contractCreateForm.signedAt),
    client_reference: clientReference,
  });
  return "ok";
}

async function persistFrameworkContractStatusUpdate({
  patientId,
  contractStatusId,
  contractStatusForm,
  contractStatusScanFile,
  saveSignedContractScan,
}: {
  patientId: string | undefined;
  contractStatusId: string;
  contractStatusForm: ContractFormState;
  contractStatusScanFile: File | null;
  saveSignedContractScan: (patientId: string, file: File, signedAtIso: string | null) => Promise<unknown>;
}) {
  const signedAtIso = berlinLocalInputToIso(contractStatusForm.signedAt);
  if (patientId && contractStatusForm.status === "signed" && contractStatusScanFile) {
    await saveSignedContractScan(patientId, contractStatusScanFile, signedAtIso);
    clearApiCache("/documents");
    clearApiCache(`/patients/${patientId}/documents`);
  }
  await updateFrameworkContractStatus(contractStatusId, {
    status: contractStatusForm.status,
    signed_at: signedAtIso,
  });
  if (patientId) clearApiCache(`/patients/${patientId}/framework-contracts`);
}

type UsePatientDetailFinancialActionsParams = {
  id: string | undefined;
  userRole: string | undefined;
  lang: Lang;
  t: Translations;
  l: (key: string) => string;
  invoices: InvoiceItem[];
  dunningEvents: DunningEvent[];
  appendDunningEvent: (event: DunningEvent) => void;
  preloadOverlayLayers: () => void;
  reload: () => void;
  contractBusy: boolean;
  contractCreateForm: ContractFormState;
  contractStatusId: string;
  contractStatusForm: ContractFormState;
  invoiceBusy: boolean;
  invoiceManageId: string;
  invoiceStatusForm: InvoiceStatusFormState;
  dunningBusy: boolean;
  dunningNote: string;
  setTabActionError: (value: SetStateAction<string>) => void;
  setContractCreateOpen: (value: SetStateAction<boolean>) => void;
  setContractCreateForm: (value: SetStateAction<ContractFormState>) => void;
  setContractBusy: (value: SetStateAction<boolean>) => void;
  setContractStatusId: (value: SetStateAction<string>) => void;
  setContractStatusForm: (value: SetStateAction<ContractFormState>) => void;
  setInvoiceManageId: (value: SetStateAction<string>) => void;
  setInvoiceStatusForm: (value: SetStateAction<InvoiceStatusFormState>) => void;
  setInvoiceBusy: (value: SetStateAction<boolean>) => void;
  setDunningBusy: (value: SetStateAction<boolean>) => void;
  setDunningNote: (value: SetStateAction<string>) => void;
};

export function usePatientDetailFinancialActions({
  id,
  userRole,
  lang,
  t,
  l,
  invoices,
  dunningEvents,
  appendDunningEvent,
  preloadOverlayLayers,
  reload,
  contractBusy,
  contractCreateForm,
  contractStatusId,
  contractStatusForm,
  invoiceBusy,
  invoiceManageId,
  invoiceStatusForm,
  dunningBusy,
  dunningNote,
  setTabActionError,
  setContractCreateOpen,
  setContractCreateForm,
  setContractBusy,
  setContractStatusId,
  setContractStatusForm,
  setInvoiceManageId,
  setInvoiceStatusForm,
  setInvoiceBusy,
  setDunningBusy,
  setDunningNote,
}: UsePatientDetailFinancialActionsParams) {
  const [contractError, setContractError] = useState("");
  const [invoiceStatusError, setInvoiceStatusError] = useState("");
  const [dunningError, setDunningError] = useState("");
  const [contractSignedScanFile, setContractSignedScanFile] = useState<File | null>(null);
  const [contractStatusScanFile, setContractStatusScanFile] = useState<File | null>(null);

  const contractCreateInFlightRef = useRef(false);
  const contractCreateClientRef = useRef<string | null>(null);
  const contractCreateDraftIdRef = useRef<string | null>(null);
  const invoiceStatusInFlightRef = useRef(false);
  const dunningCreateInFlightRef = useRef(false);

  const contractValidationMessages = useMemo(
    () => buildContractValidationMessages(lang, t),
    [lang, t],
  );

  const [saveSignedContractScan] = useState(() =>
    createSignedContractScanSaver({
      upload: (patientId, file) =>
        uploadPatientDocument(buildPatientFrameworkContractUploadFormData(patientId, file)),
      markSigned: (documentId, signedAtIso) =>
        markPatientDocumentSigned(documentId, {
          compliance_kind: "framework_contract",
          signed_at: signedAtIso,
        }),
    }),
  );

  const mayImportSignedContractScan = canImportSignedContractScan(userRole);

  function contractScanAwareErrorMessage(error: unknown, fallback: string) {
    if (error instanceof SignedContractScanUploadError) {
      return (
        signedContractScanRefusalText(error.reason, l("patient_contract_scan_refused")) ??
        contractActionErrorMessage(error.reason, contractValidationMessages, fallback)
      );
    }
    return contractActionErrorMessage(error, contractValidationMessages, fallback);
  }

  async function handleCreateContract(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (contractBusy || contractCreateInFlightRef.current) return;
    if (!id) return;
    if (contractSignedScanFile && contractSignedScanFile.size > 25 * 1024 * 1024) {
      setContractError(
        lang === "de"
          ? "Die Datei darf höchstens 25 MB groß sein."
          : "Размер файла не должен превышать 25 МБ.",
      );
      return;
    }
    if (contractSignedScanFile && !isAcceptedSignedContractScan(contractSignedScanFile)) {
      setContractError(l("patient_contract_scan_type"));
      return;
    }
    const validationError = validateCreateContractForm(
      { ...contractCreateForm, patientId: id, conditionsText: "" },
      contractValidationMessages,
    );
    if (validationError) {
      setContractError(validationError);
      return;
    }
    if (isSignedAtInFuture(berlinLocalInputToIso(contractCreateForm.signedAt))) {
      setContractError(l("api_contracts_signed_at_in_future"));
      return;
    }
    const clientReference = contractCreateClientRef.current ?? crypto.randomUUID();
    contractCreateClientRef.current = clientReference;
    contractCreateInFlightRef.current = true;
    setContractBusy(true);
    setContractError("");
    setTabActionError("");
    await runWithFinally(
      async () => {
        try {
          const outcome = await persistFrameworkContractCreate({
            patientId: id,
            contractCreateForm,
            contractSignedScanFile,
            clientReference,
            draftIdRef: contractCreateDraftIdRef,
            saveSignedContractScan,
          });
          if (outcome === "invalid_scan") {
            setContractError(l("patient_contract_scan_type"));
            return;
          }
          toast.success(t.common_active);
          contractCreateClientRef.current = null;
          contractCreateDraftIdRef.current = null;
          setContractSignedScanFile(null);
          setContractCreateOpen(false);
          setContractCreateForm(blankContractForm());
          reload();
        } catch (error) {
          setContractError(contractScanAwareErrorMessage(error, t.common_failed_create));
        }
      },
      () => {
        contractCreateInFlightRef.current = false;
        setContractBusy(false);
      },
    );
  }

  function openContractStatusEditor(contract: ContractItem) {
    preloadOverlayLayers();
    setContractError("");
    setContractStatusScanFile(null);
    setContractStatusId(contract.id);
    setContractStatusForm(contractToForm(contract));
  }

  function openCreateContract() {
    preloadOverlayLayers();
    contractCreateClientRef.current = crypto.randomUUID();
    contractCreateDraftIdRef.current = null;
    setContractSignedScanFile(null);
    setContractError("");
    setContractCreateOpen(true);
  }

  function handleCloseContractStatus() {
    setContractError("");
    setContractStatusScanFile(null);
    setContractStatusId("");
  }

  function handleContractCreateOpenChange(open: boolean) {
    if (!open) {
      const leftDraft = contractCreateDraftIdRef.current !== null;
      contractCreateClientRef.current = null;
      contractCreateDraftIdRef.current = null;
      setContractSignedScanFile(null);
      if (leftDraft) {
        if (id) {
          clearApiCache("/documents");
          clearApiCache(`/patients/${id}/documents`);
          clearApiCache(`/patients/${id}/framework-contracts`);
        }
        reload();
      }
    }
    setContractError("");
    setContractCreateOpen(open);
  }

  async function handleSaveContractStatus(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!contractStatusId) return;
    if (contractStatusScanFile && contractStatusScanFile.size > 25 * 1024 * 1024) {
      setContractError(
        lang === "de"
          ? "Die Datei darf höchstens 25 MB groß sein."
          : "Размер файла не должен превышать 25 МБ.",
      );
      return;
    }
    if (
      contractStatusForm.status === "signed" &&
      contractStatusScanFile &&
      !isAcceptedSignedContractScan(contractStatusScanFile)
    ) {
      setContractError(l("patient_contract_scan_type"));
      return;
    }
    const validationError = validateContractStatusForm(
      { ...contractStatusForm, conditionsText: "" },
      contractValidationMessages,
    );
    if (validationError) {
      setContractError(validationError);
      return;
    }
    if (isSignedAtInFuture(berlinLocalInputToIso(contractStatusForm.signedAt))) {
      setContractError(l("api_contracts_signed_at_in_future"));
      return;
    }
    setContractBusy(true);
    setContractError("");
    setTabActionError("");
    await runWithFinally(
      async () => {
        try {
          await persistFrameworkContractStatusUpdate({
            patientId: id,
            contractStatusId,
            contractStatusForm,
            contractStatusScanFile,
            saveSignedContractScan,
          });
          toast.success(t.common_active);
          setContractStatusScanFile(null);
          setContractStatusId("");
          setContractStatusForm(blankContractForm());
          reload();
        } catch (error) {
          setContractError(contractScanAwareErrorMessage(error, t.common_failed_update));
        }
      },
      () => {
        setContractBusy(false);
      },
    );
  }

  function openInvoiceManager(invoice: InvoiceItem) {
    preloadOverlayLayers();
    setInvoiceStatusError("");
    setDunningError("");
    setInvoiceManageId(invoice.id);
    setInvoiceStatusForm(invoiceToStatusForm(invoice));
    setDunningNote("");
  }

  function handleCloseInvoiceManager() {
    setInvoiceStatusError("");
    setDunningError("");
    setInvoiceManageId("");
  }

  const managedInvoice = invoiceManageId
    ? invoices.find((invoice) => invoice.id === invoiceManageId)
    : undefined;
  const managedInvoiceReleased = Boolean(managedInvoice && isInvoiceReleased(managedInvoice));
  const invoiceStatusNeedsReason = Boolean(
    managedInvoice && statusChangeReasonKind(managedInvoice, invoiceStatusForm.status),
  );
  const managedInvoiceStatus = managedInvoice?.status ?? "";
  const availableInvoiceStatusOptions = useMemo(
    () =>
      invoiceManageId
        ? INVOICE_STATUS_OPTIONS.filter((status) =>
            canPickInvoiceStatus(managedInvoiceStatus, status),
          )
        : EMPTY_INVOICE_STATUS_OPTIONS,
    [invoiceManageId, managedInvoiceStatus],
  );

  function handleInvoiceStatusValueChange(value: string) {
    const nextStatus = value as InvoiceStatus;
    setInvoiceStatusForm((current) => {
      if (managedInvoice && managedInvoiceReleased) {
        const wasReason = Boolean(statusChangeReasonKind(managedInvoice, current.status));
        const needsReason = Boolean(statusChangeReasonKind(managedInvoice, nextStatus));
        if (!wasReason && needsReason) {
          return { ...current, status: nextStatus, notes: "" };
        }
        if (wasReason && !needsReason) {
          return { ...current, status: nextStatus, notes: managedInvoice.notes ?? "" };
        }
      }
      return { ...current, status: nextStatus };
    });
  }

  async function handleSaveInvoiceStatus(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (invoiceBusy || invoiceStatusInFlightRef.current) return;
    if (!invoiceManageId) return;
    if (patientInvoiceStatusReasonTooShort(invoiceStatusNeedsReason, invoiceStatusForm.notes)) {
      return;
    }
    invoiceStatusInFlightRef.current = true;
    setInvoiceBusy(true);
    setInvoiceStatusError("");
    setTabActionError("");
    await runWithFinally(
      async () => {
        try {
          await saveInvoiceStatusWithConfirmations({
            invoiceManageId,
            invoiceStatusForm,
            managedInvoiceReleased,
            lang,
            failedUpdateLabel: t.common_failed_update,
          });
          toast.success(t.common_active);
          setInvoiceStatusError("");
          setDunningError("");
          setInvoiceManageId("");
          reload();
        } catch (error) {
          setInvoiceStatusError(localizeInvoiceError(error, lang, t.common_failed_update));
        }
      },
      () => {
        invoiceStatusInFlightRef.current = false;
        setInvoiceBusy(false);
      },
    );
  }

  async function handleCreateDunning() {
    if (dunningBusy || dunningCreateInFlightRef.current) return;
    const nextLevel = nextDunningLevel(dunningEvents);
    if (!invoiceManageId || !nextLevel) return;
    dunningCreateInFlightRef.current = true;
    setDunningBusy(true);
    setDunningError("");
    setTabActionError("");
    await runWithFinally(
      async () => {
        try {
          const created = await createInvoiceDunningEvent<DunningEvent>(invoiceManageId, {
            level: nextLevel,
            note: toOptional(dunningNote),
          });
          appendDunningEvent(created);
          setDunningNote("");
          toast.success(t.common_active);
          reload();
        } catch (error) {
          setDunningError(localizeInvoiceError(error, lang, t.common_failed_create));
        }
      },
      () => {
        dunningCreateInFlightRef.current = false;
        setDunningBusy(false);
      },
    );
  }

  return {
    contractError,
    invoiceStatusError,
    dunningError,
    contractSignedScanFile,
    setContractSignedScanFile,
    contractStatusScanFile,
    setContractStatusScanFile,
    mayImportSignedContractScan,
    managedInvoice,
    managedInvoiceReleased,
    invoiceStatusNeedsReason,
    availableInvoiceStatusOptions,
    openCreateContract,
    openContractStatusEditor,
    handleCloseContractStatus,
    handleContractCreateOpenChange,
    handleCreateContract,
    handleSaveContractStatus,
    openInvoiceManager,
    handleCloseInvoiceManager,
    handleInvoiceStatusValueChange,
    handleSaveInvoiceStatus,
    handleCreateDunning,
  };
}
