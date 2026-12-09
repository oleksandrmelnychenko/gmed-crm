import { SectionHeading } from "@/components/ui/section-heading";
import { useCallback, useEffect, useId, useMemo, useRef, useState, type FocusEvent, type ReactNode } from "react";
import { Check, ChevronDown, Files, LoaderCircle, UserRound, IdCardLanyard, Folders } from "lucide-react";

import { checkboxClass, inputClass, selectClass, tokens } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { CountrySelect } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { useInAppNavigationBlocker } from "@/lib/use-unsaved-guard";
import { cn } from "@/lib/utils";

import {
  saveLeadIdentityDocumentData,
  saveRepresentativeIdentityDocumentData,
  type IdentityDocumentDataInput,
  type IdentityDocumentSaveOptions,
  type RepresentativeUploadKind,
} from "../data/lead-risk-api";
import type { LeadCustody, LeadPortalIntake, LeadRepresentative } from "../data/lead-portal-intake-api";
import { isMinor } from "../model/lead-wizard.model";
import {
  ID_DOCUMENT_TYPES,
  identityDocumentDraft,
  identityDocumentDraftChanged,
  identityDocumentEnteredLine,
  identityDocumentFieldErrors,
  identityDocumentInput,
  identityDocumentSavableDraft,
  identityDocumentServerError,
  identityDocumentSourceIsReset,
  identityDocumentSourceIsStale,
  identityDocumentStatus,
  identityDocumentStatusText,
  identityFieldErrorText,
  type IdentityDocumentDraft,
  type IdentityDocumentErrors,
  type IdentityDocumentField,
  type IdentityDocumentSource,
  type IdentityDocumentStatus,
} from "../model/lead-identity-document-data";
import { idDocumentTypeLabel, representativeName, representativeRoleLabel } from "../model/lead-gwg-statements";
import type { RecognitionHolderCurrent, RecognitionHolderPatch } from "../model/identity-recognition";
import type { Tx } from "../model/lead-payer";
import type { LeadStaffIdDataMarks } from "../model/lead-risk-intake";
import { LeadIdentityRecognition, type RecognitionScan } from "./lead-identity-recognition";
import { LeadRepresentativeUploads } from "./lead-representative-uploads";
import { PARENT_ROLE_CHIP_CLASS } from "./trusted-contact-role";

const identityInputClass = cn(inputClass, "bg-card text-foreground disabled:opacity-100 disabled:bg-muted/20");
const identitySelectClass = cn(selectClass, "bg-card text-foreground disabled:opacity-100 disabled:bg-muted/20");

const WARNING_TEXT = "text-amber-700 dark:text-amber-300";

/**
 * Where focus goes when staff open a list or a calendar of the form: the
 * popups live in a portal, outside the form, but staff have not left it
 * (DEV 2026-10-22: opening the country list saved a half-filled form).
 */
const POPUP_SELECTOR = '[data-overlay-interaction-root], .MuiPopper-root, .MuiPickersPopper-root, .MuiDialog-root, [role="listbox"]';

type SaveState = "idle" | "saving" | "saved" | "error";

/** How long after the last edit the form stores by itself. */
export const IDENTITY_AUTOSAVE_DELAY_MS = 800;

const STATUS_TONE: Record<IdentityDocumentStatus["kind"], StatusChipTone> = {
  no_scan: "warning",
  unreadable: "warning",
  incomplete: "warning",
  invalid: "error",
  expired: "error",
  complete: "success",
};

function isSource(value: unknown): value is IdentityDocumentSource {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value) && "id_document_type" in (value as object);
}

function draftOfInput(input: IdentityDocumentDataInput): IdentityDocumentDraft {
  return identityDocumentDraft({ ...input });
}

/** The status chip of one person's document: one line that says what is next. */
export function IdentityDocumentStatusChip({
  status,
  tx,
  testId,
  noScanText,
}: {
  status: IdentityDocumentStatus;
  tx: Tx;
  testId?: string;
  /** What to say while no scan is on file where this form cannot upload one (the lead card of Sales). */
  noScanText?: string;
}) {
  return (
    <StatusChip tone={STATUS_TONE[status.kind]} className="whitespace-normal" data-testid={testId} data-status={status.kind}>
      {status.kind === "no_scan" && noScanText ? noScanText : identityDocumentStatusText(status, tx)}
    </StatusChip>
  );
}

function FormField({
  label,
  error,
  errorId,
  children,
  className,
  onBlur,
}: {
  label: string;
  error?: string;
  errorId: string;
  children: ReactNode;
  className?: string;
  onBlur?: () => void;
}) {
  return (
    <label className={cn("min-w-0 space-y-1.5", className)} onBlur={onBlur}>
      <span className={cn(tokens.text.label, "block font-mono text-foreground")}>{label}</span>
      {children}
      {error ? (
        <span id={errorId} role="alert" className="block text-xs font-medium text-destructive">
          {error}
        </span>
      ) : null}
    </label>
  );
}

