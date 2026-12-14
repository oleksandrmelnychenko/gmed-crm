import { BarChart3, HeartPulse, MessageSquare, Star } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  checkboxClass,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  tokens,
} from "@/components/ui-shell";
import type { Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  feedbackScoreValue,
  npsOptions,
  scoreOptions,
} from "../model/feedback-model";
import {
  FEEDBACK_SCALE_IDS,
  SCORE_NOT_RATED,
  type SetFeedbackForm,
} from "../model/feedback-workspace";
import type { FeedbackFormState } from "../model/types";
import { Field, titleWithDot } from "./feedback-primitives";

const selectClassName = shellSelectClassName;
const textareaClassName = shellTextareaClass;

function scoreField(
  label: string,
  value: string,
  onChange: (value: string) => void,
  options: string[],
  notRatedLabel: string,
) {
  return (
    <Field label={label}>
      <NativeComboboxSelect
        value={value || SCORE_NOT_RATED}
        onChange={(event) =>
          onChange(
            !event.target.value || event.target.value === SCORE_NOT_RATED
              ? ""
              : event.target.value,
          )
        }
        className={selectClassName}
      >
        <option value={SCORE_NOT_RATED}>{notRatedLabel}</option>
        {options.map((option) => (
          <option key={option} value={option}>
            {option}
          </option>
        ))}
      </NativeComboboxSelect>
    </Field>
  );
}

export function ScoreGrid({
  t,
  form,
  setForm,
}: {
  t: Translations;
  form: FeedbackFormState;
  setForm: SetFeedbackForm;
}) {
  const notRated = t.feedback_not_rated;
  const required = (label: string) => `${label} *`;
  return (
    <div className="grid gap-3 md:grid-cols-2">
      {scoreField(
        required(t.feedback_overall),
        form.overallScore,
        (value) => setForm((current) => ({ ...current, overallScore: value })),
        scoreOptions,
        notRated,
      )}
      {scoreField(
        required(`${t.uiText.feedback_nps_label} 0-10`),
        form.npsScore,
        (value) => setForm((current) => ({ ...current, npsScore: value })),
        npsOptions,
        notRated,
      )}
      {scoreField(
        t.feedback_patient_manager,
        form.patientManagerScore,
        (value) => setForm((current) => ({ ...current, patientManagerScore: value })),
        scoreOptions,
        notRated,
      )}
      {scoreField(
        t.feedback_interpreter,
        form.interpreterScore,
        (value) => setForm((current) => ({ ...current, interpreterScore: value })),
        scoreOptions,
        notRated,
      )}
      {scoreField(
        t.feedback_concierge,
        form.conciergeScore,
        (value) => setForm((current) => ({ ...current, conciergeScore: value })),
        scoreOptions,
        notRated,
      )}
      {scoreField(
        t.feedback_treatment_quality,
        form.treatmentScore,
        (value) => setForm((current) => ({ ...current, treatmentScore: value })),
        scoreOptions,
        notRated,
      )}
      {scoreField(
        t.feedback_doctors,
        form.doctorScore,
        (value) => setForm((current) => ({ ...current, doctorScore: value })),
        scoreOptions,
        notRated,
      )}
      {scoreField(
        t.feedback_organization,
        form.organizationScore,
        (value) => setForm((current) => ({ ...current, organizationScore: value })),
        scoreOptions,
        notRated,
      )}
      {scoreField(
        t.feedback_service_quality,
        form.serviceScore,
        (value) => setForm((current) => ({ ...current, serviceScore: value })),
        scoreOptions,
        notRated,
      )}
      {scoreField(
        t.feedback_infrastructure_ambience,
        form.infrastructureScore,
        (value) => setForm((current) => ({ ...current, infrastructureScore: value })),
        scoreOptions,
        notRated,
      )}
      {scoreField(
        t.feedback_price_value,
        form.priceValueScore,
        (value) => setForm((current) => ({ ...current, priceValueScore: value })),
        scoreOptions,
        notRated,
      )}
      <Field label={t.feedback_treatment_success}>
        <NativeComboboxSelect
          value={form.treatmentSuccess || SCORE_NOT_RATED}
          onChange={(event) =>
            setForm((current) => ({
              ...current,
              treatmentSuccess:
                !event.target.value || event.target.value === SCORE_NOT_RATED
                  ? ""
                  : event.target.value,
            }))
          }
          className={selectClassName}
        >
          <option value={SCORE_NOT_RATED}>{notRated}</option>
          <option value="yes">{t.feedback_treatment_success_yes}</option>
          <option value="partial">{t.feedback_treatment_success_partial}</option>
          <option value="no">{t.feedback_treatment_success_no}</option>
        </NativeComboboxSelect>
      </Field>
      <label className={cn("flex items-center gap-3 rounded-lg px-3 py-2", tokens.surface.mutedCard)}>
        <input
          type="checkbox"
          checked={form.complicationReported}
          onChange={(event) =>
            setForm((current) => ({ ...current, complicationReported: event.target.checked }))
          }
          className={checkboxClass}
        />
        <span className="text-sm text-muted-foreground">{t.feedback_complication_after_visit}</span>
      </label>
    </div>
  );
}

