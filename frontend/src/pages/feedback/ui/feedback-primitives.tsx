import type { ReactNode } from "react";
import {
  ClipboardCheck,
  FileLock2,
  Lightbulb,
  LoaderCircle,
  MessageSquare,
  Star,
  type LucideIcon,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Banner as ShellBanner,
  StatusBadge,
  SuccessBanner,
  tokens,
} from "@/components/ui-shell";
import type { Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  usePortalLabels,
  type PortalFeedbackItem,
} from "@/pages/patients/model/portal-shared";
import { PortalDateChip } from "@/pages/patients/ui/portal-page-layout";

import {
  feedbackReviewStatusLabel,
  feedbackSourceDisplay,
  feedbackStatusTone,
  treatmentSuccessLabel,
} from "../model/feedback-workspace";

export function titleWithDot(title: ReactNode, icon: LucideIcon) {
  return <SectionHeading icon={icon}>{title}</SectionHeading>;
}

export function Banner({
  tone,
  children,
}: {
  tone: "error" | "warning" | "success";
  children: ReactNode;
}) {
  if (tone === "success") return <SuccessBanner>{children}</SuccessBanner>;
  return <ShellBanner tone={tone}>{children}</ShellBanner>;
}

export function Field({
  label,
  className,
  children,
}: {
  label: ReactNode;
  className?: string;
  children: ReactNode;
}) {
  return (
    <label className={cn("flex flex-col gap-1.5", className)}>
      <span className={tokens.text.label}>{label}</span>
      {children}
    </label>
  );
}

export function LoadingState({ label }: { label: string }) {
  return (
    <div className="flex min-h-[40vh] items-center justify-center">
      <div className="flex items-center gap-2 rounded-full border border-border bg-card px-4 py-2 text-sm text-muted-foreground">
        <LoaderCircle className="size-4 animate-spin" />
        {label}
      </div>
    </div>
  );
}

export function EmptyState({
  title,
  description,
}: {
  title: string;
  description: string;
}) {
  return (
    <div className={cn("rounded-xl px-4 py-6 text-center", tokens.surface.dashed)}>
      <h3 className="text-base font-semibold text-foreground">{title}</h3>
      <p className="mx-auto mt-2 max-w-2xl text-sm text-muted-foreground">{description}</p>
    </div>
  );
}

export function FeedbackSummaryLine({ label, value }: { label: string; value?: string | null }) {
  const { portalNotSetLabel } = usePortalLabels();
  return (
    <div className="flex min-w-0 items-baseline gap-2 px-3 py-1.5">
      <span className="min-w-0 break-words text-xs font-medium text-muted-foreground">
        {label}
      </span>
      <span className="h-px min-w-3 flex-1 self-center bg-border/70" />
      <span className="max-w-[55%] shrink-0 break-words text-right text-sm font-semibold leading-snug text-foreground">
        {value || portalNotSetLabel()}
      </span>
    </div>
  );
}

export function FeedbackTextSection({
  title,
  icon,
  children,
}: {
  title: string;
  icon: LucideIcon;
  children: ReactNode;
}) {
  return (
    <section className="min-w-0 rounded-lg bg-card p-3">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h2 className={tokens.text.sectionTitle}>{titleWithDot(title, icon)}</h2>
        </div>
      </div>
      <div className="mt-3 whitespace-pre-wrap break-words text-sm text-foreground [overflow-wrap:anywhere]">
        {children}
      </div>
    </section>
  );
}

export function FeedbackReviewHeaderVariants({
  item,
  t,
  patient,
}: {
  item: PortalFeedbackItem;
  t: Translations;
  patient: boolean;
}) {
  const { formatPortalDateTime, npsBandLabel } = usePortalLabels();
  const title = item.patient_name || t.feedback_patient_feedback;
  const context =
    [item.patient_pid, item.appointment_title, item.provider_name, item.doctor_name]
      .filter(Boolean)
      .join(" - ") || t.feedback_general_feedback;
  const submittedAt = formatPortalDateTime(item.submitted_at);
  const tags = (
    <>
      <Badge variant="outline" className="rounded-full">
        {feedbackSourceDisplay(item.source, t)}
      </Badge>
      <Badge variant="outline" className="rounded-full">
        {t.uiText.feedback_nps_label} {item.nps_score} - {npsBandLabel(item.nps_score)}
      </Badge>
    </>
  );

  return (
    <section className="rounded-lg bg-card">
      <div className="p-3">
        <div className="grid gap-2 md:grid-cols-[minmax(0,1fr)_auto]">
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <StatusBadge tone={feedbackStatusTone(item.status)}>
                {feedbackReviewStatusLabel(item.status, t)}
              </StatusBadge>
            </div>
            <h3 className="mt-1.5 break-words text-lg font-semibold leading-snug text-foreground">
              {title}
            </h3>
            <p className="mt-1.5 break-words text-xs leading-5 text-muted-foreground">{context}</p>
            <div className="mt-2 flex flex-wrap gap-1.5">{tags}</div>
          </div>
          <div className="flex items-start md:justify-end">
            <span className="font-mono text-xs leading-5 text-muted-foreground">
              {patient ? <PortalDateChip timestamp={item.submitted_at} /> : submittedAt}
            </span>
          </div>
        </div>
      </div>
    </section>
  );
}

