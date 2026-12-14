import { LoaderCircle, Wrench } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Banner, Field, textareaClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { useLang } from "@/lib/i18n";

import { SecurityDialog } from "../shared/security-primitives";

export interface MaintenanceDialogProps {
  open: boolean;
  maintEnabled: boolean;
  maintDraftMsg: string;
  maintBusy: boolean;
  maintError: string;
  onOpenChange: (open: boolean) => void;
  onDraftMessageChange: (value: string) => void;
  onSaveMaintenance: (enabled: boolean) => void;
}

export function MaintenanceDialog({
  open,
  maintEnabled,
  maintDraftMsg,
  maintBusy,
  maintError,
  onOpenChange,
  onDraftMessageChange,
  onSaveMaintenance,
}: MaintenanceDialogProps) {
  const { t } = useLang();

  return (
    <SecurityDialog
      icon={Wrench}
      open={open}
      onOpenChange={onOpenChange}
      title={t.security_maintenance}
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            className="h-8 rounded-lg text-xs"
            onClick={() => onOpenChange(false)}
          >
            {t.common_cancel}
          </Button>
          {maintEnabled ? (
            <Button
              type="button"
              variant="outline"
              className="h-8 rounded-lg text-xs"
              disabled={maintBusy}
              onClick={() => onSaveMaintenance(false)}
            >
              {maintBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
              {t.security_maintenance_off}
            </Button>
          ) : null}
          <Button
            type="button"
            variant={maintEnabled ? "default" : "destructive"}
            className="h-8 rounded-lg text-xs"
            disabled={maintBusy}
            onClick={() => onSaveMaintenance(true)}
          >
            {maintBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
            {maintEnabled ? t.common_save : t.security_maintenance_on}
          </Button>
        </>
      }
    >
      {maintError ? <Banner tone="error">{maintError}</Banner> : null}
      <section className="space-y-3 rounded-xl border border-border/60 bg-card p-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <AdminSectionTitle icon={Wrench}>{t.security_maintenance}</AdminSectionTitle>
          <StatusChip tone={maintEnabled ? "warning" : "success"}>
            {maintEnabled ? t.common_active : t.common_inactive}
          </StatusChip>
        </div>
        <Field label={t.security_maintenance_msg} htmlFor="maintenance-message">
          <textarea
            id="maintenance-message"
            rows={5}
            placeholder={t.security_maintenance_default_msg}
            value={maintDraftMsg}
            onChange={(event) => onDraftMessageChange(event.target.value)}
            className={textareaClass}
          />
        </Field>
      </section>
    </SecurityDialog>
  );
}
