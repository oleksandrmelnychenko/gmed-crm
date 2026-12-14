import { useRef, useState, type FormEvent } from "react";
import { LoaderCircle, Send } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import {
  Banner,
  Field,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { appDateKey, berlinLocalInputToIso } from "@/lib/app-time-zone";
import { uiText, type Lang } from "@/lib/i18n";
import { parseMoneyInput } from "@/lib/money";
import { cn } from "@/lib/utils";
import {
  blankServiceDetailsForm,
  serviceDetailsError,
  serviceDetailsKind,
  serviceDetailsPayload,
  serviceDetailsTitle,
  taxonomyCodeOf,
  type ServiceDetailsForm,
} from "@/pages/concierge/service-details";
import { ServiceDetailsFields } from "@/pages/concierge/service-details-fields";
import {
  createPortalServiceRequest,
  runWithFinally,
} from "@/pages/patients/data/portal-api";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { ProviderTaxonomyCascadeSelect } from "@/pages/providers/ui/provider-taxonomy-cascade-select";

import { serviceRequestPlaceholders } from "../../model/portal-service-request-placeholders";

type ServiceRequestFormState = {
  serviceKind: string;
  taxonomyNodeId: string;
  title: string;
  vendorName: string;
  vendorContact: string;
  startsAt: string;
  endsAt: string;
  costEstimate: string;
  serviceNotes: string;
  details: ServiceDetailsForm;
};

function blankServiceRequestForm(): ServiceRequestFormState {
  return {
    details: blankServiceDetailsForm(),
    serviceKind: "hotel",
    taxonomyNodeId: "",
    title: "",
    vendorName: "",
    vendorContact: "",
    startsAt: "",
    endsAt: "",
    costEstimate: "",
    serviceNotes: "",
  };
}

function toIsoDateTime(value: string) {
  return berlinLocalInputToIso(value) ?? undefined;
}

function requestDetailsKind(
  form: ServiceRequestFormState,
  taxonomyLeaves: ProviderTaxonomyNode[],
) {
  return serviceDetailsKind(form.serviceKind, taxonomyCodeOf(form.taxonomyNodeId, taxonomyLeaves));
}

export function PortalServiceRequestDialog({
  open,
  taxonomyLeaves,
  t,
  lang,
  onOpenChange,
  onSubmitted,
}: {
  open: boolean;
  taxonomyLeaves: ProviderTaxonomyNode[];
  t: Record<string, string>;
  lang: Lang;
  onOpenChange: (open: boolean) => void;
  onSubmitted: () => void;
}) {
  const [form, setForm] = useState<ServiceRequestFormState>(blankServiceRequestForm);
  const [requestBusy, setRequestBusy] = useState(false);
  const [requestError, setRequestError] = useState("");
  const submitInFlightRef = useRef(false);

  const detailsKind = requestDetailsKind(form, taxonomyLeaves);
  const placeholders = serviceRequestPlaceholders(form.serviceKind, detailsKind, lang);
  const mobileInputClass = cn(
    inputClass,
    "min-h-11 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
  );
  const mobileSelectClass = cn(
    selectClass,
    "min-h-11 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
  );
  const mobileDateTimeClass = cn(mobileInputClass, "w-full min-w-0 max-w-full");

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (requestBusy || submitInFlightRef.current) return;
    if (form.startsAt && form.startsAt.slice(0, 10) < appDateKey()) {
      setRequestError(uiText("api_portal_service_start_in_past", lang));
      return;
    }
    if (form.startsAt && form.endsAt && form.endsAt <= form.startsAt) {
      setRequestError(uiText("api_portal_service_period_inverted", lang));
      return;
    }
    const kind = requestDetailsKind(form, taxonomyLeaves);
    const detailsError = serviceDetailsError(kind, form.details, lang);
    if (detailsError) {
      setRequestError(detailsError);
      return;
    }
    submitInFlightRef.current = true;
    setRequestBusy(true);
    setRequestError("");

    const servicePayload = {
      service_kind: form.serviceKind,
      taxonomy_node_id: form.taxonomyNodeId || undefined,
      title: form.title,
      vendor_name: form.vendorName || undefined,
      vendor_contact: form.vendorContact || undefined,
      starts_at: toIsoDateTime(form.startsAt),
      ends_at: toIsoDateTime(form.endsAt),
      patient_budget: form.costEstimate.trim()
        ? parseMoneyInput(form.costEstimate)
        : undefined,
      patient_note: form.serviceNotes || undefined,
      details: serviceDetailsPayload(kind, form.details),
    };

    await runWithFinally(
      async () => {
        try {
          await createPortalServiceRequest(servicePayload);
          clearApiCache("/me/concierge-services");
          setForm(blankServiceRequestForm());
          setRequestBusy(false);
          onSubmitted();
        } catch (err) {
          setRequestError(err instanceof Error ? err.message : t.services_error_create);
          setRequestBusy(false);
        }
      },
      () => {
        submitInFlightRef.current = false;
      },
    );
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(nextOpen) => {
        if (requestBusy) return;
        onOpenChange(nextOpen);
      }}
    >
      <AdminDialogScaffold
        title={t.services_request_title}
        bodyClassName="bg-card [&_label]:font-mono [&_label]:text-xs"
        onSubmit={(event) => void handleSubmit(event)}
        footer={
          <div className="flex px-4 py-3 sm:justify-end">
            <Button
              type="submit"
              className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11"
              disabled={requestBusy}
            >
              {requestBusy ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <Send className="size-4" />
              )}
              {t.services_submit}
            </Button>
          </div>
        }
      >
        <div className="space-y-3">
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label={t.services_form_service_type}>
              <NativeComboboxSelect
                value={form.serviceKind}
                onChange={(event) =>
                  setForm((current) => ({
                    ...current,
                    serviceKind: event.target.value ?? "hotel",
                  }))
                }
                className={mobileSelectClass}
              >
                <option value="hotel">{t.services_type_hotel}</option>
                <option value="transfer">{t.services_type_transfer}</option>
                <option value="vip_terminal">{t.services_type_vip_terminal}</option>
                <option value="flight">{t.services_type_flight}</option>
                <option value="chauffeur">{t.services_type_chauffeur}</option>
                <option value="translation_support">{t.services_type_translation_support}</option>
                <option value="other">{t.services_type_other}</option>
              </NativeComboboxSelect>
            </Field>

            <Field label={t.services_form_title} htmlFor="portal-service-title">
              <Input
                id="portal-service-title"
                value={form.title}
                onChange={(event) =>
                  setForm((current) => ({ ...current, title: event.target.value }))
                }
                placeholder={placeholders.title}
                className={mobileInputClass}
                required
              />
            </Field>
          </div>

          <Field label={t.services_category}>
            <ProviderTaxonomyCascadeSelect
              value={form.taxonomyNodeId}
              nodes={taxonomyLeaves}
              providerType="non_medical"
              mode="leaf"
              placeholder={t.common_not_set}
              containerClassName="grid gap-2 sm:grid-cols-2"
              selectClassName={mobileSelectClass}
              onChange={(taxonomyNodeId) =>
                setForm((current) => ({
                  ...current,
                  taxonomyNodeId,
                }))
              }
            />
          </Field>

          {detailsKind ? (
            <fieldset className="space-y-2" data-testid="portal-service-details">
              <legend className="text-sm font-semibold text-foreground">
                {serviceDetailsTitle(detailsKind, lang)}
              </legend>
              <ServiceDetailsFields
                kind={detailsKind}
                value={form.details}
                lang={lang}
                idPrefix="portal-service-details"
                inputClassName={mobileInputClass}
                textareaClassName={cn(
                  textareaClass,
                  "text-base md:text-sm pointer-coarse:text-base",
                )}
                labelClassName="text-xs font-medium text-foreground"
                onChange={(key, value) =>
                  setForm((current) => ({
                    ...current,
                    details: { ...current.details, [key]: value },
                  }))
                }
              />
            </fieldset>
          ) : null}

          <div className="grid gap-3 sm:grid-cols-2">
            <Field label={t.services_form_preferred_vendor} htmlFor="portal-service-vendor">
              <Input
                id="portal-service-vendor"
                value={form.vendorName}
                onChange={(event) =>
                  setForm((current) => ({ ...current, vendorName: event.target.value }))
                }
                placeholder={placeholders.vendor}
                className={mobileInputClass}
              />
            </Field>
            <Field label={t.services_form_vendor_contact} htmlFor="portal-service-vendor-contact">
              <Input
                id="portal-service-vendor-contact"
                value={form.vendorContact}
                onChange={(event) =>
                  setForm((current) => ({ ...current, vendorContact: event.target.value }))
                }
                placeholder={t.services_form_vendor_contact_placeholder}
                className={mobileInputClass}
              />
            </Field>
          </div>

          <div className="grid gap-3 sm:grid-cols-2">
            <Field label={t.services_preferred_start}>
              <Input
                type="datetime-local"
                value={form.startsAt}
                onChange={(event) =>
                  setForm((current) => ({ ...current, startsAt: event.target.value }))
                }
                className={mobileDateTimeClass}
              />
            </Field>
            <Field label={t.services_preferred_end}>
              <Input
                type="datetime-local"
                value={form.endsAt}
                onChange={(event) =>
                  setForm((current) => ({ ...current, endsAt: event.target.value }))
                }
                className={mobileDateTimeClass}
              />
            </Field>
          </div>

          <Field
            label={t.services_form_budget}
            htmlFor="portal-service-budget"
            className="sm:max-w-xs"
          >
            <MoneyInput
              id="portal-service-budget"
              allowZero
              value={form.costEstimate}
              onChange={(event) =>
                setForm((current) => ({ ...current, costEstimate: event.target.value }))
              }
              placeholder="250,00"
              className={mobileInputClass}
            />
          </Field>

          <Field label={t.services_form_notes} htmlFor="portal-service-notes">
            <textarea
              id="portal-service-notes"
              maxLength={4000}
              value={form.serviceNotes}
              onChange={(event) =>
                setForm((current) => ({ ...current, serviceNotes: event.target.value }))
              }
              placeholder={placeholders.notes}
              className={cn(
                textareaClass,
                "min-h-24 text-base md:text-sm pointer-coarse:text-base",
              )}
            />
          </Field>

          {requestError ? <Banner tone="error">{requestError}</Banner> : null}
        </div>
      </AdminDialogScaffold>
    </Dialog>
  );
}
