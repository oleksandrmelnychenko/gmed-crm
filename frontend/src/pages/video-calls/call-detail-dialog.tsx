import { useEffect, useRef, useState } from "react";
import {
  FileText,
  Film,
  LoaderCircle,
  Lock,
  PhoneCall,
  Play,
  ShieldCheck,
  Trash2,
  Video,
} from "lucide-react";

import { Banner } from "@/components/ui-shell";
import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { formatAppDate, formatAppTime } from "@/lib/app-time-zone";
import { formatRoleLabel } from "@/lib/role-labels";
import {
  deleteVideoCall,
  deleteVideoCallRecording,
  fetchVideoCallDetails,
  fetchVideoCallRecordingBlob,
  updateVideoCallMetadata,
  type VideoCallDetails,
  type VideoCallRecording,
} from "@/lib/video-call/api";
import { saveCallNotes } from "@/lib/video-call/call-notes-store";
import { fillVideoCallText, type VideoCallStaffTexts, type VideoCallTexts } from "@/lib/video-call/texts";

import { formatCallLength } from "./model";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export interface VideoCallDetailDialogProps {
  callId: string | null;
  onClose: () => void;
  onChanged: () => void;
  onCallAgain?: (userIds: string[], patientId: string | null, leadId: string | null) => void;
  canCallAgain: boolean;
  meId: string | null;
  lang: "ru" | "de";
  texts: VideoCallTexts;
  staffTexts: VideoCallStaffTexts;
  commonError: string;
}

