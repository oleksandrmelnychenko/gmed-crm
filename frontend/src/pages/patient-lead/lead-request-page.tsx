import { portalTabTone } from "@/components/ui/portal-tab-style";
import { SectionHeading } from "@/components/ui/section-heading";
import { LeadRequestSwitcher, flushAndSwitchRequest } from "./lead-request-switcher";
import "./lead-request-wizard.css";
import { Suspense, createContext, lazy, memo, useCallback, useContext, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type ComponentType, type ReactNode, type RefObject } from "react";
import {
  ArrowRight,
  Check,
  ClipboardCheck,
  ClipboardList,
  Clock,
  ConciergeBell,
  ContactRound,
  Files,
  FileSignature,
  IdCard,
  Inbox,
  ListPlus,
  LoaderCircle,
  LockKeyhole,
  LogOut,
  RotateCw,
  Share2,
  ShieldPlus,
  UserRound,
} from "lucide-react";
import { CabinetStaffModeContext, cabinetStaffText, useCabinetStaffMode } from "./lead-request-staff-mode";
import { useLocation, useSearchParams } from "react-router-dom";

import { Banner } from "@/components/ui-shell";
import { ComboboxTextContext, comboboxTextFor } from "@/components/ui/combobox-text";
import { Button } from "@/components/ui/button";
import { formatAppDate } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { setPortalAccountLabel } from "@/lib/portal-account-label";
import { publishLeadCabinetLang, readStoredLeadCabinetLang, storeLeadCabinetLang } from "./lead-cabinet-language";
import { setLeadPortalClosed } from "./lead-portal-closed";
import { LEAD_PORTAL_ACCESS_ENDED_EVENT } from "@/pages/leads/model/lead-time-events";
import { isLeadPortalUser } from "@/lib/staff-route-access";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";

import {
  LEAD_REQUEST_ACCESS_CHANGED,
  LEAD_REQUEST_SENT_REFUSED,
  fetchMyLeadRequest,
  fetchMyLeadRequestList,
  saveCabinetLanguage,
  type LeadRequest,
} from "./lead-request-api";
import { ServerConflictContext, useServerConflictRegistry } from "./lead-request-server-sync";
import {
  AutosaveFlushContext,
  AutosaveSavedContext,
  CabinetGoToContext,
  RequestPatchContext,
  SaveBlockedContext,
  StepNameContext,
  StepPositionContext,
  createRequestQueue,
  runWithCleanup,
  type AutosaveFlush,
  type CabinetGoTo,
  type RequestPatch,
  type RequestQueue,
} from "./lead-request-parts";
import { draftFromRecipient, recipientPayerOpenKeys } from "./lead-request-recipient-model";
import { insuranceDetailsMissing } from "./lead-request-model";
import { findCabinetTarget, firstCabinetTarget, firstProblemIn, keyLockedForViewer, revealCabinetTarget, type CabinetTarget } from "./lead-request-field-target";
import { ContactStep, PersonStep } from "./lead-request-person-step";
import type { StepNav, StepProps } from "./lead-request-step-frame";
import {
  initialStep,
  closedByHealthConsent,
  inquiryConsentMissing,
  missingByStep,
  nextHeldByMissing,
  nextHoldKeys,
  nextIsStrict,
  stepDone,
  stepMissingCount,
  stepMissingKeys,
  stepReadOnly,
  visibleSteps,
  type StepId,
} from "./lead-request-steps";
import {
  LEAD_CABINET_LANGS,
  actsAsVormund,
  guardianCabinetTitle,
  isRetiredLeadLang,
  leadRequestText,
  offeredLeadCabinetLang,
  resolveLeadCabinetLang,
  type LeadCabinetLang,
  type LeadRequestText,
} from "./lead-request-text";

/**
 * Lead cabinet (owner decision 2026-10-03): the prospective patient — or a
 * parent for a minor — enters the personal data, uploads documents and sends
 * the request to the manager. Nothing else of the patient portal is shown.
 * Since the trigger flow (2026-10-07) the form is a stepper of short steps in
 * a wider layout, with the follow-up blocks as a step of their own.
 */
type LeadSession = {
  enqueue: RequestQueue;
  flushers: Set<AutosaveFlush>;
  saved: () => void;
};

/**
 * The cabinet of the logged-in client, or — with `staffLeadId` — the form of
 * one request that staff fill in for the client from the wizard (owner
 * decision 2026-10-29; `/leads/{id}/client-form`, or `embedded` in a dialog of
 * the wizard).
 */
const LEAD_PORTAL_ACCESS_ENDED_EVENTS = [LEAD_PORTAL_ACCESS_ENDED_EVENT] as const;
const LEAD_PORTAL_UPDATED_EVENTS = ["lead.portal_updated"] as const;

function createDeferredStep<Props extends object>(
  load: () => Promise<(props: Props) => ReactNode>,
) {
  let loaded: ComponentType<Props> | null = null;
  let pending: Promise<void> | null = null;
  const loadOnce = (): Promise<{ default: ComponentType<Props> }> => {
    if (loaded) return Promise.resolve({ default: loaded });
    return load().then((component) => {
      loaded = component;
      return { default: component };
    });
  };
  const LazyComponent = lazy(loadOnce);
  const preload = (): Promise<void> | null => {
    if (loaded) return null;
    if (!pending) {
      pending = loadOnce().then(
        () => undefined,
        () => {
          pending = null;
        },
      );
    }
    return pending;
  };
  function DeferredStep(props: Props) {
    const [Component] = useState<ComponentType<Props>>(() => loaded ?? LazyComponent);
    return <Component {...props} />;
  }
  return { Component: DeferredStep, preload };
}

const loadIdentityStep = () => import("./lead-request-identity-step");
const loadBillingStep = () => import("./lead-request-billing-step");
const loadDocumentsStep = () => import("./lead-request-documents-step");
const loadServicesStep = () => import("./lead-request-services-step-view");
const loadDisclosureStep = () => import("./lead-request-disclosure-step");
const loadFollowUpStep = () => import("./lead-request-follow-up");
const loadSendStep = () => import("./lead-request-send-step");

const IdentityStepLoader = createDeferredStep(async () => (await loadIdentityStep()).IdentityStep);
const BillingStepLoader = createDeferredStep(async () => (await loadBillingStep()).BillingStep);
const DeclarationsStepLoader = createDeferredStep(async () => (await loadDocumentsStep()).DeclarationsStep);
const DocumentsStepLoader = createDeferredStep(async () => (await loadDocumentsStep()).DocumentsStep);
const ServicesStepLoader = createDeferredStep(async () => (await loadServicesStep()).ServicesStep);
const DisclosureStepLoader = createDeferredStep(async () => (await loadDisclosureStep()).DisclosureStep);
const FollowUpStepLoader = createDeferredStep(async () => (await loadFollowUpStep()).FollowUpStep);
const SendStepLoader = createDeferredStep(async () => (await loadSendStep()).SendStep);

const LazyIdentityStep = IdentityStepLoader.Component;
const LazyBillingStep = BillingStepLoader.Component;
const LazyDeclarationsStep = DeclarationsStepLoader.Component;
const LazyDocumentsStep = DocumentsStepLoader.Component;
const LazyServicesStep = ServicesStepLoader.Component;
const LazyDisclosureStep = DisclosureStepLoader.Component;
const LazyFollowUpStep = FollowUpStepLoader.Component;
const LazySendStep = SendStepLoader.Component;

const STEP_PRELOADERS: Partial<Record<StepId, () => Promise<void> | null>> = {
  identity: IdentityStepLoader.preload,
  billing: BillingStepLoader.preload,
  declarations: DeclarationsStepLoader.preload,
  documents: DocumentsStepLoader.preload,
  services: ServicesStepLoader.preload,
  disclosure: DisclosureStepLoader.preload,
  follow_up: FollowUpStepLoader.preload,
  send: SendStepLoader.preload,
};

function preloadStep(stepId: StepId | null | undefined): Promise<void> | null {
  if (!stepId) return null;
  const loader = STEP_PRELOADERS[stepId];
  return loader ? loader() : null;
}

function StepLoadingFallback() {
  return (
    <div role="status" data-lead-step-loading="true" className="flex flex-1 items-center justify-center py-12 text-muted-foreground">
      <LoaderCircle aria-hidden="true" className="size-5 animate-spin" />
    </div>
  );
}

