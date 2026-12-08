import { useCallback, useEffect, useState, type FormEvent } from "react";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  ChevronDown,
  ShieldAlert,
} from "lucide-react";

import { StatusChip } from "@/components/ui/status-chip";
import { ComplianceSection } from "@/pages/admin/ui/compliance-section";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Banner, Field, selectClass, textareaClass } from "@/components/ui-shell";
import { berlinLocalInputToIso, formatAppDateTime } from "@/lib/app-time-zone";
import { useLang, type Translations } from "@/lib/i18n";
import {
  fetchSecurityIncidents,
  reportSecurityIncident,
  updateSecurityIncident,
  type SecurityIncident,
} from "@/pages/admin/data/admin-api";

const CATEGORIES = ["confidentiality", "integrity", "availability"] as const;
const SEVERITIES = ["low", "medium", "high", "critical"] as const;
const STATUSES = ["open", "contained", "resolved", "closed"] as const;
const RISKS = ["pending", "no_risk", "risk", "high_risk"] as const;

function dateTime(value: string | null) {
  // Stored as UTC instants; the register reads in German time, DD.MM.YYYY HH:mm.
  return value ? formatAppDateTime(value) || value : "—";
}

/** Catalog values are lower case for inline use; chips and options start upper case. */
function sentence(text: string) {
  return text ? text.charAt(0).toLocaleUpperCase() + text.slice(1) : text;
}

/**
 * The server refusals of the register in the UI language (screens QA
 * 2026-11-12, E F14: closing without a reason showed English text).
 */
export function incidentErrorText(cause: unknown, t: Translations): string {
  const message = cause instanceof Error ? cause.message : String(cause);
  if (message.startsWith("Record the authority notification")) return t.incident_error_authority_required;
  if (message.startsWith("A high-risk breach needs")) return t.incident_error_subjects_required;
  if (message.startsWith("Reopening a closed incident")) return t.incident_error_reopen_reason;
  if (message === "text too long") return t.incident_error_text_too_long;
  if (message === "Incident not found") return t.incident_error_not_found;
  return message;
}

function hoursLeft(deadline: string) {
  return Math.round((new Date(deadline).getTime() - Date.now()) / 3_600_000);
}

/**
 * Art. 33 DSGVO register. Staff report here; CEO and IT admin assess the risk
 * and record either the report to the authority or why none was needed.
 */
