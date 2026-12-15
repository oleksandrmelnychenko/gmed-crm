import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { t as getTranslations } from "@/lib/i18n";
import type { VideoCallPhase } from "@/lib/video-call/call-store";

import type { LeadDetailDerivedState } from "../model/leads-page-helpers";
import { leadPermissions } from "../model/leads-model";
import type { LeadDetailRecord, LeadVideoCallTarget } from "../model/types";
import { LeadVideoCallButton } from "./lead-video-call-button";
import { LeadDetailHeader } from "./sheets/lead-detail-sheet";
import { LeadWizardHeader } from "./wizard/lead-wizard-shell";

const mocks = vi.hoisted(() => ({
  user: {
    id: "staff-1",
    role: "patient_manager",
    capabilities: undefined as string[] | undefined,
  },
  videoEnabled: true,
  phase: "idle" as VideoCallPhase,
  startLeadCall: vi.fn<(leadId: string) => Promise<void>>(),
  toastError: vi.fn<(message: string) => void>(),
  capturedButtons: new Map<string, { disabled?: boolean; onClick?: () => void }>(),
}));

vi.mock("@/lib/auth", () => ({
  useAuth: () => ({ user: mocks.user }),
}));

vi.mock("@/components/video-call/video-call-provider", () => ({
  useVideoCall: () => ({
    enabled: mocks.videoEnabled,
    snapshot: { phase: mocks.phase },
    startLeadCall: mocks.startLeadCall,
  }),
}));

vi.mock("@/components/ui/toast", () => ({
  toast: {
    error: mocks.toastError,
    success: vi.fn(),
    info: vi.fn(),
  },
}));

vi.mock("@/components/ui/button", () => ({
  Button: ({
    children,
    onClick,
    disabled,
    ...props
  }: ComponentProps<"button"> & { "data-testid"?: string }) => {
    const testId = props["data-testid"];
    if (testId) {
      mocks.capturedButtons.set(testId, {
        disabled,
        onClick: onClick ? () => onClick({} as never) : undefined,
      });
    }
    return (
      <button {...props} disabled={disabled}>
        {children}
      </button>
    );
  },
}));

const ru = (text: string) => text;
const de = (_ru: string, text: string) => text;

const SELF_TARGET: LeadVideoCallTarget[] = [
  { user_id: "portal-user-1", name: "Anna Muster", kind: "self" },
];

const GUARDIAN_TARGETS: LeadVideoCallTarget[] = [
  { user_id: "guardian-1", name: "Elena Muster", kind: "guardian" },
];

function makeDetail(
  id: string,
  videoCallTargets?: LeadVideoCallTarget[],
): LeadDetailRecord {
  return {
    id,
    first_name: "Anna",
    last_name: "Muster",
    qualification_status: "in_progress",
    converted_patient_id: null,
    video_call_targets: videoCallTargets,
  } as unknown as LeadDetailRecord;
}

const DEFAULT_DERIVED: LeadDetailDerivedState = {
  detailLeadType: "console",
  detailMedicalHidden: false,
  detailIsIntakeLead: false,
  detailIsConsoleLead: true,
  leadWorkflow: "open",
  detailOutOfWork: false,
  detailIsConverted: false,
  detailCanPromoteToConsole: false,
  detailCanOpenWizard: true,
  detailCanReopen: false,
  detailCanConvertNow: false,
  detailConvertDisabledReason: undefined,
  gateEditable: true,
  detailIsMinor: false,
  detailSanctionsConfirmed: false,
};

function renderWizardHeader(opts: {
  leadId?: string | null;
  videoCallTargets?: LeadVideoCallTarget[] | null;
  loading?: boolean;
  disabled?: boolean;
  tx?: (ruText: string, deText: string) => string;
} = {}) {
  const leadId = "leadId" in opts ? opts.leadId : "lead-42";
  const videoCallTargets = "videoCallTargets" in opts ? opts.videoCallTargets : SELF_TARGET;
  const loading = opts.loading ?? false;
  const disabled = opts.disabled ?? false;
  const tx = opts.tx ?? ru;
  return renderToStaticMarkup(
    <LeadWizardHeader
      title="Anna Muster"
      leadId={leadId}
      videoCallTargets={videoCallTargets}
      canMarkNotQualified={false}
      canReopen={false}
      canArchive={false}
      canShowDetails={false}
      canRefresh
      loading={loading}
      disabled={disabled}
      tx={tx}
      onNotQualified={() => undefined}
      onReopen={() => undefined}
      onArchive={() => undefined}
      onShowDetails={() => undefined}
      onRefresh={() => undefined}
    />,
  );
}

