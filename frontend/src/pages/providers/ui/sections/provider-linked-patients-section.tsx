import { useLang } from "@/lib/i18n";

import type { ProviderDetail } from "../../model/types";
import { PaginatedLinkedPatientsGrid } from "../shared/provider-detail-primitives";

export function LinkedPatientsSection({
  detail,
}: {
  detail: ProviderDetail;
}) {
  const { t } = useLang();
  return (
    <PaginatedLinkedPatientsGrid
      patients={detail.linked_patients}
      toolbarTitle={t.providers_linked_patients}
      emptyState={
        <div className="px-4 py-6 text-center text-sm text-muted-foreground">
          {t.providers_no_patients}
        </div>
      }
    />
  );
}
