import { useEffect, useRef, useState } from "react";
import { UserPlus } from "lucide-react";

import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { useLang } from "@/lib/i18n";
import type { VideoCall } from "@/lib/video-call/api";
import type { VideoCallStore } from "@/lib/video-call/call-store";
import { fillVideoCallText, type VideoCallStaffTexts, type VideoCallTexts } from "@/lib/video-call/texts";

import { VideoCallPeoplePicker, callRefusal, refusalToast, type PeoplePickerSelection } from "./video-call-people-picker";

/**
 * A 403 at add names the picked person and/or people already in the call who
 * may not be in a call with them. The picker lists neither of the latter, so
 * they are named in the notice, from the call the adder already sees; the
 * picked person is marked either way.
 */
export function addRefusal(
  refusedIds: string[],
  pickedId: string,
  call: VideoCall,
  staffTexts: VideoCallStaffTexts,
): { refused: string[]; notice: string | null } {
  const refused = [pickedId, ...refusedIds.filter((id) => id !== pickedId)];
  const refusedSet = new Set(refusedIds);
  const names = call.participants
    .filter((person) => person.user_id !== pickedId && refusedSet.has(person.user_id))
    .map((person) => person.name);
  return { refused, notice: names.length > 0 ? fillVideoCallText(staffTexts.cannot_add, { names: names.join(", ") }) : null };
}

/**
 * «Добавить участника» from the expanded call: one more person, picked from
 * the people I may call, never someone already in the call. Rendered inside
 * the overlay, so Escape closes only this dialog.
 */
export function VideoCallAddParticipant({
  open,
  onClose,
  call,
  actions,
  texts,
  staffTexts,
  lang,
}: {
  open: boolean;
  onClose: () => void;
  call: VideoCall;
  actions: Pick<VideoCallStore, "addParticipant" | "ringAgain">;
  texts: VideoCallTexts;
  staffTexts: VideoCallStaffTexts;
  lang: "ru" | "de";
}) {
  return (
    <Dialog
      open={open}
      dirty={false}
      allowImplicitDismissal
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogContent className="sm:max-w-lg">
        <DialogTitle><SectionHeading icon={UserPlus}>{staffTexts.add_participant}</SectionHeading></DialogTitle>
        {open ? (
          <AddParticipantForm
            call={call}
            actions={actions}
            texts={texts}
            staffTexts={staffTexts}
            lang={lang}
            onDone={onClose}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

function AddParticipantForm({
  call,
  actions,
  texts,
  staffTexts,
  lang,
  onDone,
}: {
  call: VideoCall;
  actions: Pick<VideoCallStore, "addParticipant" | "ringAgain">;
  texts: VideoCallTexts;
  staffTexts: VideoCallStaffTexts;
  lang: "ru" | "de";
  onDone: () => void;
}) {
  const { t } = useLang();
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<string[]>([]);
  const [patientRequired, setPatientRequired] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  // A refusal arriving after the dialog closed is said in a toast instead.
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const submit = async (selection: PeoplePickerSelection) => {
    const userId = selection.userIds[0];
    if (!userId) return;
    setBusy(true);
    setRefused([]);
    setPatientRequired(false);
    setNotice(null);
    try {
      if (call.participants.some((p) => p.user_id === userId && p.state === "left")) {
        await actions.ringAgain(userId);
      } else {
        await actions.addParticipant({ userId, patientId: selection.patientId });
      }
      onDone();
    } catch (error) {
      const refusal = callRefusal(error, texts, staffTexts);
      if (!mounted.current) {
        const named = refusal.kind === "refused" ? addRefusal(refusal.userIds, userId, call, staffTexts).notice : null;
        const text = named ?? refusalToast(refusal, texts, staffTexts);
        if (text) toast.error(text);
        return;
      }
      if (refusal.kind === "refused") {
        const shown = addRefusal(refusal.userIds, userId, call, staffTexts);
        setRefused(shown.refused);
        setNotice(shown.notice);
      } else if (refusal.kind === "restricted") setRefused([userId]);
      else if (refusal.kind === "patient_required" && selection.portalHasPatientChoice) setPatientRequired(true);
      else if (refusal.kind === "message") setNotice(refusal.text);
      else if (refusal.kind === "ended") onDone();
      else toast.error(texts.connect_failed);
    } finally {
      setBusy(false);
    }
  };

  const departed = call.participants.filter((person) => person.state === "left");
  return (
    <>
      {departed.length > 0 && (
        <ul className="max-h-36 space-y-1 overflow-auto">
          {departed.map((person) => (
            <li key={person.user_id} className="flex items-center justify-between gap-2 rounded-lg bg-muted/50 px-3 py-1.5">
              <span className="min-w-0 truncate text-sm">{person.name}</span>
              <button type="button" disabled={busy} className="min-h-10 shrink-0 text-sm font-medium text-primary disabled:opacity-50"
                onClick={() => void submit({ userIds: [person.user_id], patientId: null, portalUserId: null, portalHasPatientChoice: false })}>
                {staffTexts.ring_again}
              </button>
            </li>
          ))}
        </ul>
      )}
    <VideoCallPeoplePicker
      mode="one"
      texts={staffTexts}
      lang={lang}
      excludeUserIds={call.participants.map((person) => person.user_id)}
      refused={refused}
      patientRequired={patientRequired}
      submitLabel={staffTexts.add}
      busy={busy}
      notice={notice}
      loadErrorText={t.common_error}
      retryLabel={texts.retry}
      onSubmit={(selection) => void submit(selection)}
    />
    </>
  );
}
