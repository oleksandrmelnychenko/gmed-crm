import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import { Check, NotebookPen, X } from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { useLang } from "@/lib/i18n";
import { toast } from "@/components/ui/toast";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import {
  VIDEO_CALL_RECORD_TARGETS,
  addVideoCallClinicalEntry,
  type VideoCallRecordTarget,
} from "@/lib/video-call/api";
import { shiftCursor } from "@/lib/video-call/call-notes-merge";
import { callNotes, type CallNotesState } from "@/lib/video-call/call-notes-store";
import { fillVideoCallText, type VideoCallStaffTexts, type VideoCallTexts } from "@/lib/video-call/texts";

import { useCallScreen } from "./use-call-screen";
import { useWindowDrag } from "./use-window-drag";

const NOTES_WINDOW_SIZE = { width: 384, height: 448 } as const;
const NOTES_POSITION_KEY = "gmed_video_notes_window_position";

type NotesTexts = { texts: VideoCallTexts; staffTexts: VideoCallStaffTexts };

/**
 * The selected words of the notes go into a section of the patient's medical
 * record; the notes themselves stay as they are.
 */
function RecordTargets({
  field,
  selected,
  callId,
  staffTexts,
}: {
  field: RefObject<HTMLTextAreaElement | null>;
  /** The selected words; empty without a selection. */
  selected: string;
  callId: string;
  staffTexts: VideoCallStaffTexts;
}) {
  const busy = useRef(false);
  /** What went into the record from which words, so a second press does not add them twice. */
  const [added, setAdded] = useState<{ text: string; targets: VideoCallRecordTarget[] }>({ text: "", targets: [] });

  const add = async (target: VideoCallRecordTarget) => {
    const element = field.current;
    const text = element ? element.value.slice(element.selectionStart, element.selectionEnd).trim() : "";
    // The buttons stay as they are while saving: greying all of them out and back reads as a flicker.
    if (!text || busy.current) return;
    busy.current = true;
    try {
      await addVideoCallClinicalEntry(callId, target, text);
      setAdded((before) => ({ text, targets: before.text === text ? [...before.targets, target] : [target] }));
      toast.success(fillVideoCallText(staffTexts.record_added, { section: staffTexts[`record_${target}`] }));
    } catch {
      toast.error(staffTexts.record_failed);
    } finally {
      busy.current = false;
    }
  };

  return (
    <div role="group" aria-label={staffTexts.record_to} className="flex shrink-0 items-center gap-1 overflow-x-auto border-t sm:flex-wrap sm:overflow-visible border-border px-3 py-2">
      <span className="hidden w-full text-[12px] text-muted-foreground sm:block">{staffTexts.record_to}</span>
      {VIDEO_CALL_RECORD_TARGETS.map((target) => {
        const section = staffTexts[`record_${target}`];
        const done = selected !== "" && added.text === selected && added.targets.includes(target);
        return (
          // Around the button, so a press on a disabled one leaves the selection alone too.
          <span key={target} className="relative shrink-0" onMouseDown={(event) => event.preventDefault()}>
            <Button
              type="button"
              size="xs"
              disabled={!selected || done}
              onClick={() => void add(target)}
              className="pointer-coarse:min-h-9"
            >
              {section}
            </Button>
            {done ? (
              <span
                role="img"
                aria-label={fillVideoCallText(staffTexts.record_added, { section })}
                className="pointer-events-none absolute -top-1 -right-1 grid size-3.5 place-items-center rounded-full bg-emerald-600 text-white"
              >
                <Check aria-hidden="true" className="size-2.5" />
              </span>
            ) : null}
          </span>
        );
      })}
    </div>
  );
}