export function VideoCallDetailDialog({
  callId,
  onClose,
  onChanged,
  onCallAgain,
  canCallAgain,
  meId,
  lang,
  texts,
  staffTexts,
  commonError,
}: VideoCallDetailDialogProps) {
  const [details, setDetails] = useState<VideoCallDetails | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadFailed, setLoadFailed] = useState(false);

  const [title, setTitle] = useState("");
  const [notes, setNotes] = useState("");
  const [saving, setSaving] = useState(false);

  const [activeRecId, setActiveRecId] = useState<string | null>(null);
  const [activeRecMime, setActiveRecMime] = useState<string>("video/webm");
  const [mediaUrl, setMediaUrl] = useState<string | null>(null);
  const [mediaLoading, setMediaLoading] = useState(false);
  const [mediaError, setMediaError] = useState(false);

  const [confirmDeleteCall, setConfirmDeleteCall] = useState(false);
  const [deletingCall, setDeletingCall] = useState(false);
  const [confirmDeleteRecId, setConfirmDeleteRecId] = useState<string | null>(null);
  const [deletingRecId, setDeletingRecId] = useState<string | null>(null);

  const mediaUrlRef = useRef<string | null>(null);
  const playbackAbortRef = useRef<AbortController | null>(null);
  const playbackRequestIdRef = useRef(0);
  const active = useRef(false);
  const savingRef = useRef(false);

  const replaceMediaUrl = (nextUrl: string) => {
    if (mediaUrlRef.current) {
      URL.revokeObjectURL(mediaUrlRef.current);
    }
    mediaUrlRef.current = nextUrl;
  };

  const revokeMedia = () => {
    playbackRequestIdRef.current += 1;
    playbackAbortRef.current?.abort();
    playbackAbortRef.current = null;
    if (mediaUrlRef.current) {
      URL.revokeObjectURL(mediaUrlRef.current);
      mediaUrlRef.current = null;
    }
    setMediaUrl(null);
    setActiveRecId(null);
    setMediaLoading(false);
    setMediaError(false);
  };

  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
      if (mediaUrlRef.current) {
        URL.revokeObjectURL(mediaUrlRef.current);
        mediaUrlRef.current = null;
      }
      playbackAbortRef.current?.abort();
      playbackAbortRef.current = null;
    };
  }, []);

  useEffect(() => {
    revokeMedia();
    setConfirmDeleteCall(false);
    setConfirmDeleteRecId(null);
    if (!callId) {
      setDetails(null);
      setLoadFailed(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setLoadFailed(false);
    fetchVideoCallDetails(callId)
      .then((data) => {
        if (cancelled) return;
        setDetails(data);
        setTitle(data.title ?? "");
        setNotes(data.notes ?? "");
      })
      .catch(() => {
        if (cancelled) return;
        setDetails(null);
        setLoadFailed(true);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
      revokeMedia();
    };
  }, [callId]);

  const handlePlay = async (rec: VideoCallRecording) => {
    if (!callId) return;
    if (activeRecId === rec.id && mediaUrl) return;
    revokeMedia();
    playbackRequestIdRef.current = playbackRequestIdRef.current + 1;
    const requestId = playbackRequestIdRef.current;
    setActiveRecId(rec.id);
    setActiveRecMime(rec.mime_type);
    setMediaLoading(true);
    setMediaError(false);

    const controller = new AbortController();
    playbackAbortRef.current = controller;
    try {
      const { blob, contentType } = await fetchVideoCallRecordingBlob(callId, rec.id, controller.signal);
      if (controller.signal.aborted || playbackRequestIdRef.current !== requestId) return;
      const url = URL.createObjectURL(blob);
      replaceMediaUrl(url);
      setActiveRecMime(contentType || rec.mime_type);
      setMediaUrl(url);
    } catch {
      if (!controller.signal.aborted && playbackRequestIdRef.current === requestId) {
        setMediaError(true);
      }
    } finally {
      if (playbackRequestIdRef.current === requestId) {
        setMediaLoading(false);
      }
    }
  };

  const handleSaveMetadata = async (afterSave?: () => void) => {
    if (!callId || !details || savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    try {
      let updated = details;
      if (title.trim() !== (details.title ?? "").trim()) {
        updated = await updateVideoCallMetadata(callId, { title: title.trim() || null });
      }
      if (!active.current) return;
      if (notes.trim() !== (details.notes ?? "").trim()) {
        const api = { fetchVideoCallDetails, updateVideoCallMetadata };
        const saved = await saveCallNotes(api, callId, details.notes ?? "", notes, () => active.current);
        if (!active.current) return;
        updated = saved.details;
      }
      setDetails(updated);
      setTitle(updated.title ?? "");
      setNotes(updated.notes ?? "");
      toast.success(staffTexts.saved);
      onChanged();
      afterSave?.();
    } catch {
      if (active.current) toast.error(commonError);
    } finally {
      savingRef.current = false;
      if (active.current) setSaving(false);
    }
  };

  const handleDeleteRecording = async (recordingId: string) => {
    if (!callId || deletingRecId) return;
    setDeletingRecId(recordingId);
    try {
      await deleteVideoCallRecording(callId, recordingId);
      if (activeRecId === recordingId) revokeMedia();
      setDetails((prev) =>
        prev
          ? { ...prev, recordings: prev.recordings.filter((rec) => rec.id !== recordingId) }
          : prev,
      );
      setConfirmDeleteRecId(null);
      toast.success(staffTexts.recording_deleted);
      onChanged();
    } catch {
      toast.error(commonError);
    } finally {
      setDeletingRecId(null);
    }
  };

  const handleDeleteCall = async () => {
    if (!callId || deletingCall) return;
    setDeletingCall(true);
    try {
      await deleteVideoCall(callId);
      revokeMedia();
      toast.success(staffTexts.call_deleted);
      onChanged();
      onClose();
    } catch {
      toast.error(commonError);
    } finally {
      setDeletingCall(false);
    }
  };

  const dirty =
    details !== null &&
    (title.trim() !== (details.title ?? "").trim() || notes.trim() !== (details.notes ?? "").trim());
  // Dialog handles navigation inside the app. A tab close or reload bypasses it.
  useEffect(() => {
    if (!dirty) return;
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = true;
    };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty]);

  const otherUserIds = (details?.participants ?? [])
    .filter((p) => p.user_id !== meId)
    .map((p) => p.user_id);
  const isAudioOnly = activeRecMime.startsWith("audio/");

  return (
    <Dialog
      open={callId !== null}
      dirty={dirty}
      onSaveBeforeDismiss={() => void handleSaveMetadata(onClose)}
      onOpenChange={(open, event) => {
        if (open) return;
        if (savingRef.current) event.cancel();
        else onClose();
      }}
    >
      <DialogContent className="max-h-[90dvh] overflow-y-auto sm:max-w-2xl lg:max-w-4xl">
        <div className="grid gap-1">
          <DialogTitle><SectionHeading icon={Video}>{details?.title || staffTexts.call_details}</SectionHeading></DialogTitle>
          {details ? (
            <DialogDescription className="flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-xs tabular-nums">
              <span>
                {formatAppDate(details.created_at)} {formatAppTime(details.created_at)}
              </span>
              {details.duration_seconds !== null ? (
                <span>{formatCallLength(details.duration_seconds)}</span>
              ) : null}
            </DialogDescription>
          ) : null}
        </div>

        {loading ? (
          <div className="flex items-center justify-center py-8 text-sm text-muted-foreground">
            <LoaderCircle aria-hidden="true" className="mr-2 size-4 animate-spin" />
          </div>
        ) : loadFailed || !details ? (
          <Banner tone="error">{commonError}</Banner>
        ) : (
          <div className="grid gap-5">
            {/* Recordings playback & management (playback-only, no download) */}
            <section className="grid gap-2.5">
              <div className="flex items-center justify-between gap-2">
                <h3><SectionHeading icon={Film}>{staffTexts.recordings}</SectionHeading></h3>
                {details.recordings.length > 0 ? (
                  <span className="inline-flex items-center gap-1 text-[11px] text-muted-foreground">
                    <Lock aria-hidden="true" className="size-3" />
                    AES-256-GCM
                  </span>
                ) : null}
              </div>

              {details.recordings.length === 0 ? (
                <p className="text-sm text-muted-foreground">{staffTexts.no_recordings}</p>
              ) : (
                <>
                  <ul className="grid gap-2">
                    {details.recordings.map((rec) => {
                      const active = activeRecId === rec.id;
                      const confirming = confirmDeleteRecId === rec.id;
                      return (
                        <li
                          key={rec.id}
                          className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-muted/30 px-3 py-2"
                        >
                          <div className="min-w-0 space-y-0.5">
                            <div className="flex flex-wrap items-center gap-2 text-xs text-foreground">
                              <span className="font-mono tabular-nums">
                                {formatAppDate(rec.created_at)} {formatAppTime(rec.created_at)}
                              </span>
                              {rec.duration_seconds !== null ? (
                                <span className="font-mono tabular-nums font-medium">
                                  {formatCallLength(rec.duration_seconds)}
                                </span>
                              ) : null}
                              <span className="text-muted-foreground">{formatBytes(rec.size_bytes)}</span>
                            </div>
                            <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                              {rec.recorded_by_name ? <span>{rec.recorded_by_name}</span> : null}
                              <span className="inline-flex items-center gap-1 text-emerald-700 dark:text-emerald-400">
                                <ShieldCheck aria-hidden="true" className="size-3" />
                                {fillVideoCallText(staffTexts.consent_confirmed, {
                                  count: String(rec.consent_count),
                                })}
                              </span>
                            </div>
                          </div>

                          <div className="flex shrink-0 items-center gap-1.5">
                            <Button
                              type="button"
                              size="sm"
                              variant={active ? "default" : "outline"}
                              onClick={() => void handlePlay(rec)}
                            >
                              <Play aria-hidden="true" className="size-3.5" />
                              {staffTexts.play_recording}
                            </Button>
                            {confirming ? (
                              <>
                                <Button
                                  type="button"
                                  size="sm"
                                  variant="destructive"
                                  disabled={deletingRecId === rec.id}
                                  onClick={() => void handleDeleteRecording(rec.id)}
                                >
                                  {staffTexts.delete_recording}
                                </Button>
                                <Button
                                  type="button"
                                  size="sm"
                                  variant="ghost"
                                  onClick={() => setConfirmDeleteRecId(null)}
                                >
                                  {staffTexts.cancel}
                                </Button>
                              </>
                            ) : (
                              <Button
                                type="button"
                                size="sm"
                                variant="ghost"
                                aria-label={staffTexts.delete_recording}
                                title={staffTexts.delete_recording}
                                className="text-destructive hover:text-destructive"
                                onClick={() => setConfirmDeleteRecId(rec.id)}
                              >
                                <Trash2 aria-hidden="true" className="size-4" />
                              </Button>
                            )}
                          </div>
                        </li>
                      );
                    })}
                  </ul>

                  {mediaLoading ? (
                    <div className="flex items-center gap-2 rounded-lg border border-border bg-muted/40 px-3 py-4 text-sm text-muted-foreground">
                      <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
                      {staffTexts.playback_loading}
                    </div>
                  ) : mediaError ? (
                    <Banner tone="error">{staffTexts.playback_failed}</Banner>
                  ) : mediaUrl ? (
                    <div className="grid gap-1.5 rounded-lg border border-border bg-card p-2">
                      {isAudioOnly ? (
                        <audio
                          src={mediaUrl}
                          onError={() => setMediaError(true)}
                          controls
                          controlsList="nodownload"
                          onContextMenu={(event) => event.preventDefault()}
                          className="w-full"
                        />
                      ) : (
                        <video
                          src={mediaUrl}
                          onError={() => setMediaError(true)}
                          controls
                          playsInline
                          controlsList="nodownload"
                          disablePictureInPicture
                          onContextMenu={(event) => event.preventDefault()}
                          className="max-h-[24rem] w-full rounded bg-black"
                        />
                      )}
                      <p className="flex items-center gap-1.5 px-1 text-[11px] text-muted-foreground">
                        <Lock aria-hidden="true" className="size-3 shrink-0" />
                        {staffTexts.no_download_notice}
                      </p>
                    </div>
                  ) : null}
                </>
              )}
            </section>

            {/* Encrypted Title & Notes */}
            <section className="grid gap-3 border-t border-border pt-4">
              <h3><SectionHeading icon={FileText}>{staffTexts.call_notes}</SectionHeading></h3>
              <label className="grid gap-1">
                <span className="text-xs font-medium text-muted-foreground">{staffTexts.call_title}</span>
                <Input
                  value={title}
                  maxLength={200}
                  placeholder={staffTexts.call_title_placeholder}
                  disabled={!details.can_edit || saving}
                  onChange={(event) => setTitle(event.target.value)}
                />
              </label>
              <label className="grid gap-1">
                <span className="text-xs font-medium text-muted-foreground">{staffTexts.call_notes}</span>
                <textarea
                  value={notes}
                  maxLength={10000}
                  rows={12}
                  placeholder={staffTexts.call_notes_placeholder}
                  readOnly={!details.can_edit}
                  disabled={saving}
                  onChange={(event) => setNotes(event.target.value)}
                  className="field-sizing-content max-h-[60dvh] min-h-64 w-full resize-y rounded-md border border-input bg-background px-3 py-2 text-sm leading-relaxed text-foreground shadow-xs placeholder:text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
                />
              </label>
              <p className="text-xs text-muted-foreground">{staffTexts.personal_notes}</p>
              {details.can_edit ? (
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[11px] text-muted-foreground">
                    {details.notes_updated_at
                      ? `${formatAppDate(details.notes_updated_at)} ${formatAppTime(details.notes_updated_at)}${
                          details.notes_updated_by_name ? ` · ${details.notes_updated_by_name}` : ""
                        }`
                      : null}
                  </span>
                  <Button
                    type="button"
                    size="sm"
                    disabled={!dirty || saving}
                    onClick={() => void handleSaveMetadata()}
                  >
                    {staffTexts.save}
                  </Button>
                </div>
              ) : null}
            </section>

            {details.clinical_entries.length > 0 ? (
              <section className="grid gap-2 border-t border-border pt-4">
                <h3 className="text-sm font-semibold text-foreground">{staffTexts.record_entries}</h3>
                <ul className="grid gap-1.5">
                  {details.clinical_entries.map((entry) => (
                    <li key={entry.id} className="grid gap-0.5 rounded-md border border-border px-3 py-1.5 text-sm">
                      <div className="flex flex-wrap items-baseline justify-between gap-2">
                        <span className="font-medium text-foreground">{staffTexts[`record_${entry.target}`]}</span>
                        <span className="text-xs text-muted-foreground">
                          {formatAppTime(entry.created_at)}
                          {entry.created_by_name ? ` · ${entry.created_by_name}` : ""}
                        </span>
                      </div>
                      <p className="whitespace-pre-wrap text-foreground">{entry.text}</p>
                    </li>
                  ))}
                </ul>
              </section>
            ) : null}

            {/* Participants & Presence Timeline */}
            <section className="grid gap-2 border-t border-border pt-4">
              <h3 className="text-sm font-semibold text-foreground">{staffTexts.participants_timeline}</h3>
              <ul className="grid gap-1.5">
                {details.participants.map((person) => (
                  <li
                    key={person.user_id}
                    className="flex flex-wrap items-baseline justify-between gap-2 rounded-md border border-border px-3 py-1.5 text-sm"
                  >
                    <div className="min-w-0">
                      <span className="font-medium text-foreground">{person.name}</span>
                      <span className="ml-2 text-xs text-muted-foreground">
                        {formatRoleLabel(person.role, lang)}
                      </span>
                    </div>
                    <div className="font-mono text-xs tabular-nums text-muted-foreground">
                      {person.sessions.length > 0
                        ? person.sessions
                            .map(
                              (s) =>
                                `${formatAppTime(s.joined_at)}–${s.left_at ? formatAppTime(s.left_at) : "…"}`,
                            )
                            .join(", ")
                        : person.state === "declined"
                          ? texts.participant_declined
                          : texts.participant_no_answer}
                    </div>
                  </li>
                ))}
              </ul>
            </section>

            {/* Footer actions: Call again & Delete call */}
            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-4">
              <div>
                {details.can_delete ? (
                  confirmDeleteCall ? (
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-xs text-destructive">{staffTexts.delete_call_confirm}</span>
                      <Button
                        type="button"
                        size="sm"
                        variant="destructive"
                        disabled={deletingCall}
                        onClick={() => void handleDeleteCall()}
                      >
                        {staffTexts.delete_call}
                      </Button>
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        onClick={() => setConfirmDeleteCall(false)}
                      >
                        {staffTexts.cancel}
                      </Button>
                    </div>
                  ) : (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="text-destructive hover:text-destructive"
                      onClick={() => setConfirmDeleteCall(true)}
                    >
                      <Trash2 aria-hidden="true" className="size-4" />
                      {staffTexts.delete_call}
                    </Button>
                  )
                ) : null}
              </div>

              {onCallAgain && otherUserIds.length > 0 ? (
                <Button
                  type="button"
                  size="sm"
                  disabled={!canCallAgain || saving}
                  onClick={() => {
                    const start = () => {
                      onClose();
                      onCallAgain(otherUserIds, details.patient_id, details.lead_id ?? null);
                    };
                    if (dirty) void handleSaveMetadata(start);
                    else start();
                  }}
                >
                  <PhoneCall aria-hidden="true" className="size-4" />
                  {staffTexts.call_again}
                </Button>
              ) : null}
            </div>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
