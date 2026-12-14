import { Banner } from "@/components/ui-shell";
import { formatAppDate } from "@/lib/app-time-zone";
import { uiText, type Lang } from "@/lib/i18n";

import type { DeactivationReport } from "../../model/users-model";

export function DeactivationReportBanner({
  report,
  lang,
}: {
  report: DeactivationReport;
  lang: Lang;
}) {
  return (
    <Banner tone="warning">
      <div className="space-y-1 text-sm" data-testid="user-deactivation-report">
        <p>
          {report.name}:{" "}
          {uiText("users_deactivated_summary", lang, {
            count: report.result.revoked_patient_assignments,
          })}
        </p>
        {report.result.open_tasks.length > 0 || report.result.owned_appointments.length > 0 ? (
          <>
            <p>{uiText("users_deactivated_open_work", lang)}</p>
            {report.result.open_tasks.length > 0 ? (
              <div>
                <p className="font-medium">
                  {uiText("users_deactivated_open_tasks", lang)} ({report.result.open_tasks.length})
                </p>
                <ul className="list-disc pl-5">
                  {report.result.open_tasks.map((task) => (
                    <li key={task.id}>
                      {task.title}
                      {task.due_date ? ` · ${formatAppDate(task.due_date)}` : ""}
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
            {report.result.owned_appointments.length > 0 ? (
              <div>
                <p className="font-medium">
                  {uiText("users_deactivated_owned_appointments", lang)} (
                  {report.result.owned_appointments.length})
                </p>
                <ul className="list-disc pl-5">
                  {report.result.owned_appointments.map((appointment) => (
                    <li key={appointment.id}>
                      {formatAppDate(appointment.date)}
                      {appointment.time_start ? ` ${appointment.time_start}` : ""} ·{" "}
                      {appointment.title}
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
          </>
        ) : null}
      </div>
    </Banner>
  );
}
