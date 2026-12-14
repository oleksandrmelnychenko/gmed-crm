import { useCallback, useEffect, useMemo, useState } from "react";
import { Clock3, FilePlus2, LoaderCircle, MessageSquare, PencilLine, RefreshCw, ShieldCheck, Users } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { checkboxClass } from "@/components/record-workspace/primitives/design-tokens";
import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { StatusChip } from "@/components/ui/status-chip";
import { toast } from "@/components/ui/toast";
import { Banner } from "@/components/ui-shell";
import { PortalSection } from "../portal-page-layout";
import { ApiRequestError } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { formatPortalTimestamp } from "@/lib/portal-datetime";
import { cn } from "@/lib/utils";
import { useOutdatedDocumentRenewal } from "@/pages/documents/ui/outdated-document-renewal";
import {
  CONSENT_FORM_CHANNELS,
  CONSENT_FORM_CORE,
  hasCoreConsents,
  type ConsentFormChoices,
  type StaffConsentChannel,
  type StaffConsentRecord,
} from "@/pages/patient-lead/lead-request-api";
import { consentFormText } from "@/pages/patient-lead/lead-request-consent-form-text";
import { RequiredMark } from "@/pages/patient-lead/lead-request-parts";
import { cabinetStaffText } from "@/pages/patient-lead/lead-request-staff-mode";
import { TrustedPersonsEditor, TrustedPersonsList } from "@/pages/patient-lead/lead-trusted-persons-editor";
import {
  draftIndexOfSent,
  recipientFieldOfServer,
  trustedPersonsProblem,
  type RecipientField,
} from "@/pages/patient-lead/lead-trusted-persons-model";
import {
  fetchPatientConsentState,
  savePatientConsentChange,
  type PatientConsentState,
} from "../../data/patient-consent-choices-api";
import {
  changeToSend,
  consentDraftOf,
  coreConsentsMissing,
  documentsToRenew,
  draftChanged,
  listedPersons,
  onlyWithdraws,
  type PatientConsentDraft,
} from "../../model/patient-consent-choices";
import { runWithFinally } from "../../model/async-task";
import { ConsentCard, ConsentRecordFields, focusConsentRecordHow } from "./patient-consent-parts";

type Lang = "ru" | "de" | "uk" | "en";

