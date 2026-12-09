import { useEffect, useState } from "react";
import { useLocation } from "react-router-dom";
import {
  CalendarClock,
  FolderOpen,
  LayoutDashboard,
  LockKeyhole,
  Menu,
  MessagesSquare,
} from "lucide-react";

import { PortalSubscriptionLock } from "@/components/portal-subscription-lock";
import { StaffLink } from "@/components/staff-link";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useNavState } from "@/lib/nav-state";
import { usePortalLang } from "@/lib/portal-i18n";
import { usePortalPatientId } from "@/lib/portal-patient-context";
import {
  hasPortalSubscription,
  isPortalRouteLocked,
  isPortalSubscriptionPaused,
} from "@/lib/portal-subscription";
import { isLeadPortalUser } from "@/lib/staff-route-access";
import { useNavCounters } from "@/lib/use-nav-counters";
import { cn } from "@/lib/utils";

const PRIMARY_ROUTES = new Set(["/", "/appointments", "/documents", "/chat"]);
const KEYBOARD_SHRINK_THRESHOLD_PX = 130;
const PINCH_ZOOM_SCALE_THRESHOLD = 1.05;

export function isTextEntryElement(node: EventTarget | null): boolean {
  if (!node || typeof node !== "object") return false;
  const el = node as { isContentEditable?: boolean; tagName?: string; type?: string };
  if (el.isContentEditable) return true;
  const tag = el.tagName?.toUpperCase();
  if (tag === "TEXTAREA") return true;
  if (tag !== "INPUT") return false;
  const type = (el.type ?? "").toLowerCase();
  return !["checkbox", "radio", "button", "submit", "reset", "file", "range", "color"].includes(type);
}

export function isVisualViewportShrunkByKeyboard(
  innerHeight: number,
  vv: { height: number; scale?: number } | null | undefined,
): boolean {
  if (!vv) return false;
  if ((vv.scale ?? 1) >= PINCH_ZOOM_SCALE_THRESHOLD) return false;
  return innerHeight - vv.height > KEYBOARD_SHRINK_THRESHOLD_PX;
}

export type VirtualKeyboardEnv = {
  getInnerHeight: () => number;
  matchMedia?: (query: string) => { matches: boolean };
  visualViewport?: {
    height: number;
    scale?: number;
    addEventListener: (type: "resize", listener: () => void) => void;
    removeEventListener: (type: "resize", listener: () => void) => void;
  } | null;
  requestAnimationFrame: (callback: () => void) => number;
  cancelAnimationFrame: (handle: number) => void;
  document: {
    getActiveElement: () => EventTarget | null;
    addEventListener: (
      type: "focusin" | "focusout",
      listener: (event: { target: EventTarget | null; relatedTarget?: EventTarget | null }) => void,
    ) => void;
    removeEventListener: (
      type: "focusin" | "focusout",
      listener: (event: { target: EventTarget | null; relatedTarget?: EventTarget | null }) => void,
    ) => void;
  };
};

