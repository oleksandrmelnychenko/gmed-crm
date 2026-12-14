import type { Dispatch, FormEvent, SetStateAction } from "react";
import { ListChecks, MessageSquare, Send, Share2 } from "lucide-react";

import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { checkboxClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { useProviderTaxonomyNodes } from "@/pages/providers/data/use-provider-taxonomy-nodes";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import {
  documentSelectClassName,
  documentTextareaClassName,
} from "../../appearance/document-tones";
import {
  DEFAULT_PROVIDER_SHARE_CHANNEL,
  formatRoleLabel,
  providerShareChannelValues,
  type DocumentsPageTranslations,
} from "../../model/document-page-helpers";
import type {
  ProviderOption,
  ShareFormState,
  StaffOption,
} from "../../model/types";
import {
  Banner,
  DocumentSheetSection,
  Field,
  ShareProviderContextPanel,
} from "../shared/document-page-primitives";

export type ShareDocumentSheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  shareForm: ShareFormState;
  setShareForm: Dispatch<SetStateAction<ShareFormState>>;
  shareBusy: boolean;
  shareError: string;
  selectedDocumentCount: number;
  staff: StaffOption[];
  providers: ProviderOption[];
  shareUserOptions: StaffOption[];
  shareProviderOptions: ProviderOption[];
  shareProviderContextIdSet: Set<string> | null;
  shareContextOrderId: string;
  shareContextOrderLabel: string;
  shareContextAppointmentId: string;
  shareContextAppointmentLabel: string;
  providerShareChannelOptions: Array<{ value: string; label: string }>;
  internalShareChannelOptions: Array<{ value: string; label: string }>;
  onOpenOrderServices: () => void;
  onOpenAppointment: () => void;
  lang: Lang;
  t: DocumentsPageTranslations;
};