const TEXT: Record<Lang, {
  title: string; change: string; core: string; channels: string; persons: string; none: string; waiting: string;
  history: string; signed: string; save: string; consent: string; newVersion: string;
  sources: Record<string, string>; staff: string; nothingChanged: string; failed: string;
  loadFailed: string; retry: string;
  coreRequired: string; consentRequired: string; byGuardian: string; outdated: string; howLabel: string; saved: string;
  openDocuments: string; renewed: string;
}> = {
  ru: {
    title: "Согласия и доверенные лица", change: "Изменить согласия", core: "Обязательные согласия", channels: "Каналы связи", persons: "Доверенные лица",
    none: "Никого", waiting: "ожидает подписи", history: "История", signed: "подписано", save: "Сохранить",
    consent: "Я подтверждаю согласие", newVersion: "Создать новую версию",
    sources: { lead_portal: "Заявка", staff_recorded: "Заявка, сотрудник", staff_correction: "Исправление", patient_staff: "Сотрудник", patient_portal: "Портал" },
    staff: "GMED", nothingChanged: "Нет изменений", failed: "Не удалось сохранить.",
    loadFailed: "Не удалось загрузить согласия.", retry: "Повторить",
    coreRequired: "Отметьте три обязательных согласия.",
    consentRequired: "Подтвердите согласие на передачу данных названным лицам.",
    byGuardian: "Для несовершеннолетнего выбирает родитель или опекун.",
    outdated: "Текст согласия изменился. Обновите страницу.", howLabel: "Как клиент сообщил", saved: "Сохранено",
    openDocuments: "Открыть в документах", renewed: "Новая версия согласия — в разделе «Документы»",
  },
  de: {
    title: "Einwilligungen und Vertrauenspersonen", change: "Einwilligungen ändern", core: "Erforderliche Einwilligungen", channels: "Kommunikationswege", persons: "Vertrauenspersonen",
    none: "Niemand", waiting: "wartet auf Unterschrift", history: "Verlauf", signed: "unterschrieben", save: "Speichern",
    consent: "Ich bestätige die Einwilligung", newVersion: "Neue Version erstellen",
    sources: { lead_portal: "Anfrage", staff_recorded: "Anfrage, Mitarbeiter", staff_correction: "Korrektur", patient_staff: "Mitarbeiter", patient_portal: "Portal" },
    staff: "GMED", nothingChanged: "Keine Änderungen", failed: "Speichern fehlgeschlagen.",
    loadFailed: "Einwilligungen konnten nicht geladen werden.", retry: "Erneut versuchen",
    coreRequired: "Kreuzen Sie die drei erforderlichen Einwilligungen an.",
    consentRequired: "Bestätigen Sie die Einwilligung zur Weitergabe an die genannten Personen.",
    byGuardian: "Für Minderjährige wählt ein Elternteil oder der Vormund.",
    outdated: "Der Einwilligungstext hat sich geändert. Laden Sie die Seite neu.", howLabel: "Wie der Kunde es mitgeteilt hat", saved: "Gespeichert",
    openDocuments: "In Dokumenten öffnen", renewed: "Neue Version der Einwilligung – unter «Dokumente»",
  },
  uk: {
    title: "Згоди та довірені особи", change: "Змінити згоди", core: "Обов’язкові згоди", channels: "Канали зв’язку", persons: "Довірені особи",
    none: "Нікого", waiting: "очікує підпису", history: "Історія", signed: "підписано", save: "Зберегти",
    consent: "Я підтверджую згоду", newVersion: "Створити нову версію",
    sources: { lead_portal: "Заявка", staff_recorded: "Заявка, співробітник", staff_correction: "Виправлення", patient_staff: "Співробітник", patient_portal: "Портал" },
    staff: "GMED", nothingChanged: "Немає змін", failed: "Не вдалося зберегти.",
    loadFailed: "Не вдалося завантажити згоди.", retry: "Повторити",
    coreRequired: "Позначте три обов’язкові згоди.",
    consentRequired: "Підтвердьте згоду на передачу даних названим особам.",
    byGuardian: "За неповнолітнього обирає батько, мати або опікун.",
    outdated: "Текст згоди змінився. Оновіть сторінку.", howLabel: "Як клієнт повідомив", saved: "Збережено",
    openDocuments: "Відкрити в документах", renewed: "Нова версія згоди — у розділі «Документи»",
  },
  en: {
    title: "Consents and trusted persons", change: "Change consents", core: "Required consents", channels: "Communication channels", persons: "Trusted persons",
    none: "Nobody", waiting: "awaiting signature", history: "History", signed: "signed", save: "Save",
    consent: "I confirm the consent", newVersion: "Create new version",
    sources: { lead_portal: "Request", staff_recorded: "Request, staff", staff_correction: "Correction", patient_staff: "Staff", patient_portal: "Portal" },
    staff: "GMED", nothingChanged: "No changes", failed: "Could not save.",
    loadFailed: "Could not load consents.", retry: "Retry",
    coreRequired: "Tick the three required consents.",
    consentRequired: "Confirm the consent to share data with the named persons.",
    byGuardian: "For a minor, a parent or the guardian chooses.",
    outdated: "The consent text has changed. Reload the page.", howLabel: "How the client told us", saved: "Saved",
    openDocuments: "Open in documents", renewed: "New version of the consent — under «Documents»",
  },
};

export function consentText(lang: string) {
  return TEXT[(["ru", "de", "uk", "en"] as const).find((code) => code === lang) ?? "ru"];
}