export function PatientRatingScale({
  label,
  value,
  options,
  onChange,
  notChosenLabel,
  requiredLabel,
  prominent = false,
  id,
  missing = false,
}: {
  label: string;
  value: string;
  options: string[];
  onChange: (value: string) => void;
  notChosenLabel: string;
  requiredLabel?: string;
  prominent?: boolean;
  id?: string;
  missing?: boolean;
}) {
  const isNpsScale = options.length > 5;

  return (
    <div
      id={id}
      role="group"
      aria-label={label}
      data-cabinet-invalid={missing ? "true" : undefined}
      className={cn(
        "portal-rating-scale min-w-0 py-2",
        !prominent && "pointer-coarse:sm:grid-cols-[minmax(0,1fr)_minmax(15.5rem,auto)]!",
      )}
    >
      <div className="mb-2 flex flex-wrap items-start justify-between gap-x-2 gap-y-1">
        <span
          className={cn(
            "min-w-0 text-sm text-foreground",
            prominent ? "font-semibold" : "font-medium",
          )}
        >
          {prominent ? titleWithDot(label, isNpsScale ? BarChart3 : Star) : label}
          {requiredLabel ? (
            <span className="text-destructive" title={requiredLabel} aria-label={requiredLabel}>
              {" "}
              *
            </span>
          ) : null}
        </span>
        <span
          className={cn(
            "shrink-0 text-right text-sm tabular-nums",
            value
              ? "font-semibold text-foreground"
              : missing
                ? "font-medium text-destructive"
                : "text-muted-foreground",
          )}
        >
          {value || (missing && requiredLabel ? requiredLabel : notChosenLabel)}
        </span>
      </div>
      <div
        className={cn(
          "grid gap-1.5",
          isNpsScale ? "grid-cols-4 min-[400px]:grid-cols-6 md:grid-cols-11" : "grid-cols-5",
        )}
      >
        {options.map((option) => {
          const selected = option === value;
          return (
            <button
              key={option}
              type="button"
              aria-pressed={selected}
              aria-label={`${label}: ${option}`}
              className={cn(
                "flex min-h-11 min-w-0 items-center justify-center rounded-lg border text-sm font-semibold transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 sm:h-9 sm:min-h-0 pointer-coarse:h-auto pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0",
                selected
                  ? "border-primary bg-primary text-primary-foreground"
                  : "border-border bg-card text-foreground hover:border-ring hover:bg-muted",
              )}
              onClick={() => onChange(selected ? "" : option)}
            >
              {option}
            </button>
          );
        })}
      </div>
    </div>
  );
}