function renderDetailHeader({
  detail = makeDetail("lead-99", SELF_TARGET),
  role = mocks.user.role,
  lang = "ru" as "ru" | "de",
  actionBusy = null as string | null,
}: {
  detail?: LeadDetailRecord | null;
  role?: string;
  lang?: "ru" | "de";
  actionBusy?: string | null;
} = {}) {
  const permissions = leadPermissions({ role, capabilities: mocks.user.capabilities });
  return renderToStaticMarkup(
    <LeadDetailHeader
      open
      isConciergeReadOnly={permissions.canViewPage && !permissions.canEdit}
      detail={detail}
      paneTab="overview"
      derived={DEFAULT_DERIVED}
      permissions={permissions}
      canViewPatients={false}
      actionBusy={actionBusy}
      lang={lang}
      t={getTranslations(lang)}
      tx={lang === "de" ? de : ru}
      onSetPaneTab={() => undefined}
      onOpenPatient={() => undefined}
      onOpenWizard={() => undefined}
      onUpdateStatus={() => undefined}
      onPromoteToConsole={() => undefined}
      onRequestConvert={() => undefined}
    />,
  );
}

beforeEach(() => {
  mocks.user = { id: "staff-1", role: "patient_manager", capabilities: undefined };
  mocks.videoEnabled = true;
  mocks.phase = "idle";
  mocks.startLeadCall.mockReset();
  mocks.startLeadCall.mockResolvedValue(undefined);
  mocks.toastError.mockReset();
  mocks.capturedButtons.clear();
});

