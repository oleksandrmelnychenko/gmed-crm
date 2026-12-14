import { lazy, Suspense, useEffect, useLayoutEffect, useMemo, type CSSProperties, type ReactNode } from "react";

import { CommandPalette } from "@/components/command-palette";
import { Toaster } from "@/components/ui/toast";
import { useAuth } from "@/lib/auth";
import { DEFAULT_THEME, themeCssVariables, withContrast, withControls } from "@/lib/appearance-theme";
import { useAppearanceTheme } from "@/lib/use-appearance-theme";
import { useLang } from "@/lib/i18n";
import { useNavState } from "@/lib/nav-state";
import { isLeadPortalUser, pageLabelKeyForPath } from "@/lib/staff-route-access";
import { isDarkHexColor, syncNativeChrome } from "@/lib/mobile/runtime";
import { cn } from "@/lib/utils";
import { useLeadCabinetLang } from "@/pages/patient-lead/lead-cabinet-language";
import { leadShellNavLabel, leadShellText } from "@/pages/patient-lead/lead-shell-text";
import { closeDetachedDocument, useDetachedDocument } from "@/pages/documents/ui/floating-viewer/detached-document-store";
import { useLocation } from "react-router-dom";

import { NavPanel } from "../nav-panel";
import { Topbar } from "../topbar";
import { PatientMobileTabbar } from "./patient-mobile-tabbar";
import { WorkspaceRailResolver, type WorkspaceRailKind } from "./workspace-rail-resolver";
import "./patient-portal-theme.css";
import "../ui/gmed-theme.css";
import "./gmed-shell-theme.css";
import "./staff-portal-theme.css";
import "../ui/gmed-controls.css";
import "../ui/form-labels.css";

// The movable document window of the staff app (owner 2026-11-30), loaded once a document is detached.
const DetachedDocumentHost = lazy(() =>
  import("@/pages/documents/ui/floating-viewer/detached-document-host").then((module) => ({ default: module.DetachedDocumentHost })),
);

type AppShellFrameProps = {
  children: ReactNode;
  workspaceRailKind: WorkspaceRailKind;
  hideMobileTabbar?: boolean;
};

