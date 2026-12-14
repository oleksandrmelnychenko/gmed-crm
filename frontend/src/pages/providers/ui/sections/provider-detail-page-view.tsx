import { LoaderCircle } from "lucide-react";

import { useLang } from "@/lib/i18n";

import type { ProviderDetail } from "../../model/types";
import { Banner } from "../shared/provider-basic-primitives";
import {
  ProviderDetailSections,
  type ProviderDetailSectionsProps,
} from "./provider-detail-sections";
import { ProviderProfileReadOnlySection } from "./provider-profile-readonly-section";

export type ProviderDetailPageViewProps = Omit<
  ProviderDetailSectionsProps,
  "detail" | "profileSlot" | "documentsBeforeProfile"
> & {
  detail: ProviderDetail | null;
  detailBusy: boolean;
};

export default function ProviderDetailPageView({
  detail,
  detailBusy,
  detailError,
  ...sectionProps
}: ProviderDetailPageViewProps) {
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  return (
    <div className="w-full space-y-4">
      {detailBusy ? (
        <div className="flex min-h-[520px] items-center justify-center text-sm text-muted-foreground">
          <LoaderCircle className="mr-2 size-4 animate-spin" />
          {l("providers_loading_provider")}
        </div>
      ) : detail ? (
        <div className="flex min-h-0 flex-col">
          <ProviderDetailSections
            {...sectionProps}
            detail={detail}
            detailError={detailError}
            profileSlot={<ProviderProfileReadOnlySection detail={detail} />}
          />
        </div>
      ) : detailError ? (
        <div className="p-4">
          <Banner tone="error">{detailError}</Banner>
        </div>
      ) : (
        <div className="flex min-h-[520px] items-center justify-center text-sm text-muted-foreground">
          {t.providers_select_to_open_workspace}
        </div>
      )}
    </div>
  );
}
