import { FileLock2, FilePlus2 } from "lucide-react";

import { AdminSectionTitle, AdminSheetScaffold } from "@/components/admin-page-patterns";
import { Banner, Field, textareaClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { uiText, useLang } from "@/lib/i18n";

import {
  PRIVACY_REQUEST_TYPE_VALUES,
  privacyRequestTypeLabel,
  type PrivacyRequestSource,
  type PrivacyRequestType,
  type PrivacySheetPatient,
} from "../../model/compliance-model";

export interface CreatePrivacyRequestDialogProps {
  open: boolean;
  patient: PrivacySheetPatient;
  actionError: string;
  privacyRequestType: PrivacyRequestType | "";
  privacyRequestSource: PrivacyRequestSource | "";
  privacyReason: string;
  privacyCreateBusy: boolean;
  onOpenChange: (open: boolean) => void;
  onRequestTypeChange: (value: PrivacyRequestType | "") => void;
  onRequestSourceChange: (value: PrivacyRequestSource | "") => void;
  onReasonChange: (value: string) => void;
  onSubmit: () => void;
}

export function CreatePrivacyRequestDialog({
  open,
  patient,
  actionError,
  privacyRequestType,
  privacyRequestSource,
  privacyReason,
  privacyCreateBusy,
  onOpenChange,
  onRequestTypeChange,
  onRequestSourceChange,
  onReasonChange,
  onSubmit,
}: CreatePrivacyRequestDialogProps) {
  const { lang, t } = useLang();

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
        className="flex max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] min-w-0 flex-col overflow-hidden p-0 pb-[var(--safe-area-bottom)] pl-[var(--safe-area-left)] pr-[var(--safe-area-right)] sm:w-[calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-w-[720px] sm:pb-0 sm:pl-0 sm:pr-0"
      >
        <AdminSheetScaffold
          icon={FilePlus2}
          headerClassName="border-b border-border bg-card py-3"
          bodyClassName="bg-muted/35 p-4 pb-[max(1rem,var(--safe-area-bottom))]"
          title={t.compliance_create_request}
          description={patient.label}
        >
          <section className="space-y-3 rounded-xl border border-border bg-card p-4">
            <AdminSectionTitle icon={FileLock2}>
              {t.compliance_privacy_requests_title}
            </AdminSectionTitle>
            <div
              className="rounded-lg border border-border/60 bg-card px-3 py-2"
              data-testid="privacy-request-dialog-patient"
            >
              <div className="text-xs text-muted-foreground">{t.orders_patient}</div>
              <div className="text-sm font-semibold text-foreground">{patient.label}</div>
            </div>
            {actionError ? <Banner tone="error">{actionError}</Banner> : null}
            <Field label={t.compliance_request_type_label} required>
              <NativeComboboxSelect
                aria-label={t.compliance_request_type_label}
                value={privacyRequestType}
                onChange={(event) =>
                  onRequestTypeChange((event.target.value ?? "") as PrivacyRequestType | "")
                }
                className="h-10 w-full rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
              >
                <option value="">{uiText("privacy_request_type_choose", lang)}</option>
                {PRIVACY_REQUEST_TYPE_VALUES.map((value) => (
                  <option key={value} value={value}>
                    {privacyRequestTypeLabel(value, t)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
            <Field label={uiText("privacy_source_label", lang)} required>
              <NativeComboboxSelect
                aria-label={uiText("privacy_source_label", lang)}
                value={privacyRequestSource}
                onChange={(event) =>
                  onRequestSourceChange((event.target.value ?? "") as PrivacyRequestSource | "")
                }
                className="h-10 w-full rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
              >
                <option value="">{uiText("privacy_source_choose", lang)}</option>
                <option value="patient_request">
                  {uiText("privacy_source_option_patient", lang)}
                </option>
                <option value="admin_intake">
                  {uiText("privacy_source_option_agency", lang)}
                </option>
              </NativeComboboxSelect>
            </Field>
            <Field label={t.compliance_request_reason} htmlFor="privacy-request-reason">
              <textarea
                id="privacy-request-reason"
                value={privacyReason}
                onChange={(event) => onReasonChange(event.target.value)}
                placeholder={t.compliance_request_reason_placeholder}
                rows={3}
                className={textareaClass}
              />
            </Field>
            <Button
              type="button"
              className="min-h-10 rounded-lg text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
              disabled={privacyCreateBusy || !privacyRequestType || !privacyRequestSource}
              onClick={onSubmit}
            >
              {privacyCreateBusy ? t.compliance_saving : t.compliance_create_request}
            </Button>
          </section>
        </AdminSheetScaffold>
      </DialogContent>
    </Dialog>
  );
}
