import { useEffect, useRef, useState, type FormEvent } from "react";
import { CalendarClock, ClipboardPen, LoaderCircle, Send, Stethoscope } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import {
  Banner,
  Field,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import type { Lang, Translations } from "@/lib/i18n";
import type { PortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";
import {
  createPortalAppointmentRequest,
  runWithFinally,
} from "@/pages/patients/data/portal-api";
import {
  PORTAL_REQUEST_DATE_OR_REASON_KEY,
  PORTAL_REQUEST_DATE_PROBLEM_KEYS,
  portalRequestDateProblem,
  portalRequestNeedsDateOrReason,
} from "@/pages/patients/model/portal-shared";
import { PatientSheetScaffold } from "@/pages/patients/ui/shared/patient-sheet-scaffold";

import { PortalSection as Section } from "../portal-page-layout";

type RequestFormState = {
  appointmentType: "medical" | "non_medical";
  carePathKind: "regular" | "preventive" | "control" | "followup";
  preferredDateFrom: string;
  preferredDateTo: string;
  preferredTimeOfDay: string;
  specialty: string;
  location: string;
  reason: string;
  notes: string;
};

function blankRequestForm(): RequestFormState {
  return {
    appointmentType: "medical",
    carePathKind: "regular",
    preferredDateFrom: "",
    preferredDateTo: "",
    preferredTimeOfDay: "flexible",
    specialty: "",
    location: "",
    reason: "",
    notes: "",
  };
}

export function PortalAppointmentRequestDialog({
  open,
  t,
  portalLang,
  lang,
  resolveUiText,
  onOpenChange,
  onSubmitted,
}: {
  open: boolean;
  t: Translations;
  portalLang: PortalLang;
  lang: Lang;
  resolveUiText: (
    key: string,
    portalLang: PortalLang,
    fallbackLang: "de" | "ru",
    params?: Record<string, string>,
  ) => string;
  onOpenChange: (open: boolean) => void;
  onSubmitted: () => void;
}) {
  const [requestForm, setRequestForm] = useState<RequestFormState>(blankRequestForm);
  const [requestBusy, setRequestBusy] = useState(false);
  const [requestError, setRequestError] = useState("");
  const [requestErrorReveal, setRequestErrorReveal] = useState(0);
  const submitRequestInFlightRef = useRef(false);
  const requestErrorRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!requestErrorReveal) return;
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    requestErrorRef.current?.scrollIntoView?.({
      block: "nearest",
      behavior: reduced ? "auto" : "smooth",
    });
  }, [requestErrorReveal]);

  const showRequestError = (message: string) => {
    setRequestError(message);
    setRequestBusy(false);
    setRequestErrorReveal((value) => value + 1);
  };

  async function handleSubmitRequest(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (requestBusy || submitRequestInFlightRef.current) return;
    const dateProblem = portalRequestDateProblem(
      requestForm.preferredDateFrom,
      requestForm.preferredDateTo,
      appDateKey(),
    );
    if (dateProblem) {
      showRequestError(
        resolveUiText(PORTAL_REQUEST_DATE_PROBLEM_KEYS[dateProblem], portalLang, lang),
      );
      return;
    }
    if (
      portalRequestNeedsDateOrReason(
        requestForm.preferredDateFrom,
        requestForm.preferredDateTo,
        requestForm.reason,
      )
    ) {
      showRequestError(resolveUiText(PORTAL_REQUEST_DATE_OR_REASON_KEY, portalLang, lang));
      return;
    }
    submitRequestInFlightRef.current = true;
    setRequestBusy(true);
    setRequestError("");

    const requestPayload = {
      appointment_type: requestForm.appointmentType,
      care_path_kind:
        requestForm.appointmentType === "medical"
          ? requestForm.carePathKind
          : "regular",
      preferred_date_from: requestForm.preferredDateFrom || undefined,
      preferred_date_to: requestForm.preferredDateTo || undefined,
      preferred_time_of_day: requestForm.preferredTimeOfDay || undefined,
      specialty: requestForm.specialty || undefined,
      location: requestForm.location || undefined,
      reason: requestForm.reason || undefined,
      notes: requestForm.notes || undefined,
    };

    await runWithFinally(
      async () => {
        try {
          await createPortalAppointmentRequest(requestPayload);
          clearApiCache("/me/appointment-requests");
          setRequestForm(blankRequestForm());
          setRequestBusy(false);
          onSubmitted();
        } catch (err) {
          showRequestError(
            err instanceof Error
              ? err.message
              : t.portal_appointments_failed_to_send_appointment_request,
          );
        }
      },
      () => {
        submitRequestInFlightRef.current = false;
      },
    );
  }

  return (
    <PatientSheetScaffold
      open={open}
      onOpenChange={(nextOpen) => {
        if (requestBusy) return;
        onOpenChange(nextOpen);
      }}
      title={t.portal_appointments_request_a_visit}
      width="form-heavy"
      presentation="dialog"
      bodyClassName="bg-card"
      bodyWrapperClassName="portal-request-form"
      onSubmit={(event) => void handleSubmitRequest(event)}
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-auto min-h-11 flex-1 max-w-full whitespace-normal rounded-lg sm:min-h-9 sm:flex-none pointer-coarse:min-h-11"
            onClick={() => onOpenChange(false)}
          >
            {t.common_cancel}
          </Button>
          <Button
            type="submit"
            size="sm"
            className="h-auto min-h-11 flex-1 max-w-full whitespace-normal rounded-lg gap-1.5 sm:min-h-9 sm:flex-none pointer-coarse:min-h-11"
            disabled={requestBusy}
          >
            {requestBusy ? (
              <LoaderCircle className="size-3.5 animate-spin" />
            ) : (
              <Send className="size-3.5" />
            )}
            {t.portal_appointments_send_appointment_request}
          </Button>
        </>
      }
    >
      <Section icon={ClipboardPen} title={t.portal_appointments_group_request_details}>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label={t.portal_appointments_type} htmlFor="portal-appointment-type">
            <NativeComboboxSelect
              id="portal-appointment-type"
              value={requestForm.appointmentType}
              onChange={(event) =>
                setRequestForm((current) => ({
                  ...current,
                  appointmentType: event.target.value as "medical" | "non_medical",
                  carePathKind:
                    event.target.value === "medical" ? current.carePathKind : "regular",
                }))
              }
              className={cn(
                selectClass,
                "min-h-11 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
              )}
            >
              <option value="medical">{t.portal_appointments_medical}</option>
              <option value="non_medical">{t.portal_appointments_non_medical}</option>
            </NativeComboboxSelect>
          </Field>
          <Field label={t.portal_appointments_care_path} htmlFor="portal-appointment-care-path">
            <NativeComboboxSelect
              id="portal-appointment-care-path"
              value={requestForm.carePathKind}
              onChange={(event) =>
                setRequestForm((current) => ({
                  ...current,
                  carePathKind: event.target.value as
                    | "regular"
                    | "preventive"
                    | "control"
                    | "followup",
                }))
              }
              disabled={requestForm.appointmentType !== "medical"}
              className={cn(
                selectClass,
                "min-h-11 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
              )}
            >
              <option value="regular">{t.portal_appointments_regular}</option>
              <option value="preventive">{t.portal_appointments_preventive}</option>
              <option value="control">{t.portal_appointments_control}</option>
              <option value="followup">{t.portal_appointments_follow_up}</option>
            </NativeComboboxSelect>
          </Field>
        </div>
      </Section>
      <Section icon={CalendarClock} title={t.portal_appointments_group_schedule_preferences}>
        <div className="grid gap-3 sm:grid-cols-3">
          <Field
            label={t.portal_appointments_preferred_from}
            htmlFor="portal-appointment-preferred-from"
          >
            <Input
              id="portal-appointment-preferred-from"
              type="date"
              value={requestForm.preferredDateFrom}
              onChange={(event) =>
                setRequestForm((current) => ({
                  ...current,
                  preferredDateFrom: event.target.value,
                }))
              }
              className={cn(
                inputClass,
                "min-h-11 w-full min-w-0 max-w-full text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
              )}
            />
          </Field>
          <Field
            label={t.portal_appointments_preferred_to}
            htmlFor="portal-appointment-preferred-to"
          >
            <Input
              id="portal-appointment-preferred-to"
              type="date"
              value={requestForm.preferredDateTo}
              onChange={(event) =>
                setRequestForm((current) => ({
                  ...current,
                  preferredDateTo: event.target.value,
                }))
              }
              className={cn(
                inputClass,
                "min-h-11 w-full min-w-0 max-w-full text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
              )}
            />
          </Field>
          <Field label={t.portal_appointments_time_window} htmlFor="portal-appointment-time-window">
            <NativeComboboxSelect
              id="portal-appointment-time-window"
              value={requestForm.preferredTimeOfDay}
              onChange={(event) =>
                setRequestForm((current) => ({
                  ...current,
                  preferredTimeOfDay: event.target.value,
                }))
              }
              className={cn(
                selectClass,
                "min-h-11 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
              )}
            >
              <option value="flexible">{t.portal_appointments_flexible}</option>
              <option value="morning">{t.portal_appointments_morning}</option>
              <option value="midday">{t.portal_appointments_midday}</option>
              <option value="afternoon">{t.portal_appointments_afternoon}</option>
              <option value="evening">{t.portal_appointments_evening}</option>
            </NativeComboboxSelect>
          </Field>
        </div>
      </Section>
      <Section icon={Stethoscope} title={t.portal_appointments_group_visit_context}>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field
            label={t.portal_appointments_specialty_or_topic}
            htmlFor="portal-appointment-specialty"
          >
            <input
              id="portal-appointment-specialty"
              value={requestForm.specialty}
              onChange={(event) =>
                setRequestForm((current) => ({ ...current, specialty: event.target.value }))
              }
              placeholder={t.portal_appointments_cardiology_diagnostics_transfer_hotel_etc}
              className={cn(
                inputClass,
                "min-h-11 w-full border border-input px-3 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
              )}
            />
          </Field>
          <Field
            label={t.portal_appointments_location_preference}
            htmlFor="portal-appointment-location"
          >
            <input
              id="portal-appointment-location"
              value={requestForm.location}
              onChange={(event) =>
                setRequestForm((current) => ({ ...current, location: event.target.value }))
              }
              placeholder={t.portal_appointments_clinic_city_or_remote_request}
              className={cn(
                inputClass,
                "min-h-11 w-full border border-input px-3 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base",
              )}
            />
          </Field>
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label={t.portal_appointments_reason} htmlFor="portal-appointment-reason">
            <textarea
              id="portal-appointment-reason"
              value={requestForm.reason}
              onChange={(event) =>
                setRequestForm((current) => ({ ...current, reason: event.target.value }))
              }
              placeholder={t.portal_appointments_what_do_you_need_and_what_should_the_team_consider}
              className={cn(
                textareaClass,
                "min-h-[88px] text-base md:min-h-[80px] md:text-sm pointer-coarse:text-base",
              )}
            />
          </Field>
          <Field label={t.portal_appointments_additional_note} htmlFor="portal-appointment-notes">
            <textarea
              id="portal-appointment-notes"
              value={requestForm.notes}
              onChange={(event) =>
                setRequestForm((current) => ({ ...current, notes: event.target.value }))
              }
              placeholder={t.portal_appointments_optional_logistical_or_clinical_context}
              className={cn(
                textareaClass,
                "min-h-[88px] text-base md:min-h-[80px] md:text-sm pointer-coarse:text-base",
              )}
            />
          </Field>
        </div>
      </Section>
      {requestError ? (
        <div ref={requestErrorRef} className="scroll-my-3">
          <Banner tone="error">{requestError}</Banner>
        </div>
      ) : null}
    </PatientSheetScaffold>
  );
}
