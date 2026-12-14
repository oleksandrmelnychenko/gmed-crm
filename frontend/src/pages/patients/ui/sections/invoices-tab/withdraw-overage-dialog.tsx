import { CircleMinus } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Banner, Field, textareaClass } from "@/components/ui-shell";
import type { useLang } from "@/lib/i18n";
import { PatientSheetScaffold } from "../../shared/patient-sheet-scaffold";

export function WithdrawOverageDialog({
  open,
  reason,
  busy,
  error,
  t,
  onReasonChange,
  onClose,
  onSubmit,
}: {
  open: boolean;
  reason: string;
  busy: boolean;
  error: string;
  t: ReturnType<typeof useLang>["t"];
  onReasonChange: (value: string) => void;
  onClose: () => void;
  onSubmit: () => void;
}) {
  return (
    <PatientSheetScaffold
      icon={CircleMinus}
      presentation="dialog"
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
      title={t.patient_invoices_withdraw_approved_overage}
      bodyClassName="space-y-4 px-5 py-4"
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg"
            onClick={onClose}
            disabled={busy}
          >
            {t.patient_invoices_cancel}
          </Button>
          <Button
            type="submit"
            size="sm"
            variant="destructive"
            className="h-8 rounded-lg"
            disabled={busy || !reason.trim()}
          >
            {t.patient_invoices_decline}
          </Button>
        </>
      }
    >
      {error ? (
        <Banner tone="error" withIcon>
          {error}
        </Banner>
      ) : null}
      <p className="text-sm text-muted-foreground">{t.patient_invoices_withdraw_approved_hint}</p>
      <Field label={t.patient_invoices_withdraw_approved_reason} htmlFor="withdraw-overage-reason">
        <textarea
          id="withdraw-overage-reason"
          value={reason}
          onChange={(event) => onReasonChange(event.target.value)}
          className={textareaClass}
          rows={3}
          disabled={busy}
        />
      </Field>
    </PatientSheetScaffold>
  );
}
