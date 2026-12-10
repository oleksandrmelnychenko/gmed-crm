import { Inbox } from "lucide-react";
import { StaffLink } from "@/components/staff-link";

import { formatAppDateTime } from "@/lib/app-time-zone";
import {
  portalRequestHref,
  portalRequestKindLabel,
  type OpenPortalRequest,
} from "@/lib/portal-requests";

type PortalRequestPillProps = {
  requests: readonly OpenPortalRequest[] | null | undefined;
  subject: { kind: "patient" | "lead"; id: string };
  role: string | undefined;
  lang: "ru" | "de";
};

/**
 * «Новый запрос» in a collapsed list row (owner 2026-12-10): the open portal
 * requests of the patient or lead, the oldest first; the chip opens the place
 * where staff handle the oldest one.
 */
export function PortalRequestPill({ requests, subject, role, lang }: PortalRequestPillProps) {
  if (!requests || requests.length === 0) return null;
  const oldest = requests[0];
  const label = lang === "de" ? "Neue Anfrage" : "Новый запрос";
  const title = requests
    .map((request) => `${portalRequestKindLabel(request.kind, lang)} · ${formatAppDateTime(request.requested_at)}`)
    .join("\n");
  return (
    <StaffLink
      to={portalRequestHref(oldest, subject, role)}
      data-testid="portal-request-pill"
      title={title}
      aria-label={`${label}: ${title.replace(/\n/g, "; ")}`}
      onClick={(event) => event.stopPropagation()}
      onKeyDown={(event) => event.stopPropagation()}
      className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full border border-sky-500/25 bg-sky-500/10 px-2 py-0.5 text-[10px] font-semibold leading-4 text-sky-700 hover:bg-sky-500/15 dark:border-sky-400/25 dark:bg-sky-400/10 dark:text-sky-300"
    >
      <Inbox aria-hidden="true" className="size-3 shrink-0" />
      {label}
      {requests.length > 1 ? <span className="tabular-nums">· {requests.length}</span> : null}
    </StaffLink>
  );
}
