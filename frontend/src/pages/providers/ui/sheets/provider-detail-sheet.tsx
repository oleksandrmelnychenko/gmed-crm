import type { FormEvent } from "react";
import { Building2, LoaderCircle } from "lucide-react";

import { AdminSheetScaffold, SheetActionsFooter } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { hasFormChanges } from "@/lib/form-changes";
import { useLang } from "@/lib/i18n";

import { providerToForm } from "../../model/list-model";
import type {
  InsuranceProviderItem,
  ProviderDetail,
  ProviderFormState,
  ProviderSummary,
  SpecializationItem,
} from "../../model/types";
import { ProviderChildrenSection } from "../provider-children-section";
import {
  ProviderDetailSections,
  type ProviderDetailSectionsProps,
} from "../sections/provider-detail-sections";
import { Banner } from "../shared/provider-basic-primitives";
import { ProviderFormFields } from "../shared/provider-form-fields";

export type ProviderDetailSheetProps = Omit<
  ProviderDetailSectionsProps,
  "detail" | "profileSlot" | "documentsBeforeProfile" | "onEdit"
> & {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  detail: ProviderDetail | null;
  detailBusy: boolean;
  providerForm: ProviderFormState;
  providerBusy: boolean;
  specializations: SpecializationItem[];
  insuranceProviders: InsuranceProviderItem[];
  parentProviderOptions: ProviderSummary[];
  onSubmitProvider: (event: FormEvent<HTMLFormElement>) => void;
  onProviderFieldChange: (field: keyof ProviderFormState, value: string) => void;
  onProviderContactsChange: (contacts: ProviderFormState["contacts"]) => void;
  onManageSpecializations?: () => void;
};

export function ProviderDetailSheet({
  open,
  onOpenChange,
  detail,
  detailBusy,
  detailError,
  providerForm,
  providerBusy,
  specializations,
  insuranceProviders,
  parentProviderOptions,
  permissions,
  taxonomyNodes,
  onOpenProvider,
  onSubmitProvider,
  onProviderFieldChange,
  onProviderContactsChange,
  onManageSpecializations,
  ...sectionProps
}: ProviderDetailSheetProps) {
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  return (
    <Sheet
      dirty={Boolean(detail && hasFormChanges(providerForm, providerToForm(detail)))}
      requireChanges
      open={open}
      onOpenChange={onOpenChange}
    >
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[880px]">
        {detailBusy ? (
          <div className="flex h-full items-center justify-center text-sm text-muted-foreground">
            <LoaderCircle className="mr-2 size-4 animate-spin" />
            {l("providers_loading_provider")}
          </div>
        ) : detail ? (
          <div className="flex flex-1 min-h-0 flex-col">
            <AdminSheetScaffold
              icon={Building2}
              title={detail.name || t.providers_detail}
              description={t.providers_subtitle}
              hideHeader
              footer={
                <SheetActionsFooter>
                  <Button
                    type="button"
                    variant="outline"
                    className="h-9 rounded-lg"
                    onClick={() => onOpenChange(false)}
                  >
                    {t.common_cancel}
                  </Button>
                  {permissions.canEditProvider ? (
                    <Button
                      type="submit"
                      form="provider-profile-form"
                      className="h-9 rounded-lg gap-1.5"
                      disabled={providerBusy}
                    >
                      {providerBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                      {providerBusy ? t.patients_saving : t.common_save}
                    </Button>
                  ) : null}
                </SheetActionsFooter>
              }
            >
              <ProviderDetailSections
                {...sectionProps}
                detail={detail}
                detailError={detailError}
                permissions={permissions}
                taxonomyNodes={taxonomyNodes}
                onOpenProvider={onOpenProvider}
                documentsBeforeProfile
                profileSlot={
                  <>
                    <ProviderChildrenSection onOpenProvider={onOpenProvider}>
                      {detail.children}
                    </ProviderChildrenSection>
                    {permissions.canEditProvider || permissions.canViewPage ? (
                      <form
                        id="provider-profile-form"
                        onSubmit={onSubmitProvider}
                        className="space-y-3"
                      >
                        <ProviderFormFields
                          form={providerForm}
                          specializations={specializations}
                          insuranceProviders={insuranceProviders}
                          taxonomyNodes={taxonomyNodes}
                          parentProviderOptions={parentProviderOptions}
                          currentProviderId={detail.id}
                          onChange={onProviderFieldChange}
                          onContactsChange={onProviderContactsChange}
                          forceNonMedical={permissions.forceNonMedical}
                          disabled={!permissions.canEditProvider}
                          onManageSpecializations={onManageSpecializations}
                          grouped
                        />
                        {!permissions.canEditProvider ? (
                          <p className="text-[12px] text-muted-foreground italic">
                            {t.providers_edit_restricted_note}
                          </p>
                        ) : null}
                      </form>
                    ) : null}
                  </>
                }
              />
            </AdminSheetScaffold>
          </div>
        ) : detailError ? (
          <div className="p-4">
            <Banner tone="error">{detailError}</Banner>
          </div>
        ) : (
          <div className="flex h-full items-center justify-center text-sm text-muted-foreground">
            {t.providers_select_to_open_workspace}
          </div>
        )}
      </SheetContent>
    </Sheet>
  );
}

export default ProviderDetailSheet;
