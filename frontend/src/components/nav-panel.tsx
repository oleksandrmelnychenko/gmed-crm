import { useEffect, useId, useRef, useState } from "react";
import { NavLink, useLocation } from "react-router-dom";
import { ChevronDown, LogOut, LockKeyhole, X } from "lucide-react";
import { GmedWordmark } from "@/components/gmed-wordmark";
import { navItemIcon } from "@/components/nav-item-icon";
import { useAuth } from "@/lib/auth";
import { formatUnknownValue, useLang, type Translations } from "@/lib/i18n";
import { useNavCounters } from "@/lib/use-nav-counters";
import { useNavState } from "@/lib/nav-state";
import { usePortalLang } from "@/lib/portal-i18n";
import { portalNavText } from "@/lib/portal-nav-text";
import { usePortalAccountLabel } from "@/lib/portal-account-label";
import { useLeadPortalClosed } from "@/pages/patient-lead/lead-portal-closed";
import { useLeadCabinetLangState } from "@/pages/patient-lead/lead-cabinet-language";
import { LEAD_PORTAL_AFTER_REQUEST, leadPortalFeatureLabels, leadShellNavLabel, leadShellText } from "@/pages/patient-lead/lead-shell-text";
import {
  canAccessStaffRoute,
  isLeadPortalUser,
  listLeadPortalNavItems,
  listPatientPortalNavItems,
  listStaffNavItems,
  PATIENT_PORTAL_NAV_GROUPS,
  portalNavItemAlsoActive,
  type PatientPortalNavGroup,
  type PatientPortalNavItem,
  type StaffNavItem,
  type StaffNavSection,
} from "@/lib/staff-route-access";
import { cn } from "@/lib/utils";
import { isNativeRuntime } from "@/lib/mobile/runtime";
import { LeadPortalPlanDialog } from "@/components/lead-portal-plan-dialog";
import { PortalSubscriptionLock } from "@/components/portal-subscription-lock";
import {
  hasPortalSubscription,
  isPortalRouteLocked,
  isPortalSubscriptionPaused,
} from "@/lib/portal-subscription";
import { clearApiCache } from "@/lib/api";
import { isPortalLegalRepresentative, selectPortalPatient, usePortalPatientId } from "@/lib/portal-patient-context";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { PortalSidebarPatientSwitcher } from "@/components/app-shell/portal-patient-switcher";
import { useLocalStorage } from "@/components/data-table/use-local-storage";

interface NavItem {
  id: string;
  to: string;
  labelKey: string;
  /** Said instead of the catalog text (the lead cabinet's shell in its own language). */
  label?: string;
  locked?: boolean;
  /** The heading the entry stands under in the patient portal. */
  group?: PatientPortalNavGroup;
  /** Portal pages without a menu entry that this entry stands for. */
  alsoActiveOn?: readonly string[];
}

const STAFF_NAV_SECTIONS: StaffNavSection[] = [
  "main",
  "crm",
  "medicine",
  "accounting",
  "security",
  "dsgvo",
  "admin",
];

const navSectionsSerializer = {
  parse(raw: string): StaffNavSection[] {
    const value: unknown = JSON.parse(raw);
    return Array.isArray(value) ? STAFF_NAV_SECTIONS.filter((section) => value.includes(section)) : [];
  },
  stringify: (value: StaffNavSection[]) => JSON.stringify(value),
};

const SECTION_LABEL_KEYS: Record<StaffNavSection, string> = {
  main: "nav_main",
  crm: "nav_crm",
  medicine: "nav_medicine",
  accounting: "nav_accounting",
  security: "nav_section_security",
  dsgvo: "nav_section_dsgvo",
  admin: "nav_admin",
};

function toNavItem(item: StaffNavItem, lang: string): NavItem {
  const fallbackLabel =
    item.id === "admin/translation-glossary"
      ? lang === "de"
        ? "Übersetzungsglossar"
        : "Словарь терминов"
      : undefined;
  return {
    id: item.id,
    to: item.to,
    labelKey: item.labelKey,
    ...(fallbackLabel ? { label: fallbackLabel } : {}),
  };
}

