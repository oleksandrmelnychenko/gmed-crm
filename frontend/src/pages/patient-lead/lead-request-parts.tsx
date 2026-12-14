import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { SectionHeading } from "@/components/ui/section-heading";
import { createContext, memo, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import {
  ArrowRight,
  Check,
  CircleAlert,
  FileText,
  Info,
  LoaderCircle,
  Lock,
  Trash2,
  type LucideIcon,
  Upload,
} from "lucide-react";
import { useCabinetStaffMode } from "./lead-request-staff-mode";
import { StaffConsentRecordFields } from "./lead-request-staff-consent";
import type { StaffConsentRecord } from "./lead-request-api";

import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { checkboxClass, selectClass } from "@/components/record-workspace/primitives/design-tokens";
import { ApiRequestError } from "@/lib/api";
import { formatPortalTimestamp } from "@/lib/portal-datetime";
import { useUnsavedGuard } from "@/lib/use-unsaved-guard";
import { cn } from "@/lib/utils";

import {
  giveLeadConsent,
  revokeLeadConsent,
  type LeadRequest,
  type LeadRequestDocument,
} from "./lead-request-api";
import {
  LEAD_UPLOAD_ACCEPT,
  consentGiven,
  isReusedIdentityDocument,
  type PersonalField,
  type RefusedIdentityCopy,
  type SaveState,
} from "./lead-request-model";
import type { CabinetTarget } from "./lead-request-field-target";
import { SECTION_ANCHORS, type SectionAnchor, type StepId } from "./lead-request-steps";
import type { LeadRequestText } from "./lead-request-text";
import { sameDraftValue } from "./lead-request-autosave";
import { useServerConflictDismiss, useServerConflictNotice } from "./lead-request-server-sync";

export async function runWithCleanup<Result>(task: () => Promise<Result>, cleanup: () => void): Promise<Result> {
  try {
    return await task();
  } finally {
    cleanup();
  }
}

export type Step = StepId;

export { SECTION_ANCHORS, type SectionAnchor };

export type CabinetGoTo = (step: StepId, target?: CabinetTarget) => void;

export const CabinetGoToContext = createContext<CabinetGoTo | null>(null);

export function GoToSectionButton({
  step,
  anchor,
  field,
  label,
  testId,
}: {
  step: StepId;
  anchor: SectionAnchor;
  field?: string;
  label: string;
  testId?: string;
}) {
  const goTo = useContext(CabinetGoToContext);
  if (!goTo) return null;
  return (
    <Button
      type="button"
      variant="outline"
      size="sm"
      className="mt-2 h-auto min-h-11 w-full max-w-full justify-center gap-1.5 whitespace-normal py-2 text-center leading-snug sm:min-h-9 sm:w-auto sm:justify-start sm:py-1.5 sm:text-left"
      data-testid={testId}
      data-target-step={step}
      data-target-anchor={anchor}
      onClick={() => goTo(step, { anchor, field })}
    >
      {label}
      <ArrowRight aria-hidden="true" className="size-3.5 shrink-0" />
    </Button>
  );
}

export const MissingShownContext = createContext(false);

export const ConsentNoteAboveContext = createContext(false);

export const StepMissingContext = createContext<{ keys: ReadonlySet<string>; message: string } | null>(null);

const FIELD_ID_PREFIX = "lead-request-";

export function useStepMissingError(id: string): string | undefined {
  const missing = useContext(StepMissingContext);
  if (!missing || !id.startsWith(FIELD_ID_PREFIX)) return undefined;
  return missing.keys.has(id.slice(FIELD_ID_PREFIX.length)) ? missing.message : undefined;
}

export function errorBody(error: unknown): Record<string, unknown> | null {
  return error instanceof ApiRequestError && error.body ? (error.body as Record<string, unknown>) : null;
}

export function errorMessage(error: unknown, text?: LeadRequestText): string {
  if (text) {
    const body = errorBody(error);
    const code = typeof body?.code === "string" ? body.code : error instanceof ApiRequestError ? error.code : undefined;
    if (code === "health_consent_required") return text.healthConsentRequired;
    if (code === "dob_staff_only") return text.dobStaffOnly;
    if (code === "lead_request_guardian_only") return text.guardianOnly;
    if (code === "request_already_sent") return text.sentChangeRefused;
    if (error instanceof ApiRequestError && error.status === 413) return text.errors.file_too_large;
    if (code === "too_many_documents" && typeof body?.max_documents === "number") return text.tooManyDocuments(body.max_documents);
    if (code === "unsupported_file_type" && body?.format === "heic") return text.errors.heic_not_supported;
    return (code && text.errors[code]) || text.errors.request_failed;
  }
  return error instanceof Error ? error.message : String(error);
}

export type RequestQueue = <Result>(task: () => Promise<Result>) => Promise<Result>;

export function createRequestQueue(): RequestQueue {
  let tail: Promise<unknown> = Promise.resolve();
  let writesTail: Promise<unknown> = Promise.resolve();
  let uploadBatches = 0;
  const run = <Result,>(task: () => Promise<Result>, upload: boolean) => {
    const result = tail.then(task);
    tail = result.catch(() => undefined);
    if (upload) {
      uploadBatches += 1;
      void tail.then(() => { uploadBatches -= 1; });
    } else {
      writesTail = tail;
    }
    return result;
  };
  const enqueue: RequestQueue = (task) => run(task, false);
  queueLanes.set(enqueue, {
    upload: (task) => run(task, true),
    read: (task) => writesTail.then(task),
    uploading: () => uploadBatches > 0,
  });
  return enqueue;
}

type QueueLanes = { upload: RequestQueue; read: RequestQueue; uploading: () => boolean };
const queueLanes = new WeakMap<RequestQueue, QueueLanes>();

export function enqueueUploadBatch<Result>(enqueue: RequestQueue, task: () => Promise<Result>): Promise<Result> {
  const lanes = queueLanes.get(enqueue);
  return lanes ? lanes.upload(task) : enqueue(task);
}

export async function readAfterWrites<Result>(
  enqueue: RequestQueue,
  task: () => Promise<Result>,
): Promise<{ result: Result; uploadsPending: boolean }> {
  const lanes = queueLanes.get(enqueue);
  if (!lanes) return { result: await enqueue(task), uploadsPending: false };
  const uploadsPending = lanes.uploading();
  return { result: await lanes.read(task), uploadsPending };
}

export function useRequestQueue(): RequestQueue {
  return useState(createRequestQueue)[0];
}

export type AutosaveFlush = {
  save: () => Promise<boolean>;
  version: () => string | undefined;
  held?: () => boolean;
};
export const AutosaveFlushContext = createContext<Set<AutosaveFlush> | null>(null);

export const StepRefusedEntryContext = createContext<((key: object, refused: boolean) => void) | null>(null);

export type RequestPatch = (update: (current: LeadRequest) => LeadRequest) => void;
export const RequestPatchContext = createContext<RequestPatch | null>(null);

export function useRequestPatch(onChange: (request: LeadRequest) => void, request: LeadRequest): RequestPatch {
  const patch = useContext(RequestPatchContext);
  const latest = useRef(request);
  useLayoutEffect(() => {
    latest.current = request;
  }, [request]);
  return useCallback<RequestPatch>((update) => {
    if (patch) patch(update);
    else onChange(update(latest.current));
  }, [patch, onChange]);
}
export const AutosaveSavedContext = createContext<(() => void) | null>(null);
export const SaveBlockedContext = createContext(0);
/** «Шаг N из M» of the open step, shown in every step footer. */
export const StepPositionContext = createContext<string | null>(null);
/** The shown step's name: a section titled the same does not repeat it under the phone's step line. */
export const StepNameContext = createContext<string | null>(null);

export function runDraftSave<Result>(enqueue: RequestQueue, fields: ReadonlySet<string>, task: () => Promise<Result>) {
  return fields.size === 0 ? task() : enqueue(task);
}

const AUTOSAVE_DELAY_MS = 700;

export function useAutosave<Draft>(draft: Draft, save: (snapshot: Draft) => Promise<boolean> | boolean) {
  const flushers = useContext(AutosaveFlushContext);
  const onSaved = useContext(AutosaveSavedContext);
  const onSavedRef = useRef(onSaved);
  const latest = useRef({ draft, save });
  const flushed = useRef<{ draft: Draft } | null>(null);
  useLayoutEffect(() => {
    onSavedRef.current = onSaved;
    latest.current = { draft, save };
  }, [onSaved, draft, save]);
  const track = useUnsavedGuard(draft, save);

  useEffect(() => {
    const saveLatest = async () => {
      while (true) {
        const current = latest.current;
        try {
          if (!(await track(current.draft, current.save(current.draft)))) return false;
          flushed.current = { draft: current.draft };
        } catch {
          return false;
        }
        if (Object.is(current.draft, latest.current.draft) || sameDraftValue(current.draft, latest.current.draft)) return true;
      }
    };
    const flush: AutosaveFlush = { save: saveLatest, version: () => JSON.stringify(latest.current.draft) };
    flushers?.add(flush);
    return () => { flushers?.delete(flush); };
  }, [flushers, track]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      flushed.current = null;
      void Promise.resolve(track(draft, save(draft)))
        .then((saved) => {
          if (saved) onSavedRef.current?.();
        })
        .catch(() => undefined);
    }, AUTOSAVE_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [draft, save, track]);

  useEffect(() => () => {
    if (flushed.current && (Object.is(flushed.current.draft, latest.current.draft) || sameDraftValue(flushed.current.draft, latest.current.draft))) return;
    void Promise.resolve(latest.current.save(latest.current.draft)).catch(() => undefined);
  }, []);
}

