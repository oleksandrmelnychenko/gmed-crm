import { useEffect, useRef, useState } from "react";

import { Banner, PageHeader, Section } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { useVideoCall } from "@/components/video-call/video-call-provider";
import { formatAppDate, formatAppTime } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { fetchRecentVideoCalls, type RecentVideoCall } from "@/lib/video-call/api";
import type { VideoCallSnapshot } from "@/lib/video-call/call-store";
import {
  videoCallStaffTexts,
  videoCallTexts,
  type VideoCallStaffTexts,
  type VideoCallTexts,
} from "@/lib/video-call/texts";
import { isInCall, otherPartyLabel, participantOf } from "@/lib/video-call/view-model";

import { formatCallLength, outcomeWord, videoCallsPageMode } from "./model";
import { NewCallDialog } from "./new-call-dialog";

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
  onRetry: () => void;
}

/** «Видеозвонки»: «Новый звонок», the calls running now and my recent calls. */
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
  onRetry,
}: VideoCallsPageViewProps) {
  const idle = snapshot.phase === "idle";
  const mineInTab = isInCall(snapshot) ? (snapshot.call?.id ?? null) : null;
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

      {snapshot.open.length > 0 ? (
        <Section title={staffTexts.running_now}>
          <ul className="grid gap-2">
            {snapshot.open.map((call) => (
              <li
                key={call.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-card px-3 py-2"
              >
                <span className="min-w-0 truncate text-sm font-medium text-foreground">{otherPartyLabel(call, meId)}</span>
                {call.id === mineInTab ? (
                  <span className="flex flex-wrap items-center gap-2">
                    <span className="text-sm text-muted-foreground">{staffTexts.in_call}</span>
                    <Button type="button" size="sm" variant="outline" onClick={onExpand}>
                      {texts.expand}
                    </Button>
                  </span>
                ) : (
                  <span className="flex flex-wrap items-center gap-2">
                    {/* In it on another tab or device: «Присоединиться» moves it here. */}
                    {meId !== null && participantOf(call, meId)?.state === "present" ? (
                      <span className="text-sm text-muted-foreground">{staffTexts.in_call}</span>
                    ) : null}
                    <Button type="button" size="sm" disabled={!idle} onClick={() => onJoin(call.id)}>
                      {staffTexts.join}
                    </Button>
                  </span>
                )}
              </li>
            ))}
          </ul>
        </Section>
      ) : null}

      <Section title={staffTexts.recent}>
        {recentError ? (
          <Banner tone="error">
            <div className="flex flex-wrap items-center gap-2">
              <span>{recentError}</span>
              <Button type="button" size="sm" variant="outline" onClick={onRetry}>
                {texts.retry}
              </Button>
            </div>
          </Banner>
        ) : recent === null ? null : recent.length === 0 ? (
          <p className="text-sm text-muted-foreground">{staffTexts.no_calls}</p>
        ) : (
          <ul className="grid gap-2">
            {recent.map((call) => (
              <RecentRow key={call.id} call={call} staffTexts={staffTexts} />
            ))}
          </ul>
        )}
      </Section>
    </div>
  );
}

function RecentRow({ call, staffTexts }: { call: RecentVideoCall; staffTexts: VideoCallStaffTexts }) {
  const word = outcomeWord(call, staffTexts);
  const length =
    word === null && call.duration_seconds !== null ? formatCallLength(call.duration_seconds) : null;
  return (
    <li className="grid gap-1 rounded-lg border border-border bg-card px-3 py-2 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-center sm:gap-3">
      <span className="min-w-0 truncate text-sm font-medium text-foreground">
        {call.people.map((person) => person.name).join(", ")}
      </span>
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
    </li>
  );
}

export function VideoCallsPage() {
  const call = useVideoCall();
  const { lang, t } = useLang();
  const { staffGo } = useStaffNavigate();
  const mode = videoCallsPageMode(call.enabled);
  const [recent, setRecent] = useState<RecentVideoCall[] | null>(null);
  const [recentFailed, setRecentFailed] = useState(false);
  const [reload, setReload] = useState(0);
  const [dialogOpen, setDialogOpen] = useState(false);
  const requestSeq = useRef(0);
  const openCount = call.snapshot.open.length;
  const previousOpenCount = useRef(openCount);
  const finished = call.snapshot.finished;

  useEffect(() => {
    if (mode === "redirect") staffGo("/", { replace: true });
  }, [mode, staffGo]);

  // A call that left «Сейчас идёт» has ended: it now belongs to the recent list.
  useEffect(() => {
    if (openCount < previousOpenCount.current) setReload((value) => value + 1);
    previousOpenCount.current = openCount;
  }, [openCount]);

  // The server heard my leave or my cancelled start: no phantom «Идёт» row.
  useEffect(() => {
    if (finished > 0) setReload((value) => value + 1);
  }, [finished]);

  useEffect(() => {
    if (mode !== "page") return;
    const seq = ++requestSeq.current;
    fetchRecentVideoCalls()
      .then((calls) => {
        if (requestSeq.current !== seq) return;
        setRecent(calls);
        setRecentFailed(false);
      })
      .catch(() => {
        if (requestSeq.current !== seq) return;
        setRecent(null);
        setRecentFailed(true);
      });
  }, [mode, reload]);

  if (mode === "redirect") return null;
  const texts = videoCallTexts(lang);
  const staffTexts = videoCallStaffTexts(lang === "ru" ? "ru" : "de");

  return (
    <>
      <VideoCallsPageView
        title={t.nav_video_calls}
        snapshot={call.snapshot}
        recent={recent}
        recentError={recentFailed ? t.common_error : null}
        texts={texts}
        staffTexts={staffTexts}
        lang={lang === "ru" ? "ru" : "de"}
        meId={call.meId}
        onNewCall={() => setDialogOpen(true)}
        onJoin={(id) => void call.actions.openPrejoin(id)}
        onExpand={() => call.actions.setView("expanded")}
        onRetry={() => setReload((value) => value + 1)}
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
    </>
  );
}
