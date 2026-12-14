import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";

import { notifyOrderBudgetChanged } from "@/components/order-budget/order-budget";
import { Sheet, SheetContent, SheetHeader, SheetTitle } from "@/components/ui/sheet";
import { apiFetch, clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useAppointmentsMetadata } from "@/pages/appointments/data/use-appointments-metadata";
import {
  appointmentPermissions,
  appointmentRecordPermissions,
} from "@/pages/appointments/model/selectors";
import type { AppointmentDetail } from "@/pages/appointments/model/types";
import type { VisitOrderPeriod } from "@/pages/appointments/model/visit-date-warnings";
import { MemoizedEditAppointmentSection } from "@/pages/appointments/ui/sections/edit-appointment-section";

import { confirmationResetNotice } from "../model/order-visit-update";
import { VISIT_PROVIDER_EXCLUDED_TAXONOMY } from "./order-appointment-entry";

type OrderVisitEditSheetProps = {
  orderId: string;
  appointmentId: string;
  lang: string;
  orderPeriod?: VisitOrderPeriod | null;
  onClose: () => void;
  onSaved: (notice: string) => void;
  onError: (message: string) => void;
};

export default function OrderVisitEditSheet({
  orderId,
  appointmentId,
  lang,
  orderPeriod,
  onClose,
  onSaved,
  onError,
}: OrderVisitEditSheetProps) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const { t } = useLang();
  const { user } = useAuth();
  const { providers, taxonomyNodes, staff, interpreters, providersError, metadataLoading } =
    useAppointmentsMetadata({
      failedLoadMessage: t.common_failed_load,
      excludeTaxonomyCode: VISIT_PROVIDER_EXCLUDED_TAXONOMY,
    });
  const [detail, setDetail] = useState<AppointmentDetail | null>(null);
  const permissions = appointmentRecordPermissions(appointmentPermissions(user ?? undefined), detail);

  useEffect(() => {
    let cancelled = false;
    apiFetch<AppointmentDetail>(`/appointments/${encodeURIComponent(appointmentId)}`, {
      forceFresh: true,
    })
      .then((loaded) => {
        if (!cancelled) setDetail(loaded);
      })
      .catch((reason: unknown) => {
        if (!cancelled) onError(reason instanceof Error ? reason.message : String(reason));
      });
    return () => {
      cancelled = true;
    };
  }, [appointmentId]);

  useEffect(() => {
    if (detail && !permissions.canEditSchedule) {
      onError(tx("Этот приём нельзя изменить.", "Dieser Termin kann nicht geändert werden."));
    }
  }, [detail]);

  if (!detail || metadataLoading) {
    return (
      <Sheet
        open
        onOpenChange={(open) => {
          if (!open) onClose();
        }}
      >
        <SheetContent side="right" className="w-full sm:max-w-xl">
          <SheetHeader>
            <SheetTitle>{tx("Загрузка приёма…", "Termin wird geladen…")}</SheetTitle>
          </SheetHeader>
          <div className="flex items-center gap-2 px-4 py-6 text-sm text-muted-foreground" role="status">
            <LoaderCircle className="size-4 animate-spin" />
            {tx("Загружаем данные приёма…", "Termindaten werden geladen…")}
          </div>
        </SheetContent>
      </Sheet>
    );
  }
  if (!permissions.canEditSchedule) return null;

  const handleSaved = async (notice: string) => {
    clearApiCache("/appointments");
    let reset = "";
    if (detail.status === "confirmed") {
      try {
        const fresh = await apiFetch<AppointmentDetail>(
          `/appointments/${encodeURIComponent(detail.id)}`,
          { forceFresh: true },
        );
        if (fresh.status === "planned") reset = confirmationResetNotice(lang);
      } catch {
        void 0;
      }
    }
    notifyOrderBudgetChanged(orderId);
    onSaved([reset, notice].filter(Boolean).join(" "));
  };

  return (
    <MemoizedEditAppointmentSection
      detail={detail}
      appointments={[]}
      providers={providers}
      providersError={providersError}
      taxonomyNodes={taxonomyNodes}
      staff={staff}
      interpreters={interpreters}
      permissions={permissions}
      currentUserId={user?.id}
      currentUserRole={user?.role}
      orderPeriod={orderPeriod}
      showSummary={false}
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      onSaved={(notice) => void handleSaved(notice)}
    />
  );
}