export function CabinetSection({
  title,
  icon,
  accessory,
  children,
  className,
  compact: compactProp,
}: {
  title: ReactNode;
  icon?: LucideIcon;
  accessory?: ReactNode;
  children: ReactNode;
  className?: string;
  compact?: boolean;
}) {
  const sectionIcon = icon ?? FileText;
  const compact = compactProp ?? true;
  const stepName = useContext(StepNameContext);
  const repeatsStepName = !accessory && typeof title === "string" && title === stepName;
  return (
    <section data-cabinet-section className={cn("min-w-0 overflow-x-clip rounded-xl border border-border/60 bg-card", className)}>
      <div data-cabinet-section-header data-repeats-step-name={repeatsStepName || undefined} className={cn("flex flex-wrap items-center justify-between gap-2", compact ? "px-2.5 pt-2.5 sm:px-3 sm:pt-3" : "px-2.5 pt-2.5 sm:px-4 sm:pt-4")}>
        <div className="flex min-w-0 items-center gap-2">
          <h3 className="min-w-0 max-w-full break-words text-sm font-semibold text-foreground"><SectionHeading icon={sectionIcon}>{title}</SectionHeading></h3>
        </div>
        {accessory ? <div className="min-w-0 max-w-full">{accessory}</div> : null}
      </div>
      <div data-cabinet-section-body className={cn("space-y-3", compact ? "p-2.5 sm:p-3" : "p-2.5 sm:p-4")}>{children}</div>
    </section>
  );
}

