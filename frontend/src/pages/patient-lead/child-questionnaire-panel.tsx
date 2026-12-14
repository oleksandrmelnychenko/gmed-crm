import { ClipboardPenLine, UserRound } from "lucide-react";
import { useCallback, useEffect, useState } from "react";

import { portalProfileTabClass } from "@/components/app-shell/portal-patient-switcher";
import { StaffLink } from "@/components/staff-link";
import { Button, buttonVariants } from "@/components/ui/button";
import { useAuth } from "@/lib/auth";
import { useRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import { LEAD_PORTAL_ACCESS_ENDED_EVENT } from "@/pages/leads/model/lead-time-events";
import { useInterfaceLang } from "./lead-cabinet-language";
import { fetchMyLeadRequests } from "./lead-request-api";
import { leadRequestText } from "./lead-request-text";

const CHILD_FORM_EVENTS = [LEAD_PORTAL_ACCESS_ENDED_EVENT, "lead.portal_updated"] as const;

type ChildForm = { id: string; name: string; submitted: boolean };

/** The forms of the parent's minor children; only the request API grants access to a form. */
function useChildQuestionnaireForms() {
  const { user } = useAuth();
  const count = user?.lead_portal?.requests ?? 0;
  const [forms, setForms] = useState<ChildForm[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [revision, setRevision] = useState(0);
  const refresh = useCallback(() => {
    setForms(null);
    setFailed(false);
    setRevision((current) => current + 1);
  }, []);
  useRealtimeSubscription(CHILD_FORM_EVENTS, refresh);
  useEffect(() => {
    if (!count) return;
    let active = true;
    void fetchMyLeadRequests().then((items) => {
      if (!active) return;
      setForms(items.filter((item) => item.access_kind === "guardian" && item.minor === true).map((item) => ({
        id: item.lead_id,
        name: [item.personal_data.first_name, item.personal_data.last_name].filter(Boolean).join(" "),
        submitted: Boolean(item.submitted_at),
      })));
      setFailed(false);
    }).catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [count, revision]);
  return { count, forms, failed, refresh };
}

/**
 * The children's forms as tabs beside the profile tabs (owner 2026-12-13):
 * a child who is not a patient yet gets a tab that opens its form.
 */
export function ChildQuestionnaireTabs() {
  const lang = useInterfaceLang();
  const text = leadRequestText(lang);
  const { forms } = useChildQuestionnaireForms();
  if (!forms?.length) return null;
  return (
    <>
      {forms.map(({ id, name, submitted }) => (
        <StaffLink
          key={id}
          data-testid={`portal-child-form-tab-${id}`}
          className={portalProfileTabClass(false)}
          to={`/request?lead=${encodeURIComponent(id)}`}
          state={{ childQuestionnaireId: id }}
        >
          <span aria-hidden="true" className="flex size-7 shrink-0 items-center justify-center rounded-full bg-muted text-foreground/80">
            <ClipboardPenLine className="size-3.5" />
          </span>
          <span className="min-w-0">
            <span className="block max-w-[14rem] truncate text-sm font-semibold leading-tight">{name || text.childFormTitle}</span>
            <span className={cn("block text-[11px] leading-4", submitted ? "text-muted-foreground" : "font-medium text-primary")}>
              {submitted ? text.childFormTitle : text.fillChildForm}
            </span>
          </span>
        </StaffLink>
      ))}
    </>
  );
}

/** Entry from the parent's own account or dashboard when no profile tabs are shown. */
export function ChildQuestionnairePanel() {
  const { user } = useAuth();
  const lang = useInterfaceLang();
  const text = leadRequestText(lang);
  const { count, forms, failed, refresh } = useChildQuestionnaireForms();

  const represented = user?.patients?.filter((patient) => patient.access_kind === "guardian") ?? [];
  if (!count && represented.length === 0) return null;
  if (count && failed) return (
    <div role="status" className="mb-3 flex flex-wrap items-center gap-3 rounded-xl border bg-card p-3.5 text-sm sm:p-4">
      <span className="min-w-0 flex-1">{text.loadFailed}</span>
      <Button type="button" variant="outline" className="h-auto min-h-11 w-full whitespace-normal py-2 sm:min-h-9 sm:w-auto sm:py-1.5" onClick={refresh}>{text.retry}</Button>
    </div>
  );
  if (!count || forms?.length === 0) return represented.length > 0 ? (
    <div className="mb-3 flex flex-wrap items-center gap-x-3 gap-y-1 rounded-xl border bg-card px-4 py-3 text-sm">
      <UserRound aria-hidden="true" className="size-4 text-muted-foreground" />
      <span>{text.representedPatient}</span>
      {represented.map((patient) => <strong key={patient.id} className="break-words">{patient.name}</strong>)}
    </div>
  ) : null;
  if (!forms) return null;
  return (
    <ul className="mb-3 grid gap-2" aria-label={text.childFormTitle}>
      {forms.map(({ id, name, submitted }) => (
        <li key={id} className="flex flex-wrap items-center justify-between gap-3 rounded-xl border bg-card p-4">
          <div className="flex min-w-0 items-center gap-3">
            <ClipboardPenLine aria-hidden="true" className="size-5 shrink-0 text-muted-foreground" />
            <div className="min-w-0">
              <span className="text-xs text-muted-foreground">{text.childFormTitle}</span>
              {name && <p className="break-words text-lg font-semibold">{name}</p>}
            </div>
          </div>
          <StaffLink
            className={cn(
              buttonVariants({ variant: submitted ? "outline" : "default", size: "lg" }),
              "h-auto min-h-11 w-full whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:w-auto sm:py-1.5",
            )}
            to={`/request?lead=${encodeURIComponent(id)}`}
            state={{ childQuestionnaireId: id }}
          >
            {submitted ? text.openChildForm : text.fillChildForm}
            {name && <span className="sr-only"> — {name}</span>}
          </StaffLink>
        </li>
      ))}
    </ul>
  );
}
