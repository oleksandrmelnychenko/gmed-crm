import { BellRing, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Banner as ShellBanner,
  StatusBadge,
  textareaClass as shellTextareaClass,
} from "@/components/ui-shell";
import { useLang, type TranslationKey } from "@/lib/i18n";
import { dunningLevelTone } from "../../appearance/status-appearance";
import {
  dunningCreditNotice,
  dunningDeadlineHint,
  dunningOverrideCopy,
} from "../../model/invoice-dunning";
import {
  getDunningLevelLabel,
  type InvoicesPageText,
} from "../../model/invoices-page-helpers";
import type { DunningEvent, DunningForm, InvoiceItem } from "../../model/types";
import { Field } from "../shared/invoices-primitives";

const textareaClassName = shellTextareaClass;

export type InvoiceDunningDialogProps = {
  open: boolean;
  detail: InvoiceItem | null;
  detailBusy: boolean;
  dunningBusy: boolean;
  dunningError: string | null;
  dunningForm: DunningForm;
  dunningBlockKey: TranslationKey | null;
  nextDunning: DunningEvent["level"] | null;
  dunningDeadline: string | null;
  canOverrideDunningDeadline: boolean;
  dunningOverrideReason: string;
  dunningOverrideReady: boolean;
  canCreateDunning: boolean;
  dunningActionLabel: string;
  text: InvoicesPageText;
  formatMoney: (value: unknown, currency?: string) => string;
  onOpenChange: (open: boolean) => void;
  onDunningErrorChange: (error: string | null) => void;
  onDunningFormChange: (form: DunningForm) => void;
  onDunningOverrideReasonChange: (reason: string) => void;
  onReload: () => void;
  onCreateDunning: () => void;
};

export function InvoiceDunningDialog({
  open,
  detail,
  detailBusy,
  dunningBusy,
  dunningError,
  dunningForm,
  dunningBlockKey,
  nextDunning,
  dunningDeadline,
  canOverrideDunningDeadline,
  dunningOverrideReason,
  dunningOverrideReady,
  canCreateDunning,
  dunningActionLabel,
  text,
  formatMoney,
  onOpenChange,
  onDunningErrorChange,
  onDunningFormChange,
  onDunningOverrideReasonChange,
  onReload,
  onCreateDunning,
}: InvoiceDunningDialogProps) {
  const { t, lang } = useLang();
  const dunningLevelLabel = (level: string) => getDunningLevelLabel(level, t);

  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (!dunningBusy) {
          onOpenChange(nextOpen);
          onDunningErrorChange(null);
          if (!nextOpen) onDunningOverrideReasonChange("");
        }
      }}
    >
      <DialogContent className="flex max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col gap-0 overflow-hidden p-0 sm:max-w-xl">
        <DialogHeader className="shrink-0 border-b border-border px-5 py-4 pr-12 sm:px-6">
          <DialogTitle>
            <SectionHeading icon={BellRing}>{text.nextEscalation}</SectionHeading>
          </DialogTitle>
        </DialogHeader>
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] px-5 py-4 sm:px-6 sm:py-5">
          {dunningError ? (
            <ShellBanner tone="error">
              <div className="space-y-2">
                <p>{dunningError}</p>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={detailBusy}
                  onClick={() => {
                    onDunningErrorChange(null);
                    onReload();
                  }}
                >
                  {t.common_refresh}
                </Button>
              </div>
            </ShellBanner>
          ) : dunningBlockKey && dunningBlockKey !== "invoices_workspace_dunning_not_sent" ? (
            <ShellBanner tone="warning">{t[dunningBlockKey]}</ShellBanner>
          ) : null}
          <div className="grid gap-2 sm:grid-cols-2">
            <div className="rounded-lg border border-border/70 bg-card px-4 py-3">
              <div className="text-xs text-muted-foreground">{text.dunningAction}</div>
              <div className="mt-1">
                <StatusBadge tone={nextDunning ? dunningLevelTone(nextDunning) : "neutral"}>
                  {nextDunning === "collections"
                    ? t.invoices_workspace_dunning_level_collections
                    : nextDunning
                      ? dunningLevelLabel(nextDunning)
                      : text.noFurtherEscalation}
                </StatusBadge>
              </div>
            </div>
            <div className="rounded-lg border border-border/70 bg-card px-4 py-3">
              <div className="text-xs text-muted-foreground">
                {t.invoices_workspace_balance_due}
              </div>
              <div className="mt-1 text-lg font-semibold leading-none text-foreground">
                {detail ? (
                  <span className="money">
                    {formatMoney(detail.reminder_amount ?? detail.balance_due, detail?.currency)}
                  </span>
                ) : (
                  t.common_not_set
                )}
              </div>
            </div>
          </div>
          {detail &&
          dunningCreditNotice(
            detail.recipient_credit_available,
            formatMoney(detail.recipient_credit_available, detail.currency),
            lang,
          ) ? (
            <ShellBanner tone="warning">
              <span data-testid="dunning-credit-available">
                {dunningCreditNotice(
                  detail.recipient_credit_available,
                  formatMoney(detail.recipient_credit_available, detail.currency),
                  lang,
                )}
              </span>
            </ShellBanner>
          ) : null}
          {dunningDeadline ? (
            <ShellBanner tone="warning">
              {dunningDeadlineHint(dunningDeadline, lang, canOverrideDunningDeadline)}
            </ShellBanner>
          ) : null}
          {dunningDeadline && canOverrideDunningDeadline ? (
            <Field label={dunningOverrideCopy(lang).label}>
              <textarea
                className={textareaClassName}
                value={dunningOverrideReason}
                maxLength={1000}
                onChange={(event) => {
                  onDunningOverrideReasonChange(event.target.value);
                  onDunningErrorChange(null);
                }}
                disabled={!canCreateDunning}
                placeholder={dunningOverrideCopy(lang).placeholder}
              />
            </Field>
          ) : null}
          <Field label={text.dunningNote}>
            <textarea
              className={textareaClassName}
              value={dunningForm.note}
              onChange={(event) => {
                onDunningFormChange({ note: event.target.value });
                onDunningErrorChange(null);
              }}
              disabled={!canCreateDunning}
              placeholder={text.dunningPlaceholder}
            />
          </Field>
        </div>
        <div className="flex shrink-0 flex-wrap justify-end gap-2 border-t border-border bg-muted/40 px-5 py-3 pb-[max(0.75rem,var(--safe-area-bottom))] sm:px-6 sm:py-4">
          <Button
            type="button"
            variant="outline"
            className="min-h-9 pointer-coarse:min-h-11"
            disabled={dunningBusy}
            onClick={() => {
              onOpenChange(false);
              onDunningErrorChange(null);
              onDunningOverrideReasonChange("");
            }}
          >
            {t.common_cancel}
          </Button>
          <Button
            type="button"
            className="min-h-9 pointer-coarse:min-h-11"
            disabled={!canCreateDunning || !dunningOverrideReady}
            onClick={onCreateDunning}
          >
            {dunningBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
            {dunningActionLabel}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