export function ShareDocumentSheet({
  open,
  onOpenChange,
  onSubmit,
  shareForm,
  setShareForm,
  shareBusy,
  shareError,
  selectedDocumentCount,
  staff,
  providers,
  shareUserOptions,
  shareProviderOptions,
  shareProviderContextIdSet,
  shareContextOrderId,
  shareContextOrderLabel,
  shareContextAppointmentId,
  shareContextAppointmentLabel,
  providerShareChannelOptions,
  internalShareChannelOptions,
  onOpenOrderServices,
  onOpenAppointment,
  lang,
  t,
}: ShareDocumentSheetProps) {
  const taxonomyNodes = useProviderTaxonomyNodes();

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[640px]">
        <form onSubmit={onSubmit} className="flex flex-1 min-h-0 flex-col">
          <AdminSheetScaffold
            icon={Share2}
            title={t.documents_create_share}
            description={t.documents_share}
            footer={(
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.documents_create_share}
                submittingLabel={t.documents_sharing}
                submitting={shareBusy}
                onCancel={() => onOpenChange(false)}
              />
            )}
          >
            <div className="space-y-4 rounded-xl">
              {shareError ? <Banner tone="error">{shareError}</Banner> : null}
              {selectedDocumentCount > 1 ? (
                <div className="rounded-xl border border-sky-200 bg-sky-50/80 px-4 py-3 text-sm font-medium text-sky-900">
                  {t.documents_sharing_selected.replace(
                    "{count}",
                    String(selectedDocumentCount),
                  )}
                </div>
              ) : null}

              <DocumentSheetSection icon={Send} title={t.documents_section_recipient}>
                <div className="space-y-4">
                  <div className="inline-flex flex-wrap gap-1 rounded-xl border border-border bg-muted/25 p-1">
                    <Button
                      type="button"
                      variant={shareForm.targetType === "user" ? "default" : "outline"}
                      className="h-9 rounded-lg"
                      onClick={() =>
                        setShareForm((current) => ({
                          ...current,
                          targetType: "user",
                          providerId: "",
                          message: "",
                        }))
                      }
                    >
                      {t.documents_internal_user}
                    </Button>
                    <Button
                      type="button"
                      variant={shareForm.targetType === "provider" ? "default" : "outline"}
                      className="h-9 rounded-lg"
                      onClick={() =>
                        setShareForm((current) => ({
                          ...current,
                          targetType: "provider",
                          userId: "",
                          channel: providerShareChannelValues(
                            shareProviderOptions.find(
                              (provider) => provider.id === current.providerId,
                            ),
                          ).includes(current.channel)
                            ? current.channel
                            : DEFAULT_PROVIDER_SHARE_CHANNEL,
                        }))
                      }
                    >
                      {t.documents_provider_target}
                    </Button>
                  </div>
                  <div className="grid gap-4 md:grid-cols-2">
                    {shareForm.targetType === "user" ? (
                      <Field label={t.patients_assign_owner} required>
                        <NativeComboboxSelect
                          value={shareForm.userId}
                          onChange={(event) =>
                            setShareForm((current) => ({
                              ...current,
                              userId: event.target.value,
                            }))
                          }
                          className={documentSelectClassName}
                          disabled={shareUserOptions.length === 0}
                        >
                          <option value="">
                            {shareUserOptions.length === 0 && staff.length > 0
                              ? t.documents_share_no_allowed_users
                              : t.documents_select_user}
                          </option>
                          {shareUserOptions.map((item) => (
                            <option key={item.id} value={item.id}>
                              {item.name} · {formatRoleLabel(item.role, lang)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                    ) : (
                      <Field label={t.common_provider} required>
                        <ProviderSelectWithTaxonomyFilter
                          value={shareForm.providerId}
                          providers={shareProviderOptions}
                          taxonomyNodes={taxonomyNodes}
                          providerPlaceholder={t.documents_select_provider}
                          taxonomyPlaceholder={t.providers_category}
                          taxonomyAllLabel={t.providers_all}
                          providerDisabled={
                            Boolean(shareProviderContextIdSet) &&
                            shareProviderOptions.length === 0
                          }
                          containerClassName="grid-cols-1 sm:grid-cols-2"
                          taxonomySelectClassName={documentSelectClassName}
                          providerSelectClassName={documentSelectClassName}
                          providerLabel={(item) =>
                            `${item.name} - ${item.address_city || t.documents_no_city}`
                          }
                          onChange={(providerId) =>
                            setShareForm((current) => {
                              const provider = providers.find((item) => item.id === providerId);
                              const channels = providerShareChannelValues(provider);
                              return {
                                ...current,
                                providerId,
                                channel: channels.includes(current.channel)
                                  ? current.channel
                                  : channels[0] ?? DEFAULT_PROVIDER_SHARE_CHANNEL,
                              };
                            })
                          }
                        />
                        {shareProviderContextIdSet ? (
                          <ShareProviderContextPanel
                            hasEligibleProviders={shareProviderOptions.length > 0}
                            orderId={shareContextOrderId}
                            orderLabel={shareContextOrderLabel}
                            appointmentId={shareContextAppointmentId}
                            appointmentLabel={shareContextAppointmentLabel}
                            translations={t}
                            onOpenOrderServices={onOpenOrderServices}
                            onOpenAppointment={onOpenAppointment}
                          />
                        ) : null}
                      </Field>
                    )}
                    <Field label={t.documents_share_channel} required>
                      <NativeComboboxSelect
                        value={shareForm.channel}
                        onChange={(event) =>
                          setShareForm((current) => ({
                            ...current,
                            channel: event.target.value,
                          }))
                        }
                        className={documentSelectClassName}
                      >
                        {(shareForm.targetType === "provider"
                          ? providerShareChannelOptions
                          : internalShareChannelOptions
                        ).map((option) => (
                          <option key={option.value} value={option.value}>
                            {option.label}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                  </div>
                </div>
              </DocumentSheetSection>

              <DocumentSheetSection icon={MessageSquare} title={t.documents_section_message}>
                <Field
                  label={t.documents_share_message}
                  required={shareForm.targetType === "provider"}
                >
                  <textarea
                    value={shareForm.message}
                    onChange={(event) =>
                      setShareForm((current) => ({
                        ...current,
                        message: event.target.value,
                      }))
                    }
                    placeholder={t.documents_share_message_placeholder}
                    className={cn(documentTextareaClassName, "min-h-[140px]")}
                  />
                </Field>
              </DocumentSheetSection>

              <DocumentSheetSection icon={ListChecks} title={t.documents_section_confirmation}>
                <label className="flex items-center gap-3 rounded-lg border border-border/60 bg-muted/25 px-4 py-3 text-sm text-foreground">
                  <input
                    type="checkbox"
                    checked={shareForm.requiresConfirmation}
                    onChange={(event) =>
                      setShareForm((current) => ({
                        ...current,
                        requiresConfirmation: event.target.checked,
                      }))
                    }
                    className={checkboxClass}
                  />
                  {t.documents_require_confirmation}
                </label>
              </DocumentSheetSection>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}

export default ShareDocumentSheet;
