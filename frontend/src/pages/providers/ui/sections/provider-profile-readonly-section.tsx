import { Contact, FileSignature, Tags } from "lucide-react";

import { Section } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";

import { providerDetailSectionClassName } from "../../appearance/providers-page-appearance";
import {
  contractReadOnlyValue,
  useProvidersPageLanguageHelpers,
} from "../../model/providers-page-helpers";
import type { ProviderDetail } from "../../model/types";
import {
  ProviderWebsiteValue,
  ReadOnlyContacts,
  ReadOnlyLine,
} from "../shared/provider-detail-primitives";

export function ProviderProfileReadOnlySection({ detail }: { detail: ProviderDetail }) {
  const { taxonomyAttributeReadOnlyRows } = useProvidersPageLanguageHelpers();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const fallback = t.common_not_set;
  const attributeRows = taxonomyAttributeReadOnlyRows(detail, lang);

  return (
    <div className="space-y-3">
      {attributeRows.length > 0 ? (
        <Section
          icon={Tags}
          className={providerDetailSectionClassName}
          title={lang === "ru" ? "Атрибуты категории" : "Kategorieattribute"}
        >
          <div className="grid gap-x-8 gap-y-1 lg:grid-cols-2">
            {attributeRows.map((row) => (
              <ReadOnlyLine key={row.label} label={row.label} value={row.value} />
            ))}
          </div>
        </Section>
      ) : null}

      <Section icon={Contact} className={providerDetailSectionClassName} title={l("patients_contact")}>
        <div className="space-y-3">
          <div className="grid gap-x-8 gap-y-1 lg:grid-cols-2">
            <ReadOnlyLine
              label={t.providers_website}
              value={<ProviderWebsiteValue value={detail.website} fallback={fallback} />}
              wrap
            />
          </div>
          <ReadOnlyContacts
            contacts={detail.contacts}
            fallbackPhone={detail.phone}
            fallbackEmail={detail.email}
            columns={2}
          />
        </div>
      </Section>

      <Section
        icon={FileSignature}
        className={providerDetailSectionClassName}
        title={l("providers_contract_and_notes")}
      >
        <div className="grid gap-x-8 gap-y-1 lg:grid-cols-2">
          <ReadOnlyLine
            label={t.providers_contract}
            value={contractReadOnlyValue(detail.kooperationsvertrag, fallback)}
          />
          <ReadOnlyLine label={t.providers_notes} value={detail.notes || fallback} />
        </div>
      </Section>
    </div>
  );
}