/** Heading, field and save state; shared by the floating window and the column of the expanded call. */
function VideoCallNotesForm({
  notes,
  texts,
  staffTexts,
  onOpenRecord,
}: NotesTexts & { notes: CallNotesState; onOpenRecord?: () => void }) {
  const { user } = useAuth();
  const { t } = useLang();
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const requestClose = () => {
    if (notes.save === "failed") setConfirmDiscard(true);
    else void callNotes.close();
  };
  const mayEditRecord = notes.patientId !== null && hasCapability(user, "patients.medical.edit");
  const [selected, setSelected] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const cursor = useRef({ text: notes.text, start: notes.text.length, end: notes.text.length });
  const ready = notes.load === "ready";

  // A change from another window came in while writing: the cursor stays at its words.
  useLayoutEffect(() => {
    const element = field.current;
    const before = cursor.current;
    if (!element || before.text === notes.text) return;
    const start = shiftCursor(before.text, notes.text, before.start);
    const end = shiftCursor(before.text, notes.text, before.end);
    cursor.current = { text: notes.text, start, end };
    if (document.activeElement === element) element.setSelectionRange(start, end);
  }, [notes.text]);

  useEffect(() => {
    if (ready) field.current?.focus({ preventScroll: true });
  }, [ready]);

  const unsaved = notes.save !== "saved";
  useEffect(() => {
    if (!unsaved) return undefined;
    const warn = (event: BeforeUnloadEvent) => {
      void callNotes.flush();
      event.preventDefault();
      event.returnValue = true;
    };
    const flushHidden = () => {
      if (document.visibilityState === "hidden") void callNotes.flush();
    };
    window.addEventListener("beforeunload", warn);
    document.addEventListener("visibilitychange", flushHidden);
    return () => {
      window.removeEventListener("beforeunload", warn);
      document.removeEventListener("visibilitychange", flushHidden);
    };
  }, [unsaved]);

  const remember = (element: HTMLTextAreaElement) => {
    cursor.current = { text: element.value, start: element.selectionStart, end: element.selectionEnd };
    setSelected(element.value.slice(element.selectionStart, element.selectionEnd).trim());
  };

  return (
    <>
      <div className="flex shrink-0 items-center gap-2 border-b border-border py-1.5 pr-1.5 pl-3">
        <NotebookPen aria-hidden="true" className="size-5 shrink-0 text-primary" />
        <p className="min-w-0 flex-1 truncate text-sm font-semibold text-foreground" title={notes.name}>
          {staffTexts.notes} · {notes.name}
        </p>
        {mayEditRecord ? (
          <StaffLink
            to={`/patients/${notes.patientId}?tab=clinical`}
            onClick={onOpenRecord}
            className="shrink-0 text-[12px] font-medium text-primary hover:underline"
          >
            {staffTexts.patient_card}
          </StaffLink>
        ) : null}
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          title={staffTexts.close}
          aria-label={staffTexts.close}
          onClick={requestClose}
          className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        >
          <X aria-hidden="true" />
        </Button>
      </div>
      <textarea
        ref={field}
        value={notes.text}
        maxLength={10_000}
        disabled={!ready}
        aria-label={staffTexts.call_notes}
        placeholder={staffTexts.call_notes_placeholder}
        onChange={(event) => {
          remember(event.target);
          callNotes.setText(event.target.value);
        }}
        onSelect={(event) => remember(event.currentTarget)}
        onBlur={() => { if (notes.save !== "failed") void callNotes.flush(); }}
        className="min-h-0 flex-1 cursor-text touch-auto resize-none bg-background px-3 py-2 text-base text-foreground select-text placeholder:text-muted-foreground focus-visible:outline-none sm:text-sm"
      />
      {mayEditRecord ? (
        <RecordTargets field={field} selected={ready ? selected : ""} callId={notes.callId} staffTexts={staffTexts} />
      ) : null}
      <div
        role="status"
        className="flex min-h-9 shrink-0 items-center justify-between gap-2 border-t border-border px-3 py-1 text-[12px] text-muted-foreground"
      >
        <span className="min-w-0 truncate" title={staffTexts.personal_notes}>{staffTexts.personal_notes}</span>
        {notes.load === "failed" ? (
          <>
            <span className="text-destructive">{staffTexts.notes_load_failed}</span>
            <Button type="button" size="xs" onClick={() => void callNotes.reload()}>
              {texts.retry}
            </Button>
          </>
        ) : notes.load === "loading" ? null : notes.save === "failed" ? (
          <>
            <span className="text-destructive">{staffTexts.not_saved}</span>
            <Button type="button" size="xs" onClick={() => void callNotes.flush()}>
              {staffTexts.save}
            </Button>
          </>
        ) : notes.save === "saved" ? (
          notes.text ? <span>{staffTexts.saved}</span> : null
        ) : (
          <span>{staffTexts.saving}</span>
        )}
      </div>
      <DirtyDismissConfirmDialog
        open={confirmDiscard && notes.save === "failed"}
        title={t.common_discard_unsaved_confirm}
        message={t.common_overlay_dismiss_blocked}
        cancelLabel={t.common_cancel}
        confirmLabel={t.common_discard_unsaved_action}
        saveLabel={t.common_save_and_close}
        onCancel={() => setConfirmDiscard(false)}
        onConfirm={callNotes.discard}
        onSave={() => {
          setConfirmDiscard(false);
          void callNotes.close();
        }}
      />
    </>
  );
}

