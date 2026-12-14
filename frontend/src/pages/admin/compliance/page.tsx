import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";
import { RefreshCcw } from "lucide-react";
import { useSearchParams } from "react-router-dom";

import { AdminGuideButton } from "@/components/admin-guide";
import { ReadOnlyBanner } from "@/components/read-only-scope";
import { Banner, PageHeader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { ApiRequestError, clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useRealtimeSubscription } from "@/lib/realtime";
import {
  createPatientPrivacyRequest,
  downloadPatientComplianceExport,
  executeCompliancePrivacyRequest,
  fetchCompliancePrivacyQueue,
  fetchPatientCompliancePrivacyRequests,
  reviewCompliancePrivacyRequest,
} from "@/pages/admin/data/admin-api";
import { IncidentRegisterSection } from "@/pages/admin/ui/incident-register-section";
import { PatientPrivacySections } from "@/pages/admin/ui/patient-privacy-sections";
import { privacyExecutionSummary } from "@/pages/admin-compliance-execution";
import {
  canExportPatientData,
  canWritePrivacyRegister,
  privacyRequestErrorMessage,
  registerPatientReady,
  resolveActivePatientLabel,
} from "@/pages/admin-compliance.helpers";

import {
  fetchCompliancePatientOptions,
  fetchCompliancePatientSummary,
} from "./data/compliance-patient-api";
import {
  COMPLIANCE_REALTIME_EVENTS,
  adminComplianceReducer,
  computePrivacyCounters,
  createAdminComplianceFieldPatch,
  createInitialAdminComplianceState,
  type AdminComplianceState,
  type LoadedPatientSummary,
  type PatientOption,
  type PrivacyRequestRecord,
  type PrivacyRequestSource,
  type PrivacyRequestType,
  type PrivacyReviewAction,
  type PrivacySheetPatient,
} from "./model/compliance-model";
import { PatientExportSection } from "./ui/sections/patient-export-section";
import { PatientPrivacyWorkspaceSection } from "./ui/sections/patient-privacy-workspace-section";
import { PrivacyReviewQueueSection } from "./ui/sections/privacy-review-queue-section";

const LazyCreatePrivacyRequestDialog = lazy(async () => {
  const mod = await import("./ui/sheets/create-privacy-request-dialog");
  return { default: mod.CreatePrivacyRequestDialog };
});

const LazyReviewPrivacyRequestDialog = lazy(async () => {
  const mod = await import("./ui/sheets/review-privacy-request-dialog");
  return { default: mod.ReviewPrivacyRequestDialog };
});

function useAdminCompliancePageContent() {
  const { t } = useLang();
  const { user } = useAuth();
  const readOnly = !canWritePrivacyRegister(user);
  const [searchParams, setSearchParams] = useSearchParams();
  const patientParam = searchParams.get("patient") ?? "";

  const [complianceState, dispatchComplianceState] = useReducer(
    adminComplianceReducer,
    patientParam,
    createInitialAdminComplianceState,
  );
  const {
    actionError,
    activePatientId,
    exportResult,
    patientError,
    patientInput,
    patientLoading,
    patientPrivacyRequests,
    privacyActionBusy,
    privacyCreateBusy,
    privacyQueue,
    privacyQueueLoading,
    privacyReason,
    privacyRequestSource,
    privacyRequestType,
    privacySheetOpen,
    reviewSheetRecord,
  } = complianceState;

  const setComplianceField = <K extends keyof AdminComplianceState>(
    field: K,
    nextValue: SetStateAction<AdminComplianceState[K]>,
  ) => dispatchComplianceState(createAdminComplianceFieldPatch(field, nextValue));

  const setPrivacyQueue = (nextValue: SetStateAction<PrivacyRequestRecord[]>) =>
    setComplianceField("privacyQueue", nextValue);
  const setPrivacyQueueLoading = (nextValue: SetStateAction<boolean>) =>
    setComplianceField("privacyQueueLoading", nextValue);
  const setPatientInput = (nextValue: SetStateAction<string>) =>
    setComplianceField("patientInput", nextValue);
  const setActivePatientId = (nextValue: SetStateAction<string>) =>
    setComplianceField("activePatientId", nextValue);
  const setPatientPrivacyRequests = (nextValue: SetStateAction<PrivacyRequestRecord[]>) =>
    setComplianceField("patientPrivacyRequests", nextValue);
  const setPatientLoading = (nextValue: SetStateAction<boolean>) =>
    setComplianceField("patientLoading", nextValue);
  const setPatientError = (nextValue: SetStateAction<string>) =>
    setComplianceField("patientError", nextValue);
  const setPrivacyRequestType = (nextValue: SetStateAction<PrivacyRequestType | "">) =>
    setComplianceField("privacyRequestType", nextValue);
  const setPrivacyRequestSource = (nextValue: SetStateAction<PrivacyRequestSource | "">) =>
    setComplianceField("privacyRequestSource", nextValue);
  const setPrivacyReason = (nextValue: SetStateAction<string>) =>
    setComplianceField("privacyReason", nextValue);
  const setPrivacyCreateBusy = (nextValue: SetStateAction<boolean>) =>
    setComplianceField("privacyCreateBusy", nextValue);
  const setPrivacyActionBusy = (nextValue: SetStateAction<string | null>) =>
    setComplianceField("privacyActionBusy", nextValue);
  const setPrivacySheetOpen = (nextValue: SetStateAction<boolean>) =>
    setComplianceField("privacySheetOpen", nextValue);
  const setReviewSheetRecord = (nextValue: SetStateAction<PrivacyRequestRecord | null>) =>
    setComplianceField("reviewSheetRecord", nextValue);
  const setExportResult = (nextValue: SetStateAction<string | null>) =>
    setComplianceField("exportResult", nextValue);
  const setActionError = (nextValue: SetStateAction<string>) =>
    setComplianceField("actionError", nextValue);

  const privacyCounters = useMemo(() => computePrivacyCounters(privacyQueue), [privacyQueue]);

  const syncPatientQuery = useCallback(
    (value: string) => {
      const normalized = value.trim();
      const current = searchParams.get("patient") ?? "";
      if (normalized === current) {
        return;
      }

      const next = new URLSearchParams(searchParams);
      if (normalized) {
        next.set("patient", normalized);
      } else {
        next.delete("patient");
      }
      setSearchParams(next, { replace: true });
    },
    [searchParams, setSearchParams],
  );

  const loadPrivacyQueue = useCallback(async () => {
    setPrivacyQueueLoading(true);
    try {
      const items = await fetchCompliancePrivacyQueue<PrivacyRequestRecord>();
      setPrivacyQueue(items);
    } catch {
      setPrivacyQueue([]);
    } finally {
      setPrivacyQueueLoading(false);
    }
  }, []);

  const requestedPatientRef = useRef("");
  const loadPatientWorkspace = useCallback(
    async (patientId: string) => {
      requestedPatientRef.current = patientId;
      setPatientLoading(true);
      setPatientError("");
      const stillRequested = () => requestedPatientRef.current === patientId;

      try {
        const privacyRequests =
          await fetchPatientCompliancePrivacyRequests<PrivacyRequestRecord>(patientId);
        if (stillRequested()) setPatientPrivacyRequests(privacyRequests);
      } catch (error) {
        if (stillRequested()) {
          setPatientPrivacyRequests([]);
          setPatientError(privacyRequestErrorMessage(error, t));
        }
      } finally {
        if (stillRequested()) setPatientLoading(false);
      }
    },
    [t],
  );

  const [decisionReason, setDecisionReason] = useState("");
  const [reviewNote, setReviewNote] = useState("");
  const [restrictDuringBusinessHold, setRestrictDuringBusinessHold] = useState(false);
  const [patientOptions, setPatientOptions] = useState<PatientOption[]>([]);
  const [patientOptionsLoaded, setPatientOptionsLoaded] = useState(false);
  const patientPickerPath = hasCapability(user, "patients.view")
    ? "/patients"
    : "/admin/compliance/patient-lookup";
  useEffect(() => {
    let cancelled = false;
    void fetchCompliancePatientOptions(patientPickerPath)
      .then((options) => {
        if (!cancelled) setPatientOptions(options);
      })
      .catch(() => undefined)
      .finally(() => {
        if (!cancelled) setPatientOptionsLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, [patientPickerPath]);

  const [loadedPatient, setLoadedPatient] = useState<LoadedPatientSummary | null>(null);
  const knownPatientLabel = resolveActivePatientLabel(
    activePatientId,
    patientOptions,
    patientPrivacyRequests,
  );
  const needsPatientLookup =
    Boolean(activePatientId) && patientOptionsLoaded && !patientLoading && !knownPatientLabel;
  useEffect(() => {
    if (!needsPatientLookup || loadedPatient?.id === activePatientId) return;
    let cancelled = false;
    void fetchCompliancePatientSummary(activePatientId)
      .then((summary) => {
        if (!cancelled) setLoadedPatient(summary);
      })
      .catch(() => {
        if (!cancelled) setLoadedPatient({ id: activePatientId });
      });
    return () => {
      cancelled = true;
    };
  }, [activePatientId, loadedPatient?.id, needsPatientLookup]);
  const activePatientLabel =
    knownPatientLabel ||
    resolveActivePatientLabel(
      activePatientId,
      [],
      [],
      loadedPatient?.id === activePatientId ? loadedPatient : null,
    ) ||
    "—";

  useEffect(() => {
    void loadPrivacyQueue();
  }, [loadPrivacyQueue]);

  useEffect(() => {
    if (!patientParam || requestedPatientRef.current === patientParam) {
      return;
    }

    setPatientInput(patientParam);
    setActivePatientId(patientParam);
    void loadPatientWorkspace(patientParam);
  }, [loadPatientWorkspace, patientParam]);

  const refreshWorkspace = useCallback(async () => {
    await Promise.all([
      loadPrivacyQueue(),
      activePatientId ? loadPatientWorkspace(activePatientId) : Promise.resolve(),
    ]);
  }, [activePatientId, loadPatientWorkspace, loadPrivacyQueue]);

  useRealtimeSubscription(COMPLIANCE_REALTIME_EVENTS, () => {
    clearApiCache("/admin/compliance/privacy-requests");
    if (activePatientId) {
      clearApiCache(`/admin/compliance/patient/${activePatientId}`);
    }
    void refreshWorkspace();
  });

  const selectPatient = (value: string) => {
    const targetPatientId = value.trim();
    setPatientInput(targetPatientId);
    setActionError("");

    if (!targetPatientId) {
      requestedPatientRef.current = "";
      setActivePatientId("");
      setPatientPrivacyRequests([]);
      setPatientError("");
      setPatientLoading(false);
      syncPatientQuery("");
      return;
    }

    setActivePatientId(targetPatientId);
    setPatientPrivacyRequests([]);
    syncPatientQuery(targetPatientId);
    void loadPatientWorkspace(targetPatientId);
  };

  const handleLoadPatientRegister = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    selectPatient(patientInput);
  };

  const patientReady = registerPatientReady({
    activePatientId,
    pickedPatientId: patientInput,
    loading: patientLoading,
    error: patientError,
  });
  const [privacySheetPatient, setPrivacySheetPatient] = useState<PrivacySheetPatient | null>(null);

  const handleCreatePrivacyRequest = async () => {
    const target = privacySheetPatient;
    if (!target?.id) {
      setActionError(t.compliance_uuid_required);
      return;
    }

    if (!privacyRequestType || !privacyRequestSource) {
      return;
    }

    setPrivacyCreateBusy(true);
    setActionError("");

    try {
      await createPatientPrivacyRequest(target.id, {
        request_type: privacyRequestType,
        source: privacyRequestSource,
        reason: privacyReason.trim() || undefined,
      });

      setPrivacyReason("");
      setPrivacyRequestType("");
      setPrivacyRequestSource("");
      setPrivacySheetOpen(false);
      setPrivacySheetPatient(null);
      await Promise.all([
        loadPrivacyQueue(),
        requestedPatientRef.current === target.id
          ? loadPatientWorkspace(target.id)
          : Promise.resolve(),
      ]);
    } catch (error) {
      setActionError(privacyRequestErrorMessage(error, t));
    } finally {
      setPrivacyCreateBusy(false);
    }
  };

  const handleReviewPrivacyRequest = async (
    requestId: string,
    patientId: string,
    action: PrivacyReviewAction,
  ) => {
    const busyToken = `${requestId}:${action}`;
    setPrivacyActionBusy(busyToken);
    setActionError("");

    try {
      await reviewCompliancePrivacyRequest(requestId, {
        action,
        reason: action === "approve" ? undefined : decisionReason.trim() || undefined,
        note: reviewNote.trim() || undefined,
        restrict_processing: action === "hold" ? restrictDuringBusinessHold : undefined,
      });
      setDecisionReason("");
      setReviewNote("");
      setRestrictDuringBusinessHold(false);

      await Promise.all([
        loadPrivacyQueue(),
        activePatientId === patientId ? loadPatientWorkspace(patientId) : Promise.resolve(),
      ]);
      return true;
    } catch (error) {
      setActionError(privacyRequestErrorMessage(error, t));
      return false;
    } finally {
      setPrivacyActionBusy(null);
    }
  };

  const handleExecutePrivacyRequest = async (
    requestId: string,
    patientId: string,
    requestType: string,
  ) => {
    if (requestType === "erasure" && !window.confirm(t.compliance_anonymize_confirm)) {
      return false;
    }

    const busyToken = `${requestId}:execute`;
    setPrivacyActionBusy(busyToken);
    setActionError("");

    try {
      const payload = await executeCompliancePrivacyRequest<unknown>(requestId);
      setExportResult(privacyExecutionSummary(payload, t.uiText));

      await Promise.all([
        loadPrivacyQueue(),
        activePatientId === patientId ? loadPatientWorkspace(patientId) : Promise.resolve(),
      ]);
      return true;
    } catch (error) {
      setActionError(privacyRequestErrorMessage(error, t));
      return false;
    } finally {
      setPrivacyActionBusy(null);
    }
  };

  const latestReviewRecord = reviewSheetRecord
    ? (privacyQueue.find((record) => record.id === reviewSheetRecord.id) ??
      patientPrivacyRequests.find((record) => record.id === reviewSheetRecord.id) ??
      reviewSheetRecord)
    : null;

  const doExport = async () => {
    const targetPatientId = patientReady ? activePatientId.trim() : "";
    if (!targetPatientId) {
      setActionError(t.compliance_uuid_required);
      return;
    }

    setActionError("");
    setExportResult(null);

    try {
      const filename = await downloadPatientComplianceExport(targetPatientId);
      setExportResult(`${t.compliance_downloaded} ${filename}`);
    } catch (error) {
      const message =
        error instanceof ApiRequestError && error.status === 403
          ? t.uiText.compliance_export_forbidden
          : error instanceof Error
            ? error.message
            : String(error);
      setExportResult(`${t.admin_system_export_error_prefix}: ${message}`);
    }
  };

  const handleOpenReviewSheet = useCallback((record: PrivacyRequestRecord) => {
    setActionError("");
    setDecisionReason("");
    setRestrictDuringBusinessHold(false);
    setReviewSheetRecord(record);
  }, []);

  const exportResultIsError =
    exportResult?.startsWith(`${t.admin_system_export_error_prefix}:`) ?? false;

  return (
    <div className="space-y-3">
      <PageHeader
        title={t.compliance_title}
        description={t.compliance_subtitle}
        actions={
          <>
            <AdminGuideButton title={t.compliance_title} description={t.compliance_subtitle} />
            <Button
              type="button"
              variant="outline"
              className="h-8 gap-1.5 rounded-lg bg-card px-3 text-xs"
              disabled={privacyQueueLoading}
              onClick={() => void refreshWorkspace()}
            >
              <RefreshCcw className="size-3.5" />
              {t.common_refresh}
            </Button>
          </>
        }
      />

      <div className="min-w-0 space-y-3" data-testid="compliance-workspace">
        {readOnly ? <ReadOnlyBanner /> : null}
        {actionError ? <Banner tone="error">{actionError}</Banner> : null}

        <PatientPrivacyWorkspaceSection
          readOnly={readOnly}
          activePatientId={activePatientId}
          activePatientLabel={activePatientLabel}
          patientInput={patientInput}
          patientOptions={patientOptions}
          patientError={patientError}
          patientLoading={patientLoading}
          patientReady={patientReady}
          privacyCreateBusy={privacyCreateBusy}
          patientPrivacyRequests={patientPrivacyRequests}
          onSelectPatient={selectPatient}
          onPatientInputChange={setPatientInput}
          onLoadPatientRegister={handleLoadPatientRegister}
          onOpenCreateRequest={() => {
            setActionError("");
            setPrivacySheetPatient({ id: activePatientId, label: activePatientLabel });
            setPrivacySheetOpen(true);
          }}
        />

        <PatientExportSection
          canExport={canExportPatientData(user?.role)}
          activePatientLabel={activePatientLabel}
          patientReady={patientReady}
          exportResult={exportResult}
          exportResultIsError={exportResultIsError}
          onExport={() => void doExport()}
        />

        <PrivacyReviewQueueSection
          privacyQueue={privacyQueue}
          privacyQueueLoading={privacyQueueLoading}
          privacyCounters={privacyCounters}
          privacyActionBusy={privacyActionBusy}
          userRole={user?.role}
          onOpenReviewSheet={handleOpenReviewSheet}
        />

        {privacySheetOpen && privacySheetPatient !== null ? (
          <Suspense fallback={null}>
            <LazyCreatePrivacyRequestDialog
              open={privacySheetOpen}
              patient={privacySheetPatient}
              actionError={actionError}
              privacyRequestType={privacyRequestType}
              privacyRequestSource={privacyRequestSource}
              privacyReason={privacyReason}
              privacyCreateBusy={privacyCreateBusy}
              onOpenChange={(open) => {
                setPrivacySheetOpen(open);
                if (!open) setPrivacySheetPatient(null);
              }}
              onRequestTypeChange={setPrivacyRequestType}
              onRequestSourceChange={setPrivacyRequestSource}
              onReasonChange={setPrivacyReason}
              onSubmit={() => void handleCreatePrivacyRequest()}
            />
          </Suspense>
        ) : null}

        {reviewSheetRecord !== null && latestReviewRecord !== null ? (
          <Suspense fallback={null}>
            <LazyReviewPrivacyRequestDialog
              open={reviewSheetRecord !== null}
              record={reviewSheetRecord}
              latestRecord={latestReviewRecord}
              readOnly={readOnly}
              userRole={user?.role}
              actionError={actionError}
              privacyActionBusy={privacyActionBusy}
              decisionReason={decisionReason}
              reviewNote={reviewNote}
              restrictDuringBusinessHold={restrictDuringBusinessHold}
              onOpenChange={(open) => !open && setReviewSheetRecord(null)}
              onClose={() => setReviewSheetRecord(null)}
              onDecisionReasonChange={setDecisionReason}
              onReviewNoteChange={setReviewNote}
              onRestrictDuringBusinessHoldChange={setRestrictDuringBusinessHold}
              onRecordedStep={() => void loadPrivacyQueue()}
              onReview={handleReviewPrivacyRequest}
              onExecute={handleExecutePrivacyRequest}
            />
          </Suspense>
        ) : null}

        <PatientPrivacySections
          patientId={activePatientId}
          patientLabel={activePatientLabel}
          canManageConsents={user?.role === "ceo" || user?.role === "patient_manager"}
          canViewConsents={
            user?.role === "ceo" ||
            user?.role === "patient_manager" ||
            hasCapability(user, "compliance.view")
          }
          actionsDisabled={!patientReady}
        />

        <IncidentRegisterSection
          canManage={user?.role === "ceo" || user?.role === "it_admin"}
          canView={hasCapability(user, "compliance.view")}
        />
      </div>
    </div>
  );
}

export function AdminCompliancePage(...args: Parameters<typeof useAdminCompliancePageContent>) {
  return useAdminCompliancePageContent(...args);
}