function errorCode(error: unknown): { code?: string; field?: unknown; index?: unknown } {
  if (!(error instanceof ApiRequestError)) return {};
  const body = (error.body ?? {}) as { code?: string; error?: string; field?: unknown; index?: unknown };
  return { code: body.code ?? body.error ?? error.code, field: body.field, index: body.index };
}

/** The channels a person may still choose: Threema only while it is ticked (no longer offered). */
function shownChannels(state: PatientConsentState): (keyof ConsentFormChoices)[] {
  return CONSENT_FORM_CHANNELS.filter((key) => key !== "channel_threema" || state.requested?.choices.channel_threema);
}

/**
 * The three consents the service runs on, offered while the newest choice lacks one of them
 * (`coreConsentsMissing`, QA T6-02). Each is required; none is offered for unticking later.
 */
export function CoreConsentFields(props: {
  choices: ConsentFormChoices;
  options: Record<keyof ConsentFormChoices, string>;
  disabled?: boolean;
  showErrors: boolean;
  testIdPrefix: string;
  onToggle: (key: keyof ConsentFormChoices) => void;
}) {
  const { choices, options, showErrors, testIdPrefix, onToggle } = props;
  const disabled = props.disabled ?? false;
  return (
    <div className="space-y-1.5">
      {CONSENT_FORM_CORE.map((key) => {
        const missing = showErrors && !choices[key];
        return (
          <label key={key} className={cn(
            "flex min-h-11 min-w-0 cursor-pointer items-start gap-2.5 rounded-lg px-2 py-1.5 hover:bg-muted/40 sm:min-h-0 sm:px-0 sm:py-0 pointer-coarse:min-h-11 pointer-coarse:py-1.5",
            missing && "text-destructive",
          )}>
            <input type="checkbox" className={cn(checkboxClass, "mt-0.5 shrink-0")} checked={choices[key]} disabled={disabled}
              aria-required="true" aria-invalid={missing || undefined}
              onChange={() => onToggle(key)} data-testid={`${testIdPrefix}-${key}`} />
            <span>{options[key]}<RequiredMark /></span>
          </label>
        );
      })}
    </div>
  );
}

/**
 * «Изменить согласия» (owner request 2026-11-16): the channels and the trusted persons of the
 * Einverständniserklärung. Staff (`patientId`) record how the client told them; the patient
 * (`patientId = null`, portal) saves directly. A removal applies at once, an addition once the new
 * version of the form is signed.
 */
export function PatientConsentChoicesDialog({
  state,
  patientId,
  open,
  onOpenChange,
  onSaved,
}: {
  state: PatientConsentState;
  patientId: string | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSaved: (state: PatientConsentState) => void;
}) {
  if (!open) return null;
  return (
    <PatientConsentChoicesDialogBody
      state={state}
      patientId={patientId}
      onOpenChange={onOpenChange}
      onSaved={onSaved}
    />
  );
}

