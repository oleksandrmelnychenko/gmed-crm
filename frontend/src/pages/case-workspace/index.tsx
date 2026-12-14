import { Suspense, lazy, useEffect, useMemo, useState } from "react";
import { Archive, BriefcaseMedical, LoaderCircle } from "lucide-react";
import { useParams, useSearchParams } from "react-router-dom";

import { SectionHeading } from "@/components/ui/section-heading";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { apiFetch } from "@/lib/api";
import {
  formatEnumLabelFromKeys,
  t as translateCatalog,
  useLang,
  type Translations,
} from "@/lib/i18n";
import { CASE_STATUS_LABEL_KEYS } from "@/lib/i18n/catalogs/cases-clinical";
import { cn } from "@/lib/utils";
import {
  daysInStatus,
  daysInStatusLabel,
} from "@/pages/leads/appearance/status-appearance";

import { CaseWorkspaceProvider, useCaseWorkspace } from "./context";
import { OverviewSection } from "./overview-section";
import { useSelectedCaseSpecialization } from "./subject-store";
import {
  CASE_RECORD_SECTION_KEYS,
  type CaseSectionKey,
  normalizeCaseSectionKey,
} from "./sections";

const LazyCardiologySection = lazy(() =>
  import("./cardiology-section").then((m) => ({ default: m.CardiologySection })),
);
const LazyGastroenterologySection = lazy(() =>
  import("./gastroenterology-section").then((m) => ({
    default: m.GastroenterologySection,
  })),
);
const LazyHistorySection = lazy(() =>
  import("./history-section").then((m) => ({ default: m.HistorySection })),
);
const LazyNeurologySection = lazy(() =>
  import("./neurology-section").then((m) => ({ default: m.NeurologySection })),
);
const LazyOrthopedicsSection = lazy(() =>
  import("./orthopedics-section").then((m) => ({ default: m.OrthopedicsSection })),
);
const LazyPainSection = lazy(() =>
  import("./pain-section").then((m) => ({ default: m.PainSection })),
);
const LazyPulmonologySection = lazy(() =>
  import("./pulmonology-section").then((m) => ({ default: m.PulmonologySection })),
);
const LazySpecializationDiagnosesSection = lazy(() =>
  import("./specialization-diagnoses-section").then((m) => ({
    default: m.SpecializationDiagnosesSection,
  })),
);
const LazySymptomsSection = lazy(() =>
  import("./symptoms-section").then((m) => ({ default: m.SymptomsSection })),
);
const LazyUrologySection = lazy(() =>
  import("./urology-section").then((m) => ({ default: m.UrologySection })),
);
const LazyCaseRecordAnamneseSection = lazy(() =>
  import("./patient-record-sections").then((m) => ({
    default: m.CaseRecordAnamneseSection,
  })),
);
const LazyCaseRecordDiagnosesSection = lazy(() =>
  import("./patient-record-sections").then((m) => ({
    default: m.CaseRecordDiagnosesSection,
  })),
);
const LazyCaseRecordMedicationsSection = lazy(() =>
  import("./patient-record-sections").then((m) => ({
    default: m.CaseRecordMedicationsSection,
  })),
);
const LazyCaseRecordAllergiesSection = lazy(() =>
  import("./patient-record-sections").then((m) => ({
    default: m.CaseRecordAllergiesSection,
  })),
);
const LazyCaseRecordBefundeSection = lazy(() =>
  import("./patient-record-sections").then((m) => ({
    default: m.CaseRecordBefundeSection,
  })),
);
const LazyCaseRecordProceduresSection = lazy(() =>
  import("./patient-record-sections").then((m) => ({
    default: m.CaseRecordProceduresSection,
  })),
);
const LazyCaseRecordVerlaufSection = lazy(() =>
  import("./patient-record-sections").then((m) => ({
    default: m.CaseRecordVerlaufSection,
  })),
);

type CasePatientSummary = {
  id: string;
  patient_id?: string | null;
  first_name?: string | null;
  last_name?: string | null;
};

const STATUS_BADGE_CLASS: Record<string, string> = {
  open: "border-emerald-200 bg-emerald-50 text-emerald-700",
  in_progress: "border-amber-200 bg-amber-50 text-amber-700",
  closed: "border-border/60 bg-muted/25 text-muted-foreground",
};

const CASE_CLOSE_REASONS = ["abgeschlossen", "abgebrochen", "dublette"] as const;

function caseStatusLabel(status: string, labels: Translations) {
  return formatEnumLabelFromKeys(status, CASE_STATUS_LABEL_KEYS, labels);
}

function tri(lang: string, key: string) {
  const catalog = translateCatalog(lang === "de" ? "de" : "ru");
  return catalog.uiText[key] ?? key;
}

function closeReasonLabel(reason: string, lang: string) {
  return tri(lang, `case_ws_close_reason_${reason}`);
}

