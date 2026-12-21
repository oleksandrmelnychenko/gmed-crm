import { useEffect, useMemo, useRef, useState } from "react";
import { FileText, Film, PhoneCall, PhoneOff, Trash2 } from "lucide-react";

import { Banner, PageHeader, Section } from "@/components/ui-shell";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select-field";
import { toast } from "@/components/ui/toast";
import { NewCallDialog } from "@/components/video-call/new-call-dialog";
import { useVideoCall } from "@/components/video-call/video-call-provider";
import { formatAppDate, formatAppTime } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";
import {
  deleteVideoCall,
  endVideoCall,
  fetchRecentVideoCalls,
  type RecentVideoCall,
  type RecentVideoCallsPage,
} from "@/lib/video-call/api";
import type { VideoCallSnapshot } from "@/lib/video-call/call-store";
import {
  videoCallStaffTexts,
  videoCallTexts,
  type VideoCallStaffTexts,
  type VideoCallTexts,
} from "@/lib/video-call/texts";
import { isInCall, otherPartyLabel, participantOf } from "@/lib/video-call/view-model";

import { VideoCallDetailDialog } from "./call-detail-dialog";
import {
  callAgain, formatCallLength, outcomeWord, videoCallsPageMode, withFreshFirstPage, withNextPage,
} from "./model";

const SEARCH_DEBOUNCE_MS = 250;

export interface VideoCallsPageViewProps {
  title: string;
  snapshot: VideoCallSnapshot;
  /** `null` while loading or after a failed read. */
  recent: RecentVideoCall[] | null;
  /** The failed read in words; «Повторить» next to it. */
  recentError: string | null;
  texts: VideoCallTexts;
  staffTexts: VideoCallStaffTexts;
  lang: "ru" | "de";
  meId: string | null;
  onNewCall: () => void;
  onJoin: (callId: string) => void;
  onExpand: () => void;
  onEnd?: (callId: string) => Promise<void>;
  onLeave?: () => void;
  onDecline?: (callId: string) => void;
  onRetry: () => void;
  /** CRUD filter & row action props (optional for backwards compatibility in tests). */
  isCeo?: boolean;
  scope?: "mine" | "all";
  onScopeChange?: (scope: "mine" | "all") => void;
  search?: string;
  onSearchChange?: (value: string) => void;
  outcomeFilter?: string;
  onOutcomeFilterChange?: (value: string) => void;
  hasRecordingOnly?: boolean;
  onHasRecordingOnlyChange?: (value: boolean) => void;
  onOpenDetails?: (callId: string) => void;
  onCallAgain?: (call: RecentVideoCall) => void;
  onDeleteCall?: (callId: string) => void;
  deletingCallId?: string | null;
  /** Set while older calls follow the shown ones. */
  onShowMore?: () => void;
  loadingMore?: boolean;
}