export function IncidentRegisterSection({
  canManage,
  canView = false,
}: {
  canManage: boolean;
  /** Reads the register without deciding (CEO Assistant, QA 2026-10-12 B3-11). */
  canView?: boolean;
}) {
  const showsRegister = canManage || canView;
  const { t } = useLang();
  const l = useCallback((key: string) => t.uiText[key] ?? key, [t]);

  const [incidents, setIncidents] = useState<SecurityIncident[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [openId, setOpenId] = useState<string | null>(null);
  const [form, setForm] = useState({
    title: "",
    description: "",
    category: "confidentiality",
    severity: "medium",
    affected: "",
    awareAt: "",
  });
  const [decision, setDecision] = useState({
    status: "",
    risk: "",
    authorityReference: "",
    noNotificationReason: "",
    subjectsReason: "",
    reopenReason: "",
    measures: "",
  });

  const load = useCallback(async () => {
    if (!showsRegister) return;
    try {
      setIncidents(await fetchSecurityIncidents());
    } catch (cause) {
      setError(incidentErrorText(cause, t));
    }
  }, [showsRegister]);

  useEffect(() => {
    void load();
  }, [load]);

  const submitReport = async (event: FormEvent) => {
    event.preventDefault();
    if (form.title.trim() === "" || form.description.trim().length < 10) {
      setError(l("incidents_error_required"));
      return;
    }
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const created = await reportSecurityIncident({
        title: form.title.trim(),
        description: form.description.trim(),
        category: form.category,
        severity: form.severity,
        affected_subjects_count: form.affected === "" ? undefined : Number(form.affected),
        // The 72-hour clock runs from when staff became aware (Art. 33 DSGVO),
        // which can be earlier than the report; empty means "now".
        became_aware_at: berlinLocalInputToIso(form.awareAt) ?? undefined,
      });
      setNotice(`${l("incidents_reported")}: ${created.reference}`);
      setForm({ title: "", description: "", category: "confidentiality", severity: "medium", affected: "", awareAt: "" });
      await load();
    } catch (cause) {
      setError(incidentErrorText(cause, t));
    } finally {
      setBusy(false);
    }
  };

  const openIncident = (incident: SecurityIncident) => {
    setOpenId(openId === incident.id ? null : incident.id);
    setDecision({
      status: incident.status,
      risk: incident.risk_assessment,
      authorityReference: incident.authority_reference ?? "",
      noNotificationReason: incident.no_notification_reason ?? "",
      subjectsReason: incident.subjects_no_notification_reason ?? "",
      reopenReason: "",
      measures: incident.measures_taken ?? "",
    });
  };

  const saveDecision = async (incident: SecurityIncident, extra: Record<string, unknown> = {}) => {
    setBusy(true);
    setError("");
    try {
      await updateSecurityIncident(incident.id, {
        status: decision.status,
        risk_assessment: decision.risk,
        authority_reference: decision.authorityReference,
        no_notification_reason: decision.noNotificationReason,
        subjects_no_notification_reason: decision.subjectsReason,
        measures_taken: decision.measures,
        // Only sent when a closed case is moved back to an open status.
        reopen_reason:
          incident.status === "closed" && decision.status !== "closed"
            ? decision.reopenReason.trim()
            : undefined,
        ...extra,
      });
      await load();
    } catch (cause) {
      setError(incidentErrorText(cause, t));
    } finally {
      setBusy(false);
    }
  };

  return (
    <ComplianceSection icon={ShieldAlert} title={l("incidents_title")}>
      <p className="text-xs text-muted-foreground">{l("incidents_intro")}</p>
      {error ? <Banner tone="error">{error}</Banner> : null}
      {notice ? <p className="text-sm text-emerald-700">{notice}</p> : null}

      <form className="grid grid-cols-1 gap-3 rounded-xl border border-border/70 bg-muted/20 p-3 md:grid-cols-2" onSubmit={submitReport} data-testid="incident-report-form">
        <Field label={l("incidents_field_title")} htmlFor="incident-title" required>
          <Input
            id="incident-title"
            className="h-9 rounded-lg bg-field"
            maxLength={200}
            value={form.title}
            onChange={(event) => setForm({ ...form, title: event.target.value })}
          />
        </Field>
        <Field label={l("incidents_field_affected")} htmlFor="incident-affected">
          <Input
            id="incident-affected"
            type="number"
            min={0}
            className="h-9 rounded-lg bg-field"
            value={form.affected}
            onChange={(event) => setForm({ ...form, affected: event.target.value })}
          />
        </Field>
        <Field label={l("incidents_field_aware_at")} htmlFor="incident-aware-at">
          <Input
            id="incident-aware-at"
            type="datetime-local"
            className="h-9 rounded-lg bg-field"
            value={form.awareAt}
            onChange={(event) => setForm({ ...form, awareAt: event.target.value })}
          />
        </Field>
        <Field label={l("incidents_field_category")} htmlFor="incident-category">
          <NativeComboboxSelect
            id="incident-category"
            className={selectClass}
            value={form.category}
            onChange={(event) => setForm({ ...form, category: event.target.value })}
          >
            {CATEGORIES.map((value) => (
              <option key={value} value={value}>
                {sentence(l(`incidents_category_${value}`))}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field label={l("incidents_field_severity")} htmlFor="incident-severity">
          <NativeComboboxSelect
            id="incident-severity"
            className={selectClass}
            value={form.severity}
            onChange={(event) => setForm({ ...form, severity: event.target.value })}
          >
            {SEVERITIES.map((value) => (
              <option key={value} value={value}>
                {sentence(l(`incidents_severity_${value}`))}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field label={l("incidents_field_description")} htmlFor="incident-description" className="md:col-span-2" required>
          <textarea
            id="incident-description"
            className={textareaClass}
            maxLength={8000}
            value={form.description}
            onChange={(event) => setForm({ ...form, description: event.target.value })}
          />
        </Field>
        <div className="md:col-span-2">
          <Button
            type="submit"
            className="h-8 rounded-lg px-3 text-xs"
            disabled={busy}
          >
            {l("incidents_report")}
          </Button>
        </div>
      </form>

      {showsRegister ? (
        <div className="space-y-2" data-testid="incident-register">
          {incidents.length === 0 ? (
            <p className="text-sm text-muted-foreground">{l("incidents_empty")}</p>
          ) : null}
          {incidents.map((incident) => {
            const left = hoursLeft(incident.authority_deadline);
            return (
              <div key={incident.id} className="rounded-xl border border-border/70 bg-muted/10 p-3">
                <button
                  type="button"
                  className="flex w-full flex-wrap items-center gap-2 rounded-lg text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  aria-expanded={openId === incident.id}
                  onClick={() => openIncident(incident)}
                >
                  <span className="font-mono text-xs text-muted-foreground">{incident.reference}</span>
                  <span className="text-sm font-medium">{incident.title}</span>
                  <StatusChip tone={incident.status === "resolved" || incident.status === "closed" ? "success" : "warning"}>{sentence(l(`incidents_status_${incident.status}`))}</StatusChip>
                  <StatusChip tone={incident.severity === "critical" || incident.severity === "high" ? "error" : "neutral"}>{sentence(l(`incidents_severity_${incident.severity}`))}</StatusChip>
                  {incident.authority_notified_late ? (
                    <StatusChip tone="error">{l("incidents_notified_late")}</StatusChip>
                  ) : null}
                  {incident.reopened_at ? (
                    <StatusChip tone="warning">{l("incidents_reopened")}</StatusChip>
                  ) : null}
                  {incident.notification_decision_documented ? (
                    <StatusChip tone="success">{l("incidents_decision_documented")}</StatusChip>
                  ) : incident.authority_deadline_missed ? (
                    <StatusChip tone="error">{l("incidents_deadline_missed")}</StatusChip>
                  ) : (
                    <StatusChip tone="warning">
                      {l("incidents_deadline_left")}: {left} {l("incidents_hours_unit")}
                    </StatusChip>
                  )}
                  <ChevronDown className={`ml-auto size-4 shrink-0 text-muted-foreground transition-transform ${openId === incident.id ? "rotate-180" : ""}`} />
                </button>

                {openId === incident.id ? (
                  <div className="mt-3 space-y-3">
                    <p className="whitespace-pre-line text-sm">{incident.description}</p>
                    <p className="text-xs text-muted-foreground">
                      {l("incidents_aware_at")}: {dateTime(incident.became_aware_at)} · {l("incidents_deadline")}:{" "}
                      {dateTime(incident.authority_deadline)} · {l("incidents_reported_by")}: {incident.reported_by_name}
                      {incident.authority_notified_at
                        ? ` · ${l("incidents_authority_notified")}: ${dateTime(incident.authority_notified_at)}`
                        : ""}
                      {incident.subjects_notified_at
                        ? ` · ${l("incidents_subjects_notified")}: ${dateTime(incident.subjects_notified_at)}`
                        : ""}
                    </p>
                    {!canManage ? (
                      // Read-only: the recorded decision, no form (QA B3-11).
                      <p className="text-xs text-muted-foreground" data-testid="incident-read-only-decision">
                        {l("incidents_field_risk")}: {sentence(l(`incidents_risk_${incident.risk_assessment}`))}
                        {incident.authority_reference
                          ? ` · ${l("incidents_field_authority_reference")}: ${incident.authority_reference}`
                          : ""}
                        {incident.no_notification_reason
                          ? ` · ${l("incidents_field_no_notification_reason")}: ${incident.no_notification_reason}`
                          : ""}
                        {incident.measures_taken
                          ? ` · ${l("incidents_field_measures")}: ${incident.measures_taken}`
                          : ""}
                      </p>
                    ) : null}
                    {canManage ? (<>
                    <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                      <Field label={l("incidents_field_status")} htmlFor={`incident-status-${incident.id}`}>
                        <NativeComboboxSelect
                          id={`incident-status-${incident.id}`}
                          className={selectClass}
                          value={decision.status}
                          onChange={(event) => setDecision({ ...decision, status: event.target.value })}
                        >
                          {STATUSES.map((value) => (
                            <option key={value} value={value}>
                              {sentence(l(`incidents_status_${value}`))}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                      <Field label={l("incidents_field_risk")} htmlFor={`incident-risk-${incident.id}`}>
                        <NativeComboboxSelect
                          id={`incident-risk-${incident.id}`}
                          className={selectClass}
                          value={decision.risk}
                          onChange={(event) => setDecision({ ...decision, risk: event.target.value })}
                        >
                          {RISKS.map((value) => (
                            <option key={value} value={value}>
                              {sentence(l(`incidents_risk_${value}`))}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                      <Field label={l("incidents_field_authority_reference")} htmlFor={`incident-ref-${incident.id}`}>
                        <Input
                          id={`incident-ref-${incident.id}`}
                          className="h-9 rounded-lg bg-field"
                          value={decision.authorityReference}
                          onChange={(event) => setDecision({ ...decision, authorityReference: event.target.value })}
                        />
                      </Field>
                      <Field label={l("incidents_field_no_notification_reason")} htmlFor={`incident-reason-${incident.id}`}>
                        <Input
                          id={`incident-reason-${incident.id}`}
                          className="h-9 rounded-lg bg-field"
                          value={decision.noNotificationReason}
                          onChange={(event) => setDecision({ ...decision, noNotificationReason: event.target.value })}
                        />
                      </Field>
                      {decision.risk === "high_risk" ? (
                        <Field
                          label={l("incidents_field_subjects_no_notification_reason")}
                          htmlFor={`incident-subjects-reason-${incident.id}`}
                          className="md:col-span-2"
                        >
                          <Input
                            id={`incident-subjects-reason-${incident.id}`}
                            className="h-9 rounded-lg bg-field"
                            value={decision.subjectsReason}
                            onChange={(event) => setDecision({ ...decision, subjectsReason: event.target.value })}
                          />
                        </Field>
                      ) : null}
                      {decision.risk === "high_risk" &&
                      decision.status === "closed" &&
                      !incident.subjects_notified_at &&
                      decision.subjectsReason.trim() === "" ? (
                        <p className="text-xs text-red-700 md:col-span-2">{l("incidents_subjects_required")}</p>
                      ) : null}
                      {incident.status === "closed" && decision.status !== "closed" ? (
                        <Field
                          label={l("incidents_field_reopen_reason")}
                          htmlFor={`incident-reopen-${incident.id}`}
                          className="md:col-span-2"
                          required
                        >
                          <Input
                            id={`incident-reopen-${incident.id}`}
                            className="h-9 rounded-lg bg-field"
                            value={decision.reopenReason}
                            onChange={(event) => setDecision({ ...decision, reopenReason: event.target.value })}
                          />
                        </Field>
                      ) : null}
                      {incident.reopen_reason ? (
                        <p className="text-xs text-muted-foreground md:col-span-2">
                          {l("incidents_reopened")}: {dateTime(incident.reopened_at ?? null)} · {incident.reopen_reason}
                        </p>
                      ) : null}
                      <Field label={l("incidents_field_measures")} htmlFor={`incident-measures-${incident.id}`} className="md:col-span-2">
                        <textarea
                          id={`incident-measures-${incident.id}`}
                          className={textareaClass}
                          value={decision.measures}
                          onChange={(event) => setDecision({ ...decision, measures: event.target.value })}
                        />
                      </Field>
                    </div>
                    <div className="flex flex-wrap gap-2">
                      <Button
                        type="button"
                        className="h-8 rounded-lg text-xs"
                        disabled={
                          busy ||
                          (incident.status === "closed" &&
                            decision.status !== "closed" &&
                            decision.reopenReason.trim().length < 10)
                        }
                        onClick={() => void saveDecision(incident)}
                      >
                        {l("incidents_save")}
                      </Button>
                      {!incident.authority_notified_at ? (
                        <Button
                          type="button"
                          variant="outline"
                          className="h-8 rounded-lg text-xs"
                          disabled={busy}
                          onClick={() => void saveDecision(incident, { authority_notified_at: new Date().toISOString() })}
                        >
                          {l("incidents_mark_authority_notified")}
                        </Button>
                      ) : null}
                      {!incident.subjects_notified_at ? (
                        <Button
                          type="button"
                          variant="outline"
                          className="h-8 rounded-lg text-xs"
                          disabled={busy}
                          onClick={() => void saveDecision(incident, { subjects_notified_at: new Date().toISOString() })}
                        >
                          {l("incidents_mark_subjects_notified")}
                        </Button>
                      ) : null}
                    </div>
                    </>) : null}
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      ) : null}
    </ComplianceSection>
  );
}