describe("Lead video call button (LeadWizardHeader & LeadDetailHeader)", () => {
  it.each(["ceo", "patient_manager", "sales"] as const)(
    "renders enabled in both headers for %s when video_call_targets is non-empty and video is enabled",
    (role) => {
      mocks.user = { id: `staff-${role}`, role, capabilities: undefined };

      const wizardHtml = renderWizardHeader({ leadId: "lead-42", videoCallTargets: SELF_TARGET });
      expect(wizardHtml).toContain('data-testid="lead-video-call-button"');
      expect(wizardHtml).toContain("Видеозвонок");
      expect(wizardHtml).not.toMatch(/[іїєґІЇЄҐ]/);
      expect(mocks.capturedButtons.get("lead-video-call-button")?.disabled).toBe(false);

      mocks.capturedButtons.clear();
      const detailHtml = renderDetailHeader({
        detail: makeDetail("lead-99", GUARDIAN_TARGETS),
        role,
        lang: "de",
      });
      expect(detailHtml).toContain('data-testid="lead-video-call-button"');
      expect(detailHtml).toContain("Videoanruf");
      expect(detailHtml).not.toMatch(/[іїєґІЇЄҐ]/);
      expect(mocks.capturedButtons.get("lead-video-call-button")?.disabled).toBe(false);
    },
  );

  it("renders disabled in both headers when video_call_targets is empty or missing", () => {
    mocks.user = { id: "staff-sales", role: "sales", capabilities: undefined };

    const wizardEmptyHtml = renderWizardHeader({ videoCallTargets: [] });
    expect(wizardEmptyHtml).toContain('data-testid="lead-video-call-button"');
    expect(mocks.capturedButtons.get("lead-video-call-button")?.disabled).toBe(true);

    mocks.capturedButtons.clear();
    const wizardMissingHtml = renderWizardHeader({ videoCallTargets: undefined });
    expect(wizardMissingHtml).toContain('data-testid="lead-video-call-button"');
    expect(mocks.capturedButtons.get("lead-video-call-button")?.disabled).toBe(true);

    mocks.capturedButtons.clear();
    const detailEmptyHtml = renderDetailHeader({ detail: makeDetail("lead-99", []), role: "sales" });
    expect(detailEmptyHtml).toContain('data-testid="lead-video-call-button"');
    expect(mocks.capturedButtons.get("lead-video-call-button")?.disabled).toBe(true);
    mocks.capturedButtons.get("lead-video-call-button")?.onClick?.();
    expect(mocks.startLeadCall).not.toHaveBeenCalled();

    mocks.capturedButtons.clear();
    const detailMissingHtml = renderDetailHeader({ detail: makeDetail("lead-99", undefined), role: "sales" });
    expect(detailMissingHtml).toContain('data-testid="lead-video-call-button"');
    expect(mocks.capturedButtons.get("lead-video-call-button")?.disabled).toBe(true);
  });

  it("renders disabled while another video call is active in this tab", () => {
    mocks.phase = "connected";
    const html = renderWizardHeader({ videoCallTargets: SELF_TARGET });
    expect(html).toContain('data-testid="lead-video-call-button"');
    expect(mocks.capturedButtons.get("lead-video-call-button")?.disabled).toBe(true);
  });

  it.each(["concierge", "ceo_assistant", "billing", "interpreter", "teamlead_interpreter", "it_admin", "patient"] as const)(
    "hides the button in both headers for roles without leads.edit (%s)",
    (role) => {
      mocks.user = { id: `user-${role}`, role, capabilities: undefined };

      const wizardHtml = renderWizardHeader({ videoCallTargets: SELF_TARGET });
      expect(wizardHtml).not.toContain('data-testid="lead-video-call-button"');

      const detailHtml = renderDetailHeader({ detail: makeDetail("lead-99", SELF_TARGET), role });
      expect(detailHtml).not.toContain('data-testid="lead-video-call-button"');
    },
  );

  it("hides the button when video calls are disabled or user lacks video_calls.use", () => {
    mocks.videoEnabled = false;
    expect(renderWizardHeader({ videoCallTargets: SELF_TARGET })).not.toContain(
      'data-testid="lead-video-call-button"',
    );
    expect(renderDetailHeader({ detail: makeDetail("lead-99", SELF_TARGET) })).not.toContain(
      'data-testid="lead-video-call-button"',
    );

    mocks.videoEnabled = true;
    mocks.user = {
      id: "staff-custom",
      role: "sales",
      capabilities: ["leads.view", "leads.edit"],
    };
    expect(renderWizardHeader({ videoCallTargets: SELF_TARGET })).not.toContain(
      'data-testid="lead-video-call-button"',
    );
    expect(renderDetailHeader({ detail: makeDetail("lead-99", SELF_TARGET), role: "sales" })).not.toContain(
      'data-testid="lead-video-call-button"',
    );
  });

  it("hides the button when no lead is loaded yet", () => {
    expect(renderWizardHeader({ leadId: null, videoCallTargets: SELF_TARGET })).not.toContain(
      'data-testid="lead-video-call-button"',
    );
    expect(renderDetailHeader({ detail: null })).not.toContain(
      'data-testid="lead-video-call-button"',
    );
  });

  it("clicking triggers startLeadCall(lead.id) from both LeadWizardHeader and LeadDetailHeader", async () => {
    renderWizardHeader({ leadId: "lead-42", videoCallTargets: SELF_TARGET });
    mocks.capturedButtons.get("lead-video-call-button")?.onClick?.();
    await Promise.resolve();
    expect(mocks.startLeadCall).toHaveBeenCalledTimes(1);
    expect(mocks.startLeadCall).toHaveBeenCalledWith("lead-42");

    mocks.startLeadCall.mockClear();
    mocks.capturedButtons.clear();
    mocks.user = { id: "staff-sales", role: "sales", capabilities: undefined };
    renderDetailHeader({ detail: makeDetail("lead-99", GUARDIAN_TARGETS), role: "sales" });
    mocks.capturedButtons.get("lead-video-call-button")?.onClick?.();
    await Promise.resolve();
    expect(mocks.startLeadCall).toHaveBeenCalledTimes(1);
    expect(mocks.startLeadCall).toHaveBeenCalledWith("lead-99");
  });

  it("prevents duplicate requests while a call creation request is in flight and surfaces API errors via toast", async () => {
    let resolveCall!: () => void;
    mocks.startLeadCall.mockImplementationOnce(
      () => new Promise<void>((resolve) => {
        resolveCall = resolve;
      }),
    );

    renderToStaticMarkup(
      <LeadVideoCallButton leadId="lead-in-flight" videoCallTargets={SELF_TARGET} tx={ru} />,
    );
    const click = mocks.capturedButtons.get("lead-video-call-button")?.onClick;
    click?.();
    click?.();
    expect(mocks.startLeadCall).toHaveBeenCalledTimes(1);
    resolveCall();
    await Promise.resolve();

    mocks.startLeadCall.mockRejectedValueOnce({ code: "video_call_lead_no_portal_access" });
    renderToStaticMarkup(
      <LeadVideoCallButton leadId="lead-no-access" videoCallTargets={SELF_TARGET} tx={de} />,
    );
    mocks.capturedButtons.get("lead-video-call-button")?.onClick?.();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(mocks.toastError).toHaveBeenCalledWith("Der Lead hat keinen aktiven Portalzugang");
  });
});