function toPatientNavItem(item: PatientPortalNavItem): NavItem {
  return { id: item.id, to: item.to, labelKey: item.labelKey, group: item.group, alsoActiveOn: item.alsoActiveOn };
}

export function NavPanel() {
  const { user, logout, refreshUser } = useAuth();
  const { staffGo } = useStaffNavigate();
  const { lang, t } = useLang();
  const { portalLang } = usePortalLang();
  const { collapsed, compactViewport, close } = useNavState();
  const isPatientPortal = user?.role === "patient";
  const isLeadPortal = isLeadPortalUser(user);
  const staffTexts = t as unknown as Record<string, string>;
  const tr = isPatientPortal && !isLeadPortal ? portalNavText(staffTexts, portalLang) : staffTexts;
  // The lead cabinet speaks DE, EN, UA and RU; its shell follows (QA 2026-10-24, A-7).
  const { lang: cabinetLang, settled: cabinetLangSettled } = useLeadCabinetLangState(user, lang);
  const shellText = isLeadPortal ? leadShellText(cabinetLang) : null;
  const portalName = shellText?.portalName ?? tr.portal_dashboard_patient_portal;
  const navAriaLabel = shellText?.menu ?? tr.nav_portal_menu ?? (lang === "de" ? "Navigation" : "Навигация");
  const closeDrawerLabel = shellText?.planDialog.close ?? tr.common_close;
  // On the request page the cabinet may still take the language of the request over once it is
  // loaded: until then the side bar shows a neutral skeleton, not the portal language for a
  // moment first (QA 2026-10-25, E-13). Every other page keeps the fallback language.
  const { pathname } = useLocation();
  const requestRoute = pathname.replace(/\/+$/, "") === "" || pathname.replace(/\/+$/, "") === "/request";
  const shellPending = isLeadPortal && !cabinetLangSettled && requestRoute;
  const withShellLabel = (item: NavItem): NavItem =>
    shellText ? { ...item, label: leadShellNavLabel(shellText, item.id, tr[item.labelKey] ?? item.labelKey) } : item;
  const logoutLabel = shellText?.signOut ?? tr.nav_logout;
  const patientId = usePortalPatientId(user?.id);
  const subscribed = hasPortalSubscription(user, patientId);
  // A paused subscription keeps agreed visits, the subscriptions page and the chat.
  const subscriptionPaused = isPortalSubscriptionPaused(user ?? null, patientId);
  // An ambiguous family login first opens the patient chooser in the shell;
  // no service module mounts until a person is selected.
  const needsPatientSelection = (user?.patients?.length ?? 0) > 1
    && !user?.patients?.some((patient) => patient.id === patientId);
  const [lockedModule, setLockedModule] = useState<{ id: string; label: string } | null>(null);
  // A parent's login in the lead cabinet is no patient: the cabinet names it.
  const cabinetAccountLabel = usePortalAccountLabel(isPatientPortal ? user?.id : null);
  // A parent in the patient portal of a minor is the legal representative,
  // not the patient (owner decision 2026-11-13).
  const portalAccountLabel = isPatientPortal && !isLeadPortal && isPortalLegalRepresentative(user, patientId)
    ? tr.portal_role_legal_representative ?? null
    : cabinetAccountLabel;
  // A parent whose access to every request ended sees the cabinet's notice alone, without the
  // locked entries of the patient portal (QA 2026-10-24, B-2/D-4).
  const leadPortalClosed = useLeadPortalClosed(isLeadPortal ? user?.id : null);
  // The patient's "Chat" entry counts unread answers like the staff one
  // (global QA 2026-11-10); the lead cabinet and a portal without an open
  // chat (no subscription, person not chosen yet) have no chat to count.
  const patientChatOpen = isPatientPortal && !isLeadPortal && (subscribed || subscriptionPaused) && !needsPatientSelection;
  const counters = useNavCounters(
    Boolean(user) && (!isPatientPortal || patientChatOpen),
    Boolean(user && !isPatientPortal && canAccessStaffRoute(user.role, "/leads", user.capabilities)),
  );
  // One entry for the patient portal to come opens the dialog that lists it (owner 2026-10-26, C1):
  // not ten locked entries that dominate the navigation of somebody who has not even sent the request.
  const patientPortalNav = isPatientPortal
    ? isLeadPortal
      ? [
          ...listLeadPortalNavItems().filter((item) => item.id !== "account" && item.id !== "legal").map(toPatientNavItem),
          ...(leadPortalClosed ? [] : [{ id: LEAD_PORTAL_AFTER_REQUEST, to: "#", labelKey: LEAD_PORTAL_AFTER_REQUEST, locked: true }]),
          ...listLeadPortalNavItems().filter((item) => item.id === "account" || item.id === "legal").map(toPatientNavItem),
        ].map(withShellLabel)
      : listPatientPortalNavItems({ leadRequests: Boolean(user?.lead_portal?.requests) })
        .map((item) => ({ ...toPatientNavItem(item), locked: !needsPatientSelection && isPortalRouteLocked(user ?? null, patientId, item.to) }))
    : [];
  const staffNavBySection =
    user && user.role !== "patient"
      ? groupStaffNavItems(
          listStaffNavItems(user.role, user.capabilities, {
            hasPersonnelFile: user.has_personnel_file,
            videoCallsEnabled: Boolean(user.video_calls_enabled) && !isNativeRuntime(),
          }),
          lang,
        )
      : new Map<StaffNavSection, NavItem[]>();
  const closeOnCompactViewport = () => {
    if (!collapsed && compactViewport) {
      close();
    }
  };

  const navRef = useRef<HTMLElement>(null);
  const mobileDrawerOpen = compactViewport && !collapsed;

  const closeAndRestoreFocus = () => {
    close();
    const trigger = document.querySelector<HTMLElement>('[data-testid="portal-menu-button"]');
    trigger?.focus();
  };

  useEffect(() => {
    if (!mobileDrawerOpen) return;

    const mainContent = document.getElementById("main-content") as (HTMLElement & { inert: boolean }) | null;
    const tabbar = document.querySelector<HTMLElement>(".patient-mobile-tabbar") as (HTMLElement & { inert: boolean }) | null;
    const hadMainInert = Boolean(mainContent?.inert);
    const hadTabbarInert = Boolean(tabbar?.inert);

    if (mainContent && !hadMainInert) mainContent.inert = true;
    if (tabbar && !hadTabbarInert) tabbar.inert = true;

    const active = document.activeElement;
    if (!active || !navRef.current?.contains(active)) {
      const closeButton = navRef.current?.querySelector<HTMLElement>('[data-testid="mobile-nav-close"]');
      closeButton?.focus({ preventScroll: true });
    }

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        close();
        const trigger = document.querySelector<HTMLElement>('[data-testid="portal-menu-button"]');
        trigger?.focus();
        return;
      }
      if (event.key === "Tab" && navRef.current) {
        const focusables = Array.from(
          navRef.current.querySelectorAll<HTMLElement>(
            'a[href], button:not(:disabled), [tabindex]:not([tabindex="-1"])',
          ),
        ).filter((el) => el.offsetParent !== null && !el.closest("[hidden]"));
        if (focusables.length === 0) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        if (event.shiftKey && document.activeElement === first) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault();
          first.focus();
        }
      }
    };
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      if (mainContent && !hadMainInert) mainContent.inert = false;
      if (tabbar && !hadTabbarInert) tabbar.inert = false;
    };
  }, [close, mobileDrawerOpen]);

  return (
    <>
    <nav
      ref={navRef}
      aria-label={navAriaLabel}
      inert={compactViewport && collapsed}
      className={cn(
        "app-navigation relative z-40 flex min-h-0 shrink-0 flex-col overflow-hidden bg-sidebar transition-[width,transform] duration-200 ease-out motion-reduce:transition-none lg:relative lg:inset-auto lg:translate-x-0 max-lg:fixed max-lg:inset-y-0 max-lg:left-0 max-lg:z-50 max-lg:w-[min(20rem,86vw)] max-lg:border-r max-lg:border-sidebar-border max-lg:pt-[var(--safe-area-top)] max-lg:pl-[var(--safe-area-left)] max-lg:shadow-2xl",
        collapsed
          ? "w-14 items-center max-lg:pointer-events-none max-lg:-translate-x-full"
          : "w-60 max-lg:translate-x-0",
      )}
    >
      <div className="flex shrink-0 items-center justify-between gap-2 border-b border-sidebar-border px-3 py-2 lg:hidden">
        <div className="flex min-w-0 items-center gap-2">
          <GmedWordmark className="h-5 w-auto shrink-0 text-foreground" />
          <span className="truncate text-xs font-semibold text-foreground">
            {isPatientPortal ? portalName : "CONSOLE"}
          </span>
        </div>
        <button
          type="button"
          onClick={closeAndRestoreFocus}
          aria-label={closeDrawerLabel}
          title={closeDrawerLabel}
          data-testid="mobile-nav-close"
          className="inline-flex size-11 shrink-0 items-center justify-center rounded-lg text-sidebar-foreground/80 transition-colors hover:bg-sidebar-accent hover:text-sidebar-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring motion-reduce:transition-none"
        >
          <X aria-hidden="true" className="size-5" />
        </button>
      </div>
      {user && (
        <div className={cn("shrink-0", collapsed ? "px-2 pt-3" : "px-3 pt-3")}>
          <UserCard
            name={user.name}
            role={user.role}
            // The lead cabinet names a parent's login; a lead's own name stands alone (labels audit 2026-10-26, B1).
            roleText={shellPending ? null : portalAccountLabel || null}
            hideRole={isLeadPortal && !portalAccountLabel}
            tr={tr}
            translations={t}
            collapsed={collapsed}
          />
          {!shellPending &&
          isPatientPortal &&
          !isLeadPortal &&
          !pathname.startsWith("/request") &&
          !pathname.startsWith("/trusted-persons") &&
          (user.patients?.length ?? 0) > 1 ? (
            <PortalSidebarPatientSwitcher
              patients={user.patients ?? []}
              selectedPatientId={patientId}
              lang={lang}
              collapsed={collapsed}
              onSelect={(nextPatientId) => {
                if (nextPatientId === patientId) {
                  closeOnCompactViewport();
                  return;
                }
                clearApiCache();
                selectPortalPatient(user.id, nextPatientId);
                void refreshUser().catch(() => null);
                const onAccountOnlyPage = ["/account", "/legal", "/security"].some(
                  (path) => pathname === path || pathname.startsWith(`${path}/`),
                );
                staffGo(onAccountOnlyPage ? "/" : pathname, { replace: true });
                closeOnCompactViewport();
              }}
            />
          ) : null}
        </div>
      )}
      <div className={cn("min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] py-4", collapsed ? "w-full px-2" : "px-3")}>
        {shellPending ? (
          <NavSkeleton collapsed={collapsed} />
        ) : isPatientPortal ? (
          <PatientNavGroups
            items={patientPortalNav}
            tr={tr}
            translations={t}
            collapsed={collapsed}
            counters={patientChatOpen ? { chat: counters.chatUnread } : undefined}
            onNavigate={closeOnCompactViewport}
            lockedLabel={shellText?.locked ?? tr.nav_portal_locked ?? (lang === "de" ? "Gesperrt" : "Закрыто")}
            onLocked={(id, label) => {
              setLockedModule({ id, label });
              closeOnCompactViewport();
            }}
          />
        ) : (
          <StaffNavGroups
            staffNavBySection={staffNavBySection}
            tr={tr}
            translations={t}
            collapsed={collapsed}
            counters={{ chat: counters.chatUnread, leads: counters.newLeads }}
            onNavigate={closeOnCompactViewport}
          />
        )}
      </div>

      <div className={cn("shrink-0 border-t border-sidebar-border max-lg:pb-[max(0.75rem,var(--safe-area-bottom))]", collapsed ? "py-2 px-2" : "py-3 px-3")}>
        <button
          type="button"
          onClick={logout}
          title={collapsed && !shellPending ? logoutLabel : undefined}
          aria-label={logoutLabel}
          aria-busy={shellPending || undefined}
          className={cn(
            "flex items-center rounded-lg text-sidebar-foreground/85 transition-colors hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-sidebar-ring motion-reduce:transition-none",
            collapsed ? "justify-center size-11 mx-auto" : "gap-3 w-full px-3 py-2.5 max-lg:min-h-11 pointer-coarse:min-h-11 text-sm",
          )}
        >
          <LogOut aria-hidden="true" className={cn("shrink-0", collapsed ? "size-5" : "size-[18px]")} />
          {!collapsed && (shellPending
            ? <span aria-hidden="true" className="h-3.5 w-20 animate-pulse rounded bg-sidebar-foreground/15 motion-reduce:animate-none" />
            : <span className="whitespace-nowrap overflow-hidden">{logoutLabel}</span>)}
        </button>
      </div>
    </nav>
    {isLeadPortal && lockedModule ? <LeadPortalPlanDialog
      key={lockedModule.id}
      lang={cabinetLang}
      // The whole portal, not one module: the server knows it as "services".
      moduleId={lockedModule.id === LEAD_PORTAL_AFTER_REQUEST ? "services" : lockedModule.id}
      moduleLabel={lockedModule.label}
      features={lockedModule.id === LEAD_PORTAL_AFTER_REQUEST ? leadPortalFeatureLabels(cabinetLang) : undefined}
      onClose={() => setLockedModule(null)}
    /> : null}
    {!isLeadPortal && lockedModule ? <PortalSubscriptionLock paused={subscriptionPaused} label={lockedModule.label} onClose={() => setLockedModule(null)} /> : null}
    </>
  );
}

