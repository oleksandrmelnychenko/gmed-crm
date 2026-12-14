import type { FormEvent } from "react";
import { BriefcaseBusiness, BriefcaseMedical } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { SheetFormFooter } from "@/components/admin-page-patterns";
import { Dialog } from "@/components/ui/dialog";
import { useOpenedFormDirty } from "@/hooks/use-opened-form-dirty";
import { useLang } from "@/lib/i18n";

import type {
  ProviderTaxonomyNode,
  ProviderType,
  ServiceFormState,
} from "../../model/types";
import { Banner } from "../shared/provider-basic-primitives";
import { ServiceFormFields } from "../shared/provider-people-form-fields";

export function ProviderServiceFormSheet({
  open,
  onOpenChange,
  form,
  busy,
  error,
  providerType,
  taxonomyNodes,
  onSubmit,
  onChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  form: ServiceFormState;
  busy: boolean;
  error: string;
  providerType: ProviderType;
  taxonomyNodes: ProviderTaxonomyNode[];
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onChange: (field: keyof ServiceFormState, value: string) => void;
}) {
  const dirty = useOpenedFormDirty(open, form);
  const { t } = useLang();
  const submitLabel = form.id ? t.common_save : t.providers_service_new;

  return (
    <Dialog dirty={dirty} requireChanges={Boolean(form.id)} open={open} onOpenChange={onOpenChange}>
      <AdminDialogScaffold
        icon={providerType === "medical" ? BriefcaseMedical : BriefcaseBusiness}
        onSubmit={onSubmit}
        title={form.id ? t.providers_service_detail : t.providers_service_new}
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
          <ServiceFormFields
            form={form}
            providerType={providerType}
            taxonomyNodes={taxonomyNodes}
            onChange={onChange}
          />
        </div>
      </AdminDialogScaffold>
    </Dialog>
  );
}

export default ProviderServiceFormSheet;
