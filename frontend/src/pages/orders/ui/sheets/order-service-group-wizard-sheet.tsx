import { useMemo, useState } from "react";
import { Split } from "lucide-react";
import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  createOrderServiceGroup,
  type CreateOrderServiceGroupInput,
} from "@/lib/api/clinical";
import { useLang } from "@/lib/i18n";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { runWithFinally } from "../../model/async-task";
import { createOrderUiTextFormatter } from "../../model/orders-page-helpers";
import type { DoctorOption, ProviderOption } from "../../model/types";
import { OrderServiceGroupWizard } from "../order-service-group-panel";

export type OrderServiceGroupWizardSheetProps = {
  open: boolean;
  orderId: string | null;
  orderDate?: string | null;
  orderCurrency?: string | null;
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  providerDoctors: Record<string, DoctorOption[]>;
  agencyServices: AgencyServiceItem[];
  onLoadProviderDoctors: (providerId: string) => void;
  onClose: () => void;
  onCreated: () => void;
};

export function OrderServiceGroupWizardSheet(props: OrderServiceGroupWizardSheetProps) {
  if (!props.open) return null;
  return (
    <OrderServiceGroupWizardSheetContent
      orderId={props.orderId}
      orderDate={props.orderDate}
      orderCurrency={props.orderCurrency}
      providers={props.providers}
      taxonomyNodes={props.taxonomyNodes}
      providerDoctors={props.providerDoctors}
      agencyServices={props.agencyServices}
      onLoadProviderDoctors={props.onLoadProviderDoctors}
      onClose={props.onClose}
      onCreated={props.onCreated}
    />
  );
}

function OrderServiceGroupWizardSheetContent({
  orderId,
  orderDate,
  orderCurrency,
  providers,
  taxonomyNodes,
  providerDoctors,
  agencyServices,
  onLoadProviderDoctors,
  onClose,
  onCreated,
}: Omit<OrderServiceGroupWizardSheetProps, "open">) {
  const { t, lang } = useLang();
  const l = useMemo(() => createOrderUiTextFormatter(lang, t), [lang, t]);
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleCreateServiceGroup(input: CreateOrderServiceGroupInput) {
    if (!orderId) {
      setError(l("orders_error_select_order_first"));
      return;
    }
    setCreating(true);
    setError(null);
    await runWithFinally(
      async () => {
        try {
          await createOrderServiceGroup(orderId, input);
          onCreated();
        } catch (err) {
          setError(
            err instanceof Error ? err.message : t.orders_service_group_failed_create,
          );
          throw err;
        }
      },
      () => {
        setCreating(false);
      },
    );
  }

  return (
    <Sheet
      open
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 sm:max-w-[860px]"
      >
        <AdminSheetScaffold
          icon={Split}
          title={t.orders_service_group_wizard_title}
          description={t.orders_service_group_wizard_steps}
          headerClassName="px-4 py-3"
          bodyClassName="min-h-0 overscroll-y-contain space-y-4 px-5 py-4"
        >
          <OrderServiceGroupWizard
            embedded
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            providerDoctors={providerDoctors}
            agencyServices={agencyServices}
            orderDate={orderDate}
            orderCurrency={orderCurrency}
            creating={creating}
            error={error}
            onLoadProviderDoctors={onLoadProviderDoctors}
            onCreate={handleCreateServiceGroup}
            onCreated={onClose}
            onCancel={onClose}
          />
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}