function StaffNavGroups({
  staffNavBySection,
  tr,
  translations,
  collapsed,
  counters,
  onNavigate,
}: {
  staffNavBySection: Map<StaffNavSection, NavItem[]>;
  tr: Record<string, string>;
  translations: UnknownTranslations;
  collapsed: boolean;
  counters?: NavCounterMap;
  onNavigate: () => void;
}) {
  const location = useLocation();
  const groupId = useId();
  const [closedSections, setClosedSections] = useLocalStorage<StaffNavSection[]>("gmed_nav_closed_sections", [], navSectionsSerializer);
  const closedSectionSet = new Set(closedSections);
  const [manuallyClosedLocation, setManuallyClosedLocation] = useState<typeof location | null>(null);
  const sections = STAFF_NAV_SECTIONS.filter((section) => (staffNavBySection.get(section)?.length ?? 0) > 0);
  const activeSection = sections.find((section) => staffNavBySection.get(section)?.some((item) =>
    item.to === "/" ? location.pathname === "/" : location.pathname === item.to || location.pathname.startsWith(`${item.to}/`),
  ));

  return (
    <div className="navigation-groups flex flex-col gap-4">
      {sections.map((section) => {
        const open = collapsed || !closedSectionSet.has(section) || (activeSection === section && manuallyClosedLocation !== location);
        const panelId = `${groupId}-${section}`;
        return (
        <div key={section} className="flex flex-col gap-1">
          {!collapsed && (
            <button
              type="button"
              aria-expanded={open}
              aria-controls={panelId}
              onClick={() => {
                setClosedSections((current) => open ? [...new Set([...current, section])] : current.filter((item) => item !== section));
                if (activeSection === section) setManuallyClosedLocation(open ? location : null);
              }}
              className="navigation-section-label flex min-h-8 w-full items-center justify-between rounded-lg px-3 text-left text-xs font-medium text-muted-foreground transition-colors hover:bg-sidebar-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-sidebar-ring max-lg:min-h-11 pointer-coarse:min-h-11"
            >
              {sectionLabel(section, tr, translations)}
              <ChevronDown aria-hidden="true" className={cn("navigation-section-chevron size-3.5 transition-transform motion-reduce:transition-none", !open && "-rotate-90")} />
            </button>
          )}
          {collapsed && <SectionDivider />}
          <div id={panelId} hidden={!open}>
          <NavGroup
            items={staffNavBySection.get(section) ?? []}
            tr={tr}
            translations={translations}
            collapsed={collapsed}
            counters={counters}
            onNavigate={onNavigate}
          />
          </div>
        </div>
        );
      })}
    </div>
  );
}