function PatientConsentChoicesDialogBody({
  state,
  patientId,
  onOpenChange,
  onSaved,
}: {
  state: PatientConsentState;
  patientId: string | null;
  onOpenChange: (open: boolean) => void;
  onSaved: (state: PatientConsentState) => void;
}) {
  const { lang } = useLang();
  const text = consentText(lang);
  const formText = useMemo(() => consentFormText(lang, state.minor && patientId === null), [lang, state.minor, patientId]);
  const [draft, setDraft] = useState<PatientConsentDraft>(() => consentDraftOf(state));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [showErrors, setShowErrors] = useState(false);
  const [serverProblem, setServerProblem] = useState<{ index: number; field: RecipientField } | null>(null);
  const [how, setHow] = useState<StaffConsentChannel | "">("");
  const [note, setNote] = useState("");
  const [howMissing, setHowMissing] = useState(false);
  const staff = patientId !== null;
  const changed = draftChanged(draft, state);
  const coreMissing = coreConsentsMissing(state);
  const sent = changeToSend(draft, state, lang);
  const withdrawal = onlyWithdraws(sent.choices, sent.recipients, state);
  const needsConsent = sent.recipients.length > 0 && !withdrawal;

  const save = async () => {
    setShowErrors(true);
    // Staff: «Как клиент сообщил» is required; it is marked with the other missing answers.
    if (staff && !how) setHowMissing(true);
    if (coreMissing && !hasCoreConsents(draft.choices)) {
      setError(text.coreRequired);
      return;
    }
    if (trustedPersonsProblem(draft.persons)) return;
    if (needsConsent && !draft.consentGiven) {
      setError(text.consentRequired);
      return;
    }
    if (staff && !how) {
      setError("");
      focusConsentRecordHow("patient-consent");
      return;
    }
    const recorded: StaffConsentRecord | null = staff && how ? { how, note } : null;
    setBusy(true);
    setError("");
    setServerProblem(null);
    await runWithFinally(
      async () => {
        try {
          const saved = await savePatientConsentChange(patientId, changeToSend(draft, state, lang, recorded));
          onSaved(saved);
          onOpenChange(false);
        } catch (cause) {
          const { code, field, index } = errorCode(cause);
          const at = draftIndexOfSent(draft.persons, index);
          const problemField = recipientFieldOfServer(field);
          if (at !== null && problemField) setServerProblem({ index: at, field: problemField });
          setError(code === "nothing_changed" ? text.nothingChanged
            : code === "consent_core_required" ? text.coreRequired
            : code === "disclosure_consent_required" ? text.consentRequired
            : code === "consent_choice_by_guardian" ? text.byGuardian
            : code === "consent_version_outdated" ? text.outdated
            : text.failed);
        }
      },
      () => {
        setBusy(false);
      },
    );
  };

  const toggle = (key: keyof ConsentFormChoices) => setDraft((current) => ({ ...current, choices: { ...current.choices, [key]: !current.choices[key] } }));

  return (
    <Dialog open onOpenChange={(next) => { if (!busy) onOpenChange(next); }} dirty={changed}>
      <AdminDialogScaffold
        icon={ShieldCheck}
        title={text.change}
        // A fixed height on sm+: removing a person never shrinks and re-centres the
        // dialog under the pointer (QA verify2 C S3-5); on mobile, max-h keeps the footer reachable when the virtual keyboard opens.
        maxWidthClassName="max-h-[min(46rem,calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom)))] sm:h-[min(46rem,calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)))] sm:max-w-3xl"
        testId="patient-consent-dialog"
        footer={(
          <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-3" data-testid="patient-consent-footer">
            {error ? <p role="alert" className="mr-auto min-w-0 text-sm text-destructive" data-testid="patient-consent-error">{error}</p> : null}
            <Button type="button" variant="outline" className="min-h-11 flex-1 sm:min-h-9 sm:flex-none pointer-coarse:min-h-11" disabled={busy} onClick={() => onOpenChange(false)} data-testid="patient-consent-cancel">
              {cabinetStaffText(lang).cancel}
            </Button>
            <Button type="button" className="min-h-11 flex-1 sm:min-h-9 sm:flex-none pointer-coarse:min-h-11" disabled={busy || !changed} onClick={() => void save()} data-testid={staff ? "patient-consent-record-save" : "patient-consent-save"}>
              {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}{text.save}
            </Button>
          </div>
        )}
      >
        {coreMissing ? (
          <ConsentCard icon={ShieldCheck} title={text.core} fieldset testId="patient-consent-core">
            <CoreConsentFields choices={draft.choices} options={formText.options} disabled={busy} showErrors={showErrors}
              testIdPrefix="patient-consent" onToggle={toggle} />
          </ConsentCard>
        ) : null}
        <ConsentCard icon={MessageSquare} title={text.channels} fieldset testId="patient-consent-channels">
          <div className="grid gap-x-4 gap-y-1.5 sm:grid-cols-2 sm:gap-y-2">
            {shownChannels(state).map((key) => (
              <label key={key} className="flex min-h-11 min-w-0 cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 hover:bg-muted/40 sm:min-h-0 sm:px-0 sm:py-0 pointer-coarse:min-h-11 pointer-coarse:py-1.5">
                <input type="checkbox" className={checkboxClass} checked={draft.choices[key]} disabled={busy}
                  onChange={() => toggle(key)} data-testid={`patient-consent-${key}`} />
                <span>{formText.options[key]}</span>
              </label>
            ))}
          </div>
        </ConsentCard>
        <ConsentCard icon={Users} title={text.persons} testId="patient-consent-persons">
          <TrustedPersonsEditor persons={draft.persons} lang={lang} disabled={busy} showErrors={showErrors} serverProblem={serverProblem}
            variant={staff ? "staff" : "cabinet"} onChange={(persons) => setDraft((current) => ({ ...current, persons }))} />
          {needsConsent ? (
            <label className="flex min-h-11 cursor-pointer items-start gap-2.5 border-t border-border/60 pt-3 sm:min-h-0" data-testid="patient-consent-disclosure">
              <input type="checkbox" className={cn(checkboxClass, "mt-0.5 shrink-0")} checked={draft.consentGiven} disabled={busy}
                onChange={() => setDraft((current) => ({ ...current, consentGiven: !current.consentGiven }))} data-testid="patient-consent-given" />
              <span><span className="font-medium">{text.consent}:</span> {state.disclosure_text}</span>
            </label>
          ) : null}
        </ConsentCard>
        {staff ? (
          <ConsentCard testId="patient-consent-record-card">
            <ConsentRecordFields lang={lang} testId="patient-consent" howLabel={text.howLabel} how={how} note={note} disabled={busy}
              missing={howMissing} onHow={(value) => { setHow(value); if (value) setHowMissing(false); }} onNote={setNote} />
          </ConsentCard>
        ) : null}
      </AdminDialogScaffold>
    </Dialog>
  );
}

