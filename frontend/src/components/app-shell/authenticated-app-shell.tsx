import { AppearanceProvider } from "@/lib/use-appearance-theme";
import { Fragment, lazy, Suspense, useRef, useState } from "react";
import { Navigate, Outlet, useLocation } from "react-router-dom";
import { LoaderCircle } from "lucide-react";

import { useAuth } from "@/lib/auth";
import { loginRedirectState } from "@/lib/login-redirect";
import { useLang } from "@/lib/i18n";
import { NavStateProvider } from "@/lib/nav-state";
import { usePortalLang } from "@/lib/portal-i18n";
import {
  canAccessLeadPortalRoute,
  canAccessPatientPortalRoute,
  canAccessStaffRoute,
  isKnownAppPath,
  isLeadPortalUser,
} from "@/lib/staff-route-access";
import { useStaffNavigate } from "@/lib/use-staff-navigate";

import { AppShellFrame } from "./app-shell-frame";
import { PortalPatientSwitcherBanner } from "./portal-patient-switcher";
import { resolveWorkspaceRailKind } from "./workspace-rail-resolver";
import { TwoFactorReminder } from "@/components/two-factor-reminder";

const ChildQuestionnairePanel = lazy(() =>
  import("@/pages/patient-lead/child-questionnaire-panel").then((module) => ({
    default: module.ChildQuestionnairePanel,
  })),
);
const ChildQuestionnaireTabs = lazy(() =>
  import("@/pages/patient-lead/child-questionnaire-panel").then((module) => ({
    default: module.ChildQuestionnaireTabs,
  })),
);
import { clearApiCache } from "@/lib/api";
import { selectPortalPatient, usePortalPatientId } from "@/lib/portal-patient-context";
import {
  isPortalRouteLocked,
  isPortalSubscriptionPaused,
} from "@/lib/portal-subscription";
import { PortalSubscriptionLock } from "@/components/portal-subscription-lock";

export function AuthenticatedAppShell() {
  const { user, loading, signOut } = useAuth();
  const { t } = useLang();
  const location = useLocation();

  if (loading) {
    return (
      <div className="flex h-dvh items-center justify-center overflow-hidden text-muted-foreground">
        {t.common_loading}
      </div>
    );
  }

  if (!user) {
    return <Navigate to="/login" replace state={loginRedirectState(signOut, location)} />;
  }

  // A forced password change confines the session to the gate page; every
  // other API call would answer 403 `password_change_required` anyway.
  if (user.password_change_required) {
    return <Navigate to="/account/password-required" replace />;
  }

  // A role that must use a second factor reaches only its setup until one is
  // enrolled; the server answers 403 `totp_enrolment_required` otherwise.
  if (user.totp_enrolment_required) {
    return <Navigate to="/account/two-factor-required" replace />;
  }

  const leadCabinet = isLeadPortalUser(user);
  // An address the app does not have shows the 404 page inside the shell; a
  // known page the login may not open still leads home (QA 2026-11-12, B S3-3).
  const knownPath = isKnownAppPath(location.pathname);
  if (leadCabinet && knownPath && !canAccessLeadPortalRoute(location.pathname)) {
    return <Navigate to="/" replace />;
  }
  if (user.role === "patient" && knownPath && !canAccessPatientPortalRoute(location.pathname)) {
    return <Navigate to="/" replace />;
  }

  return (
    <NavStateProvider>
      <AppearanceProvider key={user.id} userId={user.id} portalMode={user.role === "patient" ? (leadCabinet ? "lead" : "patient") : undefined}>
        <AuthenticatedAppShellContent />
      </AppearanceProvider>
    </NavStateProvider>
  );
}