function scheduleFrameLookup(
  find: () => ReturnType<typeof findCabinetTarget>,
  onExhausted?: () => void,
  waitTwoFrames = false,
  isPendingLoad?: () => boolean,
): () => void {
  let frame = 0;
  let tries = 0;
  let loadingFrames = 0;
  const reveal = () => {
    if (isPendingLoad?.() && loadingFrames < 300) {
      loadingFrames += 1;
      frame = window.requestAnimationFrame(reveal);
      return;
    }
    const found = find();
    if (found) {
      revealCabinetTarget(found);
      return;
    }
    tries += 1;
    if (tries < 20) {
      frame = window.requestAnimationFrame(reveal);
      return;
    }
    onExhausted?.();
  };
  if (waitTwoFrames) {
    frame = window.requestAnimationFrame(() => {
      frame = window.requestAnimationFrame(reveal);
    });
  } else {
    reveal();
  }
  return () => window.cancelAnimationFrame(frame);
}

type LeadRequestPageProps = {
  staffLeadId?: string | null;
  /** The step to open with instead of `?step=` / the request's own first step. */
  initialStep?: StepId | null;
  /**
   * Inside a dialog of the wizard: the wizard's address keeps its own `?lead=` /
   * `?step=` and the banner has no link back to the lead (closing the dialog is the way back).
   */
  embedded?: boolean;
  /** Set to a function that saves every open entry; false when one could not be saved. */
  saveRef?: RefObject<(() => Promise<boolean>) | null>;
};

type LoadedLeadRequests =
  | { kind: "staff"; leadId: string; request: LeadRequest }
  | { kind: "list"; result: Awaited<ReturnType<typeof fetchMyLeadRequestList>> };

async function fetchInitialLeadRequests(
  staffLeadId: string | null,
  hintStep: string | null = null,
): Promise<LoadedLeadRequests> {
  const hintPreload = hintStep && hintStep in STEP_PRELOADERS ? preloadStep(hintStep as StepId) : null;
  const outcome: LoadedLeadRequests = staffLeadId
    ? { kind: "staff", leadId: staffLeadId, request: await fetchMyLeadRequest(staffLeadId) }
    : { kind: "list", result: await fetchMyLeadRequestList() };
  if (hintPreload) await hintPreload;
  const firstRequest = outcome.kind === "staff" ? outcome.request : outcome.result.requests[0];
  if (firstRequest) {
    const defaultPreload = preloadStep(initialStep(firstRequest));
    if (defaultPreload) await defaultPreload;
  }
  return outcome;
}