export function subscribeVirtualKeyboardOpen(
  env: VirtualKeyboardEnv,
  onChange: (open: boolean) => void,
): () => void {
  const isCoarse = () => Boolean(env.matchMedia?.("(pointer: coarse)").matches);
  const vv = env.visualViewport;
  let blurFrame: number | null = null;

  const cancelPendingBlur = () => {
    if (blurFrame !== null) {
      env.cancelAnimationFrame(blurFrame);
      blurFrame = null;
    }
  };

  const evaluateInitial = () => {
    const viewportShrunk = isVisualViewportShrunkByKeyboard(env.getInnerHeight(), vv);
    const touchInputFocused = isCoarse() && isTextEntryElement(env.document.getActiveElement());
    onChange(viewportShrunk || touchInputFocused);
  };

  const handleViewportResize = () => {
    if (!vv) return;
    // Ignore pinch-zoom (scale >= 1.05): zooming shrinks visualViewport.height
    // without opening a virtual keyboard.
    if ((vv.scale ?? 1) >= PINCH_ZOOM_SCALE_THRESHOLD) {
      return;
    }
    cancelPendingBlur();
    // Trust visualViewport on resize: when Android Back dismisses the keyboard
    // without blurring the focused input, height returns within threshold and
    // clears keyboardOpen even though activeElement stays on the input.
    onChange(env.getInnerHeight() - vv.height > KEYBOARD_SHRINK_THRESHOLD_PX);
  };

  const handleFocusIn = (event: { target: EventTarget | null }) => {
    cancelPendingBlur();
    const target = event.target ?? env.document.getActiveElement();
    if (isCoarse() && isTextEntryElement(target)) {
      onChange(true);
    }
  };

  const handleFocusOut = (event: { relatedTarget?: EventTarget | null }) => {
    cancelPendingBlur();
    if (isCoarse() && isTextEntryElement(event.relatedTarget ?? null)) {
      onChange(true);
      return;
    }
    blurFrame = env.requestAnimationFrame(() => {
      blurFrame = null;
      const viewportShrunk = isVisualViewportShrunkByKeyboard(env.getInnerHeight(), vv);
      const touchInputFocused = isCoarse() && isTextEntryElement(env.document.getActiveElement());
      onChange(viewportShrunk || touchInputFocused);
    });
  };

  evaluateInitial();
  vv?.addEventListener("resize", handleViewportResize);
  env.document.addEventListener("focusin", handleFocusIn);
  env.document.addEventListener("focusout", handleFocusOut);

  return () => {
    cancelPendingBlur();
    vv?.removeEventListener("resize", handleViewportResize);
    env.document.removeEventListener("focusin", handleFocusIn);
    env.document.removeEventListener("focusout", handleFocusOut);
  };
}

function useVirtualKeyboardOpen() {
  const [keyboardOpen, setKeyboardOpen] = useState(false);

  useEffect(() => {
    if (typeof window === "undefined" || typeof document === "undefined") return;
    return subscribeVirtualKeyboardOpen(
      {
        getInnerHeight: () => window.innerHeight,
        matchMedia: window.matchMedia?.bind(window),
        visualViewport: window.visualViewport,
        requestAnimationFrame: (callback) => window.requestAnimationFrame(callback),
        cancelAnimationFrame: (handle) => window.cancelAnimationFrame(handle),
        document: {
          getActiveElement: () => document.activeElement,
          addEventListener: (type, listener) => document.addEventListener(type, listener as EventListener),
          removeEventListener: (type, listener) => document.removeEventListener(type, listener as EventListener),
        },
      },
      setKeyboardOpen,
    );
  }, []);

  return keyboardOpen;
}

/**
 * Thumb-zone bottom bar for the full Patient Portal on phones/tablets (<lg).
 * Rendered inside AppShellFrame's flex column (never position:fixed overlapping
 * <main> or chat composers) and uses role="toolbar" (NOT <nav>) so existing
 * landmark selectors (`page.locator("nav")`) remain uniquely the sidebar.
 */
