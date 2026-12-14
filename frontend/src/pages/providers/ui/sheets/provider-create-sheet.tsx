import type { FormEvent } from "react";
import { Building2, Hospital } from "lucide-react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { useLang } from "@/lib/i18n";

import type {
  InsuranceProviderItem,
  ProviderFormState,
  ProviderPermissions,
  ProviderSummary,
  ProviderTaxonomyNode,
  SpecializationItem,
} from "../../model/types";
import { Banner } from "../shared/provider-basic-primitives";
import { ProviderFormFields } from "../shared/provider-form-fields";

export type ProviderCreateSheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description: string;
  form: ProviderFormState;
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
};

export function ProviderCreateSheet({
  open,
  onOpenChange,
  title,
  description,
  form,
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
}: ProviderCreateSheetProps) {
  const { t } = useLang();

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <form onSubmit={onSubmit} className="flex flex-1 min-h-0 flex-col">
          <AdminSheetScaffold
            icon={permissions.forceNonMedical ? Building2 : Hospital}
            title={title}
            description={description}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={title}
                submittingLabel={t.patients_creating}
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
                onChange={onChange}
                onContactsChange={onContactsChange}
                forceNonMedical={permissions.forceNonMedical}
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

export default ProviderCreateSheet;