export function FeedbackCard({
  item,
  t,
  withInternal = false,
}: {
  item: PortalFeedbackItem;
  t: Translations;
  withInternal?: boolean;
}) {
  const notRated = t.feedback_not_rated;
  return (
    <>
      <FeedbackReviewHeaderVariants item={item} t={t} patient={!withInternal} />

      <section className="rounded-lg bg-card p-3">
        <div className="flex items-start justify-between gap-4">
          <div>
            <h2 className={tokens.text.sectionTitle}>{titleWithDot(t.feedback_scores, Star)}</h2>
          </div>
        </div>
        <div className="mt-3 grid gap-2.5 xl:grid-cols-2">
          <div className="grid gap-1">
            <FeedbackSummaryLine label={t.feedback_overall} value={String(item.overall_score)} />
            <FeedbackSummaryLine
              label={t.uiText.feedback_pm_label}
              value={item.patient_manager_score ? String(item.patient_manager_score) : notRated}
            />
            <FeedbackSummaryLine
              label={t.feedback_interpreter}
              value={item.interpreter_score ? String(item.interpreter_score) : notRated}
            />
            <FeedbackSummaryLine
              label={t.feedback_concierge}
              value={item.concierge_score ? String(item.concierge_score) : notRated}
            />
            <FeedbackSummaryLine
              label={t.feedback_treatment}
              value={item.treatment_score ? String(item.treatment_score) : notRated}
            />
            <FeedbackSummaryLine
              label={t.feedback_doctor}
              value={item.doctor_score ? String(item.doctor_score) : notRated}
            />
          </div>
          <div className="grid gap-1">
            <FeedbackSummaryLine
              label={t.feedback_organization}
              value={item.organization_score ? String(item.organization_score) : notRated}
            />
            <FeedbackSummaryLine
              label={t.feedback_service}
              value={item.service_score ? String(item.service_score) : notRated}
            />
            <FeedbackSummaryLine
              label={t.feedback_ambience}
              value={item.infrastructure_score ? String(item.infrastructure_score) : notRated}
            />
            <FeedbackSummaryLine
              label={t.feedback_price_value}
              value={item.price_value_score ? String(item.price_value_score) : notRated}
            />
            <FeedbackSummaryLine
              label={t.feedback_treatment_success}
              value={treatmentSuccessLabel(item.treatment_success, t)}
            />
            <FeedbackSummaryLine
              label={t.feedback_complication}
              value={item.complication_reported ? t.feedback_complication_reported : t.common_no}
            />
          </div>
        </div>
      </section>

      {item.comments ? (
        <FeedbackTextSection icon={MessageSquare} title={t.feedback_comment}>
          {item.comments}
        </FeedbackTextSection>
      ) : null}
      {item.improvement_notes ? (
        <FeedbackTextSection icon={Lightbulb} title={t.feedback_improvement_notes}>
          {item.improvement_notes}
        </FeedbackTextSection>
      ) : null}
      {withInternal && item.internal_note ? (
        <FeedbackTextSection icon={FileLock2} title={t.feedback_internal_note}>
          {item.internal_note}
        </FeedbackTextSection>
      ) : null}
      {item.review_note ? (
        <FeedbackTextSection icon={ClipboardCheck} title={t.feedback_review_note}>
          {item.review_note}
        </FeedbackTextSection>
      ) : null}
    </>
  );
}

export function RankingList({
  title,
  icon,
  empty,
  rows,
  horizontal = false,
}: {
  title: string;
  icon: LucideIcon;
  empty: string;
  rows: Array<{ id: string; name: string; subtitle: string; value: string }>;
  horizontal?: boolean;
}) {
  return (
    <section className="rounded-lg bg-card p-3">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h2 className={tokens.text.sectionTitle}>{titleWithDot(title, icon)}</h2>
        </div>
      </div>
      <div
        className={cn(
          "mt-3",
          horizontal ? "grid gap-1.5 md:grid-cols-2 2xl:grid-cols-5" : "space-y-1.5",
        )}
      >
        {rows.length === 0 ? (
          <p className="text-sm text-muted-foreground">{empty}</p>
        ) : (
          rows.map((row) => (
            <div
              key={row.id}
              className="flex items-center justify-between gap-3 border-b border-border/60 py-1.5 last:border-b-0"
            >
              <div className="min-w-0">
                <p className="break-words text-sm font-medium text-foreground">{row.name}</p>
                <p className="break-words text-xs text-muted-foreground">{row.subtitle}</p>
              </div>
              <StatusBadge tone="info">{row.value}</StatusBadge>
            </div>
          ))
        )}
      </div>
    </section>
  );
}