function SectionLoadingFallback() {
  const { t } = useLang();
  return (
    <div className="flex min-h-[200px] items-center justify-center rounded-xl border border-border/50 bg-card text-sm text-muted-foreground">
      <LoaderCircle className="mr-2 size-4 animate-spin" />
      {t.common_loading}
    </div>
  );
}

function renderSection(section: CaseSectionKey) {
  switch (section) {
    case "overview":
      return <OverviewSection />;
    case "symptoms":
      return <LazySymptomsSection />;
    case "pain":
      return <LazyPainSection />;
    case "cardiology":
      return <LazyCardiologySection />;
    case "gastroenterology":
      return <LazyGastroenterologySection />;
    case "orthopedics":
      return <LazyOrthopedicsSection />;
    case "neurology":
      return <LazyNeurologySection />;
    case "pulmonology":
      return <LazyPulmonologySection />;
    case "urology":
      return <LazyUrologySection />;
    case "anamnese":
      return <LazyCaseRecordAnamneseSection />;
    case "diagnoses":
      return <LazyCaseRecordDiagnosesSection />;
    case "medications":
      return <LazyCaseRecordMedicationsSection />;
    case "allergies":
      return <LazyCaseRecordAllergiesSection />;
    case "befunde":
      return <LazyCaseRecordBefundeSection />;
    case "procedures":
      return <LazyCaseRecordProceduresSection />;
    case "verlauf":
      return <LazyCaseRecordVerlaufSection />;
    case "history":
      return <LazyHistorySection />;
    default:
      return <OverviewSection />;
  }
}

function RecordUnavailableHint() {
  const { t } = useLang();
  return (
    <div className="rounded-xl border border-dashed border-border/60 bg-muted/25 px-4 py-8 text-center">
      <p className="text-sm font-medium text-foreground">
        {t.cases_workspace_record_hint_title}
      </p>
    </div>
  );
}