export function CabinetHint({ children, testId, className }: { children: ReactNode; testId?: string; className?: string }) {
  return (
    <div role="note" data-testid={testId} className={cn("flex min-w-0 items-start gap-2 rounded-lg border border-border bg-muted/40 px-3 py-2 text-xs leading-5 text-muted-foreground", className)}>
      <Info aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

export function ConsentGivenChip({ children }: { children: ReactNode }) {
  return (
    <StatusChip tone="warning">
      <Check aria-hidden="true" className="size-3 shrink-0" />
      {children}
    </StatusChip>
  );
}

export function ConsentNeededNote({ children }: { children: ReactNode }) {
  return (
    <p
      role="note"
      className="flex w-fit max-w-full items-start gap-2 rounded-md border border-amber-200 bg-amber-50 px-2.5 py-1.5 text-xs font-medium leading-5 text-amber-900 dark:border-amber-500/30 dark:bg-amber-500/10 dark:text-amber-200"
      data-testid="lead-request-consent-needed"
    >
      <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
      <span>{children}</span>
    </p>
  );
}

export function StepFooter({
  status,
  children,
}: {
  status?: ReactNode;
  children: ReactNode;
}) {
  const position = useContext(StepPositionContext);
  return (
    <div
      data-cabinet-step-footer=""
      className="sticky bottom-0 z-10 -mx-2.5 mt-auto shrink-0 bg-card sm:-mx-5"
    >
      <div className="lead-step-footer-inner border-t border-border/60 bg-card px-2.5 pt-2.5 pb-[max(0.625rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] sm:px-5 sm:pt-2.5">
        {status || position ? (
          <div className="lead-step-footer-status mb-2 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-xs text-muted-foreground sm:mb-1.5 sm:text-[11px]">
            {position ? <span data-testid="lead-request-step-position" className="max-sm:hidden">{position}</span> : null}
            <span className="ml-auto inline-flex items-center">{status}</span>
          </div>
        ) : null}
        <div className="flex flex-wrap items-center justify-between gap-2">{children}</div>
      </div>
    </div>
  );
}

export function FormField({
  field,
  text,
  error,
  required: requiredProp,
  className,
  label,
  children,
}: {
  field: PersonalField;
  text: LeadRequestText;
  error?: string;
  required?: boolean;
  className?: string;
  label?: string;
  children: ReactNode;
}) {
  const required = requiredProp ?? false;
  return (
    <LabeledField
      id={`lead-request-${field}`}
      label={label ?? text.fields[field]}
      error={error}
      required={required}
      className={className}
    >
      {children}
    </LabeledField>
  );
}

export function RequiredMark() {
  return (
    <span aria-hidden="true" className="ml-0.5 text-destructive">
      {"⁠*"}
    </span>
  );
}

export function LabeledField({
  id,
  label,
  error,
  required: requiredProp,
  question: questionProp,
  className,
  aside,
  children,
}: {
  id: string;
  label: string;
  error?: string;
  required?: boolean;
  question?: boolean;
  className?: string;
  aside?: ReactNode;
  children: ReactNode;
}) {
  const required = requiredProp ?? false;
  const question = questionProp ?? false;
  const stepMissing = useStepMissingError(id);
  const serverChanged = useServerConflictNotice(id);
  const dismissServerChanged = useServerConflictDismiss(id);
  const shownError = error ?? (required ? stepMissing : undefined);
  const labelElement = (
    <label htmlFor={id} data-cabinet-field-label className={cn("block font-mono text-xs font-medium leading-5 text-foreground/75", question && "leading-relaxed")}>
      {label}
      {required ? <RequiredMark /> : null}
    </label>
  );
  return (
    <div className={cn("min-w-0 space-y-1", className)} onFocusCapture={serverChanged ? dismissServerChanged : undefined}>
      {aside ? (
        <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-2 gap-y-1">
          {labelElement}
          {aside}
        </div>
      ) : (
        labelElement
      )}
      {children}
      {shownError ? (
        <p id={`${id}-error`} role="alert" className="text-xs text-destructive">
          {shownError}
        </p>
      ) : null}
      {serverChanged ? (
        <p className="text-xs text-muted-foreground" data-testid={`${id}-server-changed`} role="status">
          {serverChanged}
        </p>
      ) : null}
    </div>
  );
}

export function YesNoSelect({
  id,
  value,
  text,
  onChange,
  keepAnswer: keepAnswerProp,
  className,
  invalid: invalidProp,
}: {
  id: string;
  value: string;
  text: LeadRequestText;
  onChange: (answer: string) => void;
  keepAnswer?: boolean;
  className?: string;
  invalid?: boolean;
}) {
  const keepAnswer = keepAnswerProp ?? false;
  const invalid = invalidProp ?? false;
  return (
    <NativeComboboxSelect
      id={id}
      className={cn(selectClass, className)}
      value={value}
      hidePlaceholderOption={keepAnswer}
      aria-invalid={invalid || undefined}
      aria-describedby={invalid ? `${id}-error` : undefined}
      onChange={(event) => onChange(event.target.value)}
    >
      <option value="">{text.choose}</option>
      <option value="yes">{text.yesNo.yes}</option>
      <option value="no">{text.yesNo.no}</option>
    </NativeComboboxSelect>
  );
}

export function SaveIndicator({ state, text }: { state: SaveState; text: LeadRequestText }) {
  if (state === "idle") return null;
  return (
    <StatusChip
      role="status"
      aria-live="polite"
      data-testid="lead-request-save-state"
      tone={state === "error" ? "error" : state === "saved" ? "success" : "info"}
    >
      {state === "saving" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
      {state === "saved" ? <Check aria-hidden="true" className="size-3.5 text-emerald-600" /> : null}
      {state === "error" ? <CircleAlert aria-hidden="true" className="size-3.5" /> : null}
      {state === "saving" ? text.saving : state === "saved" ? text.saved : text.notSaved}
    </StatusChip>
  );
}

export const ConsentCheckbox = memo(function ConsentCheckbox({
  request,
  purpose,
  text,
  lang,
  label,
  enqueue,
  onChange,
  testId,
  privacyLink: privacyLinkProp,
  invalidText: invalidTextProp,
  withdrawAfterSend: withdrawAfterSendProp,
}: {
  request: LeadRequest;
  purpose: string;
  text: LeadRequestText;
  lang: string;
  label: string;
  enqueue: RequestQueue;
  onChange: (request: LeadRequest) => void;
  testId: string;
  privacyLink?: boolean;
  invalidText?: string | null;
  withdrawAfterSend?: boolean;
}) {
  const privacyLink = privacyLinkProp ?? false;
  const invalidText = invalidTextProp ?? null;
  const withdrawAfterSend = withdrawAfterSendProp ?? false;
  const consent = request.consents[purpose];
  const given = consentGiven(request, purpose);
  const staffMode = useCabinetStaffMode();
  const [recordOpen, setRecordOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const patch = useRequestPatch(onChange, request);

  async function toggle(checked: boolean, recorded: StaffConsentRecord | null = null) {
    if (!consent) return;
    if (staffMode && checked && !recorded) {
      setRecordOpen(true);
      return;
    }
    const afterSend = Boolean(request.submitted_at) && !staffMode;
    if (!checked && !window.confirm(afterSend && withdrawAfterSend ? text.healthConsentWithdrawConfirm : text.consentWithdrawConfirm)) return;
    setBusy(true);
    setError("");
    const withConsent = (givenAt: string | null, withdrawnAt: string | null = null) =>
      patch((current) => ({
        ...current,
        consents: { ...current.consents, [purpose]: { ...(current.consents[purpose] ?? consent), given_at: givenAt, withdrawn_at: withdrawnAt } },
      }));
    await runWithCleanup(async () => {
      try {
        if (checked) {
          const result = await enqueue(() => giveLeadConsent(request.lead_id, purpose, consent.version, lang, recorded));
          withConsent(result.given_at);
          setRecordOpen(false);
        } else {
          const result = await enqueue(() => revokeLeadConsent(request.lead_id, purpose));
          if (result.revoked === false) {
            if (afterSend) setError(text.consentWithdrawNotYours);
            else withConsent(null, new Date().toISOString());
          } else {
            withConsent(null, new Date().toISOString());
          }
        }
      } catch (cause) {
        setError(errorMessage(cause, text));
      }
    }, () => {
      setBusy(false);
    });
  }

  return (
    <div data-testid={testId} className="space-y-1.5">
      <label className="flex min-h-11 cursor-pointer items-start gap-3 rounded-lg border border-border/60 bg-muted/20 p-3 text-sm transition-colors hover:bg-muted/35 has-[:disabled]:cursor-default has-[:disabled]:hover:bg-muted/20 sm:min-h-0 sm:border-transparent sm:bg-transparent sm:p-0 sm:hover:bg-transparent">
        <input
          type="checkbox"
          aria-label={label}
          aria-invalid={invalidText && !given ? true : undefined}
          aria-describedby={invalidText && !given ? `${testId}-error` : undefined}
          className={cn(checkboxClass, "mt-0.5")}
          checked={given || (staffMode && recordOpen)}
          disabled={busy || !consent || (Boolean(request.submitted_at) && given && !staffMode)}
          onChange={(event) => {
            if (staffMode && recordOpen && !given && !event.target.checked) {
              setRecordOpen(false);
              return;
            }
            void toggle(event.target.checked);
          }}
        />
        <span className="min-w-0 leading-relaxed sm:leading-snug">{label}</span>
      </label>
      {privacyLink || (given && consent?.given_at) ? (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 pl-1 sm:pl-7">
          {privacyLink ? (
            <a
              href={`/legal?notice=form&lang=${lang}#privacy`}
              target="_blank"
              rel="noreferrer"
              className="inline-flex min-h-11 items-center py-1 text-xs font-medium text-[var(--brand)] underline underline-offset-4 sm:min-h-0 sm:py-0 pointer-coarse:min-h-11 pointer-coarse:py-1"
            >
              {text.privacyLink}
            </a>
          ) : null}
          {given && consent?.given_at ? (
            <ConsentGivenChip>{text.consentGivenAt(formatPortalTimestamp(consent.given_at))}</ConsentGivenChip>
          ) : null}
        </div>
      ) : null}
      {staffMode && recordOpen && !given ? (
        <StaffConsentRecordFields lang={lang} testId={testId} busy={busy}
          onRecord={(recorded) => void toggle(true, recorded)} onCancel={() => setRecordOpen(false)} />
      ) : null}
      {invalidText && !given && !staffMode ? <p id={`${testId}-error`} role="alert" className="mt-1.5 text-xs font-medium text-destructive">{invalidText}</p> : null}
      {Boolean(request.submitted_at) && given && !staffMode && !withdrawAfterSend ? (
        <p className="mt-1.5 text-xs leading-5 text-muted-foreground" data-testid={`${testId}-after-send`}>{text.consentWithdrawAfterSend}</p>
      ) : null}
      {Boolean(request.submitted_at) && given && !staffMode && withdrawAfterSend ? (
        <div className="mt-2 space-y-2" data-testid={`${testId}-withdraw`}>
          <p className="text-xs leading-5 text-muted-foreground">{text.healthConsentWithdrawHint}</p>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-auto min-h-11 w-full whitespace-normal py-2 text-center leading-snug text-destructive hover:bg-destructive/10 hover:text-destructive sm:min-h-8 sm:w-auto sm:py-1.5 sm:text-left"
            disabled={busy}
            onClick={() => void toggle(false)}
          >
            {text.healthConsentWithdraw}
          </Button>
        </div>
      ) : null}
      {!given && consent?.withdrawn_at && !staffMode ? (
        <p className="mt-1.5 text-xs font-medium leading-5 text-amber-800 dark:text-amber-200" role="status" data-testid={`${testId}-withdrawn`}>
          {text.consentWithdrawnAt(formatPortalTimestamp(consent.withdrawn_at))}
        </p>
      ) : null}
      {error ? <p className="mt-2 text-xs text-destructive">{error}</p> : null}
    </div>
  );
});

export const MissingList = memo(function MissingList({
  title,
  labels,
  testId,
  step,
  fields,
}: {
  title: string;
  labels: readonly string[];
  testId: string;
  step?: StepId;
  fields?: readonly (string | null)[];
}) {
  const goTo = useContext(CabinetGoToContext);
  if (labels.length === 0) return null;
  const seen = new Set<string>();
  const items = labels.flatMap((label, index) => {
    if (seen.has(label)) return [];
    seen.add(label);
    return [{ label, field: fields?.[index] ?? null }];
  });
  return (
    <div
      className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2.5 text-sm text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200"
      data-testid={testId}
    >
      <p className="font-medium">{title}</p>
      <ul className="mt-1.5 space-y-1 text-sm leading-5 sm:mt-1 sm:space-y-0.5 sm:text-[13px]">
        {items.map(({ label, field }) => (
          <li key={label} className="break-words">
            {goTo && step && field ? (
              <MissingItemLink onClick={() => goTo(step, { field })} field={field}>
                {label}
              </MissingItemLink>
            ) : (
              label
            )}
          </li>
        ))}
      </ul>
    </div>
  );
});

export function MissingItemLink({
  field,
  onClick,
  children,
}: {
  field: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      className="inline py-1 text-left leading-6 underline decoration-dotted underline-offset-2 hover:decoration-solid focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:inline sm:min-h-0 sm:py-0"
      data-testid="lead-request-missing-item"
      data-field={field}
      onClick={onClick}
    >
      {children}
    </button>
  );
}

export const FileUploadField = memo(function FileUploadField({
  id,
  label,
  required: requiredProp,
  hint,
  emptyText,
  buttonLabel,
  documents,
  consentReady,
  text,
  enqueue,
  upload,
  remove,
  testId,
}: {
  id: string;
  label: string;
  required?: boolean;
  hint: string;
  emptyText: string;
  buttonLabel: string;
  documents: readonly LeadRequestDocument[];
  consentReady: boolean;
  text: LeadRequestText;
  enqueue: RequestQueue;
  upload: (file: File) => Promise<void>;
  remove: (documentId: string) => Promise<void>;
  testId: string;
}) {
  const required = requiredProp ?? false;
  const [uploading, setUploading] = useState(false);
  const consentNoteAbove = useContext(ConsentNoteAboveContext);
  const [errors, setErrors] = useState<string[]>([]);
  const fileInput = useRef<HTMLInputElement | null>(null);

  async function uploadFiles(files: File[]) {
    if (files.length === 0) return;
    setUploading(true);
    const nextErrors: string[] = [];
    await enqueueUploadBatch(enqueue, async () => {
      for (const file of files) {
        if (file.size === 0) {
          nextErrors.push(text.fileEmpty(file.name));
          continue;
        }
        if (file.size > 25 * 1024 * 1024) {
          nextErrors.push(text.fileTooLarge(file.name));
          continue;
        }
        try {
          await upload(file);
        } catch (cause) {
          nextErrors.push(
            errorBody(cause)?.code === "inquiry_consent_required"
              ? text.identityUploadNeedsConsent
              : `${file.name}: ${errorMessage(cause, text)}`,
          );
        }
      }
    }).finally(() => {
      setErrors(Array.from(new Set(nextErrors)));
      setUploading(false);
    });
  }

  return (
    <div className="space-y-2" data-testid={testId}>
      <p id={`${id}-label`} className="font-mono text-xs font-medium leading-5 text-foreground/75">
        {label}
        {required ? <RequiredMark /> : null}
      </p>
      <input
        ref={fileInput}
        id={`${id}-files`}
        type="file"
        multiple
        accept={LEAD_UPLOAD_ACCEPT}
        className="sr-only"
        aria-labelledby={`${id}-label`}
        disabled={!consentReady || uploading}
        onChange={(event) => {
          const files = Array.from(event.currentTarget.files ?? []);
          event.currentTarget.value = "";
          void uploadFiles(files);
        }}
      />
      <div className="flex flex-wrap items-center gap-2">
        {consentReady ? <StatusChip tone="warning" className="rounded-lg whitespace-normal py-1 text-left">{hint}</StatusChip> : null}
        <Button
          type="button"
          className="cabinet-upload-action h-auto min-h-11 w-full justify-center gap-2 whitespace-normal py-2.5 text-center leading-snug sm:min-h-9 sm:w-auto sm:justify-start sm:py-1.5 sm:text-left"
          disabled={!consentReady || uploading}
          onClick={() => fileInput.current?.click()}
        >
          {uploading ? <LoaderCircle aria-hidden="true" className="size-4 shrink-0 animate-spin" /> : <Upload aria-hidden="true" className="size-4 shrink-0" />}
          {uploading ? text.uploading : buttonLabel}
        </Button>
      </div>
      {!consentReady && !consentNoteAbove ? (
        <ConsentNeededNote>{text.identityUploadNeedsConsent}</ConsentNeededNote>
      ) : null}
      {errors.map((message) => (
        <p key={message} role="alert" className="text-xs text-destructive">
          {message}
        </p>
      ))}
      <UploadedFileList
        documents={documents}
        text={text}
        emptyText={emptyText}
        testId={`${testId}-list`}
        onRemove={(documentId) => {
          setErrors([]);
          void remove(documentId).catch((cause: unknown) => setErrors([errorMessage(cause, text)]));
        }}
      />
    </div>
  );
});

export function SentLockHint({ text, className }: { text: LeadRequestText; className?: string }) {
  return (
    <StatusChip
      tone="success"
      role="note"
      className={cn(
        "items-start gap-2 rounded-lg whitespace-normal px-3 py-2 text-left leading-5",
        className,
      )}
      data-testid="lead-request-sent-locked"
    >
      <Lock aria-hidden="true" className="mt-0.5 size-4 shrink-0" />
      <span className="min-w-0 break-words">{text.sentLockedHint}</span>
    </StatusChip>
  );
}

export function InfoNote({ children, testId }: { children: ReactNode; testId?: string }) {
  return (
    <p className="flex w-fit max-w-full items-start gap-2 rounded-md border border-amber-200 bg-amber-50 px-2.5 py-1.5 text-xs leading-5 text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200" data-testid={testId}>
      <Info aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
      <span>{children}</span>
    </p>
  );
}

export function IdentityDocumentStatusChip({
  documents,
  refusedCount,
  required,
  text,
  testId,
}: {
  documents: readonly LeadRequestDocument[];
  refusedCount: number;
  required: boolean;
  text: LeadRequestText;
  testId?: string;
}) {
  if (documents.length > 0) {
    const reused = documents.every(isReusedIdentityDocument);
    return (
      <StatusChip tone="success" className="max-w-full whitespace-normal text-left" data-testid={testId} data-identity-status={reused ? "reused" : "uploaded"}>
        <Check aria-hidden="true" className="size-3 shrink-0" />
        {reused ? text.identityDocumentReusedBadge : text.identityDocumentUploadedBadge}
      </StatusChip>
    );
  }
  if (refusedCount > 0) return null;
  if (required) {
    return (
      <StatusChip tone="warning" className="max-w-full whitespace-normal text-left" data-testid={testId} data-identity-status="required">
        {text.identityDocumentRequiredBadge}
      </StatusChip>
    );
  }
  return (
    <StatusChip tone="neutral" className="max-w-full whitespace-normal text-left" data-testid={testId} data-identity-status="optional">
      {text.identityDocumentOptionalBadge}
    </StatusChip>
  );
}

export function IdentityDocumentReusedNotice({
  own,
  text,
  testId,
}: {
  own: boolean;
  text: LeadRequestText;
  testId?: string;
}) {
  return (
    <p
      role="status"
      data-testid={testId}
      className="flex min-w-0 items-start gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs leading-5 text-emerald-900 dark:border-emerald-900/50 dark:bg-emerald-950/30 dark:text-emerald-200"
    >
      <Check aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
      <span className="min-w-0 break-words">{own ? text.identityDocumentReusedHint : text.identityDocumentReusedOtherHint}</span>
    </p>
  );
}

const EMPTY_REFUSED: readonly RefusedIdentityCopy[] = [];

export const UploadedFileList = memo(function UploadedFileList({
  documents,
  text,
  emptyText,
  testId,
  onRemove,
  refused: refusedProp,
  own: ownProp,
}: {
  documents: readonly LeadRequestDocument[];
  text: LeadRequestText;
  emptyText: string;
  testId: string;
  onRemove: (documentId: string) => void;
  refused?: readonly RefusedIdentityCopy[];
  own?: boolean;
}) {
  const refused = refusedProp ?? EMPTY_REFUSED;
  const own = ownProp ?? true;
  if (refused.length > 0 && documents.length === 0) {
    return (
      <div className="space-y-1.5" data-testid={`${testId}-refused`}>
        <ul className="divide-y divide-border rounded-lg border border-dashed border-border bg-muted/30" data-testid={testId} aria-label={emptyText}>
          {refused.map((document) => (
            <li key={document.id} className="flex items-center gap-3 px-3 py-2.5 text-sm text-muted-foreground">
              <FileText aria-hidden="true" className="size-4 shrink-0" />
              <span className="min-w-0 flex-1">
                <span className="block truncate line-through">{document.file_name ?? "—"}</span>
                <span className="mt-0.5 inline-flex w-fit max-w-full items-center rounded-lg border border-red-200 bg-red-50 px-2 py-0.5 text-left text-[11px] font-medium whitespace-normal text-red-800 dark:border-red-900/50 dark:bg-red-950/30 dark:text-red-200">
                  {[document.uploaded_at ? formatPortalTimestamp(document.uploaded_at) : null, text.documentRefused].filter(Boolean).join(" · ")}
                </span>
                <span
                  className="mt-1 block text-xs leading-5 text-red-800 dark:text-red-200"
                  data-testid={`${testId}-refused-reason`}
                  data-reason={document.reason}
                >
                  {text.documentRefusedReasons[document.reason] ?? text.documentRefusedReasons.unreadable}
                </span>
              </span>
            </li>
          ))}
        </ul>
      </div>
    );
  }
  if (documents.length === 0) return <ul hidden data-testid={testId} aria-label={emptyText} />;
  return (
    <ul className="divide-y divide-border/60 rounded-lg border border-border/60 bg-card" data-testid={testId}>
      {documents.length === 0 ? null : (
        documents.map((document) => (
          <li key={document.id} className="lead-uploaded-file-row flex flex-col gap-2 px-3 py-2.5 text-sm sm:flex-row sm:items-center sm:gap-2.5 sm:py-2">
            <div className="flex min-w-0 flex-1 items-start gap-2.5 sm:items-center">
              <FileText aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground sm:mt-0" />
              <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1.5">
                <span className="min-w-0 break-words leading-5 [overflow-wrap:anywhere]">{document.file_name ?? "—"}</span>
                <span className="flex flex-wrap items-center gap-1.5">
                  <PortalDateChip timestamp={document.uploaded_at} />
                  {document.added_after_submit ? <StatusChip tone="warning">{text.addedAfterSend}</StatusChip> : null}
                  {document.reviewed ? <StatusChip tone="success"><Check aria-hidden="true" />{text.documentTakenOver}</StatusChip> : null}
                  {document.from_other_request ? <StatusChip tone="info">{own ? text.documentFromOtherRequest : text.documentFromOtherPersonRequest}</StatusChip> : null}
                  {document.from_patient_record ? <StatusChip tone="info">{text.documentFromPatientRecord}</StatusChip> : null}
                  {document.from_earlier_request ? <StatusChip tone="neutral">{text.documentFromEarlierRequest}</StatusChip> : null}
                </span>
              </span>
            </div>
            {document.can_delete ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="h-auto min-h-10 w-full shrink-0 justify-center gap-1.5 rounded-lg border border-destructive/20 bg-destructive/5 py-1.5 text-xs text-destructive hover:bg-destructive/10 hover:text-destructive sm:h-8 sm:min-h-0 sm:w-auto sm:border-transparent sm:bg-transparent sm:py-0"
                onClick={() => onRemove(document.id)}
              >
                <Trash2 aria-hidden="true" className="size-3.5 shrink-0" />
                {text.removeDocument}
              </Button>
            ) : null}
          </li>
        ))
      )}
    </ul>
  );
});