/**
 * The patient portal menu under the headings of the staff patient card
 * (owner 2026-11-28). The lead cabinet has no groups: one plain list.
 */
function PatientNavGroups({ items, collapsed, tr, translations, ...rest }: Parameters<typeof NavGroup>[0]) {
  const groups = PATIENT_PORTAL_NAV_GROUPS
    .map((group) => ({ ...group, items: items.filter((item) => item.group === group.id) }))
    .filter((group) => group.items.length > 0);
  const ungrouped = items.filter((item) => !item.group);
  if (groups.length === 0) {
    return <NavGroup items={items} collapsed={collapsed} tr={tr} translations={translations} {...rest} />;
  }
  return (
    <div className="navigation-groups flex flex-col gap-3">
      {groups.map((group, index) => (
        <section key={group.id} data-testid={`portal-nav-group-${group.id}`} className="flex flex-col gap-1">
          {collapsed
            ? index > 0 ? <SectionDivider /> : null
            : <h2 className="navigation-section-label px-3 text-xs font-medium text-muted-foreground">
                {tr[group.labelKey] ?? formatUnknownValue(group.labelKey, translations)}
              </h2>}
          <NavGroup items={group.items} collapsed={collapsed} tr={tr} translations={translations} {...rest} />
        </section>
      ))}
      {ungrouped.length > 0 ? (
        <div className={cn(!collapsed && "border-t border-sidebar-border pt-3")}>
          {collapsed ? <SectionDivider /> : null}
          <NavGroup items={ungrouped} collapsed={collapsed} tr={tr} translations={translations} {...rest} />
        </div>
      ) : null}
    </div>
  );
}