function AuthenticatedAppShellContent() {
  const { user, refreshUser } = useAuth();
  const { t } = useLang();
  const { portalLang, ptx } = usePortalLang();
  const location = useLocation();
  const { staffGo } = useStaffNavigate();
  const patientId = usePortalPatientId(user?.id);
  const [refreshingPick, setRefreshingPick] = useState(false);
  const pickRefreshRef = useRef(0);
  const patients = user?.role === "patient" ? user.patients ?? [] : [];
  const accountPage = ["/account", "/request", "/trusted-persons", "/legal", "/security"].some(
    (path) => location.pathname === path || location.pathname.startsWith(`${path}/`),
  );
  // The 404 page needs no patient picked and no subscription.
  const unknownPath = !isKnownAppPath(location.pathname);
  const needsPatient = !accountPage && !unknownPath && patients.length > 1 && !patients.some((patient) => patient.id === patientId);
  // The tariff is optional (owner decision 9, 2026-11-13): only the team
  // chat needs it; a pause keeps the chat open.
  const subscriptionPaused = isPortalSubscriptionPaused(user ?? null, patientId);
  const subscriptionLocked = user?.role === "patient" && !isLeadPortalUser(user) && !unknownPath
    && isPortalRouteLocked(user, patientId, location.pathname);

  if (
    user &&
    user.role !== "patient" &&
    !unknownPath &&
    !canAccessStaffRoute(user.role, location.pathname, user.capabilities)
  ) {
    return <Navigate to="/" replace />;
  }

  const workspaceRailKind = resolveWorkspaceRailKind({
    pathname: location.pathname,
    search: location.search,
    userRole: user?.role,
  });

  const handleSelectPortalPatient = (nextPatientId: string) => {
    if (!user || !patients.some((patient) => patient.id === nextPatientId)) return;
    if (nextPatientId === patientId) return;
    clearApiCache();
    selectPortalPatient(user.id, nextPatientId);
    staffGo(location.pathname, { replace: true });
    // The login's data may be older than the child's subscription: a hidden
    // tab reads /me not at all, and the lock showed until a reload (QA 2026-11-01).
    const token = ++pickRefreshRef.current;
    setRefreshingPick(true);
    void refreshUser()
      .catch(() => null)
      .finally(() => {
        if (pickRefreshRef.current === token) setRefreshingPick(false);
      });
  };

  const normalizedPath = location.pathname.replace(/\/+$/, "") || "/";
  const profileTabsShown = !accountPage && patients.length > 1;
  const hideMobileTabbar = needsPatient || normalizedPath === "/request";

  return (
    <AppShellFrame workspaceRailKind={workspaceRailKind} hideMobileTabbar={hideMobileTabbar}>
      <TwoFactorReminder />
      {user?.role === "patient" && !profileTabsShown && (
        normalizedPath === "/account" || (normalizedPath === "/" && !isLeadPortalUser(user))
      ) && (
        <Suspense fallback={null}>
          <ChildQuestionnairePanel key={`child-questionnaire-${user.id}`} />
        </Suspense>
      )}
      {profileTabsShown ? (
        <PortalPatientSwitcherBanner
          patients={patients}
          selectedPatientId={patientId}
          lang={portalLang}
          onSelect={handleSelectPortalPatient}
          extraTabs={user?.role === "patient" ? (
            <Suspense fallback={null}>
              <ChildQuestionnaireTabs key={`child-questionnaire-tabs-${user.id}`} />
            </Suspense>
          ) : null}
        />
      ) : null}
      {needsPatient ? (
        <p className="p-6 text-muted-foreground">
          {ptx({
            de: "Wählen Sie, für wen Sie das Portal öffnen möchten.",
            ru: "Выберите, для кого открыть кабинет.",
            en: "Please choose whose portal profile you want to open.",
            es: "Seleccione para quién desea abrir el portal.",
          })}
        </p>
      ) : refreshingPick ? (
        <div
          role="status"
          className="flex min-h-[240px] items-center justify-center gap-2 text-sm text-muted-foreground"
        >
          <LoaderCircle className="size-4 animate-spin" aria-hidden="true" />
          <span>
            {ptx({
              de: t.common_loading,
              ru: t.common_loading,
              en: "Loading…",
              es: "Cargando…",
            })}
          </span>
        </div>
      ) : subscriptionLocked ? (
        <PortalSubscriptionLock paused={subscriptionPaused} />
      ) : (
        <Fragment key={`portal-outlet-${patientId ?? "none"}`}>
          <Outlet />
        </Fragment>
      )}
    </AppShellFrame>
  );
}