export function AppShellFrame({ children, workspaceRailKind, hideMobileTabbar = false }: AppShellFrameProps) {
  const { collapsed, close } = useNavState();
  const { lang, t } = useLang();
  const { user } = useAuth();
  // The lead cabinet speaks DE, EN, UA and RU; its shell follows (QA 2026-10-24, A-7).
  const cabinetLang = useLeadCabinetLang(user, lang);
  const leadShell = isLeadPortalUser(user) ? leadShellText(cabinetLang) : null;
  const skipToContentLabel = leadShell?.skipToContent ?? (lang === "de" ? "Zum Inhalt springen" : "Перейти к содержанию");
  const toggleSidebarLabel = leadShell?.toggleSidebar ?? t.ui_toggle_sidebar;
  const leadPortal = leadShell !== null;
  const patientPortal = user?.role === "patient";
  const portalMode = !user ? undefined : leadPortal ? "lead" : patientPortal ? "patient" : "staff";
  const themeScope = !user ? null : patientPortal ? "patient-portal-theme" : "staff-portal-theme";
  const detachedDocument = useDetachedDocument();
  const staffApp = Boolean(user) && !patientPortal && !leadPortal;
  // Another login (or logout) never sees the document the last one detached.
  const userId = user?.id;
  useEffect(() => () => closeDetachedDocument(), [userId]);
  // The browser tab names the page: "GMED · Пациенты" (QA 2026-11-12, B S3-10).
  const { pathname } = useLocation();
  const pageLabel = useMemo(() => {
    const page = pageLabelKeyForPath(pathname, leadPortal ? "lead" : patientPortal ? "patient" : "staff");
    if (!page) return null;
    const catalog = t as unknown as Record<string, string | undefined>;
    const fallback = catalog[page.labelKey] ?? t.uiText[page.labelKey] ?? "";
    return leadShell ? leadShellNavLabel(leadShell, page.id, fallback) : fallback;
  }, [leadPortal, leadShell, pathname, patientPortal, t]);
  useEffect(() => {
    document.title = pageLabel ? `GMED · ${pageLabel}` : "GMED";
  }, [pageLabel]);
  const { theme, contrast, controls } = useAppearanceTheme();
  // The default uses the existing stylesheet unchanged, including its legacy dark palette.
  // A contrast level or own control colours write the full palette, Graphite included.
  const themeVariables = useMemo(() => theme.id === DEFAULT_THEME.id && contrast === "standard" && !controls
    ? {} : themeCssVariables(withControls(withContrast(theme, contrast), controls)), [theme, contrast, controls]);
  // Sheets and dialogs render into document.body and need the same palette.
  // Remove the previous workspace scope on logout or a role change.
  useLayoutEffect(() => {
    if (!themeScope) return;
    const classes = ["gmed-theme", themeScope];
    document.body.classList.add(...classes);
    const previous = Object.keys(themeVariables).map((key) => [key, document.body.style.getPropertyValue(key)]);
    for (const [key, value] of Object.entries(themeVariables)) document.body.style.setProperty(key, value);
    return () => {
      document.body.classList.remove(...classes);
      for (const [key, value] of previous) {
        if (value) document.body.style.setProperty(key, value);
        else document.body.style.removeProperty(key);
      }
    };
  }, [themeScope, themeVariables]);
  // `<html lang>` follows the cabinet language, UA and EN included (QA 2026-10-25, G F-G6): screen
  // readers and hyphenation. Every `useLang` sets the portal language there; the cabinet's wins.
  useEffect(() => {
    if (!leadPortal) return;
    const root = document.documentElement;
    const apply = () => {
      if (root.lang !== cabinetLang) root.lang = cabinetLang;
    };
    apply();
    const observer = new MutationObserver(apply);
    observer.observe(root, { attributes: true, attributeFilter: ["lang"] });
    return () => {
      observer.disconnect();
      root.lang = lang;
    };
  }, [leadPortal, cabinetLang, lang]);

  useEffect(() => {
    const syncChrome = () => {
      const dark = document.documentElement.classList.contains("dark");
      const customSurface = controls?.surface ?? theme.colors.surface;
      const surface = theme.id === DEFAULT_THEME.id && !controls?.surface
        ? (dark ? "#232631" : "#ffffff")
        : customSurface;
      const effectiveDark = surface ? isDarkHexColor(surface) : dark;
      void syncNativeChrome({ backgroundColor: surface, dark: effectiveDark });
    };
    syncChrome();
    const observer = new MutationObserver(syncChrome);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    return () => {
      observer.disconnect();
      const rootDark = document.documentElement.classList.contains("dark");
      void syncNativeChrome({
        backgroundColor: rootDark ? "#232631" : "#ffffff",
        dark: rootDark,
      });
    };
  }, [controls?.surface, theme.colors.surface, theme.id]);

  return (
    <div
      data-portal-mode={portalMode}
      className={cn("flex h-full min-h-0 min-w-0 flex-col overflow-x-clip bg-background", themeScope && "gmed-theme", themeScope)}
      style={themeScope ? themeVariables as CSSProperties : undefined}
    >
      <a
        href="#main-content"
        className="sr-only fixed left-3 top-[calc(0.75rem+var(--safe-area-top))] z-[60] rounded-md bg-foreground px-3 py-2 text-sm font-medium text-background focus:not-sr-only focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        {skipToContentLabel}
      </a>
      <Topbar />
      <div className={cn("app-shell-body relative flex min-h-0 min-w-0 flex-1 overflow-x-clip", patientPortal ? "bg-card" : "bg-muted/60")}>
        <NavPanel />
        {!collapsed ? (
          <button
            type="button"
            className="fixed inset-0 z-40 touch-none bg-foreground/25 lg:hidden"
            aria-label={toggleSidebarLabel}
            onClick={close}
          />
        ) : null}
        <WorkspaceRailResolver workspaceRailKind={workspaceRailKind} />
        <main
          id="main-content"
          tabIndex={-1}
          className={cn(
            "min-h-0 min-w-0 flex-1 overflow-x-clip overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] sm:[scrollbar-gutter:stable] bg-card px-2.5 py-3 sm:ml-1 sm:mt-1 sm:rounded-tl-lg sm:border-t sm:border-border/40 sm:px-4 sm:py-3.5 lg:px-5 lg:py-4 [&::-webkit-scrollbar-track]:my-1.5",
            workspaceRailKind === "appointment" && "bg-card",
            // Patients and leads on a phone: a 16 px gutter, not the dense staff spacing (owner 2026-10-27).
            patientPortal && "px-4 py-4",
          )}
        >
          {children}
        </main>
      </div>
      {patientPortal && !leadPortal ? <PatientMobileTabbar hidden={hideMobileTabbar} /> : null}
      <CommandPalette />
      <Toaster />
      {staffApp && detachedDocument ? (
        <Suspense fallback={null}>
          <DetachedDocumentHost />
        </Suspense>
      ) : null}
    </div>
  );
}
