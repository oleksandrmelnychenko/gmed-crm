import { memo } from "react";
import { ArrowLeft, CalendarDays, ClipboardPenLine, Plus, RefreshCw } from "lucide-react";

import { Button } from "@/components/ui/button";
import { StaffLink } from "@/components/staff-link";
import { Banner, PageHeader } from "@/components/ui-shell";

type AppointmentsPageChromeProps = {
  title: string;
  createLabel: string;
  refreshTitle: string;
  canCreate: boolean;
  reportsToggleLabel?: string;
  reportsToggleActive?: boolean;
  onToggleReports?: () => void;
  backTo?: string;
  backLabel?: string;
  onCreate: () => void;
  onRefresh: () => void;
  appointmentsError?: string | null;
  appointmentsNotice?: string | null;
  appointmentsAuxiliaryError?: string | null;
  metadataError?: string | null;
};

export function AppointmentsPageChrome({
  title,
  createLabel,
  refreshTitle,
  canCreate,
  reportsToggleLabel,
  reportsToggleActive: reportsToggleActiveProp,
  onToggleReports,
  backTo,
  backLabel,
  onCreate,
  onRefresh,
  appointmentsError,
  appointmentsNotice,
  appointmentsAuxiliaryError,
  metadataError,
}: AppointmentsPageChromeProps) {
  const reportsToggleActive = reportsToggleActiveProp ?? false;
  return (
    <div className="space-y-4">
      {backTo ? (
        <StaffLink
          to={backTo}
          className="inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
        >
          <ArrowLeft className="size-3.5" />
          {backLabel}
        </StaffLink>
      ) : null}
      <PageHeader
        title={title}
        actions={
          <>
            {reportsToggleLabel && onToggleReports ? (
              <Button
                type="button"
                variant={reportsToggleActive ? "secondary" : "outline"}
                size="sm"
                className="h-9 gap-1.5 rounded-lg px-3.5"
                aria-pressed={reportsToggleActive}
                data-testid="appointments-reports-toggle"
                onClick={onToggleReports}
              >
                {reportsToggleActive ? (
                  <CalendarDays className="size-3.5" />
                ) : (
                  <ClipboardPenLine className="size-3.5" />
                )}
                {reportsToggleLabel}
              </Button>
            ) : null}
            {canCreate ? (
              <Button
                type="button"
                size="sm"
                className="h-9 gap-1.5 rounded-lg px-3.5"
                onClick={onCreate}
              >
                <Plus className="size-3.5" />
                {createLabel}
              </Button>
            ) : null}
            <Button
              variant="outline"
              size="icon-sm"
              onClick={onRefresh}
              title={refreshTitle}
              aria-label={refreshTitle}
            >
              <RefreshCw className="size-3.5" />
            </Button>
          </>
        }
      />

      {appointmentsError ? (
        <Banner tone="error" withIcon>
          {appointmentsError}
        </Banner>
      ) : null}
      {appointmentsNotice ? (
        <Banner tone="warning" withIcon>
          {appointmentsNotice}
        </Banner>
      ) : null}
      {appointmentsAuxiliaryError ? (
        <Banner tone="warning" withIcon>
          {appointmentsAuxiliaryError}
        </Banner>
      ) : null}
      {metadataError ? (
        <Banner tone="warning" withIcon>
          {metadataError}
        </Banner>
      ) : null}
    </div>
  );
}

export const MemoizedAppointmentsPageChrome = memo(AppointmentsPageChrome);