function groupStaffNavItems(items: StaffNavItem[], lang: string): Map<StaffNavSection, NavItem[]> {
  const grouped = new Map<StaffNavSection, NavItem[]>();
  for (const item of items) {
    const bucket = grouped.get(item.section) ?? [];
    bucket.push(toNavItem(item, lang));
    grouped.set(item.section, bucket);
  }
  return grouped;
}

type NavCounterMap = Partial<Record<string, number>>;

/**
 * The side bar of the lead cabinet before its language is known: the rows of the entries
 * without their names, in no language. Shown for a moment after sign-in at most.
 */
function NavSkeleton({ collapsed }: { collapsed: boolean }) {
  const widths = ["w-24", "w-20", "w-32", "w-16", "w-28", "w-24", "w-28", "w-20"];
  return (
    <div className="flex flex-col gap-0.5" aria-busy="true" data-testid="nav-panel-skeleton">
      {widths.map((width, index) => (
        <div
          key={index}
          aria-hidden="true"
          className={cn("flex items-center", collapsed ? "mx-auto size-10 justify-center" : "h-9 gap-3 px-3")}
        >
          <span className={cn("shrink-0 animate-pulse rounded-md bg-sidebar-foreground/10 motion-reduce:animate-none", collapsed ? "size-5" : "size-[18px]")} />
          {!collapsed ? <span className={cn("h-3.5 animate-pulse rounded bg-sidebar-foreground/10 motion-reduce:animate-none", width)} /> : null}
        </div>
      ))}
    </div>
  );
}