export function PatientScoreGrid({
  t,
  form,
  setForm,
  withInterpreter,
  requiredAsked = false,
}: {
  t: Translations;
  form: FeedbackFormState;
  setForm: SetFeedbackForm;
  withInterpreter: boolean;
  requiredAsked?: boolean;
}) {
  const notChosen = t.uiText.feedback_score_not_chosen;
  const requiredLabel = t.uiText.feedback_required_scale;
  const detailedScores = (
    [
      [t.feedback_patient_manager, "patientManagerScore"],
      [t.feedback_interpreter, "interpreterScore"],
      [t.feedback_concierge, "conciergeScore"],
      [t.feedback_treatment_quality, "treatmentScore"],
      [t.feedback_doctors, "doctorScore"],
      [t.feedback_organization, "organizationScore"],
      [t.feedback_service_quality, "serviceScore"],
      [t.feedback_infrastructure_ambience, "infrastructureScore"],
      [t.feedback_price_value, "priceValueScore"],
    ] as const
  ).filter(([, field]) => withInterpreter || field !== "interpreterScore");

  return (
    <div className="space-y-3">
      <div className="grid gap-x-5 gap-y-2 rounded-xl border border-border/70 bg-card p-3 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.8fr)]">
        <PatientRatingScale
          prominent
          id={FEEDBACK_SCALE_IDS.overall}
          missing={requiredAsked && feedbackScoreValue(form.overallScore) === null}
          label={t.feedback_overall}
          value={form.overallScore}
          options={scoreOptions}
          notChosenLabel={notChosen}
          requiredLabel={requiredLabel}
          onChange={(value) => setForm((current) => ({ ...current, overallScore: value }))}
        />
        <PatientRatingScale
          prominent
          id={FEEDBACK_SCALE_IDS.nps}
          missing={requiredAsked && feedbackScoreValue(form.npsScore) === null}
          label={`${t.uiText.feedback_nps_label} 0–10`}
          value={form.npsScore}
          options={npsOptions}
          notChosenLabel={notChosen}
          requiredLabel={requiredLabel}
          onChange={(value) => setForm((current) => ({ ...current, npsScore: value }))}
        />
      </div>

      <section className="portal-detailed-ratings rounded-xl border border-border/70 bg-card p-3">
        <h3 className="mb-1 text-sm font-semibold text-foreground">
          {titleWithDot(t.feedback_scores, Star)}
        </h3>
        <p className="mb-3 text-xs text-muted-foreground">{t.uiText.feedback_optional_scores_hint}</p>
        <div className="grid gap-3 xl:grid-cols-2">
          {detailedScores.map(([label, field]) => (
            <PatientRatingScale
              key={field}
              label={label}
              value={form[field]}
              options={scoreOptions}
              notChosenLabel={notChosen}
              onChange={(value) => setForm((current) => ({ ...current, [field]: value }))}
            />
          ))}
        </div>
      </section>

      <section className="rounded-xl border border-border/70 bg-card p-3">
        <h3 className="text-sm font-semibold text-foreground">
          {titleWithDot(t.feedback_treatment_success, HeartPulse)}
        </h3>
        <div className="mt-3 grid gap-2 sm:grid-cols-3">
          {(
            [
              ["yes", t.feedback_treatment_success_yes],
              ["partial", t.feedback_treatment_success_partial],
              ["no", t.feedback_treatment_success_no],
            ] as const
          ).map(([option, label]) => (
            <button
              key={option}
              type="button"
              aria-pressed={form.treatmentSuccess === option}
              className={cn(
                "min-h-11 rounded-lg border px-3 py-2 text-sm font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 sm:min-h-10 pointer-coarse:min-h-11",
                form.treatmentSuccess === option
                  ? "border-primary bg-primary text-primary-foreground"
                  : "border-border bg-card text-foreground hover:border-ring hover:bg-muted",
              )}
              onClick={() =>
                setForm((current) => ({
                  ...current,
                  treatmentSuccess: current.treatmentSuccess === option ? "" : option,
                }))
              }
            >
              {label}
            </button>
          ))}
        </div>
        <label className="mt-2 flex min-h-11 cursor-pointer items-center gap-2.5 rounded-lg py-1.5 sm:min-h-0 pointer-coarse:min-h-11">
          <input
            type="checkbox"
            checked={form.complicationReported}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                complicationReported: event.target.checked,
              }))
            }
            className={checkboxClass}
          />
          <span className="text-sm text-foreground">{t.feedback_complication_after_visit}</span>
        </label>
      </section>
    </div>
  );
}

export function FeedbackFormNotes({
  t,
  form,
  setForm,
  includeInternal,
}: {
  t: Translations;
  form: FeedbackFormState;
  setForm: SetFeedbackForm;
  includeInternal?: boolean;
}) {
  return (
    <>
      <Field
        label={includeInternal ? t.feedback_comment : titleWithDot(t.feedback_comment, MessageSquare)}
      >
        <textarea
          value={form.comments}
          onChange={(event) => setForm((current) => ({ ...current, comments: event.target.value }))}
          className={cn(
            textareaClassName,
            !includeInternal && "min-h-24 text-base md:text-sm pointer-coarse:text-base",
          )}
          placeholder={t.feedback_comment_placeholder}
        />
      </Field>
      <Field label={t.feedback_improvement_notes}>
        <textarea
          value={form.improvementNotes}
          onChange={(event) =>
            setForm((current) => ({ ...current, improvementNotes: event.target.value }))
          }
          className={cn(
            textareaClassName,
            !includeInternal && "min-h-24 text-base md:text-sm pointer-coarse:text-base",
          )}
          placeholder={t.feedback_improvement_notes_placeholder}
        />
      </Field>
      {includeInternal ? (
        <Field label={t.feedback_internal_note}>
          <textarea
            value={form.internalNote}
            onChange={(event) =>
              setForm((current) => ({ ...current, internalNote: event.target.value }))
            }
            className={textareaClassName}
            placeholder={t.feedback_internal_note_placeholder}
          />
        </Field>
      ) : null}
    </>
  );
}