/** The state block: channels and persons that apply, additions waiting for the signature, history. */
export function PatientConsentChoicesView(props: {
  state: PatientConsentState;
  onEdit?: () => void;
  renewing?: string | null;
  onRenew?: (documentId: string) => void;
  /** The portal: lists the consent forms released to the login. */
  portal?: boolean;
}) {
  const { state, onEdit, renewing, onRenew } = props;
  const portal = props.portal ?? false;
  const { lang } = useLang();
  const text = consentText(lang);
  const formText = consentFormText(lang);
  const { applies, waiting } = listedPersons(state);
  const channels = CONSENT_FORM_CHANNELS.filter((key) => state.effective.choices[key]);
  const waitingChannels = state.pending.options.filter((key) => (CONSENT_FORM_CHANNELS as readonly string[]).includes(key));
  // The portal shows the history in the patient's language (uk / en too).
  const how = cabinetStaffText(lang).channels;
  return (
    <div className="space-y-3 text-sm" data-testid="patient-consent-choices">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5" data-testid="patient-consent-channels-applied">
          <span className="font-mono text-xs text-muted-foreground">{text.channels}:</span>
          {channels.length === 0 && waitingChannels.length === 0 ? <span className="text-muted-foreground">—</span> : null}
          {channels.map((key) => <StatusChip key={key} tone="info">{formText.options[key]}</StatusChip>)}
          {waitingChannels.map((key) => (
            <StatusChip key={key} tone="warning" data-testid="patient-consent-channel-waiting"><Clock3 aria-hidden="true" />{formText.options[key]} · {text.waiting}</StatusChip>
          ))}
        </div>
        {onEdit ? (
          <Button type="button" size="sm" variant="outline" className={cn("gap-1.5", portal && "min-h-11 w-full justify-center sm:min-h-8 sm:w-auto pointer-coarse:min-h-11")} onClick={onEdit} data-testid="patient-consent-edit">
            <PencilLine aria-hidden="true" className="size-3.5" />{text.change}
          </Button>
        ) : null}
      </div>
      <div className="space-y-1.5">
        <span className="font-mono text-xs text-muted-foreground">{text.persons}</span>
        {applies.length === 0 && waiting.length === 0 ? <p className="text-muted-foreground">{text.none}</p> : null}
        <TrustedPersonsList persons={applies} lang={lang} />
        {waiting.length > 0 ? (
          <div className="space-y-1" data-testid="patient-consent-persons-waiting">
            <StatusChip tone="warning"><Clock3 aria-hidden="true" />{text.waiting}</StatusChip>
            <TrustedPersonsList persons={waiting} lang={lang} />
          </div>
        ) : null}
      </div>
      {onRenew ? state.documents.filter((document) => document.needs_new_version).map((document) => (
        <div key={document.id} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-300/60 bg-amber-50/60 px-3 py-2 dark:bg-amber-950/20">
          <span className="min-w-0 [overflow-wrap:anywhere]">{document.title}</span>
          <Button type="button" size="sm" variant="outline" className="gap-1.5" disabled={renewing !== null && renewing !== undefined}
            onClick={() => onRenew(document.id)} data-testid={`patient-consent-renew-${document.id}`}>
            {renewing === document.id ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <FilePlus2 aria-hidden="true" className="size-3.5" />}
            {text.newVersion}
          </Button>
        </div>
      )) : null}
      {portal ? state.documents.map((document) => (
        // The consent forms released to this login (owner 2026-11-16: a portal change renews the form).
        <div key={document.id} className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 px-3 py-2" data-testid="portal-consent-document">
          <span className="flex min-w-0 flex-wrap items-center gap-1.5">
            <span className="min-w-0 [overflow-wrap:anywhere]">{document.title}</span>
            {document.signed_at
              ? <StatusChip tone="success">{text.signed}</StatusChip>
              : <StatusChip tone="warning"><Clock3 aria-hidden="true" />{text.waiting}</StatusChip>}
          </span>
          <StaffLink to="/documents" className="inline-flex min-h-11 items-center text-sm font-medium text-primary hover:underline sm:min-h-0 sm:text-xs pointer-coarse:min-h-11" data-testid="portal-consent-document-open">{text.openDocuments}</StaffLink>
        </div>
      )) : null}
      {state.history.length > 0 ? (
        <details className="text-xs">
          <summary className="inline-flex min-h-11 cursor-pointer items-center py-1 font-mono text-muted-foreground sm:min-h-0 sm:py-0 pointer-coarse:min-h-11">{text.history}</summary>
          <ul className="mt-1.5 space-y-1" data-testid="patient-consent-history">
            {state.history.map((entry) => (
              <li key={entry.id} className="flex flex-wrap items-center gap-x-2 gap-y-1">
                <span className="tabular-nums">{formatPortalTimestamp(entry.chosen_at)}</span>
                <span>{text.sources[entry.source] ?? entry.source}</span>
                {entry.recorded_how ? <span className="text-muted-foreground">{how[entry.recorded_how] ?? entry.recorded_how}</span> : null}
                {entry.chosen_by_name ? <span className="text-muted-foreground">{entry.chosen_by_name}</span> : entry.access_kind === "staff" ? <span className="text-muted-foreground">{text.staff}</span> : null}
                {entry.recorded_note ? <span className="text-muted-foreground [overflow-wrap:anywhere]">«{entry.recorded_note}»</span> : null}
                {entry.signed ? <StatusChip tone="success">{text.signed}</StatusChip> : null}
              </li>
            ))}
          </ul>
        </details>
      ) : null}
    </div>
  );
}