function CaseCloseAction({
  statusBusy,
  onCloseCase,
}: {
  statusBusy: boolean;
  onCloseCase: (reason: string) => Promise<boolean>;
}) {
  const { t, lang } = useLang();
  const [open, setOpen] = useState(false);
  const [closeReason, setCloseReason] = useState("");

  async function handleConfirm() {
    const saved = await onCloseCase(closeReason);
    if (saved) {
      setOpen(false);
      setCloseReason("");
    }
  }

  return (
    <>
      <Button
        type="button"
        variant="outline"
        className="h-8 rounded-lg bg-card px-3 text-xs"
        disabled={statusBusy}
        onClick={() => {
          setCloseReason("");
          setOpen(true);
        }}
      >
        {tri(lang, "case_ws_status_close")}
      </Button>
      {open ? (
        <Dialog open onOpenChange={setOpen} allowImplicitDismissal>
          <DialogContent className="sm:max-w-md">
            <DialogHeader>
              <DialogTitle>
                <SectionHeading icon={Archive}>
                  {tri(lang, "case_ws_status_close")}
                </SectionHeading>
              </DialogTitle>
            </DialogHeader>
            <div className="space-y-1.5">
              <span className="text-xs font-medium text-muted-foreground">
                {tri(lang, "case_ws_close_reason")}
              </span>
              <NativeComboboxSelect
                value={closeReason || "__none__"}
                onChange={(event) =>
                  setCloseReason(
                    event.target.value === "__none__" ? "" : event.target.value,
                  )
                }
                className="h-9 w-full rounded-lg border border-border bg-field px-3 text-sm"
              >
                <option value="__none__">{t.common_not_set}</option>
                {CASE_CLOSE_REASONS.map((reason) => (
                  <option key={reason} value={reason}>
                    {closeReasonLabel(reason, lang)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </div>
            <DialogFooter showCloseButton>
              <Button
                type="button"
                className="h-9 rounded-lg"
                disabled={!closeReason || statusBusy}
                onClick={() => void handleConfirm()}
              >
                {statusBusy ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : null}
                {tri(lang, "case_ws_status_close")}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
}

export function CaseWorkspacePage() {
  const { caseId } = useParams<{ caseId: string }>();
  const { t } = useLang();

  if (!caseId) {
    return (
      <div className="flex min-h-[320px] items-center justify-center text-sm text-muted-foreground">
        {t.cases_title}
      </div>
    );
  }

  return (
    <CaseWorkspaceProvider caseId={caseId}>
      <CaseWorkspaceContent />
    </CaseWorkspaceProvider>
  );
}

function CaseWorkspaceContent() {
  const { t, lang } = useLang();
  const [searchParams] = useSearchParams();
  const {
    caseId,
    detail,
    loading,
    error,
    permissions,
    sectionBusy,
    updateStatus,
  } = useCaseWorkspace();
  const activeSection = normalizeCaseSectionKey(searchParams.get("section"));
  const selectedSpecializationId = useSelectedCaseSpecialization(caseId);
  const activePatientId = detail?.patient_id ?? null;

  const [patientState, setPatientState] = useState<{
    id: string;
    data: CasePatientSummary | null;
  } | null>(null);
  const patient =
    activePatientId && patientState?.id === activePatientId
      ? patientState.data
      : null;
  const statusBusy = sectionBusy === "status";

  useEffect(() => {
    if (!activePatientId) return;
    let active = true;
    const controller = new AbortController();
    const { signal } = controller;
    apiFetch<CasePatientSummary>(`/patients/${activePatientId}`, { signal })
      .then((payload) => {
        if (active && !signal.aborted) {
          setPatientState({ id: activePatientId, data: payload });
        }
      })
      .catch(() => {
        if (active && !signal.aborted) {
          setPatientState({ id: activePatientId, data: null });
        }
      });
    return () => {
      active = false;
      controller.abort();
    };
  }, [activePatientId]);

  const patientLabelText = useMemo(() => {
    if (!activePatientId) return "";
    if (!patient) return activePatientId;
    const name = [patient.last_name, patient.first_name]
      .filter((value) => typeof value === "string" && value.trim().length > 0)
      .join(", ");
    const pid = patient.patient_id ?? patient.id;
    if (name && pid) return `${name} (${pid})`;
    return name || pid || "";
  }, [activePatientId, patient]);

  const statusDays = daysInStatus(detail?.status_changed_at);

  return (
    <div className="flex flex-col gap-6">
      <header className="rounded-xl border border-border/60 bg-muted/20 p-4">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2.5">
              <h1 className="text-base font-semibold text-foreground">
                <SectionHeading icon={BriefcaseMedical}>
                  {detail?.case_id ?? caseId}
                </SectionHeading>
              </h1>
              {detail?.status ? (
                <Badge
                  variant="outline"
                  className={cn(
                    "rounded-full",
                    STATUS_BADGE_CLASS[detail.status] ??
                      "border-border/60 bg-muted/25 text-foreground",
                  )}
                >
                  {caseStatusLabel(detail.status, t)}
                </Badge>
              ) : null}
              {detail?.status === "closed" && detail.closed_reason ? (
                <Badge
                  variant="outline"
                  className="rounded-full border-border/60 bg-muted/25 text-muted-foreground"
                >
                  {closeReasonLabel(detail.closed_reason, lang)}
                </Badge>
              ) : null}
              {statusDays != null ? (
                <span className="text-xs text-muted-foreground">
                  · {daysInStatusLabel(statusDays, lang)}
                </span>
              ) : null}
            </div>
            {patientLabelText ? (
              <p className="mt-3 inline-flex items-center gap-2 text-sm text-foreground">
                <span
                  aria-hidden
                  className="size-1.5 rounded-full bg-muted-foreground/60"
                />
                {patientLabelText}
              </p>
            ) : null}
          </div>
          {detail && permissions.canEdit ? (
            <div className="flex flex-wrap gap-2">
              {detail.status === "open" ? (
                <Button
                  type="button"
                  variant="outline"
                  className="h-8 rounded-lg bg-card px-3 text-xs"
                  disabled={statusBusy}
                  onClick={() => void updateStatus("in_progress")}
                >
                  {statusBusy ? (
                    <LoaderCircle className="size-3.5 animate-spin" />
                  ) : null}
                  {tri(lang, "case_ws_status_start")}
                </Button>
              ) : null}
              {detail.status === "open" || detail.status === "in_progress" ? (
                <CaseCloseAction
                  statusBusy={statusBusy}
                  onCloseCase={(reason) => updateStatus("closed", reason)}
                />
              ) : null}
              {detail.status === "closed" ? (
                <Button
                  type="button"
                  variant="outline"
                  className="h-8 rounded-lg bg-card px-3 text-xs"
                  disabled={statusBusy}
                  onClick={() => void updateStatus("in_progress")}
                >
                  {statusBusy ? (
                    <LoaderCircle className="size-3.5 animate-spin" />
                  ) : null}
                  {tri(lang, "case_ws_status_reopen")}
                </Button>
              ) : null}
            </div>
          ) : null}
        </div>
      </header>

      {error ? (
        <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
          {error}
        </div>
      ) : null}

      {loading ? (
        <div className="flex min-h-[280px] items-center justify-center rounded-xl border border-border/50 bg-card text-sm text-muted-foreground">
          <LoaderCircle className="mr-2 size-4 animate-spin" />
          {t.common_loading}
        </div>
      ) : selectedSpecializationId ? (
        <Suspense fallback={<SectionLoadingFallback />}>
          <LazySpecializationDiagnosesSection
            specializationId={selectedSpecializationId}
          />
        </Suspense>
      ) : !activePatientId && CASE_RECORD_SECTION_KEYS.includes(activeSection) ? (
        <RecordUnavailableHint />
      ) : (
        <Suspense fallback={<SectionLoadingFallback />}>
          {renderSection(activeSection)}
        </Suspense>
      )}
    </div>
  );
}