function closeNotesOnEscape(event: React.KeyboardEvent<HTMLElement>) {
  if (event.key !== "Escape" || event.nativeEvent.isComposing || event.defaultPrevented) return;
  event.preventDefault();
  event.stopPropagation();
  void callNotes.close();
}

function useCallNotes() {
  const { user } = useAuth();
  const notes = useSyncExternalStore(callNotes.subscribe, callNotes.getSnapshot, callNotes.getSnapshot);
  return notes && notes.userId === user?.id ? notes : null;
}

/** Next to the pictures (below them on a phone) while the call is expanded. */
export function VideoCallNotesColumn({ texts, staffTexts, onOpenRecord }: NotesTexts & { onOpenRecord: () => void }) {
  const notes = useCallNotes();
  if (!notes) return null;
  return (
    <section
      aria-label={staffTexts.call_notes}
      data-testid="video-call-notes"
      onKeyDown={closeNotesOnEscape}
      className="flex h-[50%] min-h-40 shrink-0 flex-col overflow-hidden rounded-lg border border-border bg-card lg:h-auto lg:w-96"
    >
      <VideoCallNotesForm key={notes.callId} notes={notes} texts={texts} staffTexts={staffTexts} onOpenRecord={onOpenRecord} />
    </section>
  );
}

/** The movable window: while the call is collapsed, and after its end until it is closed. */
export function VideoCallNotesWindow() {
  const notes = useCallNotes();
  const screen = useCallScreen();
  const { style, handlers } = useWindowDrag(NOTES_WINDOW_SIZE, NOTES_POSITION_KEY);
  if (!notes || !screen?.staffTexts) return null;
  return (
    <section
      aria-label={screen.staffTexts.call_notes}
      data-testid="video-call-notes"
      onKeyDown={closeNotesOnEscape}
      style={style}
      {...handlers}
      className="fixed right-[max(0.75rem,var(--safe-area-right))] bottom-[calc(5rem+143px+var(--safe-area-bottom))] z-[60] flex h-[min(28rem,calc(var(--vvh,100dvh)-15rem))] w-[min(24rem,calc(100vw-1.5rem))] cursor-grab touch-none flex-col overflow-hidden rounded-xl border border-border bg-card shadow-lg select-none active:cursor-grabbing lg:bottom-[calc(1rem+143px+var(--safe-area-bottom))]"
    >
      <VideoCallNotesForm key={notes.callId} notes={notes} texts={screen.texts} staffTexts={screen.staffTexts} />
    </section>
  );
}