// Labels too long for one line of the open sidebar ("Правовая информация и защита данных",
// "Meine Benachrichtigungen") wrap instead of being cut off.
const WRAPPING_NAV_ITEM_IDS: ReadonlySet<string> = new Set(["trusted_persons", "legal", "notifications", "after_request"]);

function NavGroup({
  items,
  tr,
  translations,
  collapsed,
  counters,
  onNavigate,
  onLocked,
  lockedLabel,
}: {
  items: NavItem[];
  tr: Record<string, string>;
  translations: UnknownTranslations;
  collapsed: boolean;
  counters?: NavCounterMap;
  onNavigate: () => void;
  onLocked?: (id: string, label: string) => void;
  lockedLabel?: string;
}) {
  const { pathname } = useLocation();
  return (
    <div className="flex flex-col gap-0.5">
      {items.map((item) => {
        const Icon = navItemIcon(item.id);
        // On /privacy the account entry stays highlighted, and so on (QA 2026-12-08, T6-18).
        const alsoActive = portalNavItemAlsoActive(item, pathname);
        const label = navItemLabel(item, tr, translations);
        const count = counters?.[item.id] ?? 0;
        const wraps = WRAPPING_NAV_ITEM_IDS.has(item.id);
        if (item.locked) {
          return <button
            key={item.id}
            type="button"
            data-testid={`lead-portal-locked-${item.id}`}
            aria-label={`${label} — ${lockedLabel}`}
            aria-haspopup="dialog"
            title={`${label} — ${lockedLabel}`}
            onClick={() => onLocked?.(item.id, label)}
            className={cn(
              "relative flex items-center rounded-lg text-left text-sm text-sidebar-foreground/60 transition-colors hover:bg-sidebar-accent/60 hover:text-sidebar-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-sidebar-ring motion-reduce:transition-none",
              collapsed
                ? "mx-auto size-10 pointer-coarse:size-11 justify-center"
                : wraps
                  ? "gap-3 px-3 py-2 min-h-9 max-lg:min-h-11 max-lg:py-2.5 pointer-coarse:min-h-11 pointer-coarse:py-2.5"
                  : "gap-3 px-3 h-9 max-lg:h-auto max-lg:min-h-11 max-lg:py-2.5 pointer-coarse:h-auto pointer-coarse:min-h-11 pointer-coarse:py-2.5",
            )}
          >
            <Icon aria-hidden="true" strokeWidth={1.6} className={cn("shrink-0", collapsed ? "size-5" : "size-[18px]")} />
            {!collapsed ? (
              <span className={cn("min-w-0 flex-1", wraps ? "whitespace-normal leading-5" : "truncate")}>{label}</span>
            ) : null}
            <LockKeyhole aria-hidden="true" className={cn("shrink-0 text-muted-foreground", collapsed ? "absolute bottom-0.5 right-0.5 size-2.5" : "size-3.5")} />
          </button>;
        }
        return (
          <NavLink
            key={item.id}
            to={item.to}
            end={item.to === "/"}
            title={collapsed ? label : undefined}
            aria-label={collapsed ? label : undefined}
            onClick={onNavigate}
            className={({ isActive }: { isActive: boolean }) =>
              cn(
                "relative flex items-center rounded-lg text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-sidebar-ring motion-reduce:transition-none",
                collapsed
                  ? "justify-center size-10 pointer-coarse:size-11 mx-auto"
                  : wraps
                    ? "gap-3 px-3 py-2 min-h-9 max-lg:min-h-11 max-lg:py-2.5 pointer-coarse:min-h-11 pointer-coarse:py-2.5"
                    : "gap-3 px-3 h-9 max-lg:h-auto max-lg:min-h-11 max-lg:py-2.5 pointer-coarse:h-auto pointer-coarse:min-h-11 pointer-coarse:py-2.5",
                isActive || alsoActive
                  ? "bg-muted text-foreground font-semibold before:absolute before:left-0 before:top-1.5 before:bottom-1.5 before:w-[3px] before:rounded-r-full before:bg-[var(--brand)]"
                  : "text-sidebar-foreground/90 hover:text-sidebar-foreground hover:bg-sidebar-accent/60",
              )
            }
          >
            {({ isActive: routeActive }: { isActive: boolean }) => {
              const isActive = routeActive || alsoActive;
              return (
              <>
                <Icon
                  aria-hidden="true"
                  strokeWidth={isActive ? 1.85 : 1.6}
                  className={cn(
                    "shrink-0",
                    collapsed ? "size-5" : "size-[18px]",
                    isActive && "text-foreground",
                  )}
                />
                {isActive && <span aria-hidden="true" data-slot="nav-selection-dot" className="pointer-events-none absolute left-0 top-0 size-1.5 rounded-full bg-[var(--dot,#ed6e2c)]" />}
                {!collapsed && (
                  <span className={cn("min-w-0 flex-1", WRAPPING_NAV_ITEM_IDS.has(item.id) ? "whitespace-normal leading-5" : "truncate whitespace-nowrap")}>{label}</span>
                )}
                {count > 0 ? (
                  collapsed ? (
                    <span className="absolute right-1 top-1 size-2 rounded-full bg-[var(--badge,var(--brand))]" />
                  ) : (
                    <span className="ml-auto shrink-0 rounded-full bg-[var(--badge,var(--brand))]/12 px-1.5 py-0.5 font-mono text-[10px] font-semibold tabular-nums text-[color-mix(in_srgb,var(--badge,var(--brand))_70%,var(--foreground))]">
                      {count > 99 ? "99+" : count}
                    </span>
                  )
                ) : null}
              </>
              );
            }}
          </NavLink>
        );
      })}
    </div>
  );
}

