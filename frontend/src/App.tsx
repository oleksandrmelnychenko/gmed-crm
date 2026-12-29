import {
  Component,
  Suspense,
  lazy,
  useEffect,
  useState,
  type ErrorInfo,
  type ReactNode,
} from "react";
import {
  createBrowserRouter,
  createRoutesFromElements,
  Link,
  Outlet,
  Route,
  RouterProvider,
  useLocation,
  useRouteError,
} from "react-router-dom";
import { AuthProvider, useAuth } from "@/lib/auth";
import { RealtimeProvider } from "@/lib/realtime";
import { TooltipProvider } from "@/components/ui/tooltip";
import { AppLayout } from "@/components/layout";
import { LoginPage } from "@/pages/login";
import { getLang, useLang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { LegacyCasesRedirect } from "@/pages/cases/legacy-cases-redirect";
import { reloadOnceForStaleChunk } from "@/lib/stale-chunk";
import { InAppNavigationBlockerProvider } from "@/lib/use-unsaved-guard";
import { installVisualViewportCssVars } from "@/lib/mobile/runtime";
import { isLeadPortalUser } from "@/lib/staff-route-access";
import { useLeadCabinetLang } from "@/pages/patient-lead/lead-cabinet-language";
import { VideoCallProvider } from "@/components/video-call/video-call-provider";
import { VideoCallLayer } from "@/components/video-call/video-call-layer";

const CallLinkPage = lazy(() =>
  import("@/components/video-call/call-link-page").then((module) => ({
    default: module.CallLinkPage,
  })),
);

const DashboardPage = lazy(() =>
  import("@/pages/dashboard").then((module) => ({
    default: module.DashboardPage,
  })),
);

const ChatPage = lazy(() =>
  import("@/pages/chat").then((module) => ({
    default: module.ChatPage,
  })),
);

const VideoCallsPage = lazy(() =>
  import("@/pages/video-calls").then((module) => ({
    default: module.VideoCallsPage,
  })),
);

const InternalNotesPage = lazy(() =>
  import("@/pages/notes").then((module) => ({
    default: module.InternalNotesPage,
  })),
);

const AppointmentsPage = lazy(() =>
  import("@/pages/appointments").then((module) => ({
    default: module.AppointmentsPage,
  })),
);

const InterpretersPage = lazy(() =>
  import("@/pages/interpreters").then((module) => ({
    default: module.InterpretersPage,
  })),
);

const EmployeesPage = lazy(() =>
  import("@/pages/employees").then((module) => ({
    default: module.EmployeesPage,
  })),
);

const ProvidersPage = lazy(() =>
  import("@/pages/providers").then((module) => ({
    default: module.ProvidersPage,
  })),
);

const PatientsPage = lazy(() =>
  import("@/pages/patients").then((module) => ({
    default: module.PatientsPage,
  })),
);

const PatientRecommendationsPage = lazy(() =>
  import("@/pages/patients/portal-recommendations-page").then((module) => ({
    default: module.PatientRecommendationsPage,
  })),
);

const PatientMedicalRecordPage = lazy(() =>
  import("@/pages/patients/portal-medical-record-page").then((module) => ({
    default: module.PatientMedicalRecordPage,
  })),
);

const PatientLabResultsPage = lazy(() =>
  import("@/pages/patients/portal-lab-results-page").then((module) => ({
    default: module.PatientLabResultsPage,
  })),
);

const PatientImagingPage = lazy(() =>
  import("@/pages/patients/portal-imaging-page").then((module) => ({
    default: module.PatientImagingPage,
  })),
);

const PatientSubscriptionsPage = lazy(() =>
  import("@/pages/patients/portal-subscriptions-page").then((module) => ({
    default: module.PatientSubscriptionsPage,
  })),
);

const PatientNotificationsPage = lazy(() =>
  import("@/pages/patients/portal-notifications-page").then((module) => ({
    default: module.PatientNotificationsPage,
  })),
);

const LeadsPage = lazy(() =>
  import("@/pages/leads").then((module) => ({
    default: module.LeadsPage,
  })),
);

const ProjectsPage = lazy(() =>
  import("@/pages/projects").then((module) => ({
    default: module.ProjectsPage,
  })),
);

const OrdersPage = lazy(() =>
  import("@/pages/orders").then((module) => ({
    default: module.OrdersPage,
  })),
);

const ContractsPage = lazy(() =>
  import("@/pages/contracts").then((module) => ({
    default: module.ContractsPage,
  })),
);

const InvoicesPage = lazy(() =>
  import("@/pages/invoices").then((module) => ({
    default: module.InvoicesPage,
  })),
);

const CompanyFinancePage = lazy(() =>
  import("@/pages/company-finance").then((module) => ({
    default: module.CompanyFinancePage,
  })),
);

const FinanceCatalogPage = lazy(() =>
  import("@/pages/finance-catalog").then((module) => ({
    default: module.FinanceCatalogPage,
  })),
);

const MedicationsPage = lazy(() =>
  import("@/pages/medications/page").then((module) => ({ default: module.MedicationsPage })),
);

const DocumentsPage = lazy(() =>
  import("@/pages/documents").then((module) => ({
    default: module.DocumentsPage,
  })),
);

const ImagingPage = lazy(() =>
  import("@/pages/imaging").then((module) => ({
    default: module.ImagingPage,
  })),
);

const FilesPage = lazy(() =>
  import("@/pages/files").then((module) => ({
    default: module.FilesPage,
  })),
);

const SpecializationsPage = lazy(() =>
  import("@/pages/specializations").then((module) => ({
    default: module.SpecializationsPage,
  })),
);

const PrivacyPage = lazy(() =>
  import("@/pages/privacy").then((module) => ({
    default: module.PrivacyPage,
  })),
);

const ServicesPage = lazy(() =>
  import("@/pages/services").then((module) => ({
    default: module.ServicesPage,
  })),
);

const ConciergeTaskManagerPage = lazy(() =>
  import("@/pages/concierge").then((module) => ({
    default: module.ConciergeTaskManagerPage,
  })),
);

const FeedbackPage = lazy(() =>
  import("@/pages/feedback").then((module) => ({
    default: module.FeedbackPage,
  })),
);

const HotelStatisticsPage = lazy(() => import("@/pages/reports/hotels/page"));
const ReportsPage = lazy(() =>
  import("@/pages/reports").then((module) => ({
    default: module.ReportsPage,
  })),
);

const SopsPage = lazy(() =>
  import("@/pages/sops").then((module) => ({
    default: module.SopsPage,
  })),
);

const PatientDetailPage = lazy(() =>
  import("@/pages/patients/detail-entry").then((module) => ({
    default: module.PatientDetailPage,
  })),
);

const ProviderDetailPage = lazy(() =>
  import("@/pages/providers/detail-entry").then((module) => ({
    default: module.ProviderDetailPage,
  })),
);

const AdminUsersPage = lazy(() =>
  import("@/pages/admin-users").then((module) => ({
    default: module.AdminUsersPage,
  })),
);

const AdminAccessPage = lazy(() =>
  import("@/pages/admin-access").then((module) => ({
    default: module.AdminAccessPage,
  })),
);

const AdminSettingsPage = lazy(() =>
  import("@/pages/admin-settings").then((module) => ({
    default: module.AdminSettingsPage,
  })),
);

const AdminApiConnectionsPage = lazy(() =>
  import("@/pages/admin-api-connections").then((module) => ({
    default: module.AdminApiConnectionsPage,
  })),
);

const AdminDatevPage = lazy(() =>
  import("@/pages/admin-datev").then((module) => ({
    default: module.AdminDatevPage,
  })),
);

const AdminTranslationGlossaryPage = lazy(() =>
  import("@/pages/admin-translation-glossary").then((module) => ({
    default: module.AdminTranslationGlossaryPage,
  })),
);

const PersonnelPage = lazy(() =>
  import("@/pages/personnel/page").then((module) => ({
    default: module.PersonnelPage,
  })),
);

const PersonnelEmployeePage = lazy(() =>
  import("@/pages/personnel/employee-page").then((module) => ({
    default: module.PersonnelEmployeePage,
  })),
);

const MyPersonnelFilePage = lazy(() =>
  import("@/pages/personnel/my-file-page").then((module) => ({
    default: module.MyPersonnelFilePage,
  })),
);

const SanctionsPage = lazy(() =>
  import("@/pages/sanctions/page").then((module) => ({
    default: module.SanctionsPage,
  })),
);

const AdminActivityPage = lazy(() =>
  import("@/pages/admin-activity").then((module) => ({
    default: module.AdminActivityPage,
  })),
);

const AdminSecurityPage = lazy(() =>
  import("@/pages/admin-security").then((module) => ({
    default: module.AdminSecurityPage,
  })),
);

const AdminHealthPage = lazy(() =>
  import("@/pages/admin-health").then((module) => ({
    default: module.AdminHealthPage,
  })),
);

const LegalNoticePage = lazy(() =>
  import("@/pages/legal").then((module) => ({ default: module.LegalNoticePage })),
);
const TwoFactorPage = lazy(() =>
  import("@/pages/two-factor").then((module) => ({ default: module.TwoFactorPage })),
);
const LeadClientFormPage = lazy(() =>
  import("./pages/leads/lead-client-form-page").then((module) => ({
    default: module.LeadClientFormPage,
  })),
);
const LeadRequestPage = lazy(() =>
  import("@/pages/patient-lead/lead-request-page").then((module) => ({
    default: module.LeadRequestPage,
  })),
);
const LeadTrustedPersonsPage = lazy(() =>
  import("@/pages/patient-lead/lead-trusted-persons-page").then((module) => ({
    default: module.LeadTrustedPersonsPage,
  })),
);
const PayLinkPage = lazy(() =>
  import("@/pages/pay/pay-link-page").then((module) => ({
    default: module.PayLinkPage,
  })),
);
const PayerLinkPage = lazy(() =>
  import("@/pages/payer-link/payer-link-page").then((module) => ({
    default: module.PayerLinkPage,
  })),
);
const AccountPage = lazy(() =>
  import("@/pages/account").then((module) => ({ default: module.AccountPage })),
);
const AccountPasswordRequiredPage = lazy(() =>
  import("@/pages/account-password-required").then((module) => ({
    default: module.AccountPasswordRequiredPage,
  })),
);
const AccountTwoFactorRequiredPage = lazy(() =>
  import("@/pages/account-two-factor-required").then((module) => ({
    default: module.AccountTwoFactorRequiredPage,
  })),
);
const IncidentReportPage = lazy(() =>
  import("@/pages/incident-report").then((module) => ({ default: module.IncidentReportPage })),
);
const AdminCompliancePage = lazy(() =>
  import("@/pages/admin-compliance").then((module) => ({
    default: module.AdminCompliancePage,
  })),
);

const AdminCustomFieldsPage = lazy(() =>
  import("@/pages/admin-custom-fields").then((module) => ({
    default: module.AdminCustomFieldsPage,
  })),
);

const AdminAnnouncementsPage = lazy(() =>
  import("@/pages/admin-announcements").then((module) => ({
    default: module.AdminAnnouncementsPage,
  })),
);

/** The 404 page in the lead cabinet's other two languages (DE and RU come from the catalogs). */
const NOT_FOUND_CABINET_TEXT = {
  en: {
    title: "Page not found",
    body: "This address does not exist or is not available in this session.",
    home: "To the start page",
  },
  uk: {
    title: "Сторінку не знайдено",
    body: "Такої адреси немає або вона недоступна для цього сеансу.",
    home: "На головну",
  },
} as const;

function NotFoundPage() {
  const { t, lang } = useLang();
  const { user } = useAuth();
  const cabinetLang = useLeadCabinetLang(user, lang);
  // Inside the shell with a way back (QA 2026-11-12, B S3-3: an unknown
  // address landed on the home page without a word).
  const cabinetText = isLeadPortalUser(user) && (cabinetLang === "en" || cabinetLang === "uk")
    ? NOT_FOUND_CABINET_TEXT[cabinetLang]
    : null;
  const text = cabinetText ?? {
    title: t.app_not_found_title,
    body: t.app_not_found_body,
    home: lang === "de" ? "Zur Startseite" : "На главную",
  };

  return (
    <div className="flex min-h-full items-center justify-center pl-[max(1rem,var(--safe-area-left))] pr-[max(1rem,var(--safe-area-right))] py-6 sm:pl-[max(1.5rem,var(--safe-area-left))] sm:pr-[max(1.5rem,var(--safe-area-right))]" data-testid="not-found-page">
      <div className="w-full max-w-lg rounded-3xl border border-border bg-card p-5 text-center shadow-sm sm:p-8">
        <p className="text-sm font-semibold text-muted-foreground">
          404
        </p>
        <h1 className="mt-3 text-2xl font-semibold text-foreground">
          {text.title}
        </h1>
        <p className="mt-3 text-sm leading-6 text-muted-foreground">
          {text.body}
        </p>
        <Link
          to="/"
          className="mt-5 inline-flex min-h-11 w-full items-center justify-center rounded-lg bg-primary px-4 text-sm font-medium text-primary-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:h-9 sm:min-h-0 sm:w-auto [@media(pointer:coarse)_and_(hover:none)]:h-auto [@media(pointer:coarse)_and_(hover:none)]:min-h-11"
        >
          {text.home}
        </Link>
      </div>
    </div>
  );
}

const ROUTE_ERROR_TEXT = {
  de: {
    title: "Seite konnte nicht geladen werden",
    body: "Bitte laden Sie die Seite neu. Die eingegebenen Daten bleiben auf dem Server unverändert.",
    reload: "Neu laden",
    call: "Das Anruffenster konnte nicht geladen werden",
  },
  ru: {
    title: "Не удалось загрузить страницу",
    body: "Обновите страницу. Данные на сервере не изменились.",
    reload: "Обновить",
    call: "Не удалось открыть окно звонка",
  },
} as const;

function RouteErrorScreen() {
  const text = ROUTE_ERROR_TEXT[useLang().lang];
  return (
    <div className="h-full overflow-x-clip overflow-y-auto overscroll-y-contain bg-background [-webkit-overflow-scrolling:touch]">
      <div className="flex min-h-full items-center justify-center pl-[max(1rem,var(--safe-area-left))] pr-[max(1rem,var(--safe-area-right))] pt-[max(1.5rem,var(--safe-area-top))] pb-[max(1.5rem,var(--safe-area-bottom))] sm:pl-[max(1.5rem,var(--safe-area-left))] sm:pr-[max(1.5rem,var(--safe-area-right))]">
        <div className="w-full max-w-md rounded-xl border border-border bg-card p-5 text-center shadow-sm sm:p-6">
          <h1 className="text-lg font-semibold text-foreground">{text.title}</h1>
          <p className="mt-2 text-sm leading-6 text-muted-foreground">{text.body}</p>
          <button
            type="button"
            className="mt-4 inline-flex min-h-11 w-full items-center justify-center rounded-lg bg-primary px-4 text-sm font-medium text-primary-foreground sm:h-9 sm:min-h-0 sm:w-auto [@media(pointer:coarse)_and_(hover:none)]:h-auto [@media(pointer:coarse)_and_(hover:none)]:min-h-11"
            onClick={() => window.location.reload()}
          >
            {text.reload}
          </button>
        </div>
      </div>
    </div>
  );
}

/** Errors outside the page boundary: without it the router shows its own English text. */
function RootRouteError() {
  const error = useRouteError();
  useEffect(() => {
    if (!reloadOnceForStaleChunk(error)) console.error("App render failed", error);
  }, [error]);
  return <RouteErrorScreen />;
}

/**
 * The call windows are loaded on demand. When one of them cannot load or
 * crashes, the page underneath stays; a running call is never reloaded away.
 */
class CallLayerErrorBoundary extends Component<{ children: ReactNode }, { hasError: boolean }> {
  state = { hasError: false };

  static getDerivedStateFromError() {
    return { hasError: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    if (reloadOnceForStaleChunk(error)) return;
    console.error("Call window failed", error, info);
  }

  render() {
    if (!this.state.hasError) return this.props.children;
    const text = ROUTE_ERROR_TEXT[getLang()];
    return (
      <div
        role="alert"
        data-testid="call-window-error"
        className="fixed right-[max(1rem,var(--safe-area-right))] bottom-[max(1rem,var(--safe-area-bottom))] z-[80] flex max-w-[calc(100vw-2rem)] items-center gap-3 rounded-xl border border-border bg-card p-3 shadow-lg"
      >
        <span className="text-sm text-foreground">{text.call}</span>
        <button
          type="button"
          className="inline-flex min-h-9 shrink-0 items-center justify-center rounded-lg bg-primary px-3 text-sm font-medium text-primary-foreground pointer-coarse:min-h-11"
          onClick={() => window.location.reload()}
        >
          {text.reload}
        </button>
      </div>
    );
  }
}

class RouteErrorBoundary extends Component<
  { children: ReactNode; resetKey: string },
  { hasError: boolean }
> {
  state = { hasError: false };

  static getDerivedStateFromError() {
    return { hasError: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    if (reloadOnceForStaleChunk(error)) {
      return;
    }
    console.error("Route render failed", error, info);
  }

  componentDidUpdate(prevProps: { resetKey: string }) {
    // Clear a caught error when navigating to a different route — without remounting the
    // whole subtree. (Keying this boundary by location remounted Suspense + the shell on
    // every navigation, which flashed like a full page reload.)
    if (prevProps.resetKey !== this.props.resetKey && this.state.hasError) {
      this.setState({ hasError: false });
    }
  }

  render() {
    if (!this.state.hasError) {
      return this.props.children;
    }

    return <RouteErrorScreen />;
  }
}

/**
 * The legal notice is public. A signed-in patient or lead reads it inside the
 * portal, with the menu, instead of on the bare page that leads "back to login".
 */
function LegalNoticeRoute() {
  const { user, loading } = useAuth();
  if (loading) return <div className="min-h-screen bg-background" />;
  return user?.role === "patient" && !user.password_change_required ? <AppLayout /> : <Outlet />;
}

function AppRootLayout() {
  const location = useLocation();

  // The error boundary stays mounted across navigation (no key) so switching menu items
  // doesn't remount Suspense + the whole shell (which flashed like a full reload). It
  // recovers from a caught error via resetKey when the path changes.
  return (
    <AuthProvider>
      <InAppNavigationBlockerProvider>
        <RealtimeProvider>
          {/* The call lives outside every page and outside the error boundary:
              moving between sections or a crashing page never ends it. */}
          <VideoCallProvider>
            <TooltipProvider>
              <RouteErrorBoundary resetKey={location.pathname}>
                <Suspense fallback={<div className="min-h-screen bg-background" />}>
                  <Outlet />
                </Suspense>
              </RouteErrorBoundary>
              <CallLayerErrorBoundary>
                <VideoCallLayer />
              </CallLayerErrorBoundary>
            </TooltipProvider>
          </VideoCallProvider>
        </RealtimeProvider>
      </InAppNavigationBlockerProvider>
    </AuthProvider>
  );
}

const appRoutes = createRoutesFromElements(
  <Route element={<AppRootLayout />} errorElement={<RootRouteError />}>
    <Route path="/login" element={<LoginPage />} />
    <Route path="/legal" element={<LegalNoticeRoute />}>
      <Route index element={<LegalNoticePage />} />
    </Route>
    <Route path="/account/password-required" element={<AccountPasswordRequiredPage />} />
    <Route path="/account/two-factor-required" element={<AccountTwoFactorRequiredPage />} />
    <Route path="/payer" element={<PayerLinkPage />} />
    <Route path="/payer/completed" element={<PayerLinkPage />} />
    <Route path="/pay/:token" element={<PayLinkPage />} />
    <Route element={<AppLayout />}>
      <Route index element={<DashboardPage />} />
      <Route path="notifications" element={<PatientNotificationsPage />} />
      <Route path="request" element={<LeadRequestPage />} />
      <Route path="trusted-persons" element={<LeadTrustedPersonsPage />} />
      <Route path="chat" element={<ChatPage />} />
      <Route path="video-calls" element={<VideoCallsPage />} />
      <Route path="call/:id" element={<CallLinkPage />} />
      <Route path="notes" element={<InternalNotesPage />} />
      <Route path="reports" element={<ReportsPage />} />
      <Route path="hotels" element={<HotelStatisticsPage />} />
      <Route path="reports/hotels" element={<StaffRouteRedirect to="/hotels" replace />} />
      <Route path="sops" element={<SopsPage />} />
      <Route path="leads" element={<LeadsPage />} />
      <Route path="leads/:leadId/client-form" element={<LeadClientFormPage />} />
      <Route path="projects" element={<ProjectsPage />} />
      <Route path="patients" element={<PatientsPage />} />
      <Route path="patients/:id" element={<PatientDetailPage />} />
      <Route path="recommendations" element={<PatientRecommendationsPage />} />
      <Route path="medical-record" element={<PatientMedicalRecordPage />} />
      <Route path="lab-results" element={<PatientLabResultsPage />} />
      <Route path="imaging" element={<PatientImagingPage />} />
      <Route path="subscriptions" element={<PatientSubscriptionsPage />} />
      <Route path="providers" element={<ProvidersPage />} />
      <Route path="providers/:id" element={<ProviderDetailPage />} />
      <Route path="orders" element={<OrdersPage />} />
      <Route path="orders/:orderId" element={<OrdersPage />} />
      <Route path="contracts" element={<ContractsPage />} />
      <Route path="invoices" element={<InvoicesPage />} />
      <Route path="company-finance" element={<CompanyFinancePage />} />
      <Route path="finance-catalog" element={<FinanceCatalogPage />} />
      <Route path="medications" element={<MedicationsPage />} />
      <Route path="documents" element={<DocumentsPage />} />
      <Route path="documents/intake" element={<DocumentsPage />} />
      <Route path="documents/translation-requests" element={<DocumentsPage />} />
      <Route
        path="documents/specializations"
        element={<StaffRouteRedirect to="/specializations" />}
      />
      <Route path="documents/:documentId" element={<DocumentsPage />} />
      <Route path="imaging-studies" element={<ImagingPage />} />
      <Route path="files" element={<FilesPage />} />
      <Route path="specializations" element={<SpecializationsPage />} />
      <Route path="concierge" element={<StaffRouteRedirect to="/task-manager" />} />
      <Route path="task-manager" element={<ConciergeTaskManagerPage />} />
      <Route path="services" element={<ServicesPage />} />
      <Route path="feedback" element={<FeedbackPage />} />
      <Route path="privacy" element={<PrivacyPage />} />
      <Route path="cases" element={<LegacyCasesRedirect />} />
      <Route path="cases/:caseId" element={<LegacyCasesRedirect />} />
      <Route path="appointments" element={<AppointmentsPage />} />
      <Route path="employees" element={<EmployeesPage />} />
      <Route path="interpreters" element={<InterpretersPage />} />
      <Route path="interpreters/:interpreterId" element={<InterpretersPage />} />
      <Route path="admin/users" element={<AdminUsersPage />} />
      <Route path="admin/access" element={<AdminAccessPage />} />
      <Route path="admin/settings" element={<AdminSettingsPage />} />
      <Route path="admin/datev" element={<AdminDatevPage />} />
      <Route path="admin/signatures" element={<StaffRouteRedirect to="/admin/api-connections" replace />} />
      <Route path="admin/api-connections" element={<AdminApiConnectionsPage />} />
      <Route path="personnel" element={<PersonnelPage />} />
      <Route path="personnel/:employeeId" element={<PersonnelEmployeePage />} />
      <Route path="my-personnel-file" element={<MyPersonnelFilePage />} />
      <Route path="sanctions" element={<SanctionsPage />} />
      <Route path="admin/activity" element={<AdminActivityPage />} />
      <Route path="admin/security" element={<AdminSecurityPage />} />
      <Route path="admin/health" element={<AdminHealthPage />} />
      <Route path="admin/compliance" element={<AdminCompliancePage />} />
      <Route path="incidents" element={<IncidentReportPage />} />
      <Route path="account" element={<AccountPage />} />
      <Route path="security/two-factor" element={<TwoFactorPage />} />
      {/* Notification channels are hidden (owner decision 2026-11-12). */}
      <Route path="admin/notifications/*" element={<StaffRouteRedirect to="/" replace />} />
      <Route path="admin/custom-fields" element={<AdminCustomFieldsPage />} />
      <Route path="admin/announcements" element={<AdminAnnouncementsPage />} />
      <Route
        path="admin/translation-glossary"
        element={<AdminTranslationGlossaryPage />}
      />
      <Route path="*" element={<NotFoundPage />} />
    </Route>
  </Route>,
);

let appRouter: ReturnType<typeof createBrowserRouter> | null = null;
function getAppRouter() {
  if (!appRouter) {
    appRouter = createBrowserRouter(appRoutes);
  }
  return appRouter;
}

function StaffRouteRedirect({ to, replace = false }: { to: string; replace?: boolean }) {
  const { staffGo } = useStaffNavigate();

  useEffect(() => {
    staffGo(to, { replace });
  }, [staffGo, to, replace]);

  return null;
}

export default function App() {
  const [router] = useState(getAppRouter);

  useEffect(() => {
    installVisualViewportCssVars();
  }, []);

  return <RouterProvider router={router} />;
}
