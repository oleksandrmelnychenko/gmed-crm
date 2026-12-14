import type { FormEvent } from "react";
import { BadgeInfo } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { SheetFormFooter } from "@/components/admin-page-patterns";
import { Dialog } from "@/components/ui/dialog";
import { useOpenedFormDirty } from "@/hooks/use-opened-form-dirty";
import { useLang } from "@/lib/i18n";

import type { ProviderStaffRoleItem, StaffFormState } from "../../model/types";
import { Banner } from "../shared/provider-basic-primitives";
import { StaffFormFields } from "../shared/provider-people-form-fields";

export function ProviderStaffFormSheet({
  open,
  onOpenChange,
  form,
  staffRoles,
  busy,
  error,
  onSubmit,
  onChange,
  onContactsChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  form: StaffFormState;
  staffRoles: ProviderStaffRoleItem[];
  busy: boolean;
  error: string;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onChange: (field: keyof StaffFormState, value: string) => void;
  onContactsChange: (contacts: StaffFormState["contacts"]) => void;
}) {
  const dirty = useOpenedFormDirty(open, form);
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const submitLabel = form.id ? t.common_save : l("providers_staff_new");

  return (
    <Dialog dirty={dirty} requireChanges={Boolean(form.id)} open={open} onOpenChange={onOpenChange}>
      <AdminDialogScaffold
        icon={BadgeInfo}
        onSubmit={onSubmit}
        title={form.id ? l("providers_staff_detail") : l("providers_staff_new")}
        footer={
          <SheetFormFooter
            cancelLabel={t.common_cancel}
            submitLabel={submitLabel}
            submittingLabel={submitLabel}
            submitting={busy}
            onCancel={() => onOpenChange(false)}
          />
        }
      >
        <div className="space-y-3">
          {error ? <Banner tone="error">{error}</Banner> : null}
          <StaffFormFields
            form={form}
            staffRoles={staffRoles}
            onChange={onChange}
            onContactsChange={onContactsChange}
          />
        </div>
      </AdminDialogScaffold>
    </Dialog>
  );
}

export default ProviderStaffFormSheet;