export function PatientMobileTabbar({ hidden = false }: { hidden?: boolean }) {
  const { user } = useAuth();
  const { t } = useLang();
  const { ptx } = usePortalLang();
  const { collapsed, toggle, close } = useNavState();
  const { pathname } = useLocation();
  const patientId = usePortalPatientId(user?.id);
  const keyboardOpen = useVirtualKeyboardOpen();
  const [chatLockOpen, setChatLockOpen] = useState(false);

  const isPatient = user?.role === "patient" && !isLeadPortalUser(user);
  const subscribed = hasPortalSubscription(user, patientId);
  const subscriptionPaused = isPortalSubscriptionPaused(user ?? null, patientId);
  const chatLocked = isPatient && isPortalRouteLocked(user ?? null, patientId, "/chat");
  const chatOpen = isPatient && (subscribed || subscriptionPaused) && !hidden;

  const counters = useNavCounters(chatOpen, false);

  if (!isPatient) {
    return null;
  }

  const showBar = !hidden && !keyboardOpen;

  const normalizedPath = pathname.replace(/\/+$/, "") || "/";
  const homeActive = normalizedPath === "/";
  const appointmentsActive = normalizedPath === "/appointments" || normalizedPath.startsWith("/appointments/");
  const documentsActive = normalizedPath === "/documents" || normalizedPath.startsWith("/documents/");
  const chatActive = normalizedPath === "/chat" || normalizedPath.startsWith("/chat/");
  const onSecondaryRoute = !PRIMARY_ROUTES.has(normalizedPath);

  const labels = ptx({
    de: {
      toolbar: "Schnellnavigation",
      home: "Übersicht",
      appointments: "Termine",
      documents: "Dokumente",
      chat: "Chat",
      menu: "Menü",
      locked: "Gesperrt",
      toggleSidebar: t.ui_toggle_sidebar,
      chatTitle: t.nav_chat,
    },
    ru: {
      toolbar: "Быстрая навигация",
      home: "Главная",
      appointments: "Визиты",
      documents: "Документы",
      chat: "Чат",
      menu: "Меню",
      locked: "Закрыто",
      toggleSidebar: t.ui_toggle_sidebar,
      chatTitle: t.nav_chat,
    },
    en: {
      toolbar: "Quick navigation",
      home: "Overview",
      appointments: "Visits",
      documents: "Documents",
      chat: "Chat",
      menu: "Menu",
      locked: "Locked",
      toggleSidebar: "Toggle menu",
      chatTitle: "Chat",
    },
    es: {
      toolbar: "Navegación rápida",
      home: "Resumen",
      appointments: "Citas",
      documents: "Documentos",
      chat: "Chat",
      menu: "Menú",
      locked: "Bloqueado",
      toggleSidebar: "Mostrar u ocultar menú",
      chatTitle: "Chat",
    },
  });

  const tabBase =
    "relative flex min-h-[52px] min-w-0 flex-1 flex-col items-center justify-center gap-0.5 rounded-xl px-1 py-1.5 text-[11px] font-medium leading-tight transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none";
  const tabTone = (active: boolean) =>
    active
      ? "bg-muted/80 font-semibold text-foreground"
      : "text-muted-foreground hover:bg-muted/40 hover:text-foreground";

  return (
    <>
      {showBar ? (
        <div
          role="toolbar"
          aria-label={labels.toolbar}
          data-testid="patient-mobile-tabbar"
          className="patient-mobile-tabbar shrink-0 border-t border-border bg-card px-1.5 pt-1 pb-[max(0.25rem,var(--safe-area-bottom))] pl-[max(0.375rem,var(--safe-area-left))] pr-[max(0.375rem,var(--safe-area-right))] lg:hidden"
        >
          <div className="mx-auto flex max-w-lg items-stretch gap-0.5">
            <StaffLink
              to="/"
              onClick={close}
              aria-current={homeActive ? "page" : undefined}
              className={cn(tabBase, tabTone(homeActive))}
            >
              <span className="relative flex items-center justify-center">
                <LayoutDashboard aria-hidden="true" className="size-5" strokeWidth={homeActive ? 2 : 1.7} />
                {homeActive ? (
                  <span aria-hidden="true" className="absolute -top-1 -right-1.5 size-1.5 rounded-full bg-[var(--dot,#ed6e2c)]" />
                ) : null}
              </span>
              <span className="max-w-full truncate">{labels.home}</span>
            </StaffLink>

            <StaffLink
              to="/appointments"
              onClick={close}
              aria-current={appointmentsActive ? "page" : undefined}
              className={cn(tabBase, tabTone(appointmentsActive))}
            >
              <span className="relative flex items-center justify-center">
                <CalendarClock aria-hidden="true" className="size-5" strokeWidth={appointmentsActive ? 2 : 1.7} />
                {appointmentsActive ? (
                  <span aria-hidden="true" className="absolute -top-1 -right-1.5 size-1.5 rounded-full bg-[var(--dot,#ed6e2c)]" />
                ) : null}
              </span>
              <span className="max-w-full truncate">{labels.appointments}</span>
            </StaffLink>

            <StaffLink
              to="/documents"
              onClick={close}
              aria-current={documentsActive ? "page" : undefined}
              className={cn(tabBase, tabTone(documentsActive))}
            >
              <span className="relative flex items-center justify-center">
                <FolderOpen aria-hidden="true" className="size-5" strokeWidth={documentsActive ? 2 : 1.7} />
                {documentsActive ? (
                  <span aria-hidden="true" className="absolute -top-1 -right-1.5 size-1.5 rounded-full bg-[var(--dot,#ed6e2c)]" />
                ) : null}
              </span>
              <span className="max-w-full truncate">{labels.documents}</span>
            </StaffLink>

            {chatLocked ? (
              <button
                type="button"
                aria-haspopup="dialog"
                aria-label={`${labels.chat} — ${labels.locked}`}
                onClick={() => {
                  close();
                  setChatLockOpen(true);
                }}
                className={cn(tabBase, "text-muted-foreground/75 hover:bg-muted/40 hover:text-foreground")}
              >
                <span className="relative flex items-center justify-center">
                  <MessagesSquare aria-hidden="true" className="size-5" strokeWidth={1.7} />
                  <LockKeyhole aria-hidden="true" className="absolute -right-2 -bottom-0.5 size-3 text-muted-foreground" />
                </span>
                <span className="max-w-full truncate">{labels.chat}</span>
              </button>
            ) : (
              <StaffLink
                to="/chat"
                onClick={close}
                aria-current={chatActive ? "page" : undefined}
                className={cn(tabBase, tabTone(chatActive))}
              >
                <span className="relative flex items-center justify-center">
                  <MessagesSquare aria-hidden="true" className="size-5" strokeWidth={chatActive ? 2 : 1.7} />
                  {counters.chatUnread > 0 ? (
                    <span className="absolute -top-1.5 -right-2.5 flex h-4 min-w-4 items-center justify-center rounded-full bg-[var(--badge,var(--brand))] px-1 font-mono text-[10px] font-semibold tabular-nums text-[var(--badge-foreground,#fff)]">
                      {counters.chatUnread > 99 ? "99+" : counters.chatUnread}
                    </span>
                  ) : chatActive ? (
                    <span aria-hidden="true" className="absolute -top-1 -right-1.5 size-1.5 rounded-full bg-[var(--dot,#ed6e2c)]" />
                  ) : null}
                </span>
                <span className="max-w-full truncate">{labels.chat}</span>
              </StaffLink>
            )}

            <button
              type="button"
              onClick={toggle}
              aria-expanded={!collapsed}
              aria-label={labels.toggleSidebar}
              data-testid="patient-tabbar-menu"
              className={cn(tabBase, tabTone(!collapsed || onSecondaryRoute))}
            >
              <span className="relative flex items-center justify-center">
                <Menu aria-hidden="true" className="size-5" strokeWidth={!collapsed || onSecondaryRoute ? 2 : 1.7} />
                {onSecondaryRoute && collapsed ? (
                  <span aria-hidden="true" className="absolute -top-1 -right-1.5 size-1.5 rounded-full bg-[var(--dot,#ed6e2c)]" />
                ) : null}
              </span>
              <span className="max-w-full truncate">{labels.menu}</span>
            </button>
          </div>
        </div>
      ) : null}

      {chatLockOpen ? (
        <PortalSubscriptionLock
          paused={subscriptionPaused}
          label={labels.chatTitle}
          onClose={() => setChatLockOpen(false)}
        />
      ) : null}
    </>
  );
}
