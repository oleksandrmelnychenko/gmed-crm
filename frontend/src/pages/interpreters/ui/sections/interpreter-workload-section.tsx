import {
  CalendarClock,
  ChartNoAxesCombined,
  Files,
  ListChecks,
  ReceiptText,
  UsersRound,
} from "lucide-react";

import { Field, Section } from "@/components/ui-shell";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { formatCount } from "@/lib/i18n/plural";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";

import { WORKLOAD_APPOINTMENT_WORDS, type StaffPageCopy } from "../../model/copy";
import {
  billingLineStatusLabel,
  compactDate,
  displayNumber,
  displayValue,
  taskPriorityLabel,
} from "../../model/profile-mapper";
import type { InterpreterOperations } from "../../model/types";
import {
  Metric,
  OperationsList,
  interpreterInputClass,
} from "../shared/interpreter-ui-primitives";

export type InterpreterWorkloadSectionProps = {
  weeklyCapacityHours: string;
  onWeeklyCapacityHoursChange: (value: string) => void;
  operations: InterpreterOperations | null;
  operationsLoading: boolean;
  profileCopy: StaffPageCopy["profile"];
};

export function InterpreterWorkloadSection({
  weeklyCapacityHours,
  onWeeklyCapacityHoursChange,
  operations,
  operationsLoading,
  profileCopy,
}: InterpreterWorkloadSectionProps) {
  const { reportApprovalLabel } = useAppointmentLabels();
  const { lang } = useLang();

  return (
    <Section icon={ChartNoAxesCombined} title={profileCopy.performanceWorkload}>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <Field label={profileCopy.weeklyCapacityHours}>
          <Input
            type="number"
            className={interpreterInputClass}
            value={weeklyCapacityHours}
            onChange={(event) => onWeeklyCapacityHoursChange(event.target.value)}
          />
        </Field>
        <Metric
          label={profileCopy.bookedThisWeek}
          value={displayNumber(
            operations?.summary.booked_hours_week,
            profileCopy.hoursSuffix,
          )}
        />
        <Metric
          label={profileCopy.capacity}
          value={displayNumber(
            operations?.summary.capacity_hours_week,
            profileCopy.hoursSuffix,
          )}
        />
        <Metric
          label={profileCopy.utilization}
          value={displayNumber(operations?.summary.utilization_percent, "%")}
        />
        <Metric
          label={profileCopy.averageScore}
          value={
            operations?.summary.average_feedback_score == null
              ? "—"
              : `${displayNumber(operations.summary.average_feedback_score)}/5`
          }
        />
        <Metric
          label={profileCopy.feedback}
          value={displayNumber(operations?.summary.feedback_count)}
        />
        <Metric
          label={profileCopy.next30Days}
          value={displayNumber(operations?.summary.appointments_next_30_days)}
        />
        <Metric
          label={profileCopy.activeTasks}
          value={displayNumber(operations?.summary.active_tasks)}
        />
        <Metric
          label={profileCopy.overdueTasks}
          value={displayNumber(operations?.summary.overdue_tasks)}
        />
      </div>

      {operationsLoading ? (
        <div className="rounded-lg border border-border bg-background px-4 py-3 text-sm text-muted-foreground">
          {profileCopy.loadingWorkload}
        </div>
      ) : operations ? (
        <div className="grid gap-3 xl:grid-cols-2">
          <OperationsList
            icon={UsersRound}
            title={profileCopy.assignedPatients}
            items={operations.patients}
            empty={profileCopy.noAssignedPatients}
            renderItem={(item) => (
              <div>
                <span className="font-medium">
                  {displayValue(item.patient_code)} · {displayValue(item.patient_name)}
                </span>
                <span className="mt-1 block text-muted-foreground">
                  {formatCount(
                    lang === "de" ? "de" : "ru",
                    Number(item.appointment_count) || 0,
                    WORKLOAD_APPOINTMENT_WORDS,
                  )}{" "}
                  · {profileCopy.next} {compactDate(item.next_appointment_date)}
                </span>
              </div>
            )}
          />
          <OperationsList
            icon={CalendarClock}
            title={profileCopy.upcomingAppointments}
            items={operations.upcoming_appointments}
            empty={profileCopy.noUpcomingAppointments}
            renderItem={(item) => (
              <div>
                <span className="font-medium">
                  {compactDate(item.date)} · {displayValue(item.time_start)}-
                  {typeof item.end_date === "string" &&
                  typeof item.date === "string" &&
                  item.end_date > item.date
                    ? `${compactDate(item.end_date)} `
                    : ""}
                  {displayValue(item.time_end)}
                </span>
                <span className="mt-1 block text-muted-foreground">
                  {displayValue(item.patient_code)} · {displayValue(item.title)}
                </span>
              </div>
            )}
          />
          <OperationsList
            icon={ListChecks}
            title={profileCopy.activeTasks}
            items={operations.active_tasks}
            empty={profileCopy.noActiveTasks}
            renderItem={(item) => (
              <div>
                <span className="font-medium">
                  {taskPriorityLabel(item.priority, lang)} · {displayValue(item.title)}
                </span>
                <span className="mt-1 block text-muted-foreground">
                  {profileCopy.due} {compactDate(item.due_date)} ·{" "}
                  {displayValue(item.order_number)}
                </span>
              </div>
            )}
          />
          <OperationsList
            icon={Files}
            title={profileCopy.recentReports}
            items={operations.recent_reports}
            empty={profileCopy.noReports}
            renderItem={(item) => (
              <div>
                <span className="font-medium">
                  {displayNumber(item.hours, profileCopy.hoursSuffix)} ·{" "}
                  {reportApprovalLabel(String(item.approval_status ?? ""))}
                </span>
                <span className="mt-1 block text-muted-foreground">
                  {compactDate(item.appointment_date)} ·{" "}
                  {displayValue(item.patient_code)}
                  {item.billing_status
                    ? ` · ${profileCopy.billing}: ${billingLineStatusLabel(item.billing_status, lang).toLowerCase()}`
                    : null}
                </span>
              </div>
            )}
          />
          <OperationsList
            icon={ReceiptText}
            title={profileCopy.billingLines}
            items={operations.billing_lines}
            empty={profileCopy.noBillingLines}
            renderItem={(item) => (
              <div>
                <span className="font-medium">
                  {displayValue(item.order_number)} ·{" "}
                  {billingLineStatusLabel(item.status, lang)}
                </span>
                <span className="mt-1 block text-muted-foreground">
                  {displayValue(item.description)}
                  {item.unit_price == null
                    ? null
                    : ` · ${displayNumber(item.unit_price)} ${displayValue(item.currency)}`}
                </span>
              </div>
            )}
          />
        </div>
      ) : null}
    </Section>
  );
}