export function LeadRequestPage(pageProps?: LeadRequestPageProps) {
  const staffLeadId = pageProps?.staffLeadId ?? null;
  const startStep = pageProps?.initialStep ?? null;
  const embedded = pageProps?.embedded ?? false;
  const saveRef = pageProps?.saveRef;
  const staffMode = Boolean(staffLeadId);
  const [searchParams, setSearchParams] = useSearchParams();
  const location = useLocation();
  const linkedChild = location.state?.childQuestionnaireId;
  const addressLead = embedded ? null : searchParams.get("lead");
  const addressLeadRef = useRef(addressLead);
  const initialStepHint = startStep ?? (embedded ? null : searchParams.get("step"));
  const initialStepHintRef = useRef(initialStepHint);
  useLayoutEffect(() => {
    addressLeadRef.current = addressLead;
    initialStepHintRef.current = initialStepHint;
  }, [addressLead, initialStepHint]);
  const [seenAddressLead, setSeenAddressLead] = useState(addressLead);
  const { staffGo } = useStaffNavigate();
  const { lang: portalLang, setLang: setPortalLang } = useLang();
  const { user, refreshUser, logout } = useAuth();
  // A Ukrainian saved on the account before counts as no language (owner 2026-12-09, QA T9-15).
  const accountLang = isRetiredLeadLang(user?.preferred_language) ? null : user?.preferred_language ?? null;
  const userId = user?.id ?? null;
  const leadMode = isLeadPortalUser(user);
  // The cabinet also speaks EN (owner request 2026-10-04; Ukrainian not since 2026-12-09): an
  // explicit choice is remembered, otherwise the language the person entered for the request is
  // used, then the portal language.
  // Remembered per login (QA 2026-10-25, G F-G5): another login of this browser starts in its own language.
  const storedLang = useMemo(() => readStoredLeadCabinetLang(userId), [userId]);
  const [chosen, setChosen] = useState<{ userId: string | null; lang: LeadCabinetLang | null }>(() => ({ userId, lang: storedLang }));
  const chosenLang = chosen.userId === userId ? chosen.lang : storedLang;
  const [requestLang, setRequestLang] = useState<LeadCabinetLang | null>(null);
  // An EN choice saved on the account also holds on another device.
  // Staff's own language stays as it is, so German or Russian chosen for the form is not the
  // portal's: the form follows the choice itself (QA 2026-11-01, Z2 BUG-3).
  const lang = staffMode && chosenLang
    ? chosenLang
    : resolveLeadCabinetLang(chosenLang ?? offeredLeadCabinetLang(accountLang), requestLang, portalLang);
  const text = leadRequestText(lang);
  const [requests, setRequests] = useState<LeadRequest[] | null>(null);
  // The own login of a minor whose parents have access reaches no request (QA 2026-10-12, A3-01).
  const [ownAccessClosed, setOwnAccessClosed] = useState(false);
  // A parent's access to every request ended (QA 2026-10-23): the child came of age, or for a
  // reason the page does not name (a custody change, removed by staff …; QA 2026-10-24, B-2).
  const [guardianAccessEnded, setGuardianAccessEnded] = useState(false);
  const [guardianAccessEndedNeutral, setGuardianAccessEndedNeutral] = useState(false);
  // GMED archived the request (QA 2026-11-30, A-18/B-2): a closed state, not the patient portal.
  const [requestArchived, setRequestArchived] = useState(false);
  const [selected, setSelected] = useState<string | null>(() => (embedded ? staffLeadId : addressLead));
  const [switchingToId, setSwitchingToId] = useState<string | null>(null);
  const switchRequestToken = useRef(0);
  const [error, setError] = useState("");
  // Switching requests must not replace a queue whose uploads are still running.
  const [sessionsByLead, setSessionsByLead] = useState<Record<string, LeadSession>>({});
  const sessionsRef = useRef<Record<string, LeadSession>>({});
  const [saveBlocked, setSaveBlocked] = useState(false);
  // Every refused step change: the step then names the fields to check.
  const [blockedCount, setBlockedCount] = useState(0);
  const saveBlockedRef = useRef(false);
  useLayoutEffect(() => {
    saveBlockedRef.current = saveBlocked;
  }, [saveBlocked]);
  const leaving = useRef(false);
  // Writes the server refused because the request is already sent (QA 2026-11-10, A-1): such an
  // entry can never be saved, so it must not keep the person on the step.
  const sentRefusals = useRef(0);
  useEffect(() => {
    const count = () => { sentRefusals.current += 1; };
    window.addEventListener(LEAD_REQUEST_SENT_REFUSED, count);
    return () => window.removeEventListener(LEAD_REQUEST_SENT_REFUSED, count);
  }, []);
  // The corrected entry saved itself: the notice that it could not be saved
  // goes once every part of the step is saved, without another step change.
  const savedAfterBlock = useCallback((leadId: string) => {
    if (!saveBlockedRef.current || leaving.current) return;
    const flushers = Array.from(sessionsRef.current[leadId]?.flushers ?? []);
    void Promise.all(flushers.map((flush) => flush.save())).then((results) => {
      if (results.every(Boolean) && !leaving.current) setSaveBlocked(false);
    });
  }, []);
  const ensureSessions = useCallback((leadIds: string[]) => {
    const current = sessionsRef.current;
    let next: Record<string, LeadSession> | null = null;
    for (const leadId of leadIds) {
      if (!current[leadId]) {
        if (!next) next = { ...current };
        next[leadId] = {
          enqueue: createRequestQueue(),
          flushers: new Set(),
          saved: () => savedAfterBlock(leadId),
        };
      }
    }
    if (next) {
      sessionsRef.current = next;
      setSessionsByLead(next);
    }
  }, [savedAfterBlock]);
  const switchAfterSave = useCallback(async (leadId: string, action: () => void | Promise<void>, onBlocked?: () => void) => {
    if (leaving.current) return;
    leaving.current = true;
    await runWithCleanup(async () => {
      const flushers = sessionsRef.current[leadId]?.flushers ?? new Set<AutosaveFlush>();
      while (true) {
        const versions = new Map(Array.from(flushers, (flush) => [flush, flush.version()] as const));
        const refusedBefore = sentRefusals.current;
        const saving = Array.from(versions.keys());
        const results = await Promise.all(saving.map((flush) => flush.save()));
        if (!results.every(Boolean)) {
          // The request is with GMED: what was typed cannot be saved any more, and trying again
          // would never work. The step is left; the page says that the change was not saved.
          if (sentRefusals.current !== refusedBefore) {
            setSaveBlocked(false);
            await action();
            break;
          }
          // A part that only held the step (nothing sent, the missing entry marked at its field)
          // is no failed save: the step stays without the notice (QA 2026-11-10, A-2).
          const onlyHeld = saving.every((flush, index) => results[index] || flush.held?.() === true);
          if (onlyHeld) {
            setSaveBlocked(false);
          } else {
            setSaveBlocked(true);
            setBlockedCount((count) => count + 1);
          }
          onBlocked?.();
          break;
        }
        // A different section may have changed while a slower save was running.
        // Include it (and newly mounted sections) before unmounting the step.
        if (Array.from(flushers).some((flush) => !versions.has(flush) || versions.get(flush) !== flush.version())) continue;
        setSaveBlocked(false);
        await action();
        break;
      }
    }, () => {
      leaving.current = false;
    });
  }, []);
  // Switching between family requests (parent ↔ child) always succeeds: valid
  // edits are flushed first, but an incomplete, held, or rejected field on one
  // request must never trap the user from opening another person's request.
  const switchRequest = useCallback(async (fromLeadId: string, toLeadId: string) => {
    if (fromLeadId === toLeadId) return;
    const token = ++switchRequestToken.current;
    setSwitchingToId(toLeadId);
    await runWithCleanup(async () => {
      await flushAndSwitchRequest({
        fromLeadId,
        toLeadId,
        flushers: sessionsRef.current[fromLeadId]?.flushers ?? [],
        isCurrent: () => switchRequestToken.current === token,
        onSwitch: (targetLeadId) => {
          setSaveBlocked(false);
          setSelected(targetLeadId);
          if (embedded) return;
          setSearchParams((current) => {
            const params = new URLSearchParams(current);
            params.set("lead", targetLeadId);
            return params;
          }, { replace: true });
        },
      });
    }, () => {
      if (switchRequestToken.current === token) setSwitchingToId(null);
    });
  }, [embedded, setSearchParams]);
  // The wizard's dialog saves every open entry before it closes (owner 2026-10-29).
  useImperativeHandle(
    saveRef,
    () => () => {
      const leadId = selected;
      if (!leadId || !sessionsRef.current[leadId]) return Promise.resolve(true);
      return new Promise<boolean>((resolve) => {
        // Resolved by the first of: saved, blocked, or a step change already under way (not saved yet).
        void switchAfterSave(leadId, () => resolve(true), () => resolve(false)).then(() => resolve(false));
      });
    },
    [selected, switchAfterSave],
  );

  const chooseLang = useCallback(
    (next: LeadCabinetLang) => {
      setChosen({ userId, lang: next });
      // Staff only switch the form's language; their own account keeps its own.
      if (staffMode) return;
      storeLeadCabinetLang(userId, next);
      // The app's own catalogs (account page, legal notice) speak DE and RU; the shell around
      // the cabinet follows the cabinet language itself (`publishLeadCabinetLang`).
      if (next === "de" || next === "ru") setPortalLang(next);
      // Kept on the account for the e-mails to this person (owner decision
      // 2026-10-24); best effort, the cabinet works without it.
      void saveCabinetLanguage(next).catch(() => undefined);
    },
    [setPortalLang, staffMode, userId],
  );

  const langInitRef = useRef({
    userId,
    chosenLang,
    accountLang,
    portalLang,
    staffMode,
    chooseLang,
  });
  useLayoutEffect(() => {
    langInitRef.current = {
      userId,
      chosenLang,
      accountLang,
      portalLang,
      staffMode,
      chooseLang,
    };
  }, [accountLang, chooseLang, chosenLang, portalLang, staffMode, userId]);

  const applyLoadedRequests = useCallback(
    (outcome: LoadedLeadRequests) => {
      const initLanguage = (primaryLanguage: string | null | undefined) => {
        const nextRequestLang = offeredLeadCabinetLang(primaryLanguage);
        setRequestLang(nextRequestLang);
        const ctx = langInitRef.current;
        if (ctx.chosenLang || ctx.accountLang) return;
        // First visit of a request in German or Russian: the whole portal takes that language once,
        // unless the account already has a language of its own; afterwards the person's own choice counts.
        if (nextRequestLang === "de" || nextRequestLang === "ru") {
          ctx.chooseLang(nextRequestLang);
          return;
        }
        // The language the cabinet first opened in stays in this browser: afterwards only the switch
        // changes it (QA 2026-11-10, finding 12).
        if (!ctx.staffMode && ctx.userId) {
          const initialLang = resolveLeadCabinetLang(null, nextRequestLang, ctx.portalLang);
          storeLeadCabinetLang(ctx.userId, initialLang);
          setChosen({ userId: ctx.userId, lang: initialLang });
        }
      };

      if (outcome.kind === "staff") {
        const one = outcome.request;
        setError("");
        ensureSessions([one.lead_id]);
        initLanguage(one.personal_data.primary_language);
        setRequests([one]);
        setSelected(outcome.leadId);
        return;
      }

      const {
        requests: loaded,
        ownAccessClosed: closed,
        guardianAccessEnded: ended,
        guardianAccessEndedReason: endedReason,
        requestArchived: archived,
      } = outcome.result;
      setError("");
      ensureSessions(loaded.map((item) => item.lead_id));
      initLanguage(loaded[0]?.personal_data.primary_language);
      setOwnAccessClosed(closed);
      setGuardianAccessEnded(ended);
      setRequestArchived(archived);
      // An older server names no reason and ended the access only when the child came of age.
      setGuardianAccessEndedNeutral(endedReason !== null && endedReason !== "came_of_age");
      setRequests(loaded);
      const preferredLead = addressLeadRef.current;
      setSelected((current) => {
        const candidate = current ?? preferredLead;
        return candidate && loaded.some((request) => request.lead_id === candidate)
          ? candidate
          : (loaded.find((item) => item.access_kind === "guardian" && item.minor && !item.submitted_at) ?? loaded[0])?.lead_id ?? null;
      });
      // No request (left): staff may just have taken it over as a patient
      // record. The account then reaches the patient portal, which `/me`
      // says; the app switches to it on its own (H6, 2026-10-20).
      if (loaded.length === 0) void refreshUser().catch(() => { /* The page stays as it is. */ });
    },
    [ensureSessions, refreshUser],
  );

  const initialLoadRef = useRef<{ key: string; promise: Promise<LoadedLeadRequests> } | null>(null);

  const load = useCallback(async () => {
    try {
      const outcome = await fetchInitialLeadRequests(staffLeadId, initialStepHintRef.current);
      applyLoadedRequests(outcome);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }, [applyLoadedRequests, staffLeadId]);

  // Loaded again when the account changes between the cabinet and the patient portal.
  useEffect(() => {
    let active = true;
    const key = `${staffLeadId ?? ""}:${leadMode ? "lead" : "portal"}`;
    let pending = initialLoadRef.current;
    if (!pending || pending.key !== key) {
      const promise = fetchInitialLeadRequests(staffLeadId, initialStepHintRef.current);
      const entry = { key, promise };
      initialLoadRef.current = entry;
      const clear = () => {
        if (initialLoadRef.current === entry) initialLoadRef.current = null;
      };
      void promise.then(clear, clear);
      pending = entry;
    }
    void pending.promise.then(
      (outcome) => {
        if (active) applyLoadedRequests(outcome);
      },
      (cause) => {
        if (active) setError(cause instanceof Error ? cause.message : String(cause));
      },
    );
    return () => {
      active = false;
    };
  }, [applyLoadedRequests, leadMode, staffLeadId]);
  // Keep selection in sync when `?lead=` changes via link navigation or browser history.
  if (!embedded && requests && seenAddressLead !== addressLead) {
    setSeenAddressLead(addressLead);
    if (addressLead && addressLead !== selected && requests.some((item) => item.lead_id === addressLead)) {
      setSaveBlocked(false);
      setSelected(addressLead);
    }
  }
  // A request is gone for this login behind its back (owner request
  // 2026-10-26): the retention sweep deleted it, or the parents' access ended
  // on the 18th birthday. The event reaches only the logins that lost it; the
  // list read again shows the closed state the server words.
  useRealtimeSubscription(LEAD_PORTAL_ACCESS_ENDED_EVENTS, () => {
    void load();
  });

  // A parent's login that fills in requests for a child only (and is no
  // patient of its own): the side bar names it "parent / legal
  // representative" instead of "patient".
  const ownPatient = user?.portal_mode === "patient";
  useEffect(() => {
    if (!userId || !requests) return;
    const guardianOnly =
      !ownPatient && requests.length > 0 && requests.every((request) => request.access_kind === "guardian");
    setPortalAccountLabel(userId, guardianOnly
      ? requests.every((request) => actsAsVormund(request)) ? text.accountLabelVormund : text.accountLabelGuardian
      : null);
  }, [ownPatient, requests, text, userId]);
  // The shell around the cabinet (side bar, top bar) speaks the cabinet language, EN
  // included (QA 2026-10-24, A-7). Published once the language is final: not before the requests
  // are loaded while their language may still be taken over (the effect below), so the shell
  // never shows the portal language for a moment first (QA 2026-10-25, E-13).
  const languageSettled =
    Boolean(chosenLang || accountLang || error) || (requests !== null && requestLang !== "de" && requestLang !== "ru");
  useEffect(() => {
    if (userId && leadMode && languageSettled) publishLeadCabinetLang(userId, lang);
  }, [lang, languageSettled, leadMode, userId]);
  // No request left for a parent: the side bar shows no locked patient-portal entries, only
  // the neutral notice stays (QA 2026-10-24, B-2/D-4).
  useEffect(() => {
    if (!userId || !requests) return;
    setLeadPortalClosed(userId, leadMode && requests.length === 0 && (guardianAccessEnded || requestArchived));
  }, [guardianAccessEnded, leadMode, requestArchived, requests, userId]);

  const replaceRequest = useCallback((next: LeadRequest) => {
    setRequests((current) =>
      current ? current.map((request) => (request.lead_id === next.lead_id ? next : request)) : current,
    );
  }, []);
  const selectedRef = useRef(selected);
  useLayoutEffect(() => {
    selectedRef.current = selected;
  }, [selected]);
  const handleSelectRequest = useCallback((nextLeadId: string) => {
    const fromLeadId = selectedRef.current;
    if (fromLeadId) void switchRequest(fromLeadId, nextLeadId);
  }, [switchRequest]);

  if (error) {
    return (
      <LeadCabinetFrame lang={lang} onLang={chooseLang}>
        <section className="mx-auto w-full max-w-xl space-y-4 rounded-xl border border-border bg-card p-5 shadow-2xs sm:p-6">
          <Banner tone="error">{text.loadFailed}</Banner>
          <Button
            type="button"
            variant="outline"
            className="h-auto min-h-11 w-full gap-2 whitespace-normal py-2.5 sm:min-h-9 sm:w-auto sm:py-1.5"
            onClick={() => {
              setError("");
              void load();
            }}
          >
            <RotateCw aria-hidden="true" className="size-4 shrink-0" />
            {text.retry}
          </Button>
        </section>
      </LeadCabinetFrame>
    );
  }
  if (!requests) {
    return (
      <LeadCabinetFrame lang={lang} onLang={chooseLang}>
        <div role="status" className="flex min-h-[14rem] items-center justify-center gap-2.5 rounded-xl border border-border bg-card p-6 text-sm text-muted-foreground">
          <LoaderCircle aria-hidden="true" className="size-5 animate-spin" />
        </div>
      </LeadCabinetFrame>
    );
  }
  if (!staffMode && linkedChild && requests.length > 0 && !requests.some((item) =>
    item.lead_id === linkedChild && item.access_kind === "guardian" && item.minor
  )) {
    return (
      <LeadCabinetFrame lang={lang} onLang={chooseLang}>
        <section className="mx-auto w-full max-w-xl rounded-xl border border-border bg-card p-5 shadow-2xs sm:p-6">
          <Banner tone="warning">{text.guardianAccessEndedNeutral}</Banner>
        </section>
      </LeadCabinetFrame>
    );
  }
  const request = requests.find((item) => item.lead_id === selected) ?? null;
  if (!request) {
    const ClosedIcon = ownAccessClosed || guardianAccessEnded || requestArchived ? LockKeyhole : Inbox;
    return (
      <LeadCabinetFrame lang={lang} onLang={chooseLang}>
        <section className="mx-auto w-full max-w-xl space-y-4 rounded-xl border border-border bg-card p-5 shadow-2xs sm:p-6">
          <div className="flex items-start gap-3">
            <span className="flex size-10 shrink-0 items-center justify-center rounded-xl border border-border/70 bg-muted/50 text-muted-foreground">
              <ClosedIcon aria-hidden="true" className="size-5" />
            </span>
            <div className="min-w-0 flex-1 space-y-1.5">
              <h1 className="text-lg font-semibold leading-tight text-foreground sm:text-xl">{text.title}</h1>
              <p
                className="text-sm leading-6 text-muted-foreground"
                data-testid={ownAccessClosed ? "lead-request-guardian-only" : guardianAccessEnded ? "lead-request-guardian-access-ended" : requestArchived ? "lead-request-archived" : undefined}
              >
                {ownAccessClosed
                  ? text.guardianOnly
                  : guardianAccessEnded
                    ? guardianAccessEndedNeutral
                      ? text.guardianAccessEndedNeutral
                      : text.guardianAccessEnded
                    : requestArchived
                      ? text.requestArchived
                      : text.noRequest}
              </p>
            </div>
          </div>
          {/* The access ended: nothing to do here but to sign out (QA 2026-10-24, B-2). */}
          {/* An account with a patient portal keeps working: the way there, no sign-out (QA 2026-10-31, B-8). */}
          {(guardianAccessEnded || requestArchived) && !ownAccessClosed && leadMode ? (
            <Button
              type="button"
              variant="outline"
              className="h-auto min-h-11 w-full gap-2 whitespace-normal py-2.5 sm:min-h-9 sm:w-auto sm:py-1.5"
              onClick={() => void logout()}
              data-testid="lead-request-sign-out"
            >
              <LogOut aria-hidden="true" className="size-4 shrink-0" />
              {text.signOut}
            </Button>
          ) : null}
          {/* The account has the patient portal (the request became a patient record): the way there. */}
          {!ownAccessClosed && !leadMode && user?.role === "patient" ? (
            <div className="space-y-3" data-testid="lead-request-patient-portal">
              {/* Not "your request moved there": this access ended, nothing moved. */}
              {guardianAccessEnded || requestArchived ? null : <p className="text-sm leading-6">{text.noRequestPortal}</p>}
              <Button
                type="button"
                className="h-auto min-h-11 w-full gap-2 whitespace-normal py-2.5 sm:min-h-9 sm:w-auto sm:py-1.5"
                onClick={() => staffGo("/", { replace: true })}
              >
                {text.openPatientPortal}
                <ArrowRight aria-hidden="true" className="size-4 shrink-0" />
              </Button>
            </div>
          ) : null}
        </section>
      </LeadCabinetFrame>
    );
  }

  const session = sessionsByLead[request.lead_id];
  if (!session) return null;
  return (
    <CabinetStaffModeContext.Provider value={staffMode}>
    <LeadCabinetFrame lang={lang} onLang={chooseLang}>
      {staffMode ? (
        <div className="flex flex-wrap items-start justify-between gap-3 rounded-xl border border-amber-200 bg-amber-50 px-4 py-3 text-sm leading-6 text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-100" data-testid="lead-request-staff-mode">
          <span className="min-w-0 flex-1 basis-64">{cabinetStaffText(lang).banner}</span>
          {/* In the wizard's dialog, closing the dialog is the way back. */}
          {embedded ? null : (
            <Button type="button" variant="outline" size="sm" onClick={() => staffGo(`/leads?lead=${encodeURIComponent(request.lead_id)}&view=wizard`)}>
              {cabinetStaffText(lang).back}
            </Button>
          )}
        </div>
      ) : null}
      <LeadRequestSwitcher
        requests={requests}
        selectedLeadId={request.lead_id}
        switchingToId={switchingToId}
        text={text}
        onSelect={handleSelectRequest}
      />
      {saveBlocked ? <div role="alert" data-testid="lead-request-save-blocked"><Banner tone="error">{text.saveBeforeLeaving}</Banner></div> : null}
      <AutosaveFlushContext.Provider value={session.flushers}>
        <AutosaveSavedContext.Provider value={session.saved}>
          <SaveBlockedContext.Provider value={saveBlocked ? blockedCount : 0}>
            <LeadRequestView key={request.lead_id} request={request} text={text} lang={lang} enqueue={session.enqueue} switchAfterSave={switchAfterSave} onChange={replaceRequest} onAccessLost={load} startStep={startStep} syncAddress={!embedded} />
          </SaveBlockedContext.Provider>
        </AutosaveSavedContext.Provider>
      </AutosaveFlushContext.Provider>
    </LeadCabinetFrame>
    </CabinetStaffModeContext.Provider>
  );
}

export function LeadCabinetFrame({
  lang,
  onLang,
  children,
}: {
  lang: LeadCabinetLang;
  onLang: (lang: LeadCabinetLang) => void;
  children: ReactNode;
}) {
  // A request card shows the switch in its header (owner 2026-10-09); without one it stays on top.
  const [claimed, setClaimed] = useState(0);
  const claim = useCallback(() => {
    setClaimed((count) => count + 1);
    return () => setClaimed((count) => count - 1);
  }, []);
  const switchContext = useMemo(() => ({ lang, onLang, claim }), [lang, onLang, claim]);
  return (
    <CabinetLanguageContext.Provider value={switchContext}>
      <ComboboxTextContext.Provider value={comboboxTextFor(lang)}>
      <div className="mx-auto w-full max-w-[80rem] space-y-3" data-testid="lead-cabinet">
        {claimed === 0 ? (
          <div className="flex justify-end">
            <CabinetLanguageSwitch lang={lang} onLang={onLang} />
          </div>
        ) : null}
        {children}
      </div>
      </ComboboxTextContext.Provider>
    </CabinetLanguageContext.Provider>
  );
}

type CabinetLanguageSwitchContext = {
  lang: LeadCabinetLang;
  onLang: (lang: LeadCabinetLang) => void;
  claim: () => () => void;
};

const CabinetLanguageContext = createContext<CabinetLanguageSwitchContext | null>(null);

/** DE / EN / RU of the cabinet. */
const CabinetLanguageSwitch = memo(function CabinetLanguageSwitch({ lang, onLang }: { lang: LeadCabinetLang; onLang: (lang: LeadCabinetLang) => void }) {
  return (
    <div
      role="radiogroup"
      aria-label={leadRequestText(lang).language}
      className="inline-flex max-w-full rounded-lg border border-border bg-card p-0.5"
      data-testid="lead-cabinet-language"
    >
      {LEAD_CABINET_LANGS.map((option) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          aria-checked={lang === option.value}
          title={option.name}
          lang={option.value}
          className={cn(
            "min-h-8 min-w-9 rounded-md px-2 py-1 text-xs font-medium transition-colors sm:min-h-7",
            lang === option.value
              ? "bg-muted font-semibold text-foreground ring-1 ring-inset ring-border"
              : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
          )}
          onClick={() => onLang(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
});

function LeadRequestView({
  request,
  text,
  lang,
  onChange,
  onAccessLost,
  enqueue,
  switchAfterSave,
  startStep: startStepProp,
  syncAddress: syncAddressProp,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  lang: string;
  onChange: (request: LeadRequest) => void;
  onAccessLost: () => Promise<void>;
  enqueue: RequestQueue;
  switchAfterSave: (leadId: string, action: () => void | Promise<void>, onBlocked?: () => void) => Promise<void>;
  /** The step asked for by the caller; the address's `?step=` otherwise. */
  startStep?: StepId | null;
  /** Whether the step is kept in the address (`?lead=` / `?step=`); not inside the wizard's dialog. */
  syncAddress?: boolean;
}) {
  const startStep = startStepProp ?? null;
  const syncAddress = syncAddressProp ?? true;
  const guardian = request.access_kind === "guardian";
  const patientName = [request.personal_data.first_name, request.personal_data.last_name].filter(Boolean).join(" ");
  const latestRequest = useRef(request);
  useLayoutEffect(() => { latestRequest.current = request; }, [request]);
  // The notice of a write refused because the request is already sent (see below).
  const [sentRefused, setSentRefused] = useState<"fresh" | "seen" | null>(null);
  const lastSentRefusal = useRef(0);
  const applyRequest = useCallback((next: LeadRequest) => {
    latestRequest.current = next;
    onChange(next);
  }, [onChange]);
  // What a step stores after its own successful action (a document added, a consent withdrawn):
  // the notice of an earlier refused change goes with it (verification 2026-11-10). The answers
  // that arrive together with the refusal itself keep it.
  const updateRequest = useCallback((next: LeadRequest) => {
    if (Date.now() - lastSentRefusal.current > 1500) setSentRefused(null);
    applyRequest(next);
  }, [applyRequest]);
  // A part that changes one field (a consent, the payer questionnaire's summary) changes the
  // newest request, never a copy of the render its answer started from.
  const patchRequest = useCallback<RequestPatch>((update) => updateRequest(update(latestRequest.current)), [updateRequest]);
  // Both parents may edit at once (owner decision 2026-10-23): the request is
  // read again when the tab is shown again, the window gets the focus or the
  // other parent's save arrives as `lead.portal_updated`. Through the write
  // queue, so it never overtakes a save; the forms keep what is being typed.
  const conflictRegistry = useServerConflictRegistry(guardian ? text.serverChangedByParent : text.serverChangedField);
  const { user } = useAuth();
  const userId = user?.id ?? null;
  const refresh = useRef({ running: false, again: false, last: 0 });
  const refreshFromServer = useCallback((cause: "focus" | "event") => {
    const state = refresh.current;
    if (state.running) {
      state.again = true;
      return;
    }
    // The focus and the visibility change come together: one read for both.
    if (cause === "focus" && Date.now() - state.last < 1000) return;
    state.running = true;
    state.last = Date.now();
    void runWithCleanup(async () => {
      while (true) {
        const leadId = latestRequest.current.lead_id;
        let fresh: LeadRequest | null = null;
        try {
          fresh = await enqueue(() => fetchMyLeadRequest(leadId));
        } catch {
          /* The next focus or event reads it again. */
        }
        if (fresh && fresh.lead_id === latestRequest.current.lead_id && JSON.stringify(fresh) !== JSON.stringify(latestRequest.current)) {
          // A re-read is no action of the lead: it leaves the refusal notice alone.
          applyRequest(fresh);
        }
        if (!state.again) break;
        state.again = false;
        state.last = Date.now();
      }
    }, () => {
      state.running = false;
    });
  }, [enqueue, applyRequest]);
  useEffect(() => {
    const onVisible = () => { if (document.visibilityState === "visible") refreshFromServer("focus"); };
    const onFocus = () => refreshFromServer("focus");
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", onFocus);
    return () => {
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", onFocus);
    };
  }, [refreshFromServer]);
  // Each child's request is read afresh when it opens: events of a request not
  // on screen are not followed, so the other parent's change or send would be missing (QA 2026-10-30).
  const refreshOnOpenRef = useRef(refreshFromServer);
  useEffect(() => {
    refreshOnOpenRef.current("event");
  }, []);
  useRealtimeSubscription(LEAD_PORTAL_UPDATED_EVENTS, (event) => {
    if (event.entity_id !== latestRequest.current.lead_id) return;
    // The own saves already answered with the request.
    if (userId && event.actor_user_id === userId) return;
    refreshFromServer("event");
  });
  // A write the server refused because the request is already sent (QA 2026-11-10, A-1): the
  // request is read again (the steps then show their sent state), the entry that can never be
  // saved goes from the form, and one sentence says that it was not saved and whom to ask.
  const [formEpoch, setFormEpoch] = useState(0);
  useEffect(() => {
    const onRefused = () => {
      setSentRefused("fresh");
      refreshFromServer("event");
      // Once per burst: the last save of the step that goes is refused as well.
      const now = Date.now();
      if (now - lastSentRefusal.current > 3000) setFormEpoch((epoch) => epoch + 1);
      lastSentRefusal.current = now;
    };
    window.addEventListener(LEAD_REQUEST_SENT_REFUSED, onRefused);
    return () => window.removeEventListener(LEAD_REQUEST_SENT_REFUSED, onRefused);
  }, [refreshFromServer]);
  const [searchParams, setSearchParams] = useSearchParams();
  const addressStep = syncAddress ? searchParams.get("step") : null;
  const requestedStep = startStep ?? addressStep;
  const [chosenStep, setChosenStep] = useState<StepId>(() => visibleSteps(request).find((step) => step === requestedStep) ?? initialStep(request));
  const chosenStepRef = useRef(chosenStep);
  useLayoutEffect(() => {
    chosenStepRef.current = chosenStep;
  }, [chosenStep]);
  useEffect(() => {
    const reload = () => { void onAccessLost(); };
    window.addEventListener(LEAD_REQUEST_ACCESS_CHANGED, reload);
    return () => window.removeEventListener(LEAD_REQUEST_ACCESS_CHANGED, reload);
  }, [onAccessLost]);
  const deadline = request.retention_deadline_at ? formatAppDate(request.retention_deadline_at) : "";
  const steps = useMemo(() => visibleSteps(request), [request]);
  const staffMode = useCabinetStaffMode();
  // "Ergänzende Angaben" exists only while the server opened blocks.
  const openStep: StepId = steps.includes(chosenStep) ? chosenStep : "send";
  // Without the health consent (never given or withdrawn) no step after "documents" opens for the
  // client, also not from the address or a tab (owner 2026-11-14). Staff go through the steps.
  const step: StepId = !staffMode && closedByHealthConsent(request, openStep) ? "documents" : openStep;
  const missing = useMemo(() => cabinetMissing(request), [request]);
  const position = steps.indexOf(step);
  const topRef = useRef<HTMLElement | null>(null);
  const languageSwitch = useContext(CabinetLanguageContext);
  // Remove the frame's switch before painting the one in the request header.
  useLayoutEffect(() => languageSwitch?.claim(), [languageSwitch?.claim]);

  // Base-step badges appear after "next" or opening the summary. Live country
  // questions expose their pending count as soon as the server opens them.
  const [missingShownSteps, setMissingShownSteps] = useState<ReadonlySet<StepId>>(() => new Set());
  // The summary opened from the address (`?step=send`, a reload or a link) counts as opened
  // too: its list and the badges of the steps say the same (QA 2026-10-25, G-1: step 6 listed
  // the cost-estimate consent, step 3 carried no badge).
  const [sendOpened, setSendOpened] = useState(() => step === "send");
  // The first "next" on any step shows the badges of every step (owner decision 2026-10-22):
  // on step 1 the lead already sees that step 2 still needs its documents.
  const [nextPressed, setNextPressed] = useState(false);
  const showMissingOf = useCallback((id: StepId) => {
    setMissingShownSteps((current) => (current.has(id) ? current : new Set(current).add(id)));
  }, []);
  const badgesFor = useCallback(
    // A request sent once was checked as a whole: its base-step badges show.
    // Staff follow-up is sent separately; live country questions show their pending count immediately.
    (id: StepId) =>
      nextPressed || missingShownSteps.has(id) || (id === "follow_up"
        ? request.follow_up?.before_submit === true
        : sendOpened || Boolean(request.submitted_at)),
    [missingShownSteps, nextPressed, request.submitted_at, request.follow_up?.before_submit, sendOpened],
  );

  // The section or field a link points to (a box of another step, a missing item, the summary):
  // revealed once its step is on screen. Set in the same render as the step it belongs to; a part
  // that renders a moment later (a loaded section) is waited for a few frames.
  const stepRef = useRef<HTMLDivElement | null>(null);
  const [pendingTarget, setPendingTarget] = useState<CabinetTarget | null>(null);
  useEffect(() => {
    if (!pendingTarget) return;
    return scheduleFrameLookup(
      () => findCabinetTarget(pendingTarget, stepRef.current ?? document),
      undefined,
      false,
      () => Boolean(stepRef.current?.querySelector('[data-lead-step-loading="true"]')),
    );
  }, [pendingTarget]);

  // A step that "Next" (or a tab, Back, Forward) could not leave takes the person to what holds
  // it (owner 2026-11-11): the first field still missing, or the entry that could not be saved —
  // scrolled into view with the cursor in it. Looked up once the press has rendered its marks
  // (the message of a refused date, the server's refusal of a field): read at once, the first
  // press found nothing and only the second one led to the field.
  const [pendingHold, setPendingHold] = useState<{ missing: readonly string[] } | { problem: true } | null>(null);
  const requiredMessage = text.required;
  useEffect(() => {
    if (!pendingHold) return;
    return scheduleFrameLookup(
      () => {
        const root = stepRef.current;
        return "missing" in pendingHold
          ? firstCabinetTarget(pendingHold.missing, root ?? document)
          : firstProblemIn(root, requiredMessage);
      },
      "problem" in pendingHold
        ? () => {
          // Nothing on the step is marked (the connection failed): the notice above the card says so.
          document.querySelector('[data-testid="lead-request-save-blocked"]')?.scrollIntoView?.({ block: "nearest" });
        }
        : undefined,
      true,
      () => Boolean(stepRef.current?.querySelector('[data-lead-step-loading="true"]')),
    );
  }, [pendingHold, requiredMessage]);
  // What the last held press of "Next" listed as missing, for the step on screen (see `nextHeldByMissing`).
  const warned = useRef<{ step: StepId; keys: ReadonlySet<string> } | null>(null);

  // What holds "Next" (and the browser's Forward) on a step for good: the required fields of the
  // step that are still empty and that the step shows. Not for staff, who take the client's
  // answers in several calls (owner 2026-10-29), and not once the request is sent (it is
  // read-only then and must never trap anybody, QA 2026-11-10, A-1).
  const getHeldKeys = useCallback((current: LeadRequest, id: StepId): string[] => {
    if (!nextIsStrict({ staff: staffMode, submitted: Boolean(current.submitted_at) })) return [];
    const root = stepRef.current ?? document;
    return nextHoldKeys(current, id, cabinetMissing(current)).filter(
      (key) => !keyLockedForViewer(current, key) && findCabinetTarget({ field: key }, root) !== null,
    );
  }, [staffMode]);
  // The step the address named when the page last looked at it, or last wrote itself.
  const seenAddressStep = useRef(addressStep);
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);
  const stepIntent = useRef(0);
  const go = useCallback(async (next: StepId, validateCurrent = false, target?: CabinetTarget) => {
    const intent = ++stepIntent.current;
    const loading = preloadStep(next);
    if (!validateCurrent && !target) {
      // Loading a tab must not hold the save lock. A subsequent selection
      // supersedes it, and edits made while loading still need to be saved.
      const from = chosenStepRef.current;
      await loading;
      if (!mountedRef.current || intent !== stepIntent.current || from !== chosenStepRef.current) return;
    }
    if (validateCurrent) setNextPressed(true);
    // A link into the step on screen needs no saving and no step change: it only shows the field.
    if (next === step && target) {
      setPendingTarget({ ...target });
      return;
    }
    void switchAfterSave(request.lead_id, async () => {
      // All sections have now saved: the fresh answer says what the step still misses. "Next"
      // does not leave a step while a required field of it is empty (owner 2026-11-11, replacing
      // the rule of 2026-10-09): every press shows the list, leads to the first field and stays.
      if (validateCurrent) {
        const holding = getHeldKeys(latestRequest.current, step);
        if (holding.length > 0) {
          showMissingOf(step);
          setPendingHold({ missing: holding });
          return;
        }
        // Staff filling in the client's form, a request already sent, and a key the step has no
        // field for keep the rule of 2026-10-09: the first press shows the list and stays, the
        // next goes on — unless something is missing that the list of that press did not name.
        // A step of a sent request is read-only and shows no list: nothing holds it at all. Nor
        // does what this login cannot answer, the other parent's own answers (QA T9-01).
        const keys = stepReadOnly(latestRequest.current, step)
          ? []
          : stepMissingKeys(latestRequest.current, step, cabinetMissing(latestRequest.current))
            .filter((key) => !keyLockedForViewer(latestRequest.current, key));
        if (nextHeldByMissing(keys, warned.current?.step === step ? warned.current.keys : null)) {
          warned.current = { step, keys: new Set(keys) };
          showMissingOf(step);
          setPendingHold({ missing: keys });
          return;
        }
      }
      // Without the consent to process the request Next never leaves the first
      // step — not only the first time (owner 2026-10-29). Staff filling in the
      // form cannot give it and go on.
      if (validateCurrent && step === "person" && !staffMode && inquiryConsentMissing(latestRequest.current)) {
        showMissingOf(step);
        setPendingTarget({ field: "inquiry_consent" });
        return;
      }
      // The payer's consents are needed to send, and a changed name or date of birth of the payer
      // unticks them: Next does not leave step 3 without them, the box is shown (QA 2026-11-10,
      // finding 11). The step tabs stay free, as with the consent of the first step.
      if (validateCurrent && step === "billing" && !staffMode && !stepReadOnly(latestRequest.current, step)) {
        const consent = missingByStep(latestRequest.current).billing.find(
          (key) => key === "payer_contact_consent" || key === "payer_cost_estimate_consent",
        );
        if (consent) {
          showMissingOf(step);
          setPendingTarget({ field: consent });
          return;
        }
      }
      // A step after "documents" while the health consent is missing or withdrawn: the consent box
      // is shown instead, as "Next" shows a missing field (owner 2026-11-14). Not for staff.
      if (!staffMode && closedByHealthConsent(latestRequest.current, next)) {
        next = "documents";
        target = { field: "health_consent" };
        setNextPressed(true);
        showMissingOf("documents");
      }
      const pendingStep = preloadStep(next);
      if (pendingStep) await pendingStep;
      if (!mountedRef.current) return;
      // The step is left: opened again, its first "Next" shows what is missing again.
      if (next !== step) warned.current = null;
      setChosenStep(next);
      // The notice of a refused change stays for the step that opens now, then goes.
      setSentRefused((current) => (current === "fresh" ? "seen" : null));
      if (syncAddress) {
        setSearchParams((current) => {
          const params = new URLSearchParams(current);
          params.set("lead", request.lead_id);
          params.set("step", next);
          return params;
          // Every step is an entry of the browser history: Back opens the step before, it does
          // not leave the cabinet (QA 2026-11-10, finding 6).
        }, { replace: next === step });
        seenAddressStep.current = next;
      }
      if (next === "send") setSendOpened(true);
      if (target?.anchor || target?.field) {
        // A fresh object: the same section asked for again scrolls again.
        setPendingTarget({ ...target });
        return;
      }
      // A long step was left at its bottom: the next one starts at its top.
      const top = topRef.current;
      if (top) {
        const scrollParent = top.closest("#main-content, [data-testid='lead-client-form-scroll']");
        const visibleTop = scrollParent ? scrollParent.getBoundingClientRect().top : 0;
        if (top.getBoundingClientRect().top < visibleTop) {
          const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
          top.scrollIntoView({ block: "start", behavior: reduced ? "auto" : "smooth" });
        }
      }
    }, () => {
      // An incomplete local draft may never reach server validation. Next must
      // still reveal its required fields while preserving the unsaved values.
      if (validateCurrent) showMissingOf(step);
      // The step stays because an entry could not be saved: show that entry (its
      // message), not only the banner above the card, which may be out of sight.
      setPendingHold({ problem: true });
    });
  }, [switchAfterSave, request.lead_id, setSearchParams, syncAddress, step, showMissingOf, staffMode, getHeldKeys]);

  // Browser Back / Forward: the step on screen follows the address, saved first like any step
  // change. The entry before the first step change names no step: the request's own first step.
  // The address is read from the browser itself: a step tab and a quick Back may reach the screen
  // as one render that never shows the step in between (release CI 2026-11-12). Back then names
  // the address the page had first, and only the browser's popstate tells that it moved.
  const [popCount, setPopCount] = useState(0);
  useEffect(() => {
    if (!syncAddress) return;
    const moved = () => {
      stepIntent.current++;
      setPopCount((count) => count + 1);
    };
    window.addEventListener("popstate", moved);
    return () => window.removeEventListener("popstate", moved);
  }, [syncAddress]);
  useEffect(() => {
    if (!syncAddress || startStep) return;
    const addressNow = new URLSearchParams(window.location.search).get("step");
    if (seenAddressStep.current === addressNow) return;
    seenAddressStep.current = addressNow;
    const current = latestRequest.current;
    const target = addressNow ? visibleSteps(current).find((id) => id === addressNow) : initialStep(current);
    if (!target || target === chosenStepRef.current) return;
    void preloadStep(target);
    void switchAfterSave(current.lead_id, async () => {
      // Forward is "Next" by another button: it does not pass a step with an empty required
      // field either. Back, and Forward over a complete step, follow the address.
      const order = visibleSteps(latestRequest.current);
      const from = chosenStepRef.current;
      const holding = order.indexOf(target) > order.indexOf(from) ? getHeldKeys(latestRequest.current, from) : [];
      if (holding.length > 0) {
        setNextPressed(true);
        showMissingOf(from);
        setPendingHold({ missing: holding });
        setSearchParams((params) => {
          const next = new URLSearchParams(params);
          next.set("lead", current.lead_id);
          next.set("step", from);
          return next;
        }, { replace: true });
        return;
      }
      // Forward into a step the missing health consent closes: its box, the address names "documents".
      if (!staffMode && closedByHealthConsent(latestRequest.current, target)) {
        const pendingDocuments = preloadStep("documents");
        if (pendingDocuments) await pendingDocuments;
        if (!mountedRef.current) return;
        setNextPressed(true);
        showMissingOf("documents");
        setChosenStep("documents");
        setPendingTarget({ field: "health_consent" });
        setSearchParams((params) => {
          const next = new URLSearchParams(params);
          next.set("lead", current.lead_id);
          next.set("step", "documents");
          return next;
        }, { replace: true });
        return;
      }
      const pendingStep = preloadStep(target);
      if (pendingStep) await pendingStep;
      if (!mountedRef.current) return;
      warned.current = null;
      setChosenStep(target);
      setSentRefused((notice) => (notice === "fresh" ? "seen" : null));
      if (target === "send") setSendOpened(true);
    }, () => {
      // An entry could not be saved: the step stays with that entry shown, and the address names it again.
      setPendingHold({ problem: true });
      setSearchParams((params) => {
        const next = new URLSearchParams(params);
        next.set("lead", current.lead_id);
        next.set("step", chosenStepRef.current);
        return next;
      }, { replace: true });
    });
  }, [addressStep, popCount, setSearchParams, showMissingOf, startStep, switchAfterSave, syncAddress, staffMode, getHeldKeys]);

  const missingShownForStep = missingShownSteps.has(step);
  const prevStep = position > 0 ? steps[position - 1] : null;
  const nextStep = position < steps.length - 1 ? steps[position + 1] : null;
  useEffect(() => {
    if (!nextStep || !STEP_PRELOADERS[nextStep]) return;
    const timer = window.setTimeout(() => preloadStep(nextStep), 250);
    return () => window.clearTimeout(timer);
  }, [nextStep]);
  const handleBack = useCallback(() => {
    if (prevStep) go(prevStep);
  }, [go, prevStep]);
  const handleNext = useCallback(() => {
    if (nextStep) go(nextStep, true);
  }, [go, nextStep]);
  const handleShowMissing = useCallback(() => {
    showMissingOf(step);
  }, [showMissingOf, step]);
  const nav: StepNav = useMemo(() => ({
    index: position + 1,
    total: steps.length,
    onBack: prevStep ? handleBack : null,
    onNext: nextStep ? handleNext : null,
    missingShown: missingShownForStep,
    onShowMissing: handleShowMissing,
  }), [handleBack, handleNext, handleShowMissing, missingShownForStep, nextStep, position, prevStep, steps.length]);
  const props: StepProps = { request, text, lang, enqueue, onChange: updateRequest, missing: missing[step], nav };
  const goTo = useCallback<CabinetGoTo>((next, target) => go(next, false, target), [go]);
  const handlePreloadStep = useCallback((stepId: StepId) => {
    void preloadStep(stepId);
  }, []);

  return (
    <ServerConflictContext.Provider value={conflictRegistry}>
    <RequestPatchContext.Provider value={patchRequest}>
      {/* `overflow-clip`, not `hidden`: a hidden box would be the scroll container of the sticky step footer. */}
      <article ref={topRef} className="patient-request-wizard flex min-w-0 flex-[1_0_auto] flex-col overflow-clip rounded-xl border border-border bg-card" data-testid="lead-request">
        {/* Compact mobile-first header: title + language switch share the top row, deadline & guardian CTA sit neatly below on phones. */}
        <header className="lead-request-header flex flex-col gap-2 border-b border-border/60 px-3 py-2.5 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between sm:gap-x-4 sm:gap-y-2 sm:px-5 sm:py-3">
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 sm:contents">
            <h1 className="flex min-w-0 flex-1 basis-0 items-center gap-2 text-base font-semibold leading-tight sm:basis-auto sm:flex-initial">
              {/* "Request for your child" only for a parent of a minor, "the child you represent" for its
                  guardian (Vormund); an adult's representative reads "Request for <name>". */}
              <SectionHeading icon={ClipboardList}>{guardian ? guardianCabinetTitle(text, request, patientName) : text.title}</SectionHeading>
            </h1>
            {languageSwitch ? (
              <div className="shrink-0 sm:order-3">
                <CabinetLanguageSwitch lang={languageSwitch.lang} onLang={languageSwitch.onLang} />
              </div>
            ) : null}
          </div>
          {deadline ? (
            <div className="flex min-w-0 flex-wrap items-center gap-2 sm:order-2 sm:ml-auto sm:justify-end">
              {/* The server's date is the staff list's: null once the lead is out of the purge
                  (DSGVO signed, qualified). After sending it stays, worded as what happens then (R-11). */}
              {deadline ? (
                <div
                  className="flex min-w-0 max-w-full flex-1 items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-1.5 text-xs leading-snug text-amber-900 sm:flex-initial sm:leading-5 dark:border-amber-900/50 dark:bg-amber-950/30 dark:text-amber-200"
                  data-testid="lead-request-deadline"
                >
                  <Clock aria-hidden="true" className="mt-0.5 size-3.5 shrink-0 sm:size-4" />
                  <p className="min-w-0 break-words font-medium">{request.submitted_at ? text.deadlineSent(deadline) : text.deadline(deadline)}</p>
                </div>
              ) : null}
            </div>
          ) : null}
        </header>

        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          <StepNavBar
            request={request}
            text={text}
            steps={steps}
            current={step}
            missing={missing}
            badgesFor={badgesFor}
            onSelect={go}
            onPreload={handlePreloadStep}
          />
          {/* A short step keeps its footer at the bottom of the column; a new step fades in instead of jumping. */}
          <CabinetGoToContext.Provider value={goTo}>
          <StepNameContext.Provider value={text.steps[step]}>
          <StepPositionContext.Provider value={text.stepOf(position + 1, steps.length)}>
          <div
            // A refused change of the sent request starts the step's forms anew from what GMED has.
            key={`${step}:${formEpoch}`}
            ref={stepRef}
            className="flex min-w-0 flex-1 flex-col bg-background px-2.5 pt-2.5 sm:px-5 sm:pt-3 [&>section]:flex [&>section]:flex-1 [&>section]:flex-col"
            data-testid="lead-request-step"
            data-current-step={step}
          >
            {sentRefused && !staffMode ? (
              <div role="status" className="mb-3" data-testid="lead-request-sent-refused">
                <Banner tone="warning">{text.sentChangeRefused}</Banner>
              </div>
            ) : null}
            {/* No "send again" since 2026-10-26 (owner): the sent request is read-only; each step says so. */}
            {step === "person" ? <PersonStep {...props} /> : null}
            {step === "contact" ? <ContactStep {...props} /> : null}
            {step !== "person" && step !== "contact" ? (
              <Suspense fallback={<StepLoadingFallback />}>
                {step === "identity" ? <LazyIdentityStep {...props} /> : null}
                {step === "billing" ? <LazyBillingStep {...props} /> : null}
                {step === "declarations" ? <LazyDeclarationsStep {...props} /> : null}
                {step === "follow_up" ? (
                  <LazyFollowUpStep
                    request={request}
                    text={text}
                    lang={lang}
                    enqueue={enqueue}
                    onChange={updateRequest}
                    onBack={handleBack}
                    onNext={handleNext}
                    missingShown={missingShownForStep || (!request.submitted_at && sendOpened)}
                    onShowMissing={handleShowMissing}
                  />
                ) : null}
                {step === "documents" ? <LazyDocumentsStep {...props} /> : null}
                {step === "services" ? <LazyServicesStep {...props} /> : null}
                {step === "disclosure" ? <LazyDisclosureStep {...props} /> : null}
                {step === "send" ? (
                  <LazySendStep
                    request={request}
                    text={text}
                    lang={lang}
                    enqueue={enqueue}
                    onChange={updateRequest}
                    onEdit={goTo}
                  />
                ) : null}
              </Suspense>
            ) : null}
          </div>
          </StepPositionContext.Provider>
          </StepNameContext.Provider>
          </CabinetGoToContext.Provider>
        </div>
      </article>
    </RequestPatchContext.Provider>
    </ServerConflictContext.Provider>
  );
}

/**
 * What every step of the cabinet still misses: the server's lists (`missingByStep`), and in step 3
 * the insurance details of an insured person and the two fields of an organisation that receives
 * the invoice and pays, while the request is not sent — the server lists them too since
 * 2026-11-11; an older one does not. The summary and the send follow the server.
 */
function cabinetMissing(request: LeadRequest): Record<StepId, string[]> {
  const missing = missingByStep(request);
  if (request.submitted_at) return missing;
  // The insurance first, as in the form; an older server does not list its details yet.
  const billingMissingSet = new Set(missing.billing);
  const insurance = insuranceDetailsMissing(request.personal_data).filter((key) => !billingMissingSet.has(key));
  const own = recipientPayerOpenKeys(draftFromRecipient(request.billing)).filter((key) => !billingMissingSet.has(key));
  return insurance.length + own.length > 0 ? { ...missing, billing: [...insurance, ...missing.billing, ...own] } : missing;
}

/**
 * The step tabs use the staff wizard's compact orange navigation above the form.
 * Only the tab strip scrolls horizontally; phones show numbered dots and the current title. A
 * tab whose "next" showed what is missing (or every tab once the summary was
 * opened) carries a badge with the count of what its step still misses; a
 * complete step carries a check. Every step can be opened at any time.
 */
const STEP_ICONS = {
  person: UserRound, contact: ContactRound, identity: IdCard, billing: ShieldPlus,
  declarations: FileSignature, follow_up: ListPlus, disclosure: Share2, documents: Files,
  services: ConciergeBell, send: ClipboardCheck,
};

const StepNavBar = memo(function StepNavBar({
  request,
  text,
  steps,
  current,
  missing,
  badgesFor,
  onSelect,
  onPreload,
}: {
  request: LeadRequest;
  text: LeadRequestText;
  steps: StepId[];
  current: StepId;
  missing: Record<StepId, string[]>;
  badgesFor: (step: StepId) => boolean;
  onSelect: (step: StepId) => void;
  onPreload: (step: StepId) => void;
}) {
  const position = steps.indexOf(current);
  const listRef = useRef<HTMLDivElement | null>(null);
  const progressPct = Math.round(((Math.max(position, 0) + 1) / Math.max(steps.length, 1)) * 100);

  // Keep the active step pill centered in the horizontal mobile tab strip without scrolling the page vertically.
  useEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const active = list.querySelector<HTMLElement>(`[data-step="${current}"]`);
    if (!active || list.scrollWidth <= list.clientWidth + 1) return;
    const targetLeft = Math.max(0, active.offsetLeft - (list.clientWidth - active.offsetWidth) / 2);
    const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    list.scrollTo?.({ left: targetLeft, behavior: reduced ? "auto" : "smooth" });
  }, [current, steps.length]);

  return (
    <nav
      aria-label={text.stepsLabel}
      className="min-w-0 shrink-0 border-b border-border/60 bg-card px-2.5 py-2 sm:px-4 sm:py-2.5"
      data-testid="lead-request-steps"
    >
      {/* On phones (and landscape phones), show step progress + current step name concisely above the scrollable labeled pill strip. */}
      <div className="request-step-mobile-meta mb-2 space-y-1.5 sm:hidden">
        <p className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground" data-testid="lead-request-step-title">
          <span className="shrink-0 font-mono text-[11px] font-medium tabular-nums">{text.stepOf(position + 1, steps.length)}</span>
          <span aria-hidden="true">{" · "}</span>
          <SectionHeading icon={STEP_ICONS[current]}>{text.steps[current]}</SectionHeading>
        </p>
        <div aria-hidden="true" className="h-1 w-full overflow-hidden rounded-full bg-muted">
          <div
            className="h-full rounded-full bg-[var(--brand,var(--primary))] transition-[width] duration-200 motion-reduce:transition-none"
            style={{ width: `${progressPct}%` }}
          />
        </div>
      </div>
      <div
        ref={listRef}
        role="tablist"
        aria-label={text.stepsLabel}
        className="request-step-list"
      >
        {steps.map((id) => {
          const Icon = STEP_ICONS[id];
          const selected = id === current;
          const count = id === "send" || !badgesFor(id) ? 0 : stepMissingCount(request, id, missing);
          const done = stepDone(request, id, missing);
          return (
            <button
              key={id}
              type="button"
              role="tab"
              data-step={id}
              aria-selected={selected}
              aria-current={selected ? "step" : undefined}
              aria-description={!done ? text.stepPending : undefined}
              title={text.steps[id] + " · " + (done ? (id === "send" ? text.stepSent : text.stepComplete) : text.stepPending)}
              className={cn(
                "request-step-tab relative border text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring",
                portalTabTone(selected),
                selected
                  ? "max-sm:border-primary/40 max-sm:bg-primary/10 max-sm:text-foreground"
                  : "max-sm:border-border/70 max-sm:bg-background/60",
              )}
              onPointerEnter={() => onPreload(id)}
              onFocus={() => onPreload(id)}
              onClick={() => onSelect(id)}
            >
              <Icon aria-hidden="true" className="size-4 shrink-0 text-foreground" strokeWidth={1.75} />
              <span className="request-step-label min-w-0 sm:break-words">
                {text.steps[id]}
              </span>
              <span aria-hidden="true" data-step-state={done ? "complete" : "pending"} className="request-step-state">
                {done ? <Check className="size-2.5" strokeWidth={3} /> : <span className="request-step-number">{steps.indexOf(id) + 1}</span>}
              </span>
              {count > 0 ? (
                <>
                  <span
                    aria-hidden="true"
                    data-testid="lead-request-step-badge"
                    className={cn(
                      "inline-flex min-w-5 items-center justify-center rounded-full px-1.5 py-0.5 font-mono text-[10px] font-semibold leading-none sm:min-w-4 sm:px-1",
                      "bg-amber-100 text-amber-900 dark:bg-amber-900/40 dark:text-amber-100",
                    )}
                  >
                    {count}
                  </span>
                  <span className="sr-only">{text.stepMissingBadge(count)}</span>
                </>
              ) : done ? (
                <span className="sr-only">{id === "send" && request.submitted_at ? text.stepSent : text.stepComplete}</span>
              ) : null}
            </button>
          );
        })}
      </div>
    </nav>
  );
});
