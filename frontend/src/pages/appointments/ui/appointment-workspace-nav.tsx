import {
  ArrowLeft,
  CalendarClock,
  ClipboardList,
  FileHeart,
  History,
  NotebookPen,
  ReceiptText,
  Waypoints,
  type LucideIcon,
} from "lucide-react";
import { useSearchParams } from "react-router-dom";

import { StaffLink } from "@/components/staff-link";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  appointmentPermissions,
  normalizeAppointmentWorkspaceTab,
} from "@/pages/appointments/model/selectors";
import {
  isHiddenRestrictedWorkspaceTab,
  useRestrictedAppointmentWorkspace,
} from "@/pages/appointments/model/restricted-workspace";

type WorkspaceItem = {
  key: string;
  label: string;
  icon: LucideIcon;
};

export function AppointmentWorkspaceNav() {
  const [searchParams] = useSearchParams();
  const { t } = useLang();
  const { user } = useAuth();
  const l = (key: string) => t.uiText[key] ?? key;
  const isInterpreter = user?.role === "interpreter";
  const perms = appointmentPermissions(user);
  const showServicesTab =
    perms.canViewConciergeServices || perms.canManageConciergeBilling;

  const appointmentId = searchParams.get("appointment");
  const restricted = useRestrictedAppointmentWorkspace(appointmentId);
  const currentTab = normalizeAppointmentWorkspaceTab(
    searchParams.get("detailTab"),
  );

  const allItems: WorkspaceItem[] = [
    {
      key: "overview",
      label: l("appointments_overview"),
      icon: CalendarClock,
    },
    {
      key: "timeline",
      label: l("appointments_timeline"),
      icon: History,
    },
    {
      key: "coordination",
      label: l("appointments_coordination"),
      icon: Waypoints,
    },
    {
      key: "clinical",
      label: isInterpreter
        ? l("appointments_workspace_tab_interpreter_report")
        : l("appointments_workspace_tab_clinical_report"),
      icon: FileHeart,
    },
    {
      key: "workflow",
      label: l("appointments_workflow_2"),
      icon: ClipboardList,
    },
    ...(showServicesTab
      ? [
          {
            key: "services",
            label: l("appointments_services"),
            icon: ReceiptText,
          },
        ]
      : []),
    {
      key: "notes",
      label: l("appointments_notes"),
      icon: NotebookPen,
    },
  ];

  const items = allItems.filter(
    (item) => !isHiddenRestrictedWorkspaceTab(item.key, restricted),
  );

  if (!appointmentId) return null;

  const backParams = new URLSearchParams(searchParams);
  backParams.delete("appointment");
  backParams.delete("detailTab");
  const backSearch = backParams.toString();
  const backTo = backSearch ? `/appointments?${backSearch}` : "/appointments";

  return (
    <aside data-workspace-rail="appointment" className="hidden lg:flex lg:w-64 xl:w-72 shrink-0 flex-col overflow-hidden rounded-xl border border-border/70 bg-card shadow-[0_1px_2px_rgba(15,23,42,0.04)]">
      <div className="px-4 pt-4">
        <StaffLink
          replace
          to={backTo}
          className="inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
        >
          <ArrowLeft className="size-3.5" />
          {t.appointments_title}
        </StaffLink>
      </div>

      <nav aria-label={t.appointments_title} className="flex-1 overflow-y-auto px-3 py-4">
        <div className="space-y-1">
          {items.map((item) => {
            const isActive = currentTab === item.key;
            const Icon = item.icon;
            const params = new URLSearchParams(searchParams);
            params.set("appointment", appointmentId);
            params.set("detailTab", item.key);
            const to = `/appointments?${params.toString()}`;

            return (
              <StaffLink
                key={item.key}
                replace
                to={to}
                aria-current={isActive ? "page" : undefined}
                data-workspace-tab
                title={item.label}
                className="group relative flex items-center gap-3 rounded-lg px-3 h-10 text-sm transition-colors"
              >
                <Icon
                  aria-hidden="true"
                  className={cn(
                    "shrink-0 size-[18px] transition-colors",
                    isActive
                      ? "text-foreground"
                      : "text-muted-foreground group-hover:text-foreground",
                  )}
                  strokeWidth={isActive ? 1.85 : 1.7}
                />
                <span className="truncate leading-5">
                  {item.label}
                </span>
              </StaffLink>
            );
          })}
        </div>
      </nav>
    </aside>
  );
}