/**
 * Loads and edits the consent choices: the patient card (`patientId`) or the portal (`null`).
 * After a staff change the consent form gets its new version at once and the signature dialog
 * offers «Отправить на подпись» and «Передать клиенту» (fix-65 flow).
 */
export function usePatientConsentChoices(patientId: string | null, onChanged?: () => void) {
  const { lang } = useLang();
  const [state, setState] = useState<PatientConsentState | null>(null);
  const [failed, setFailed] = useState(false);
  const [editing, setEditing] = useState(false);
  const [reload, setReload] = useState(0);
  const requestKey = `${patientId ?? "portal"}|${lang}|${reload}`;
  const [settledKey, setSettledKey] = useState<string | null>(null);
  const reloading = settledKey !== requestKey;
  useEffect(() => {
    let active = true;
    fetchPatientConsentState(patientId, lang)
      .then((loaded) => { if (active) { setState(loaded); setFailed(false); } })
      .catch(() => { if (active) setFailed(true); })
      .finally(() => { if (active) setSettledKey(requestKey); });
    return () => { active = false; };
  }, [patientId, lang, requestKey]);
  const refresh = useCallback(() => setReload((value) => value + 1), []);
  const onRenewed = useCallback(() => { refresh(); onChanged?.(); }, [refresh, onChanged]);
  const renewal = useOutdatedDocumentRenewal({ onRenewed });
  const { renew } = renewal;
  const onSaved = useCallback((saved: PatientConsentState) => {
    setState(saved);
    // Portal: the server renewed the consent form and released it (owner 2026-11-16).
    toast.success(saved.renewed_document_ids?.length ? consentText(lang).renewed : consentText(lang).saved);
    // Staff: the consent form that prints the choice gets its new version at once.
    const [first] = patientId ? documentsToRenew(saved) : [];
    if (first) void renew(first, "consent_changed");
    else onChanged?.();
  }, [lang, patientId, renew, onChanged]);
  return { state, failed, reloading, editing, setEditing, onSaved, renewal, refresh };
}