/**
 * The identity document data of one person, entered by staff from the scan:
 * type, number, authority, country, issued, valid until and "Ausweis
 * unleserlich". One status line says where the document stands and what is
 * next; each field says what breaks a rule.
 *
 * Every edit is stored by itself shortly after the last keystroke, list
 * choice or calendar pick, and at once when staff leave the form, fold the
 * card, switch the step, close the wizard or leave the page (DEV 2026-10-22:
 * only the type reached the server, every later edit was lost while staff
 * stayed in the form or left it through a list, a calendar or the wizard).
 * Saves run one at a time, always with the latest typed values; a field that
 * breaks a rule keeps its error and its stored value while the other fields
 * are sent; a save never locks the fields; and neither a save's answer nor a
 * late reload of an older state replaces what staff typed since.
 */
export function LeadIdentityDocumentDataForm({
  source,
  fallbackValidUntil = "",
  save,
  tx,
  lang,
  disabled = false,
  testId,
  today = appDateKey(),
  birthDate = null,
  scanCount = null,
  confirmationPending = false,
  scans,
  holder,
  onApplyHolder,
  clientMayType = false,
  typedByStaffInClientForm = false,
  noScanText,
  unreadableToggle = true,
}: {
  /** See `IdentityDocumentStatusChip`. */
  noScanText?: string;
  /** «Документ нечитаем»: the lead's and the representatives' documents (T12); not the payer's. */
  unreadableToggle?: boolean;
  source: IdentityDocumentSource | null | undefined;
  /** The wizard's old "passport valid until", read only while nothing is stored in the new place. */
  fallbackValidUntil?: string;
  /** Stores the data; resolves with the stored document (the server's answer). */
  save: (input: IdentityDocumentDataInput, options?: IdentityDocumentSaveOptions) => Promise<unknown>;
  tx: Tx;
  lang: string;
  disabled?: boolean;
  testId: string;
  today?: string;
  /** The holder's date of birth: the document cannot be issued before it. */
  birthDate?: string | null;
  /** The scans of this person's document; `null` when unknown here. */
  scanCount?: number | null;
  /** The data are complete but nobody confirmed the scan yet (owner 2026-10-30: «пише за документ хоча він є»). */
  confirmationPending?: boolean;
  /** The files of this person's document, as listed above: with them the form offers «Распознать со скана», file by file. */
  scans?: readonly RecognitionScan[];
  /** The person's data, compared with what the document says. */
  holder?: RecognitionHolderCurrent;
  /** Takes the person's data staff ticked in the proposal; without it they are only compared. */
  onApplyHolder?: (patch: RecognitionHolderPatch) => void;
  /**
   * The cabinet may have typed the data (owner 2026-11-10): always possible
   * for the lead's own document, for a representative's when the server
   * says so (`id_data_typed_by_client`).
   */
  clientMayType?: boolean;
  /**
   * Staff typed the data in «Заполнить анкету за клиента» (the server's marker
   * `identification: staff`): they are not the client's (QA F-C5).
   */
  typedByStaffInClientForm?: boolean;
}) {
  const fieldId = useId();
  const savedKey = JSON.stringify(identityDocumentDraft(source, fallbackValidUntil));
  const saved = useMemo(() => JSON.parse(savedKey) as IdentityDocumentDraft, [savedKey]);
  const sourceAt = source?.id_data_entered_at ?? null;
  const [draft, setDraftState] = useState<IdentityDocumentDraft>(saved);
  const [baseline, setBaseline] = useState<IdentityDocumentDraft>(saved);
  const [marks, setMarks] = useState<LeadStaffIdDataMarks | null>(null);
  const [saveState, setSaveState] = useState<SaveState>("idle");
  const [error, setError] = useState("");
  const [serverErrors, setServerErrorsState] = useState<IdentityDocumentErrors>({});
  const [touched, setTouched] = useState<ReadonlySet<IdentityDocumentField>>(() => new Set());
  const [showAll, setShowAll] = useState(false);
  // The refs are what a save reads: a timer, an unmount or a page leave may
  // run after the render that scheduled it.
  const draftRef = useRef(draft);
  const baselineRef = useRef(saved);
  const baselineAtRef = useRef<string | null>(sourceAt);
  const serverErrorsRef = useRef<IdentityDocumentErrors>({});
  const rulesRef = useRef({ today, birthDate });
  rulesRef.current = { today, birthDate };
  const saveRef = useRef(save);
  saveRef.current = save;
  const txRef = useRef(tx);
  txRef.current = tx;
  const inFlightRef = useRef(false);
  const pendingRef = useRef(false);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);
  const flushRef = useRef<(options?: IdentityDocumentSaveOptions) => void>(() => undefined);

  const setDraft = (next: IdentityDocumentDraft) => {
    draftRef.current = next;
    setDraftState(next);
  };
  const setServerErrors = (next: IdentityDocumentErrors) => {
    serverErrorsRef.current = next;
    setServerErrorsState(next);
  };

  // A newer server state replaces the form unless staff typed over the last
  // known one; an older one (a reload that overtook a later save) is ignored.
  // A cleared document after a known one («Убрать данные GwG») starts the form
  // over: nothing typed before is kept or stored again.
  useEffect(() => {
    if (identityDocumentSourceIsStale(sourceAt, baselineAtRef.current)) return;
    const reset = identityDocumentSourceIsReset(sourceAt, baselineAtRef.current);
    const previous = baselineRef.current;
    baselineRef.current = saved;
    baselineAtRef.current = reset ? null : sourceAt ?? baselineAtRef.current;
    setBaseline(saved);
    setMarks(null);
    if (reset) {
      if (timerRef.current !== null) clearTimeout(timerRef.current);
      timerRef.current = null;
      pendingRef.current = false;
      serverErrorsRef.current = {};
      setServerErrorsState({});
      setSaveState("idle");
      setError("");
    }
    const current = draftRef.current;
    const next = !reset && identityDocumentDraftChanged(current, previous) ? current : saved;
    draftRef.current = next;
    setDraftState(next);
  }, [saved, sourceAt]);

  const clearTimer = () => {
    if (timerRef.current !== null) clearTimeout(timerRef.current);
    timerRef.current = null;
  };

  /**
   * Stores what is unsaved now, one save at a time: a call during a save
   * runs once that save is answered, with the values typed by then. Runs
   * after the form is gone too (unmount, page leave).
   */
  const flush = useCallback((options: IdentityDocumentSaveOptions & { reveal?: boolean } = {}) => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    if (inFlightRef.current) {
      pendingRef.current = true;
      return;
    }
    const current = draftRef.current;
    const stored = baselineRef.current;
    if (!identityDocumentDraftChanged(current, stored)) return;
    // A field the server refused keeps its stored value until it is edited.
    const refused = Object.keys(serverErrorsRef.current) as IdentityDocumentField[];
    const typed = refused.reduce<IdentityDocumentDraft>((next, field) => ({ ...next, [field]: stored[field] }), current);
    const sendable = identityDocumentSavableDraft(typed, stored, rulesRef.current);
    if (options.reveal && sendable !== current && mountedRef.current) setShowAll(true);
    if (!sendable || !identityDocumentDraftChanged(sendable, stored)) return;
    const input = identityDocumentInput(sendable);
    const sent = draftOfInput(input);
    inFlightRef.current = true;
    if (mountedRef.current) {
      setSaveState("saving");
      setError("");
    }
    const keepalive = options.keepalive ? { keepalive: true } : undefined;
    void saveRef.current(input, keepalive)
      .then((response) => {
        const answer = isSource(response) ? identityDocumentDraft(response) : sent;
        baselineRef.current = answer;
        if (isSource(response) && response.id_data_entered_at) baselineAtRef.current = response.id_data_entered_at;
        // What was sent is shown as stored ("fa 12" → "FA 12"); later typing stays.
        if (!identityDocumentDraftChanged(draftRef.current, sent)) draftRef.current = answer;
        if (!mountedRef.current) return;
        setBaseline(answer);
        if (isSource(response)) setMarks(response);
        setDraftState(draftRef.current);
        // A field the server refused before stays marked: it was not sent.
        setSaveState("saved");
      })
      .catch((saveError: unknown) => {
        const field = identityDocumentServerError(saveError);
        if (field?.field) {
          serverErrorsRef.current = { ...serverErrorsRef.current, [field.field]: field.code } as IdentityDocumentErrors;
        }
        if (!mountedRef.current) return;
        if (field?.field) {
          setServerErrorsState(serverErrorsRef.current);
          setError("");
        } else {
          setError(saveError instanceof Error && saveError.message ? saveError.message : txRef.current("Не удалось сохранить", "Speichern fehlgeschlagen"));
        }
        setSaveState("error");
      })
      .finally(() => {
        inFlightRef.current = false;
        if (pendingRef.current) {
          pendingRef.current = false;
          flushRef.current({ keepalive: options.keepalive });
        }
      });
  }, []);
  flushRef.current = flush;

  /** Stores the edits a moment after the last one (typing, a list choice, a calendar pick). */
  const schedule = () => {
    clearTimer();
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      flush();
    }, IDENTITY_AUTOSAVE_DELAY_MS);
  };

  // Folding the card keeps the form; leaving the step, closing the wizard or
  // the page stores what is still unsaved, without waiting for the timer.
  useEffect(() => {
    mountedRef.current = true;
    const leavePage = () => flush({ keepalive: true });
    const hidePage = () => {
      if (document.visibilityState === "hidden") flush({ keepalive: true });
    };
    window.addEventListener("pagehide", leavePage);
    window.addEventListener("beforeunload", leavePage);
    document.addEventListener("visibilitychange", hidePage);
    return () => {
      window.removeEventListener("pagehide", leavePage);
      window.removeEventListener("beforeunload", leavePage);
      document.removeEventListener("visibilitychange", hidePage);
      mountedRef.current = false;
      flush();
    };
  }, [flush]);

  const clientErrors = identityDocumentFieldErrors(draft, { today, birthDate });
  const changed = identityDocumentDraftChanged(draft, baseline);
  const blocked = Object.keys(clientErrors).length > 0 || Object.keys(serverErrors).length > 0;
  useInAppNavigationBlocker(!disabled && (changed || saveState === "saving"));
  const fieldError = (field: IdentityDocumentField) => {
    const server = serverErrors[field];
    if (server) return identityFieldErrorText(server, tx);
    const client = clientErrors[field];
    return client && (showAll || touched.has(field)) ? identityFieldErrorText(client, tx) : "";
  };
  const touch = (field: IdentityDocumentField) => () =>
    setTouched((current) => (current.has(field) ? current : new Set(current).add(field)));
  const patch = (next: Partial<IdentityDocumentDraft>) => {
    setSaveState((state) => (state === "saved" ? "idle" : state));
    const keys = Object.keys(next) as IdentityDocumentField[];
    if (keys.some((key) => key in serverErrorsRef.current)) {
      const rest = { ...serverErrorsRef.current };
      for (const key of keys) delete rest[key];
      setServerErrors(rest);
    }
    setDraft({ ...draftRef.current, ...next });
    schedule();
  };

  const saveOnLeave = (event: FocusEvent<HTMLDivElement>) => {
    const next = event.relatedTarget;
    if (next instanceof Element && (event.currentTarget.contains(next) || next.closest(POPUP_SELECTOR))) return;
    flush({ reveal: true });
  };

  const status = identityDocumentStatus(draft, { today, scans: scanCount, errors: { ...clientErrors, ...serverErrors } });
  const entered = identityDocumentEnteredLine(marks ?? source, tx);
  // The lead may type the data in the cabinet (owner 2026-11-10): until staff
  // saved them here, they are the client's and need a look at the scan.
  const typedInForm = clientMayType && !entered && Boolean(source?.id_document_number || source?.id_valid_until);
  // Typed by staff in the client's form: named so, never «клиентом» (QA F-C5).
  const typedByStaff = typedInForm && typedByStaffInClientForm;
  const typedByClient = typedInForm && !typedByStaffInClientForm;
  const errorId = (field: IdentityDocumentField) => `${fieldId}-${field}-error`;
  const described = (field: IdentityDocumentField) => (fieldError(field) ? errorId(field) : undefined);

  return (
    <div className="space-y-2.5" data-testid={testId} onBlur={saveOnLeave}>
      <IdentityDocumentStatusChip status={status} tx={tx} testId={`${testId}-status`} noScanText={noScanText} />
      {confirmationPending && status.kind === "complete" ? (
        <p className="text-xs font-medium leading-5 text-amber-700 dark:text-amber-300" data-testid={`${testId}-confirm-hint`}>
          {tx(
            "Остался шаг: нажмите «Подтвердить документ» у скана выше — без этого документ не считается проверенным.",
            "Ein Schritt fehlt: Klicken Sie beim Scan oben auf «Dokument bestätigen» – sonst gilt der Ausweis nicht als geprüft.",
          )}
        </p>
      ) : null}
      {scans && scans.length > 0 ? (
        <LeadIdentityRecognition
          scans={scans}
          draft={draft}
          onApply={(next) => {
            for (const field of Object.keys(next) as IdentityDocumentField[]) touch(field)();
            patch(next);
          }}
          holder={holder}
          onApplyHolder={onApplyHolder}
          tx={tx}
          lang={lang}
          disabled={disabled}
          testId={`${testId}-recognition`}
        />
      ) : null}
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <FormField label={tx("Вид документа", "Art des Dokuments")} error={fieldError("type")} errorId={errorId("type")} onBlur={touch("type")}>
          <NativeComboboxSelect
            className={cn(identitySelectClass, fieldError("type") && "border-destructive")}
            name="id_document_type"
            value={draft.type}
            disabled={disabled}
            aria-label={tx("Вид документа", "Art des Dokuments")}
            aria-invalid={Boolean(fieldError("type"))}
            onChange={(event) => patch({ type: event.target.value })}
          >
            <option value="">{tx("Не указано", "Nicht angegeben")}</option>
            {ID_DOCUMENT_TYPES.map((value) => (
              <option key={value} value={value}>
                {idDocumentTypeLabel(value, tx)}
              </option>
            ))}
          </NativeComboboxSelect>
        </FormField>
        <FormField label={tx("Номер документа", "Dokumentnummer")} error={fieldError("number")} errorId={errorId("number")} onBlur={touch("number")}>
          <Input
            className={cn(identityInputClass, "uppercase")}
            name="id_document_number"
            autoComplete="off"
            maxLength={60}
            value={draft.number}
            disabled={disabled}
            aria-invalid={Boolean(fieldError("number"))}
            aria-describedby={described("number")}
            onChange={(event) => patch({ number: event.target.value })}
          />
        </FormField>
        <FormField label={tx("Кем выдан", "Ausstellende Behörde")} error={fieldError("authority")} errorId={errorId("authority")} onBlur={touch("authority")}>
          <Input
            className={identityInputClass}
            name="id_issuing_authority"
            maxLength={200}
            value={draft.authority}
            disabled={disabled}
            aria-invalid={Boolean(fieldError("authority"))}
            aria-describedby={described("authority")}
            onChange={(event) => patch({ authority: event.target.value })}
          />
        </FormField>
        <FormField label={tx("Страна выдачи", "Ausstellungsland")} error={fieldError("country")} errorId={errorId("country")} onBlur={touch("country")}>
          <CountrySelect
            value={draft.country}
            lang={lang}
            className={cn(identitySelectClass, fieldError("country") && "border-destructive")}
            aria-label={tx("Страна выдачи", "Ausstellungsland")}
            disabled={disabled}
            onChange={(code) => patch({ country: code ?? "" })}
          />
        </FormField>
        <FormField label={tx("Дата выдачи", "Ausgestellt am")} error={fieldError("issuedOn")} errorId={errorId("issuedOn")} onBlur={touch("issuedOn")}>
          <Input
            className={identityInputClass}
            type="date"
            name="id_issued_on"
            // No `max`: the picker would keep a future date to itself and the
            // form would say «Сохранено» without it (QA 2026-10-25, F-W2); the
            // rule below names it at the field and the date is not sent.
            value={draft.issuedOn}
            disabled={disabled}
            aria-invalid={Boolean(fieldError("issuedOn"))}
            aria-describedby={described("issuedOn")}
            onChange={(event) => {
              touch("issuedOn")();
              patch({ issuedOn: event.target.value });
            }}
          />
        </FormField>
        <FormField label={tx("Действителен до", "Gültig bis")} error={fieldError("validUntil")} errorId={errorId("validUntil")} onBlur={touch("validUntil")}>
          <Input
            className={identityInputClass}
            type="date"
            name="id_valid_until"
            value={draft.validUntil}
            disabled={disabled}
            aria-invalid={Boolean(fieldError("validUntil")) || status.kind === "expired"}
            aria-describedby={described("validUntil")}
            onChange={(event) => {
              touch("validUntil")();
              patch({ validUntil: event.target.value });
            }}
          />
        </FormField>
      </div>
      {unreadableToggle ? (
        <label className="flex cursor-pointer items-center gap-2 text-sm text-foreground">
          <input
            type="checkbox"
            name="id_document_unreadable"
            className={checkboxClass}
            checked={draft.unreadable}
            disabled={disabled}
            onChange={(event) => patch({ unreadable: event.target.checked })}
          />
          {tx("Документ нечитаем (запросить новый скан)", "Ausweis unleserlich (neuen Scan anfordern)")}
        </label>
      ) : null}
      {status.kind === "expired" ? (
        <p className="text-xs font-medium text-destructive" data-testid={`${testId}-expired`}>
          {tx(
            "Срок действия истёк: данные сохраняются, но подтвердить идентификацию (лист GwG) с этим документом нельзя.",
            "Abgelaufen: Die Daten werden gespeichert, aber die Identifizierung (GwG-Bogen) kann mit diesem Dokument nicht bestätigt werden.",
          )}
        </p>
      ) : null}
      {error ? (
        <p className="text-xs font-medium text-destructive" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap items-center justify-between gap-2">
        {entered ? (
          <StatusChip tone="warning" className="whitespace-normal" data-testid={`${testId}-entered`}>
            <UserRound aria-hidden="true" />
            {entered}
          </StatusChip>
        ) : typedByStaff ? (
          <StatusChip tone="warning" className="whitespace-normal" data-testid={`${testId}-typed-by-staff`}>
            <UserRound aria-hidden="true" />
            {tx("Внесено сотрудником в анкете клиента", "Von Mitarbeitenden im Formular des Kunden erfasst")}
          </StatusChip>
        ) : typedByClient ? (
          <StatusChip tone="warning" className="whitespace-normal" data-testid={`${testId}-typed-by-client`}>
            <UserRound aria-hidden="true" />
            {tx("Внесено клиентом в кабинете", "Vom Kunden im Kabinett eingetragen")}
          </StatusChip>
        ) : null}
        <div className="flex min-h-8 items-center gap-2" aria-live="polite">
          {saveState === "saving" ? (
            <span className="inline-flex items-center gap-1 text-xs text-muted-foreground" role="status" data-testid={`${testId}-saving`}>
              <LoaderCircle aria-hidden className="size-3.5 animate-spin" />
              {tx("Сохранение…", "Wird gespeichert…")}
            </span>
          ) : changed ? (
            <>
              <span className={cn("text-xs font-medium", WARNING_TEXT)} role="status" data-testid={`${testId}-unsaved`}>
                {blocked
                  ? tx("Не сохранено · исправьте поля, отмеченные красным", "Nicht gespeichert · rot markierte Felder korrigieren")
                  : tx("Не сохранено · сохранится автоматически", "Nicht gespeichert · wird automatisch gespeichert")}
              </span>
              <Button
                type="button"
                size="sm"
                variant="default"
                className="h-8 rounded-lg"
                disabled={disabled}
                onClick={() => {
                  setShowAll(true);
                  flush({ reveal: true });
                }}
                data-testid={`${testId}-save`}
              >
                {tx("Сохранить", "Speichern")}
              </Button>
            </>
          ) : saveState === "saved" ? (
            <span className="inline-flex items-center gap-1 text-xs text-emerald-700 dark:text-emerald-300" role="status" data-testid={`${testId}-saved`}>
              <Check aria-hidden className="size-3.5" />
              {tx("Сохранено", "Gespeichert")}
            </span>
          ) : null}
        </div>
      </div>
    </div>
  );
}

/** The status of a person's stored document, for the collapsed card. */
function storedStatus(person: LeadRepresentative, today: string) {
  const draft = identityDocumentDraft(person);
  return identityDocumentStatus(draft, {
    today,
    scans: person.identity_documents.length,
    errors: identityDocumentFieldErrors(draft, { today, birthDate: person.date_of_birth }),
  });
}

/**
 * The person's own PEP and sanctions answers of the cabinet (block R), read-only
 * next to the person (QA 2026-11-10, A-St1): the patient's own stand under
 * «Юридические вопросы», a parent's or a guardian's were shown nowhere outside
 * the form of the enhanced check. `enteredByStaff`: the answers were typed by
 * staff in the client's form (the server's marker), else in the cabinet.
 */
export function RepresentativeLegalAnswers({
  person,
  enteredByStaff,
  tx,
}: {
  person: Pick<LeadRepresentative, "id" | "pep_self" | "pep_related" | "sanctions_links">;
  enteredByStaff: boolean;
  tx: Tx;
}) {
  const rows: Array<[string, boolean | null | undefined]> = [
    [tx("Политически значимое лицо (PEP)", "Politisch exponierte Person (PeP)"), person.pep_self],
    [tx("Член семьи или близкое лицо PEP", "Familienmitglied oder nahestehende Person einer PeP"), person.pep_related],
    [tx("Связи с лицами под санкциями", "Verbindungen zu sanktionierten Personen"), person.sanctions_links],
  ];
  // An older server sends no answers of the person at all.
  if (rows.every(([, answer]) => answer === undefined)) return null;
  const answered = rows.some(([, answer]) => typeof answer === "boolean");
  return (
    <div
      className="space-y-1.5 rounded-lg border border-border/60 bg-muted/20 p-3 text-xs leading-5"
      data-testid={`lead-representative-legal-answers-${person.id}`}
    >
      <p className="font-medium text-foreground">
        {tx("Юридические вопросы: ответы этого лица", "Rechtliche Fragen: eigene Angaben dieser Person")}
      </p>
      <ul className="space-y-0.5">
        {rows.map(([label, answer]) => (
          <li key={label} className="flex flex-wrap items-baseline justify-between gap-x-3">
            <span className="text-muted-foreground">{label}</span>
            <span className={answer === true ? "font-medium text-amber-700 dark:text-amber-300" : "text-foreground"}>
              {answer === true ? tx("Да", "Ja") : answer === false ? tx("Нет", "Nein") : tx("Не отвечено", "Nicht beantwortet")}
            </span>
          </li>
        ))}
      </ul>
      {answered ? (
        <p className="text-muted-foreground">
          {enteredByStaff
            ? tx("Внесено сотрудником в анкете клиента", "Von Mitarbeitenden im Formular des Kunden erfasst")
            : tx("Ответы даны в кабинете клиента", "Im Kundenportal beantwortet")}
        </p>
      ) : null}
    </div>
  );
}

function RepresentativeForm({
  leadId,
  person,
  custody,
  renderFiles,
  tx,
  lang,
  disabled,
  today,
  onSaved,
  onUploaded,
  onApplyHolder,
  legalAnswersByStaff,
}: {
  /** Staff typed the block-R answers in the client's form (marker `representative_questions`). */
  legalAnswersByStaff: boolean;
  leadId: string;
  person: LeadRepresentative;
  custody: LeadCustody | null | undefined;
  /** Takes the person's data staff ticked in the scan's proposal; without it they are only compared. */
  onApplyHolder?: (patch: RecognitionHolderPatch) => void;
  /** The person's own uploads of a kind (identity scan, power of attorney), under the person's card. */
  renderFiles?: (person: LeadRepresentative, kind: RepresentativeUploadKind) => ReactNode;
  tx: Tx;
  lang: string;
  disabled: boolean;
  today: string;
  onSaved: () => void;
  onUploaded: () => void;
}) {
  const status = storedStatus(person, today);
  // A card that needs something stays open; a complete one is folded.
  const [open, setOpen] = useState(status.kind !== "complete");
  const fileCount = person.identity_documents.length + person.authority_documents.length;
  return (
    <details
      className="group/representative overflow-hidden rounded-xl border border-border bg-card text-foreground"
      open={open}
      onToggle={(event) => setOpen(event.currentTarget.open)}
      data-testid={`lead-representative-id-card-${person.id}`}
    >
      <summary className="flex cursor-pointer list-none flex-wrap items-center gap-2 px-3 py-2.5 text-sm transition-colors hover:bg-muted/30 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
        <UserRound aria-hidden="true" className="size-4 shrink-0" />
        <span className="font-semibold text-foreground">{representativeName(person) || "—"}</span>
        <StatusChip className={cn(PARENT_ROLE_CHIP_CLASS, "whitespace-normal")}>{representativeRoleLabel(person, tx)}</StatusChip>
        {fileCount > 0 ? (
          <StatusChip tone="info">
            <Files aria-hidden="true" />
            {tx("Файлов", "Dateien")}: {fileCount}
          </StatusChip>
        ) : null}
        {!open ? (
          <IdentityDocumentStatusChip
            status={status}
            tx={tx}
            testId={status.kind === "expired" ? `lead-representative-id-expired-${person.id}` : `lead-representative-id-summary-${person.id}`}
          />
        ) : null}
        <ChevronDown aria-hidden="true" className={cn("ml-auto size-4 shrink-0 text-muted-foreground transition-transform", open && "rotate-180")} />
      </summary>
      <div className="space-y-3 border-t border-border/50 p-3 [&>[data-testid^=lead-representative-id-data]]:rounded-lg [&>[data-testid^=lead-representative-id-data]]:bg-card [&>[data-testid^=lead-representative-id-data]]:p-3">
        {/* First the scan, then the data read from it. */}
        <LeadRepresentativeUploads
          leadId={leadId}
          person={person}
          custody={custody}
          tx={tx}
          disabled={disabled}
          renderFiles={renderFiles}
          onUploaded={onUploaded}
        />
        <LeadIdentityDocumentDataForm
          source={person}
          tx={tx}
          lang={lang}
          disabled={disabled}
          today={today}
          birthDate={person.date_of_birth}
          scanCount={person.identity_documents.length}
          scans={person.identity_documents.map((file) => ({ id: file.id, name: file.file_name }))}
          holder={{
            lastName: person.last_name,
            firstName: person.first_name,
            birthDate: person.date_of_birth,
            citizenships: person.citizenships,
          }}
          onApplyHolder={onApplyHolder}
          clientMayType={person.id_data_typed_by_client === true}
          testId={`lead-representative-id-data-${person.id}`}
          save={async (input, options) => {
            const stored = await saveRepresentativeIdentityDocumentData(leadId, person.id, input, options);
            onSaved();
            return stored;
          }}
        />
        <RepresentativeLegalAnswers person={person} enteredByStaff={legalAnswersByStaff} tx={tx} />
      </div>
    </details>
  );
}

/**
 * Staff's identity document data next to the scan list of the documents
 * step: the patient's document (replaces the old "valid until" field) and one
 * card per representative the cabinet or staff named. Each card goes scan →
 * data → done, with one status line.
 */
export function LeadIdentityDocumentData({
  leadId,
  intake,
  fallbackValidUntil = "",
  tx,
  lang,
  disabled = false,
  patientScans,
  patientScanIds = null,
  patientScanFiles,
  patientBirthDate = null,
  patientScanConfirmed = null,
  patientHolder,
  onApplyPatientHolder,
  minor = false,
  representativeFiles,
  onApplyRepresentativeHolder,
  today = appDateKey(),
  onSaved,
  onUploaded,
  patientNoScanText,
}: {
  /**
   * Said instead of «сначала загрузите документ» where the patient's own scan
   * cannot be uploaded (the lead card of Sales, QA 2026-11-10): who uploads it.
   */
  patientNoScanText?: string;
  leadId: string;
  intake: LeadPortalIntake | null;
  fallbackValidUntil?: string;
  tx: Tx;
  lang: string;
  disabled?: boolean;
  /**
   * The patient's own scans, right above the patient's form — never under a
   * representative's card (QA 2026-10-10: the patient's pass.pdf looked like
   * the representative's).
   */
  patientScans?: ReactNode;
  /**
   * The ids of the scans `patientScans` lists; `null` when unknown. The
   * lead's own cabinet uploads not among them are listed here too and count
   * as the scan (QA 2026-10-22: «Файл не загружен» next to the lead's
   * pass-front.pdf).
   */
  patientScanIds?: readonly string[] | null;
  /**
   * The files offered for «Распознать со скана», named as `patientScans`
   * lists them; the scans of `patientScanIds` without a name when not given.
   */
  patientScanFiles?: readonly RecognitionScan[];
  patientBirthDate?: string | null;
  /** The server's `identity_document_verified`: false while a scan waits for «Подтвердить документ»; null when unknown. */
  patientScanConfirmed?: boolean | null;
  /** The patient's own data in the form, compared with what the scan says. */
  patientHolder?: RecognitionHolderCurrent;
  /** Takes the patient's data staff ticked in the scan's proposal (the wizard's fields). */
  onApplyPatientHolder?: (patch: RecognitionHolderPatch) => void;
  /** Takes a representative's data staff ticked in the scan's proposal (owner 2026-11-10). */
  onApplyRepresentativeHolder?: (person: LeadRepresentative, patch: RecognitionHolderPatch) => void;
  /** Minor leads are identified via their legal representatives; put representatives first and fold the child ID. */
  minor?: boolean;
  /** A representative's own uploads of a kind, under that person's card. */
  representativeFiles?: (person: LeadRepresentative, kind: RepresentativeUploadKind) => ReactNode;
  today?: string;
  /** After a save: reload the portal state and the risk assessment. */
  onSaved: () => void;
  /** After staff uploaded a representative's file; `onSaved` when not given. */
  onUploaded?: () => void;
}) {
  // The role may not read the GwG data: only the scans.
  if (intake?.identification_hidden) return patientScans ? <>{patientScans}</> : null;
  const representatives = intake?.representation?.representatives ?? [];
  const listed = new Set(patientScanIds ?? []);
  const cabinetScans = (intake?.identity_documents ?? []).filter((file) => !listed.has(file.id));
  const patientScanCount = patientScanIds ? patientScanIds.length + cabinetScans.length : null;
  const patientSection = (
    <div className="space-y-3">
      {!minor && representatives.length > 0 ? (
        <h4><SectionHeading icon={IdCardLanyard}>{patientBirthDate && isMinor(patientBirthDate, new Date()) ? tx("Документ ребёнка", "Ausweis des Kindes") : tx("Документ пациента", "Ausweis des Patienten")}</SectionHeading></h4>
      ) : null}
      {patientScans ? <div data-testid="lead-id-patient-scans">{patientScans}</div> : null}
      {cabinetScans.length > 0 ? (
        <ul className="space-y-1 text-xs" data-testid="lead-id-cabinet-scans">
          {cabinetScans.map((file) => (
            <li key={file.id} className="flex flex-wrap items-baseline gap-x-2">
              <span className="font-medium text-foreground [overflow-wrap:anywhere]">{file.file_name || "—"}</span>
              {file.uploaded_at ? <span className="text-muted-foreground">{formatAppDate(file.uploaded_at)}</span> : null}
              <span className="text-muted-foreground">{tx("Из кабинета", "Aus dem Kundenkabinett")}</span>
            </li>
          ))}
        </ul>
      ) : null}
      <LeadIdentityDocumentDataForm
        // Another lead: a fresh form (the stored baseline and entry time are per lead).
        key={leadId}
        noScanText={patientNoScanText}
        source={intake?.identification ?? null}
        fallbackValidUntil={fallbackValidUntil}
        tx={tx}
        lang={lang}
        disabled={disabled}
        today={today}
        birthDate={patientBirthDate}
        scanCount={patientScanCount}
        confirmationPending={patientScanConfirmed === false && (patientScanCount ?? 0) > 0}
        scans={[
          ...(patientScanFiles ?? (patientScanIds ?? []).map((id) => ({ id, name: "" }))),
          ...cabinetScans.map((file) => ({ id: file.id, name: file.file_name })),
        ]}
        holder={patientHolder}
        onApplyHolder={onApplyPatientHolder}
        clientMayType
        typedByStaffInClientForm={intake?.marker_kinds?.identification === "staff"}
        testId="lead-id-data"
        save={async (input, options) => {
          const stored = await saveLeadIdentityDocumentData(leadId, input, options);
          onSaved();
          return stored;
        }}
      />
    </div>
  );

  const representativesSection = representatives.length > 0 ? (
    <div className="space-y-2" data-testid="lead-representatives-id-data">
      <h4 className="flex items-center gap-2 text-sm font-semibold text-foreground">
        <SectionHeading icon={Folders}>
          {minor
            ? tx("Документы родителей или законных представителей", "Ausweise der Eltern bzw. gesetzlichen Vertreter")
            : tx("Документы представителей", "Ausweise der Vertreter")}
        </SectionHeading>
      </h4>
      {representatives.map((person) => (
        <RepresentativeForm
          key={person.id}
          leadId={leadId}
          person={person}
          custody={intake?.representation?.custody}
          renderFiles={representativeFiles}
          tx={tx}
          lang={lang}
          disabled={disabled}
          today={today}
          onSaved={onSaved}
          onUploaded={onUploaded ?? onSaved}
          onApplyHolder={onApplyRepresentativeHolder ? (patch) => onApplyRepresentativeHolder(person, patch) : undefined}
          legalAnswersByStaff={intake?.marker_kinds?.representative_questions === "staff"}
        />
      ))}
    </div>
  ) : null;

  if (minor) {
    const childHasDocumentOrData = Boolean(
      (patientScanCount ?? 0) > 0
      || intake?.identification?.id_document_number?.trim()
      || intake?.identification?.id_document_type?.trim(),
    );
    // The cabinet sends the child's request only with the child's scan
    // (`id_document_upload`): the same word here (QA T9-14).
    const childScanMissing = patientScanCount !== null
      ? patientScanCount === 0
      : (intake?.identity_documents ?? []).length === 0;
    return (
      <div className="space-y-3" data-testid="lead-identity-document-data">
        {representativesSection}
        {representatives.length === 0 ? (
          <p className="text-xs leading-5 text-muted-foreground">
            {tx(
              "Для несовершеннолетнего личность подтверждается по документам родителей или опекуна. Сначала добавьте представителя выше.",
              "Bei Minderjährigen erfolgt die Identifizierung über die Ausweise der Eltern bzw. des Vormunds. Erfassen Sie zuerst oben eine Vertretung.",
            )}
          </p>
        ) : null}
        <details
          className="rounded-xl border border-border/60 bg-muted/15 px-3 py-2.5"
          open={childHasDocumentOrData || undefined}
          data-testid="lead-minor-child-id-disclosure"
        >
          <summary className="cursor-pointer select-none text-xs font-medium text-muted-foreground hover:text-foreground">
            {tx("Документ ребёнка", "Ausweisdokument des Kindes")}
            {childScanMissing ? (
              <StatusChip tone="warning" className="ml-2 align-middle" data-testid="lead-minor-child-id-required">
                {tx("Обязательно", "Erforderlich")}
              </StatusChip>
            ) : null}
          </summary>
          <div className="mt-3">{patientSection}</div>
        </details>
      </div>
    );
  }

  return (
    <div className="space-y-3" data-testid="lead-identity-document-data">
      {patientSection}
      {representativesSection}
    </div>
  );
}
