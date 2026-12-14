import { Coins, ContactRound, Funnel, Hospital } from "lucide-react";

import { AdminSheetScaffold, AdminTableCard } from "@/components/admin-page-patterns";
import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { doctorNameWithTitle } from "@/lib/doctor-name";
import type { Lang, Translations } from "@/lib/i18n";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import {
  formatChange,
  formatMoney,
  formatMoneyMetric,
  formatPercent,
  formatReportDate,
} from "../../model/report-model";
import {
  reportBackendLabel,
  reportDoctorSpecialtyLabel,
  reportLocation,
  reportProviderTypeLabel,
  type ReportDetailState,
  type RevenueReportsText,
} from "../../model/reports-page-helpers";

export function ReportsDetailSheet({
  detail,
  selectedClinicId,
  lang,
  locale,
  t,
  text,
  onClose,
  onToggleClinicDrillDown,
}: {
  detail: NonNullable<ReportDetailState>;
  selectedClinicId: string;
  lang: Lang;
  locale: string;
  t: Translations;
  text: RevenueReportsText;
  onClose: () => void;
  onToggleClinicDrillDown: (providerId: string) => void;
}) {
  const { serviceKindLabel } = useAppointmentLabels();

  return (
    <Sheet open onOpenChange={(open) => !open && onClose()}>
      <SheetContent
        side="right"
        className="h-[var(--vvh,100dvh)] max-h-[var(--vvh,100dvh)] w-full border-l border-border p-0 sm:h-auto sm:max-h-[calc(var(--vvh,100dvh)-1.5rem)] data-[side=right]:sm:max-w-[min(92vw,42rem)] data-[side=right]:md:max-w-[min(85vw,42rem)] data-[side=right]:lg:max-w-2xl"
      >
        <AdminSheetScaffold
          icon={detail.kind === "clinic" ? Hospital : detail.kind === "doctor" ? ContactRound : Coins}
          bodyClassName="pb-[max(1rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]"
          title={
            detail.kind === "clinic"
              ? detail.row.name
              : detail.kind === "doctor"
                ? doctorNameWithTitle(detail.row.title, detail.row.name)
                : reportBackendLabel(detail.row.service_label, text, t, serviceKindLabel)
          }
          description={
            detail.kind === "clinic"
              ? text.clinicReport.description
              : detail.kind === "doctor"
                ? text.doctors.description
                : text.providerCosts.description
          }
        >
          {detail.kind === "clinic" ? (
            <>
              <AdminTableCard icon={Hospital} title={text.clinicReport.title}>
                <div className="grid gap-2.5 p-3 sm:grid-cols-2">
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.services}</p>
                    <p className="mt-1 break-words text-sm font-medium text-foreground">
                      {reportProviderTypeLabel(detail.row.provider_type, t)}
                    </p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.countries.title}</p>
                    <p className="mt-1 break-words text-sm font-medium text-foreground">
                      {reportLocation(detail.row.address_city, detail.row.address_country, lang) || text.locationNotSet}
                    </p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.patients90d}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">{detail.row.active_patients_90d}</p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.appointments90d}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">{detail.row.appointments_90d}</p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.deliveredItems}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">{detail.row.delivered_items}</p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.summary.deliveredServiceVolume}</p>
                    <p className="money mt-1 break-words text-sm font-medium text-foreground">
                      {detail.row.gross_service_volume ? formatMoney(detail.row.gross_service_volume, locale) : text.countsOnly}
                    </p>
                  </div>
                </div>
              </AdminTableCard>
              <div className="flex flex-wrap gap-2">
                <Button
                  variant={selectedClinicId === detail.row.provider_id ? "default" : "outline"}
                  className="h-auto min-h-9 whitespace-normal py-2 max-sm:min-h-11 pointer-coarse:min-h-11"
                  onClick={() => onToggleClinicDrillDown(detail.row.provider_id)}
                >
                  {selectedClinicId === detail.row.provider_id ? text.clearDrillDown : text.drillIntoDoctors}
                </Button>
                <StaffLink to={`/providers/${detail.row.provider_id}?return_to=/reports`}>
                  <Button variant="outline" className="h-auto min-h-9 whitespace-normal py-2 max-sm:min-h-11 pointer-coarse:min-h-11">
                    {text.openProvider}
                  </Button>
                </StaffLink>
              </div>
            </>
          ) : null}

          {detail.kind === "doctor" ? (
            <>
              <AdminTableCard icon={ContactRound} title={text.doctors.title}>
                <div className="grid gap-2.5 p-3 sm:grid-cols-2">
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.medicalProviders.title}</p>
                    <p className="mt-1 break-words text-sm font-medium text-foreground">{detail.row.provider_name}</p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.specialties}</p>
                    <p className="mt-1 break-words text-sm font-medium text-foreground">
                      {reportDoctorSpecialtyLabel(detail.row, lang, text.unknown)}
                    </p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.patients90d}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">{detail.row.active_patients_90d}</p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.appointments90d}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">{detail.row.appointments_90d}</p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.feedbackCount}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">{detail.row.feedback_count}</p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.followupCompletion}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">
                      {formatPercent(detail.row.followup_completion_rate, text.noBaseline)}
                    </p>
                  </div>
                </div>
              </AdminTableCard>
              <StaffLink to={`/providers/${detail.row.provider_id}?return_to=/reports`}>
                <Button variant="outline" className="h-auto min-h-9 whitespace-normal py-2 max-sm:min-h-11 pointer-coarse:min-h-11">
                  {text.openProvider}
                </Button>
              </StaffLink>
            </>
          ) : null}

          {detail.kind === "provider_cost" ? (
            <>
              <AdminTableCard icon={Coins} title={text.providerCosts.title}>
                <div className="grid gap-2.5 p-3 sm:grid-cols-2">
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.medicalProviders.title}</p>
                    <p className="mt-1 break-words text-sm font-medium text-foreground">{detail.row.provider_name}</p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.samples}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">{detail.row.sample_count}</p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.latestVsFirst}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">
                      {formatChange(detail.row.change_pct, text.noBaseline)}
                    </p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.average}</p>
                    <p className="money mt-1 break-words text-sm font-medium text-foreground">
                      {formatMoneyMetric(detail.row.avg_unit_gross, locale)}
                    </p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.min}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">
                      {formatReportDate(detail.row.first_recorded_at, locale, text.unknown)}
                    </p>
                  </div>
                  <div className="min-w-0 p-3">
                    <p className="text-xs text-muted-foreground">{text.common.latest}</p>
                    <p className="mt-1 text-sm font-medium text-foreground">
                      {formatReportDate(detail.row.last_recorded_at, locale, text.unknown)}
                    </p>
                  </div>
                </div>
              </AdminTableCard>
              {detail.row.trend_points.length > 0 ? (
                <AdminTableCard icon={Funnel} title={text.forecast.pipelineTitle}>
                  <div className="flex flex-wrap gap-2 p-3">
                    {detail.row.trend_points.map((point) => (
                      <Badge key={`${detail.row.provider_id}-${detail.row.service_label}-${point.month}`} variant="secondary" className="h-auto max-w-full whitespace-normal text-left">
                        {point.month}: <span className="money">{formatMoneyMetric(point.avg_unit_gross, locale)}</span>
                      </Badge>
                    ))}
                  </div>
                </AdminTableCard>
              ) : null}
              <StaffLink to={`/providers/${detail.row.provider_id}?return_to=/reports`}>
                <Button variant="outline" className="h-auto min-h-9 whitespace-normal py-2 max-sm:min-h-11 pointer-coarse:min-h-11">
                  {text.openProvider}
                </Button>
              </StaffLink>
            </>
          ) : null}
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}