/** Roles offered «Изменить согласия»; the server still checks the Patient Manager's assignment. */
export function canChangePatientConsents(role: string | null | undefined): boolean {
  return role === "ceo" || role === "patient_manager";
}

/**
 * «Изменить согласия» on an Einverständniserklärung row of the document tables (owner
 * 2026-11-16, fix-98). The button only asks the table to open the dialog: the dialog lives
 * outside the row (`PatientConsentChangeHost`), because the row is replaced by the new version.
 */
export function PatientConsentChangeRowButton({ title, onOpen }: { title: string; onOpen: () => void }) {
  const { lang } = useLang();
  const label = consentText(lang).change;
  return (
    <Button
      type="button"
      variant="ghost"
      size="icon-sm"
      title={label}
      aria-label={`${label}: ${title}`}
      data-testid="document-row-change-consents"
      onClick={(event) => { event.stopPropagation(); onOpen(); }}
      onKeyDown={(event) => event.stopPropagation()}
    >
      <ShieldCheck className="size-3.5" />
    </Button>
  );
}

/**
 * The patient card's «Изменить согласия» flow for a table: save, the form's new version, the
 * signature dialog, and the table reloads (`onChanged`). Loads the consent state once opened;
 * the server decides who may change it (CEO, the patient's Patient Manager).
 */
export function PatientConsentChangeHost({ patientId, onClose, onChanged }: { patientId: string | null; onClose: () => void; onChanged?: () => void }) {
  return patientId ? <PatientConsentChangeRowDialog key={patientId} patientId={patientId} onClose={onClose} onChanged={onChanged} /> : null;
}

