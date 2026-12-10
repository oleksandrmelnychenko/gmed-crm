import { Inbox } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { StaffLink } from "@/components/staff-link";
import { useStaffNavigate } from "@/lib/use-staff-navigate";

import { apiFetch } from "@/lib/api";
import {
  PORTAL_REQUEST_CHANGED_EVENT,
  PORTAL_REQUEST_HANDLER_ROLES,
  type PortalRequestSummary,
} from "@/lib/portal-requests";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";

const REALTIME_EVENTS = [PORTAL_REQUEST_CHANGED_EVENT] as const;
const PATIENTS_HREF = "/patients?requests=open";
const LEADS_HREF = "/leads?requests=open";

/**
 * Open portal requests of patients and leads in the staff header (owner
 * 2026-12-10), hidden at zero. One kind opens its list filtered to open
 * requests; both open a choice of the two lists.
 */
export function PortalRequestsHeaderPill({ role, lang }: { role: string | undefined; lang: string }) {
  const enabled = Boolean(role && PORTAL_REQUEST_HANDLER_ROLES.has(role));
  const [summary, setSummary] = useState<PortalRequestSummary | null>(null);
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const { staffGo } = useStaffNavigate();
  const de = lang === "de";

  const load = useCallback(() => {
    if (!enabled) return;
    void apiFetch<PortalRequestSummary>("/portal-requests/summary")
      .then(setSummary)
      .catch(() => setSummary(null));
  }, [enabled]);

  useEffect(() => {
    if (!enabled) {
      setSummary(null);
      return;
    }
    load();
  }, [enabled, load]);

  useDebouncedRealtimeSubscription(REALTIME_EVENTS, () => load(), 300);

  useEffect(() => {
    if (!open) return;
    function onPointerDown(event: PointerEvent) {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false);
    }
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") setOpen(false);
    }
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  if (!enabled || !summary) return null;
  // A partial or unexpected answer counts as nothing open; it never breaks the header.
  const answer: Partial<PortalRequestSummary> = summary;
  const patients = Number(answer.patients?.requests) || 0;
  const leads = Number(answer.leads?.requests) || 0;
  const total = patients + leads;
  if (total <= 0) return null;

  const label = patients > 0 && leads > 0
    ? de ? "Anfragen" : "Запросы"
    : patients > 0
      ? de ? "Patientenanfragen" : "Запросы пациентов"
      : de ? "Lead-Anfragen" : "Запросы лидов";

  return (
    <div ref={rootRef} className="relative hidden sm:block">
      <button
        type="button"
        data-testid="portal-requests-header-pill"
        onClick={() => {
          if (patients > 0 && leads > 0) {
            setOpen((current) => !current);
            return;
          }
          staffGo(patients > 0 ? PATIENTS_HREF : LEADS_HREF);
        }}
        aria-expanded={patients > 0 && leads > 0 ? open : undefined}
        className="inline-flex h-7 items-center gap-1.5 whitespace-nowrap rounded-full border border-sky-500/25 bg-sky-500/10 px-2.5 text-[11px] font-semibold text-sky-700 hover:bg-sky-500/15 dark:border-sky-400/25 dark:bg-sky-400/10 dark:text-sky-300"
      >
        <Inbox aria-hidden="true" className="size-3.5 shrink-0" />
        {label}
        <span className="tabular-nums">· {total}</span>
      </button>
      {open ? (
        <div
          role="menu"
          className="absolute right-0 top-full z-50 mt-1 grid min-w-[200px] gap-0.5 rounded-lg border border-border bg-popover p-1 text-[13px] shadow-lg"
        >
          <StaffLink
            role="menuitem"
            to={PATIENTS_HREF}
            onClick={() => setOpen(false)}
            className="flex items-center justify-between gap-3 rounded-md px-2 py-1.5 hover:bg-muted"
          >
            {de ? "Patienten" : "Пациенты"}
            <span className="tabular-nums text-muted-foreground">{patients}</span>
          </StaffLink>
          <StaffLink
            role="menuitem"
            to={LEADS_HREF}
            onClick={() => setOpen(false)}
            className="flex items-center justify-between gap-3 rounded-md px-2 py-1.5 hover:bg-muted"
          >
            {de ? "Leads" : "Лиды"}
            <span className="tabular-nums text-muted-foreground">{leads}</span>
          </StaffLink>
        </div>
      ) : null}
    </div>
  );
}