/** «Видеозвонки»: «Новый звонок», the calls running now, filters and full CRUD call history. */
export function VideoCallsPageView({
  title,
  snapshot,
  recent,
  recentError,
  texts,
  staffTexts,
  meId,
  onNewCall,
  onJoin,
  onExpand,
  onEnd,
  onLeave,
  onDecline,
  onRetry,
  isCeo = false,
  scope = "mine",
  onScopeChange,
  search = "",
  onSearchChange,
  outcomeFilter = "",
  onOutcomeFilterChange,
  hasRecordingOnly = false,
  onHasRecordingOnlyChange,
  onOpenDetails,
  onCallAgain,
  onDeleteCall,
  deletingCallId = null,
  onShowMore,
  loadingMore = false,
}: VideoCallsPageViewProps) {
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [endTarget, setEndTarget] = useState<{ id: string; name: string } | null>(null);
  const [ending, setEnding] = useState(false);
  async function confirmEnd() {
    if (!endTarget || !onEnd || ending) return;
    setEnding(true);
    try {
      await onEnd(endTarget.id);
      setEndTarget(null);
    } catch {
      toast.error(staffTexts.end_failed);
    } finally {
      setEnding(false);
    }
  }
  const stop = (id: string, name: string) => (
    <Button type="button" size="sm" variant="destructive"
      disabled={ending} onClick={() => setEndTarget({ id, name })}>
      <PhoneOff aria-hidden="true" />{texts.end_for_all}
    </Button>
  );
  const idle = snapshot.phase === "idle";
  const mineInTab = isInCall(snapshot) ? (snapshot.call?.id ?? null) : null;
  const showToolbar = Boolean(
    onSearchChange || onOutcomeFilterChange || onHasRecordingOnlyChange || (isCeo && onScopeChange),
  );

  const outcomeOptions = [
    { value: "", label: staffTexts.filter_all },
    { value: "answered", label: staffTexts.outcome_answered },
    { value: "missed", label: staffTexts.outcome_missed },
    { value: "unanswered", label: staffTexts.outcome_unanswered },
    { value: "declined", label: staffTexts.outcome_declined },
  ];

  return (
    <div className="space-y-6">
      <PageHeader
        title={title}
        actions={
          <Button type="button" disabled={!idle} onClick={onNewCall}>
            {staffTexts.new_call}
          </Button>
        }
      />

      <DirtyDismissConfirmDialog open={endTarget !== null} destructive
        title={texts.end_for_all} message={[endTarget?.name, staffTexts.confirm_end].filter(Boolean).join(" · ")}
        cancelLabel={staffTexts.cancel} confirmLabel={texts.end_for_all} confirmDisabled={ending}
        onCancel={() => { if (!ending) setEndTarget(null); }} onConfirm={() => void confirmEnd()} />
      {snapshot.open.length > 0 ? (
        <Section title={staffTexts.running_now}>
          <ul className="grid gap-2">
            {snapshot.open.map((call) => (
              <li
                key={call.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-card px-3 py-2"
              >
                <span className="min-w-0 truncate text-sm font-medium text-foreground">
                  {otherPartyLabel(call, meId)}
                </span>
                <div className="flex flex-wrap items-center justify-end gap-2">
                  {call.id === mineInTab ? (
                    <>
                      <span className="text-sm text-muted-foreground">{staffTexts.in_call}</span>
                      <Button type="button" size="sm" variant="outline" onClick={onExpand}>{texts.expand}</Button>
                      {onLeave && <Button type="button" size="sm" variant="outline" onClick={onLeave}>{texts.leave}</Button>}
                    </>
                  ) : (
                    <>
                      {meId && participantOf(call, meId)?.state === "present" && (
                        <span className="text-sm text-muted-foreground">{staffTexts.in_call}</span>
                      )}
                      {onDecline && meId && participantOf(call, meId)?.state === "invited" &&
                        participantOf(call, meId)?.invited_by !== meId && (
                        <Button type="button" size="sm" variant="outline" onClick={() => onDecline(call.id)}>{texts.decline}</Button>
                      )}
                      <Button type="button" size="sm" disabled={!idle} onClick={() => onJoin(call.id)}>
                        {meId && participantOf(call, meId)?.state === "left" ? texts.return : staffTexts.join}
                      </Button>
                    </>
                  )}
                  {onEnd && call.can_end && stop(call.id, otherPartyLabel(call, meId))}
                </div>
              </li>
            ))}
          </ul>
        </Section>
      ) : null}

      <Section title={staffTexts.recent}>
        {showToolbar ? (
          <div className="mb-3 flex flex-wrap items-center gap-2">
            {isCeo && onScopeChange ? (
              <div className="inline-flex rounded-lg border border-border bg-muted/40 p-0.5">
                <Button
                  type="button"
                  size="sm"
                  variant={scope === "mine" ? "default" : "ghost"}
                  className="h-7 px-2.5 text-xs"
                  onClick={() => onScopeChange("mine")}
                >
                  {staffTexts.my_calls}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant={scope === "all" ? "default" : "ghost"}
                  className="h-7 px-2.5 text-xs"
                  onClick={() => onScopeChange("all")}
                >
                  {staffTexts.all_calls}
                </Button>
              </div>
            ) : null}

            {onSearchChange ? (
              <Input
                type="search"
                value={search}
                maxLength={100}
                placeholder={staffTexts.search_calls_placeholder}
                aria-label={staffTexts.search}
                className="h-8 w-full sm:w-64"
                onChange={(event) => onSearchChange(event.target.value)}
              />
            ) : null}

            {onOutcomeFilterChange ? (
              <div className="w-44">
                <SelectField
                  aria-label={staffTexts.filter_all}
                  value={outcomeFilter}
                  options={outcomeOptions}
                  onValueChange={onOutcomeFilterChange}
                />
              </div>
            ) : null}

            {onHasRecordingOnlyChange ? (
              <Button
                type="button"
                size="sm"
                variant={hasRecordingOnly ? "default" : "outline"}
                className="h-8"
                onClick={() => onHasRecordingOnlyChange(!hasRecordingOnly)}
              >
                <Film aria-hidden="true" className="size-3.5" />
                {staffTexts.filter_with_recording}
              </Button>
            ) : null}
          </div>
        ) : null}

        {recentError ? (
          <Banner tone="error">
            <div className="flex flex-wrap items-center gap-2">
              <span>{recentError}</span>
              <Button type="button" size="sm" variant="outline" onClick={onRetry}>
                {texts.retry}
              </Button>
            </div>
          </Banner>
        ) : recent === null || (recent.length === 0 && onShowMore) ? null : recent.length === 0 ? (
          <p className="text-sm text-muted-foreground">{staffTexts.no_calls}</p>
        ) : (
          <ul className="grid gap-2">
            {recent.map((call) => (
              <RecentRow
                key={call.id}
                call={call}
                staffTexts={staffTexts}
                idle={idle}
                confirmingDelete={confirmDeleteId === call.id}
                deleting={deletingCallId === call.id}
                onOpenDetails={onOpenDetails}
                onCallAgain={call.outcome === "open" ? undefined : onCallAgain}
                stop={onEnd && call.outcome === "open" && (scope === "mine" || call.outgoing ||
                  call.people.some((p) => p.user_id === meId)) && !snapshot.open.some((c) => c.id === call.id)
                  ? stop(call.id, call.people.map((p) => p.name).join(", ")) : null}
                onRequestDelete={() => setConfirmDeleteId(call.id)}
                onCancelDelete={() => setConfirmDeleteId(null)}
                onConfirmDelete={() => {
                  setConfirmDeleteId(null);
                  onDeleteCall?.(call.id);
                }}
              />
            ))}
          </ul>
        )}
        {onShowMore && !recentError ? (
          <Button type="button" size="sm" variant="outline" className="mt-3" disabled={loadingMore} onClick={onShowMore}>
            {staffTexts.show_more}
          </Button>
        ) : null}
      </Section>
    </div>
  );
}

function RecentRow({
  call,
  stop,
  staffTexts,
  idle,
  confirmingDelete,
  deleting,
  onOpenDetails,
  onCallAgain,
  onRequestDelete,
  onCancelDelete,
  onConfirmDelete,
}: {
  call: RecentVideoCall;
  stop: React.ReactNode;
  staffTexts: VideoCallStaffTexts;
  idle: boolean;
  confirmingDelete: boolean;
  deleting: boolean;
  onOpenDetails?: (callId: string) => void;
  onCallAgain?: (call: RecentVideoCall) => void;
  onRequestDelete: () => void;
  onCancelDelete: () => void;
  onConfirmDelete: () => void;
}) {
  const word = outcomeWord(call, staffTexts);
  const length =
    word === null && call.duration_seconds !== null ? formatCallLength(call.duration_seconds) : null;
  const names = call.people.map((person) => person.name).join(", ");
  const recordingCount = call.recording_count ?? 0;
  const canDelete = call.can_delete ?? call.outcome !== "open";

  return (
    <li
      className={cn(
        "relative grid gap-2 rounded-lg border border-border bg-card px-3 py-2.5 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center sm:gap-3",
        onOpenDetails && "transition-colors hover:bg-muted/50 has-[[data-row-open]:focus-visible]:ring-2 has-[[data-row-open]:focus-visible]:ring-ring",
      )}
    >
      <div className="min-w-0 space-y-0.5">
        <div className="flex flex-wrap items-center gap-2">
          {onOpenDetails ? (
            // Covers the whole row; the buttons on the right lie above it.
            <button
              type="button"
              data-row-open
              aria-label={`${staffTexts.open_details}: ${names}`}
              className="min-w-0 cursor-pointer text-left text-sm font-medium text-foreground outline-none after:absolute after:inset-0 after:rounded-lg"
              onClick={() => onOpenDetails(call.id)}
            >
              <span className="line-clamp-2 break-words">{names}</span>
            </button>
          ) : (
            <span title={names} className="min-w-0 line-clamp-2 break-words text-sm font-medium text-foreground">
              {names}
            </span>
          )}
          {recordingCount > 0 ? (
            <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-primary/10 px-2 py-0.5 text-[11px] font-medium text-primary">
              <Film aria-hidden="true" className="size-3" />
              {recordingCount > 1 ? `${staffTexts.has_recording} (${recordingCount})` : staffTexts.has_recording}
            </span>
          ) : null}
          {call.has_notes ? (
            <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-muted px-2 py-0.5 text-[11px] font-medium text-muted-foreground">
              <FileText aria-hidden="true" className="size-3" />
              {staffTexts.has_notes}
            </span>
          ) : null}
        </div>
        {call.title ? (
          <p className="truncate text-xs text-muted-foreground">{call.title}</p>
        ) : null}
      </div>

      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 sm:justify-end">
        <span className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted-foreground">
          <span className="font-mono tabular-nums">
            {formatAppDate(call.created_at)} {formatAppTime(call.created_at)}
          </span>
          <span>{call.outgoing ? staffTexts.outgoing : staffTexts.incoming}</span>
          {length !== null ? (
            <span className="font-mono tabular-nums text-foreground">{length}</span>
          ) : (
            <span className="text-foreground">{word ?? staffTexts.outcome_answered}</span>
          )}
        </span>

        {stop && <div className="relative z-10">{stop}</div>}
        {onCallAgain || canDelete ? (
          <div className="relative z-10 flex shrink-0 items-center gap-1">
            {onCallAgain && call.people.length > 0 ? (
              <Button
                type="button"
                size="sm"
                variant="ghost"
                aria-label={staffTexts.call_again}
                title={staffTexts.call_again}
                disabled={!idle}
                className="h-8 px-2"
                onClick={() => onCallAgain(call)}
              >
                <PhoneCall aria-hidden="true" className="size-3.5" />
              </Button>
            ) : null}

            {canDelete ? (
              confirmingDelete ? (
                <div className="flex flex-wrap items-center gap-1">
                  <span className="text-xs text-destructive">{staffTexts.delete_call_confirm}</span>
                  <Button
                    type="button"
                    size="sm"
                    variant="destructive"
                    disabled={deleting}
                    className="h-8 px-2 text-xs"
                    onClick={onConfirmDelete}
                  >
                    {staffTexts.delete_call}
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    className="h-8 px-2 text-xs"
                    onClick={onCancelDelete}
                  >
                    {staffTexts.cancel}
                  </Button>
                </div>
              ) : (
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  aria-label={staffTexts.delete_call}
                  title={staffTexts.delete_call}
                  disabled={deleting}
                  className="h-8 px-2 text-destructive hover:text-destructive"
                  onClick={onRequestDelete}
                >
                  <Trash2 aria-hidden="true" className="size-3.5" />
                </Button>
              )
            ) : null}
          </div>
        ) : null}
      </div>
    </li>
  );
}

/**
 * Whether «Последние звонки» must be read again since the last render: a
 * call left «Сейчас идёт» (it ended), or the server heard my leave or my
 * cancelled start (`finished` grew; no phantom «Идёт» row). The mount reads
 * the list once by itself, whatever `finished` already was.
 */
export function recentListOutdated(counts: {
  openBefore: number;
  openNow: number;
  finishedBefore: number;
  finishedNow: number;
}): boolean {
  return counts.openNow < counts.openBefore || counts.finishedNow > counts.finishedBefore;
}

export function VideoCallsPage() {
  const { meId } = useVideoCall();
  // Private history and unsaved fields must not survive an account change.
  return <AccountVideoCallsPage key={meId} />;
}

function AccountVideoCallsPage() {
  const call = useVideoCall();
  const { user } = useAuth();
  const { lang, t } = useLang();
  const { staffGo } = useStaffNavigate();
  const mode = videoCallsPageMode(call.enabled);
  const isCeo = user?.role === "ceo";

  const [recent, setRecent] = useState<RecentVideoCallsPage | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [recentFailed, setRecentFailed] = useState(false);
  const [reload, setReload] = useState(0);
  const [dialogOpen, setDialogOpen] = useState(false);
  const [detailCallId, setDetailCallId] = useState<string | null>(null);
  const [deletingCallId, setDeletingCallId] = useState<string | null>(null);

  const [scope, setScope] = useState<"mine" | "all">("mine");
  const [search, setSearch] = useState("");
  const [debouncedSearch, setDebouncedSearch] = useState("");
  const [outcomeFilter, setOutcomeFilter] = useState("");
  const [hasRecordingOnly, setHasRecordingOnly] = useState(false);

  const filters = useMemo(() => ({
    search: debouncedSearch,
    scope: isCeo ? scope : "mine" as const,
    outcome: outcomeFilter,
    hasRecording: hasRecordingOnly,
  }), [debouncedSearch, isCeo, scope, outcomeFilter, hasRecordingOnly]);
  const shownFilters = useRef<typeof filters | null>(null);
  const requestSeq = useRef(0);
  // A pre-join room or a CEO history entry may disappear without changing
  // the number of active calls in this tab.
  const hasOpenHistory = recent?.calls.some((entry) => entry.outcome === "open");
  useEffect(() => {
    if (mode !== "page" || !hasOpenHistory) return;
    const refresh = () => { if (!document.hidden) setReload((n) => n + 1); };
    const handle = window.setInterval(refresh, 30_000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      window.clearInterval(handle);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [mode, hasOpenHistory]);

  const openCount = call.snapshot.open.length;
  const previousOpenCount = useRef(openCount);
  const finished = call.snapshot.finished;
  const previousFinished = useRef(finished);

  useEffect(() => {
    if (mode === "redirect") staffGo("/", { replace: true });
  }, [mode, staffGo]);

  useEffect(() => {
    const timer = window.setTimeout(() => setDebouncedSearch(search), SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [search]);

  useEffect(() => {
    const outdated = recentListOutdated({
      openBefore: previousOpenCount.current,
      openNow: openCount,
      finishedBefore: previousFinished.current,
      finishedNow: finished,
    });
    previousOpenCount.current = openCount;
    previousFinished.current = finished;
    if (outdated) setReload((value) => value + 1);
  }, [openCount, finished]);

  useEffect(() => {
    if (mode !== "page") return;
    const seq = ++requestSeq.current;
    fetchRecentVideoCalls(filters)
      .then((first) => {
        if (requestSeq.current !== seq) return;
        // The same list read again keeps the older pages somebody opened.
        const sameList = shownFilters.current === filters;
        shownFilters.current = filters;
        setRecent((shown) => withFreshFirstPage(sameList ? shown : null, first));
        setRecentFailed(false);
      })
      .catch(() => {
        if (requestSeq.current !== seq) return;
        setRecent(null);
        setRecentFailed(true);
      });
  }, [mode, reload, filters]);

  if (mode === "redirect") return null;
  const texts = videoCallTexts(lang);
  const staffTexts = videoCallStaffTexts(lang === "ru" ? "ru" : "de");

  const showMore = async () => {
    if (loadingMore || !recent?.next) return;
    const seq = requestSeq.current;
    setLoadingMore(true);
    try {
      const page = await fetchRecentVideoCalls({ ...filters, after: recent.next });
      if (requestSeq.current === seq) setRecent((shown) => (shown ? withNextPage(shown, page) : shown));
    } catch {
      if (requestSeq.current === seq) toast.error(t.common_error);
    } finally {
      setLoadingMore(false);
    }
  };

  const startAgain = (userIds: string[], patientId: string | null, leadId: string | null) => {
    if (call.snapshot.phase !== "idle") return;
    void callAgain(call.actions, { userIds: userIds.filter((id) => id !== call.meId), patientId, leadId }).catch(() => {
      toast.error(texts.connect_failed);
    });
  };

  const handleDeleteCall = async (callId: string) => {
    if (deletingCallId) return;
    setDeletingCallId(callId);
    try {
      await deleteVideoCall(callId);
      setRecent((prev) => (prev ? { ...prev, calls: prev.calls.filter((item) => item.id !== callId) } : prev));
      toast.success(staffTexts.call_deleted);
    } catch {
      toast.error(t.common_error);
    } finally {
      setDeletingCallId(null);
    }
  };

  return (
    <>
      <VideoCallsPageView
        title={t.nav_video_calls}
        snapshot={call.snapshot}
        recent={recent?.calls ?? null}
        onShowMore={recent?.next ? () => void showMore() : undefined}
        loadingMore={loadingMore}
        recentError={recentFailed ? t.common_error : null}
        texts={texts}
        staffTexts={staffTexts}
        lang={lang === "ru" ? "ru" : "de"}
        meId={call.meId}
        isCeo={isCeo}
        scope={scope}
        onScopeChange={setScope}
        search={search}
        onSearchChange={setSearch}
        outcomeFilter={outcomeFilter}
        onOutcomeFilterChange={setOutcomeFilter}
        hasRecordingOnly={hasRecordingOnly}
        onHasRecordingOnlyChange={setHasRecordingOnly}
        onNewCall={() => setDialogOpen(true)}
        onJoin={(id) => void call.actions.openPrejoin(id)}
        onExpand={() => call.actions.setView("expanded")}
        onLeave={() => void call.actions.leave()}
        onDecline={(id) => void call.actions.decline(id)}
        onEnd={async (id) => {
          // The selected row may be a different call. Never hang up the current one by mistake.
          if (call.actions.getSnapshot().call?.id === id) await call.actions.endForAll();
          else await endVideoCall(id);
          await call.actions.refresh();
          setReload((n) => n + 1);
        }}
        onRetry={() => setReload((value) => value + 1)}
        onOpenDetails={setDetailCallId}
        onCallAgain={(row) =>
          startAgain(
            row.people.map((person) => person.user_id),
            row.patient_id ?? null,
            row.lead_id ?? null,
          )
        }
        onDeleteCall={(id) => void handleDeleteCall(id)}
        deletingCallId={deletingCallId}
      />
      <NewCallDialog
        open={dialogOpen}
        onClose={() => setDialogOpen(false)}
        actions={call.actions}
        texts={texts}
        staffTexts={staffTexts}
        lang={lang === "ru" ? "ru" : "de"}
        loadErrorText={t.common_error}
        meId={call.meId}
        phase={call.snapshot.phase}
      />
      <VideoCallDetailDialog
        key={detailCallId}
        callId={detailCallId}
        onClose={() => setDetailCallId(null)}
        onChanged={() => setReload((value) => value + 1)}
        onCallAgain={startAgain}
        canCallAgain={call.snapshot.phase === "idle"}
        meId={call.meId}
        lang={lang === "ru" ? "ru" : "de"}
        texts={texts}
        staffTexts={staffTexts}
        commonError={t.common_error}
      />
    </>
  );
}