function SectionDivider() {
  return <div aria-hidden="true" className="mx-auto my-1 h-px w-6 bg-sidebar-border" />;
}

function userInitials(name: string): string {
  return name
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() ?? "")
    .join("");
}

type UnknownTranslations = Pick<Translations, "common_unknown" | "common_unknown_value">;

function sectionLabel(
  section: StaffNavSection,
  dictionary: Record<string, string>,
  translations: UnknownTranslations,
): string {
  return dictionary[SECTION_LABEL_KEYS[section]] ?? formatUnknownValue(section, translations);
}

function navItemLabel(
  item: NavItem,
  dictionary: Record<string, string>,
  translations: UnknownTranslations,
): string {
  return item.label ?? dictionary[item.labelKey] ?? formatUnknownValue(item.labelKey, translations);
}

function roleLabel(role: string, dictionary: Record<string, string>, translations: UnknownTranslations): string {
  return dictionary[`role_${role}`] ?? formatUnknownValue(role, translations);
}

function UserCard({
  name,
  role,
  roleText: roleTextOverride,
  hideRole = false,
  tr,
  translations,
  collapsed,
}: {
  name: string;
  role: string;
  /** Said instead of the role name (a parent's login in the lead cabinet). */
  roleText?: string | null;
  /** The name alone, without a caption (a lead's own login). */
  hideRole?: boolean;
  tr: Record<string, string>;
  translations: UnknownTranslations;
  collapsed: boolean;
}) {
  const roleText = roleTextOverride || roleLabel(role, tr, translations);

  if (collapsed) {
    return (
      <div
        title={hideRole ? name : `${name} - ${roleText}`}
        className="flex items-center justify-center size-10 mx-auto rounded-full bg-[var(--badge,var(--brand))] text-[12px] font-semibold text-[var(--badge-foreground,#fff)]"
      >
        {userInitials(name)}
      </div>
    );
  }
  return (
    <div className="navigation-user-card flex items-center gap-2.5 rounded-lg border border-border bg-card px-2.5 py-2 shadow-sm">
      <div className="flex items-center justify-center size-9 shrink-0 rounded-full bg-[var(--badge,var(--brand))] text-[12px] font-semibold text-[var(--badge-foreground,#fff)]">
        {userInitials(name)}
      </div>
      <div className="min-w-0 flex-1">
        {/* A long name is cut: the tooltip reads it in full (QA 2026-11-10, A-13). */}
        <p className="truncate text-[13px] font-semibold text-foreground leading-tight" title={name}>{name}</p>
        {hideRole ? null : <p className="truncate text-[10px] font-semibold text-muted-foreground mt-0.5" title={roleText}>{roleText}</p>}
      </div>
    </div>
  );
}
