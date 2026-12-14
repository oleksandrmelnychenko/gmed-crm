import { useEffect, useRef, type FormEvent, type SetStateAction } from "react";
import {
  ArrowRight,
  BookUser,
  ClipboardCheck,
  LayoutDashboard,
  LoaderCircle,
  Route,
  ShieldQuestionMark,
  UserPlus,
  type LucideIcon,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { portalFilterClass } from "@/components/ui/portal-tab-style";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { StatusBadge } from "@/components/ui-shell";
import type { LeadDetail } from "@/lib/api/types";
import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { leadDisplayName } from "../../model/lead-display-name";
import type { LeadGateErrors } from "../../model/lead-gate-form";
import type {
  FailedLeadForm,
  LeadAttachmentItem,
  LeadDetailDerivedState,
  LeadPaneTab,
  LeadTranslator,
} from "../../model/leads-page-helpers";
import type { LeadGateForm, LeadPermissions } from "../../model/types";
import { OverlayDirtyBaseline } from "../overlay-dirty-baseline";
import { LeadBanner } from "../sections/lead-detail-primitives";
import { LeadDetailsTabSection } from "../sections/lead-details-tab-section";
import { LeadIntakeDetailSection } from "../sections/lead-intake-detail-section";
import { LeadOverviewTabSection } from "../sections/lead-overview-tab-section";
import { LeadProcessTabSection } from "../sections/lead-process-tab-section";
import { LeadQualificationTabSection } from "../sections/lead-qualification-tab-section";

export function LeadDetailSheet({
  open,
  isConciergeReadOnly,
  leadFormsBaselineVersion,
  detail,
  detailLoading,
  detailError,
  paneTab,
  derived,
  permissions,
  canViewPatients,
  canOpenTaskManager,
  userRole,
  actionBusy,
  gateForm,
  gateBusy,
  gateErrors,
  gateBirthDateEntryError,
  gateSaveError,
  failedLeadForm,
  failedLeadBusy,
  failedReasonError,
  failedDeleteConfirmOpen,
  lang,
  locale,
  t,
  tx,
  onOpenChange,
  onSetPaneTab,
  onOpenPatient,
  onOpenWizard,
  onUpdateStatus,
  onPromoteToConsole,
  onRequestConvert,
  onReload,
  onDownloadAttachment,
  onSetGateForm,
  onSetGateErrors,
  onSetGateBirthDateEntryError,
  onSaveGateForm,
  onSetFailedLeadForm,
  onSetFailedReasonError,
  onResolveFailedLead,
  onSubmitFailedLeadResolution,
  onSetFailedDeleteConfirmOpen,
}: {
  open: boolean;
  isConciergeReadOnly: boolean;
  leadFormsBaselineVersion: number;
  detail: LeadDetail | null;
  detailLoading: boolean;
  detailError: string;
  paneTab: LeadPaneTab;
  derived: LeadDetailDerivedState;
  permissions: LeadPermissions;
  canViewPatients: boolean;
  canOpenTaskManager: boolean;
  userRole?: string | null;
  actionBusy: string | null;
  gateForm: LeadGateForm | null;
  gateBusy: boolean;
  gateErrors: LeadGateErrors;
  gateBirthDateEntryError: string | null;
  gateSaveError: string;
  failedLeadForm: FailedLeadForm;
  failedLeadBusy: boolean;
  failedReasonError: string;
  failedDeleteConfirmOpen: boolean;
  lang: Lang;
  locale: string;
  t: Translations;
  tx: LeadTranslator;
  onOpenChange: (open: boolean) => void;
  onSetPaneTab: (tab: LeadPaneTab) => void;
  onOpenPatient: (patientId: string) => void;
  onOpenWizard: (leadId: string) => void;
  onUpdateStatus: (leadId: string, status: string) => void;
  onPromoteToConsole: (leadId: string) => void;
  onRequestConvert: (lead: LeadDetail) => void;
  onReload: () => void;
  onDownloadAttachment: (file: LeadAttachmentItem) => void;
  onSetGateForm: (value: SetStateAction<LeadGateForm | null>) => void;
  onSetGateErrors: (value: SetStateAction<LeadGateErrors>) => void;
  onSetGateBirthDateEntryError: (value: string | null) => void;
  onSaveGateForm: (event: FormEvent<HTMLFormElement>) => void;
  onSetFailedLeadForm: (value: SetStateAction<FailedLeadForm>) => void;
  onSetFailedReasonError: (value: string) => void;
  onResolveFailedLead: (event: FormEvent<HTMLFormElement>) => void;
  onSubmitFailedLeadResolution: () => void;
  onSetFailedDeleteConfirmOpen: (open: boolean) => void;
}) {
  const conciergeTabsRef = useRef<HTMLDivElement | null>(null);
  const conciergeTabPillRef = useRef<HTMLSpanElement | null>(null);
  const conciergeTabPillReadyRef = useRef(false);

  useEffect(() => {
    if (!isConciergeReadOnly || !open) {
      conciergeTabPillReadyRef.current = false;
      return;
    }
    const tabs = conciergeTabsRef.current;
    const pill = conciergeTabPillRef.current;
    if (!tabs || !pill) return;

    const activeTab = () => tabs.querySelector<HTMLElement>(`[data-pane-tab="${paneTab}"]`);
    const movePill = (animate: boolean) => {
      const active = activeTab();
      if (!active) return;
      if (!animate) {
        const previousTransition = pill.style.transition;
        pill.style.transition = "none";
        pill.style.transform = `translateX(${active.offsetLeft}px)`;
        pill.style.width = `${active.offsetWidth}px`;
        void pill.offsetWidth;
        pill.style.transition = previousTransition;
        return;
      }
      pill.style.transform = `translateX(${active.offsetLeft}px)`;
      pill.style.width = `${active.offsetWidth}px`;
    };

    const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const animationFrame = window.requestAnimationFrame(() => {
      movePill(conciergeTabPillReadyRef.current && !reduceMotion);
      conciergeTabPillReadyRef.current = true;
      tabs.dataset.pillReady = "true";
    });
    const handleResize = () => movePill(false);
    window.addEventListener("resize", handleResize);
    return () => {
      window.cancelAnimationFrame(animationFrame);
      window.removeEventListener("resize", handleResize);
    };
  }, [isConciergeReadOnly, open, paneTab]);

  const paneTabs: Array<{
    key: LeadPaneTab;
    label: string;
    icon: LucideIcon;
  }> = [
    { key: "overview", label: t.lead_tab_overview, icon: LayoutDashboard },
    { key: "process", label: t.lead_tab_process, icon: Route },
    { key: "qualification", label: t.lead_tab_qualification, icon: ShieldQuestionMark },
    { key: "details", label: t.lead_tab_details, icon: BookUser },
  ];

  const {
    detailLeadType,
    detailMedicalHidden,
    detailIsConsoleLead,
    detailIsIntakeLead,
    detailCanPromoteToConsole,
    leadWorkflow,
    detailConvertDisabledReason,
    detailOutOfWork,
    detailIsConverted,
    detailCanOpenWizard,
    detailCanReopen,
    detailCanConvertNow,
    gateEditable,
    detailIsMinor,
    detailSanctionsConfirmed,
  } = derived;

  const paneContent = (
    <div className="flex h-full flex-col">
      <div className="shrink-0 border-b border-border px-4 pt-3 pb-2 pr-12">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <h2 className="min-w-0 text-base font-medium text-foreground">
            {detail ? leadDisplayName(detail, tx) : t.leads_title}
          </h2>
          <div className="flex shrink-0 items-center gap-2">
            {isConciergeReadOnly ? (
              <StatusBadge tone="neutral">
                {lang === "de" ? "Nur ansehen" : "Только просмотр"}
              </StatusBadge>
            ) : null}
            {detail && detailIsConverted && detail.converted_patient_id && canViewPatients ? (
              <Button
                type="button"
                size="sm"
                data-testid="lead-open-patient"
                onClick={() => onOpenPatient(detail.converted_patient_id!)}
              >
                <UserPlus className="size-3.5" />
                {tx("Открыть карточку пациента", "Patientenakte öffnen")}
              </Button>
            ) : null}
            {detail && detailCanOpenWizard ? (
              <Button
                type="button"
                variant={detailIsConverted || detailCanConvertNow || detailCanPromoteToConsole ? "outline" : "default"}
                size="sm"
                data-testid="lead-open-wizard"
                onClick={() => onOpenWizard(detail.id)}
              >
                <ClipboardCheck className="size-3.5" />
                {lang === "de" ? "Bearbeiten" : "Обработать"}
              </Button>
            ) : null}
            {detail && detailCanReopen ? (
              <Button
                type="button"
                size="sm"
                data-testid="lead-reopen"
                disabled={Boolean(actionBusy)}
                onClick={() => onUpdateStatus(detail.id, "in_progress")}
              >
                {actionBusy === `status:${detail.id}:in_progress` ? (
                  <LoaderCircle className="size-3.5 animate-spin" />
                ) : null}
                {tx("Вернуть в работу", "Zurück in Bearbeitung")}
              </Button>
            ) : null}
            {detail && permissions.canEdit && detailCanPromoteToConsole ? (
              <Button
                type="button"
                size="sm"
                className="shrink-0"
                disabled={Boolean(actionBusy)}
                title={t.lead_promote_to_console_description}
                onClick={() => onPromoteToConsole(detail.id)}
              >
                {actionBusy === `promote-console:${detail.id}` ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : (
                  <ArrowRight className="size-4" />
                )}
                {actionBusy === `promote-console:${detail.id}`
                  ? t.lead_promoting_to_console
                  : t.lead_promote_to_console}
              </Button>
            ) : detail && detailCanConvertNow ? (
              <Button
                type="button"
                size="sm"
                className="shrink-0"
                disabled={Boolean(actionBusy)}
                title={detailConvertDisabledReason}
                onClick={() => onRequestConvert(detail)}
              >
                {actionBusy === `convert:${detail.id}` ? (
                  <LoaderCircle className="size-4 animate-spin" />
                ) : (
                  <UserPlus className="size-4" />
                )}
                {t.lead_convert_action}
              </Button>
            ) : null}
          </div>
        </div>

        {detailIsConsoleLead ? (
          isConciergeReadOnly ? (
            <nav
              className="mt-3 overflow-x-auto overscroll-x-contain [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
              aria-label={lang === "de" ? "Lead-Bereiche" : "Разделы лида"}
            >
              <div className="flex w-max min-w-full justify-center py-1">
                <div ref={conciergeTabsRef} className="t-tabs lead-wizard-step-tabs" role="tablist">
                  <span
                    ref={conciergeTabPillRef}
                    className="t-tabs-pill lead-wizard-step-pill"
                    aria-hidden="true"
                  />
                  {paneTabs.map((tab) => {
                    const isActive = paneTab === tab.key;
                    const TabIcon = tab.icon;
                    return (
                      <button
                        key={tab.key}
                        type="button"
                        role="tab"
                        data-pane-tab={tab.key}
                        aria-selected={isActive}
                        onClick={() => onSetPaneTab(tab.key)}
                        className="t-tab lead-wizard-step-tab focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        <TabIcon aria-hidden="true" className="size-4 shrink-0" />
                        <span className="whitespace-nowrap">{tab.label}</span>
                      </button>
                    );
                  })}
                </div>
              </div>
            </nav>
          ) : (
            <div role="group" aria-label={lang === "de" ? "Lead-Bereiche" : "Разделы лида"} className="mt-2 flex flex-wrap gap-1">
              {paneTabs.map((tab) => {
                const isActive = paneTab === tab.key;
                const TabIcon = tab.icon;
                return (
                  <button
                    key={tab.key}
                    type="button"
                    onClick={() => onSetPaneTab(tab.key)}
                    className={portalFilterClass(isActive)}
                    aria-pressed={isActive}
                  >
                    <TabIcon aria-hidden="true" className="size-4 shrink-0 text-foreground" />
                    {tab.label}
                  </button>
                );
              })}
            </div>
          )
        ) : null}
      </div>

      <div className="flex-1 space-y-4 overflow-y-auto px-5 py-4">
        <div className={cn("space-y-4 rounded-xl", isConciergeReadOnly && "mx-auto w-full max-w-6xl")}>
          {detailLoading ? (
            <div className="flex min-h-[320px] items-center justify-center text-sm text-muted-foreground">
              <LoaderCircle className="mr-2 size-4 animate-spin" />
              {t.lead_loading_detail}
            </div>
          ) : detailError && !detail ? (
            <div className="pt-1">
              <LeadBanner tone="error">{detailError}</LeadBanner>
            </div>
          ) : detail ? (
            <>
              {detailError ? <LeadBanner tone="error">{detailError}</LeadBanner> : null}
              {detailIsIntakeLead ? (
                <LeadIntakeDetailSection
                  detail={detail}
                  detailLeadType={detailLeadType}
                  detailMedicalHidden={detailMedicalHidden}
                  permissions={permissions}
                  actionBusy={actionBusy}
                  lang={lang}
                  locale={locale}
                  t={t}
                  tx={tx}
                  onPromoteToConsole={onPromoteToConsole}
                  onDownloadAttachment={onDownloadAttachment}
                />
              ) : (
                <div className="space-y-5">
                  {paneTab === "overview" ? (
                    <LeadOverviewTabSection
                      detail={detail}
                      detailIsMinor={detailIsMinor}
                      detailIsConverted={detailIsConverted}
                      detailSanctionsConfirmed={detailSanctionsConfirmed}
                      canOpenTaskManager={canOpenTaskManager}
                      permissions={permissions}
                      lang={lang}
                      locale={locale}
                      t={t}
                      tx={tx}
                      onReload={onReload}
                    />
                  ) : null}

                  {paneTab === "process" ? (
                    <LeadProcessTabSection
                      detail={detail}
                      leadWorkflow={leadWorkflow}
                      detailIsConverted={detailIsConverted}
                      permissions={permissions}
                      actionBusy={actionBusy}
                      locale={locale}
                      t={t}
                      tx={tx}
                      onSetPaneTab={onSetPaneTab}
                      onUpdateStatus={onUpdateStatus}
                      onRequestConvert={onRequestConvert}
                    />
                  ) : null}

                  {paneTab === "qualification" ? (
                    <LeadQualificationTabSection
                      detail={detail}
                      detailMedicalHidden={detailMedicalHidden}
                      gateForm={gateForm}
                      gateEditable={gateEditable}
                      gateBusy={gateBusy}
                      gateErrors={gateErrors}
                      gateBirthDateEntryError={gateBirthDateEntryError}
                      gateSaveError={gateSaveError}
                      failedLeadForm={failedLeadForm}
                      failedLeadBusy={failedLeadBusy}
                      failedReasonError={failedReasonError}
                      failedDeleteConfirmOpen={failedDeleteConfirmOpen}
                      permissions={permissions}
                      userRole={userRole}
                      lang={lang}
                      locale={locale}
                      t={t}
                      tx={tx}
                      onSetGateForm={onSetGateForm}
                      onSetGateErrors={onSetGateErrors}
                      onSetGateBirthDateEntryError={onSetGateBirthDateEntryError}
                      onSaveGateForm={onSaveGateForm}
                      onSetFailedLeadForm={onSetFailedLeadForm}
                      onSetFailedReasonError={onSetFailedReasonError}
                      onResolveFailedLead={onResolveFailedLead}
                      onSubmitFailedLeadResolution={onSubmitFailedLeadResolution}
                      onSetFailedDeleteConfirmOpen={onSetFailedDeleteConfirmOpen}
                    />
                  ) : null}

                  {paneTab === "details" ? (
                    <LeadDetailsTabSection
                      detail={detail}
                      detailMedicalHidden={detailMedicalHidden}
                      detailOutOfWork={detailOutOfWork}
                      detailIsConverted={detailIsConverted}
                      permissions={permissions}
                      lang={lang}
                      t={t}
                      tx={tx}
                      onDownloadAttachment={onDownloadAttachment}
                    />
                  ) : null}
                </div>
              )}
            </>
          ) : (
            <div className="flex min-h-[320px] items-center justify-center text-sm text-muted-foreground">
              {t.lead_select_from_queue}
            </div>
          )}
        </div>
      </div>
    </div>
  );

  if (isConciergeReadOnly) {
    return (
      <Dialog open={open} onOpenChange={onOpenChange}>
        <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] max-w-none flex-col gap-0 overflow-hidden rounded-xl p-0 sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),52rem)] sm:w-[91vw] sm:max-w-[91vw]">
          <DialogTitle className="sr-only">
            {detail ? leadDisplayName(detail, tx) : t.leads_title}
          </DialogTitle>
          <OverlayDirtyBaseline version={leadFormsBaselineVersion} />
          {paneContent}
        </DialogContent>
      </Dialog>
    );
  }

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full max-w-none gap-0 border-l border-border p-0 sm:max-w-3xl xl:max-w-4xl"
      >
        <OverlayDirtyBaseline version={leadFormsBaselineVersion} />
        {paneContent}
      </SheetContent>
    </Sheet>
  );
}