function PatientConsentChangeRowDialog({ patientId, onClose, onChanged }: { patientId: string; onClose: () => void; onChanged?: () => void }) {
  const { lang } = useLang();
  const { state, failed, onSaved, renewal } = usePatientConsentChoices(patientId, onChanged);
  const [editing, setEditing] = useState(true);
  useEffect(() => {
    if (failed || (state && !state.can_edit)) {
      toast.error(consentText(lang).failed);
      onClose();
    }
  }, [failed, state, lang, onClose]);
  // The renewal dialog (signature, «Передать клиенту») outlives the consent dialog.
  useEffect(() => {
    if (!editing && !renewal.busyId && !renewal.dialogOpen) onClose();
  }, [editing, renewal.busyId, renewal.dialogOpen, onClose]);
  return (
    <>
      {state?.can_edit ? (
        <PatientConsentChoicesDialog state={state} patientId={patientId} open={editing} onOpenChange={setEditing} onSaved={onSaved} />
      ) : null}
      {renewal.dialog}
    </>
  );
}

/** Roles that read the consent choices of a patient (CEO Assistant only reads). */
const READING_ROLES = ["ceo", "ceo_assistant", "patient_manager"];

export function canReadPatientConsentChoices(role: string | null | undefined): boolean {
  return READING_ROLES.includes(role ?? "");
}

/** The block in the patient card (CEO, CEO Assistant, Patient Manager with the patient). */
export function PatientConsentChoicesCard({ patientId }: { patientId: string }) {
  const { lang } = useLang();
  const text = consentText(lang);
  const { state, failed, editing, setEditing, onSaved, renewal } = usePatientConsentChoices(patientId);
  if (failed || !state) return null;
  return (
    <section className="overflow-hidden rounded-lg border border-border/70 bg-card" data-testid="patient-consent-card">
      <div className="flex min-w-0 items-center gap-2 border-b border-border/70 bg-muted/20 px-3.5 py-2.5">
        <ShieldCheck aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
        <h3 className="min-w-0 break-words text-[13px] font-semibold tracking-tight text-foreground">{text.title}</h3>
      </div>
      <div className="px-3.5 py-3">
        <PatientConsentChoicesView
          state={state}
          onEdit={state.can_edit ? () => setEditing(true) : undefined}
          renewing={renewal.busyId}
          onRenew={state.can_edit ? (id) => void renewal.renew(id, "consent_changed") : undefined}
        />
      </div>
      {state.can_edit ? (
        <PatientConsentChoicesDialog state={state} patientId={patientId} open={editing} onOpenChange={setEditing} onSaved={onSaved} />
      ) : null}
      {renewal.dialog}
    </section>
  );
}

/** The block on the portal's privacy page: the patient (or the parent) changes it directly. */
export function PortalConsentChoicesSection() {
  const { lang } = useLang();
  const text = consentText(lang);
  const { state, failed, reloading, editing, setEditing, onSaved, refresh } = usePatientConsentChoices(null);
  if (failed) {
    return (
      <div data-testid="portal-consent-card">
        <PortalSection icon={ShieldCheck} title={text.title}>
          <Banner tone="error" withIcon>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span>{text.loadFailed}</span>
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="min-h-10 gap-1.5 rounded-md px-3 text-xs sm:h-7 sm:min-h-0 sm:px-2.5"
                disabled={reloading}
                onClick={refresh}
              >
                <RefreshCw className={cn("size-3.5", reloading && "animate-spin")} aria-hidden="true" />
                {text.retry}
              </Button>
            </div>
          </Banner>
        </PortalSection>
      </div>
    );
  }
  if (!state || !state.requested) return null;
  return (
    <section className="space-y-3 rounded-xl border border-border/70 bg-card p-4" data-testid="portal-consent-card">
      <h2 className="flex items-center gap-2 text-sm font-semibold"><ShieldCheck aria-hidden="true" className="size-4" />{text.title}</h2>
      <PatientConsentChoicesView state={state} portal onEdit={state.can_edit ? () => setEditing(true) : undefined} />
      {state.can_edit ? (
        <PatientConsentChoicesDialog state={state} patientId={null} open={editing} onOpenChange={setEditing} onSaved={onSaved} />
      ) : null}
    </section>
  );
}
