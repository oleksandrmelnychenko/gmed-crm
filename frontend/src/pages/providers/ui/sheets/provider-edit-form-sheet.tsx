import type { FormEvent } from "react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { hasFormChanges } from "@/lib/form-changes";
import { useLang } from "@/lib/i18n";

import { providerToForm } from "../../model/list-model";
import type {
  InsuranceProviderItem,
  ProviderDetail,
  ProviderFormState,
  ProviderPermissions,
  ProviderSummary,
  ProviderTaxonomyNode,
  SpecializationItem,
} from "../../model/types";
import { providerCategoryIcon } from "../provider-category-icon";
import { Banner } from "../shared/provider-basic-primitives";
import { ProviderFormFields } from "../shared/provider-form-fields";

export function ProviderEditFormSheet({
  open,
  onOpenChange,
  form,
  detail,
  specializations,
  insuranceProviders,
  taxonomyNodes,
  parentProviderOptions,
  permissions,
  busy,
  error,
  onSubmit,
  onChange,
  onContactsChange,
  onManageSpecializations,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  form: ProviderFormState;
  detail: ProviderDetail;
  specializations: SpecializationItem[];
  insuranceProviders: InsuranceProviderItem[];
  taxonomyNodes: ProviderTaxonomyNode[];
  parentProviderOptions: ProviderSummary[];
  permissions: ProviderPermissions;
  busy: boolean;
  error: string;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onChange: (field: keyof ProviderFormState, value: string) => void;
  onContactsChange: (contacts: ProviderFormState["contacts"]) => void;
  onManageSpecializations?: () => void;
}) {
  const { t } = useLang();

  return (
    <Sheet
      requireChanges
      dirty={hasFormChanges(form, providerToForm(detail))}
      open={open}
      onOpenChange={onOpenChange}
    >
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <form onSubmit={onSubmit} className="flex min-h-0 flex-1 flex-col">
          <AdminSheetScaffold
            icon={providerCategoryIcon(detail.provider_type, detail.taxonomy_node?.code)}
            title={t.patients_edit}
            description={detail.name || t.providers_detail}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.common_save}
                submittingLabel={t.patients_saving}
                submitting={busy}
                onCancel={() => onOpenChange(false)}
              />
            }
          >
            <div className="space-y-3 rounded-xl p-4">
              {error ? <Banner tone="error">{error}</Banner> : null}
              <ProviderFormFields
                form={form}
                specializations={specializations}
                insuranceProviders={insuranceProviders}
                taxonomyNodes={taxonomyNodes}
                parentProviderOptions={parentProviderOptions}
                currentProviderId={detail.id}
                onChange={onChange}
                onContactsChange={onContactsChange}
                forceNonMedical={permissions.forceNonMedical}
                disabled={!permissions.canEditProvider}
                onManageSpecializations={onManageSpecializations}
                grouped
              />
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}

export default ProviderEditFormSheet;
