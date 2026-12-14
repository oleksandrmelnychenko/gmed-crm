import type { Dispatch, FormEvent, SetStateAction } from "react";
import {
  CalendarDays,
  ClipboardPen,
  ListChecks,
  MessagesSquare,
  Star,
} from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Section as FormSection,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  tokens,
} from "@/components/ui-shell";
import type { Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { PortalFeedbackItem } from "@/pages/patients/model/portal-shared";

import { feedbackReviewNeedsEdit, patientLabel } from "../model/feedback-model";
import {
  feedbackReviewStatusLabel,
  useFeedbackLanguageHelpers,
  type SetFeedbackForm,
} from "../model/feedback-workspace";
import type {
  FeedbackFormState,
  PatientAppointmentOption,
  PatientOption,
} from "../model/types";
import { FeedbackFormNotes, ScoreGrid } from "./feedback-forms";
import { Banner, FeedbackCard, Field, titleWithDot } from "./feedback-primitives";

const selectClassName = shellSelectClassName;
const textareaClassName = shellTextareaClass;

export function StaffFeedbackCaptureSheet({
  open,
  onOpenChange,
  onSubmit,
  submitting,
  selectedPatientId,
  setSelectedPatientId,
  capturePatientError,
  error,
  patients,
  rateableAppointments,
  form,
  setForm,
  t,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
  submitting: boolean;
  selectedPatientId: string;
  setSelectedPatientId: Dispatch<SetStateAction<string>>;
  capturePatientError: string;
  error: string;
  patients: PatientOption[];
  rateableAppointments: PatientAppointmentOption[];
  form: FeedbackFormState;
  setForm: SetFeedbackForm;
  t: Translations;
}) {
  const { appointmentOptionLabel } = useFeedbackLanguageHelpers();

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-3xl">
        <form className="flex h-full flex-col" onSubmit={(event) => void onSubmit(event)}>
          <AdminSheetScaffold
            icon={ClipboardPen}
            title={t.feedback_capture_button}
            description={t.feedback_capture_description}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.feedback_capture_button}
                submittingLabel={t.common_loading}
                submitting={submitting}
                onCancel={() => onOpenChange(false)}
              />
            }
          >
            <div className="space-y-3">
              <FormSection icon={CalendarDays} title={`${t.feedback_patient} / ${t.feedback_visit}`}>
                <div className="grid gap-3 md:grid-cols-2">
                  <Field label={t.feedback_patient}>
                    <NativeComboboxSelect
                      value={selectedPatientId || "__empty__"}
                      onChange={(event) =>
                        setSelectedPatientId(
                          event.target.value === "__empty__" || !event.target.value
                            ? ""
                            : event.target.value,
                        )
                      }
                      aria-invalid={Boolean(capturePatientError)}
                      className={cn(
                        selectClassName,
                        capturePatientError &&
                          "border-rose-300 focus:border-rose-400 focus:ring-rose-200",
                      )}
                    >
                      <option value="__empty__">{t.feedback_select_patient}</option>
                      {patients.map((item) => (
                        <option key={item.id} value={item.id}>
                          {patientLabel(item)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                    {capturePatientError ? (
                      <p className="text-xs text-rose-600">{capturePatientError}</p>
                    ) : null}
                  </Field>

                  <Field label={t.feedback_visit}>
                    <NativeComboboxSelect
                      value={form.appointmentId || "__general__"}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          appointmentId:
                            event.target.value === "__general__" || !event.target.value
                              ? ""
                              : event.target.value,
                        }))
                      }
                      disabled={!selectedPatientId}
                      className={selectClassName}
                    >
                      <option value="__general__">{t.feedback_general_feedback}</option>
                      {rateableAppointments.map((item) => (
                        <option key={item.id} value={item.id}>
                          {appointmentOptionLabel(item)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                </div>
              </FormSection>

              {error && !capturePatientError ? <Banner tone="error">{error}</Banner> : null}

              <FormSection icon={Star} title={t.feedback_scores}>
                <ScoreGrid t={t} form={form} setForm={setForm} />
              </FormSection>

              <FormSection
                icon={MessagesSquare}
                title={`${t.feedback_comment} / ${t.feedback_internal_note}`}
              >
                <FeedbackFormNotes t={t} form={form} setForm={setForm} includeInternal />
              </FormSection>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}

export function StaffFeedbackReviewSheet({
  activeReview,
  onClose,
  onSubmit,
  reviewStatus,
  setReviewStatus,
  reviewNote,
  setReviewNote,
  reviewBusy,
  canReview,
  t,
}: {
  activeReview: PortalFeedbackItem | null;
  onClose: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
  reviewStatus: string;
  setReviewStatus: Dispatch<SetStateAction<string>>;
  reviewNote: string;
  setReviewNote: Dispatch<SetStateAction<string>>;
  reviewBusy: boolean;
  canReview: boolean;
  t: Translations;
}) {
  return (
    <Sheet
      requireChanges={feedbackReviewNeedsEdit(activeReview, reviewStatus)}
      open={Boolean(activeReview)}
      onOpenChange={(open) => !open && onClose()}
    >
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-3xl">
        {activeReview ? (
          <form className="flex h-full flex-col" onSubmit={(event) => void onSubmit(event)}>
            <AdminSheetScaffold
              icon={ListChecks}
              title={t.feedback_review_title}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_close}
                  submitLabel={t.feedback_review_save}
                  submittingLabel={t.common_loading}
                  submitting={reviewBusy}
                  submitDisabled={!canReview}
                  onCancel={onClose}
                />
              }
            >
              <div className="space-y-3 rounded-xl">
                <FeedbackCard item={activeReview} t={t} withInternal />

                {canReview ? (
                  <section className="rounded-lg bg-card p-3">
                    <div className="flex items-start justify-between gap-4">
                      <div>
                        <h2 className={tokens.text.sectionTitle}>
                          {titleWithDot(t.feedback_review_actions, ListChecks)}
                        </h2>
                      </div>
                    </div>
                    <div className="mt-3 space-y-3">
                      <Field label={t.feedback_review_status}>
                        <NativeComboboxSelect
                          value={reviewStatus}
                          onChange={(event) => setReviewStatus(event.target.value || reviewStatus)}
                          className={selectClassName}
                        >
                          <option value="reviewed">
                            {feedbackReviewStatusLabel("reviewed", t)}
                          </option>
                          <option value="archived">
                            {feedbackReviewStatusLabel("archived", t)}
                          </option>
                        </NativeComboboxSelect>
                      </Field>
                      <Field label={t.feedback_review_note}>
                        <textarea
                          value={reviewNote}
                          onChange={(event) => setReviewNote(event.target.value)}
                          className={textareaClassName}
                          placeholder={t.feedback_review_note_placeholder}
                        />
                      </Field>
                    </div>
                  </section>
                ) : null}
              </div>
            </AdminSheetScaffold>
          </form>
        ) : null}
      </SheetContent>
    </Sheet>
  );
}
