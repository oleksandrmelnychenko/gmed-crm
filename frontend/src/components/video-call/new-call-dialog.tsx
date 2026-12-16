import { useEffect, useRef, useState } from "react";
import { Video } from "lucide-react";

import {
  VideoCallPeoplePicker,
  callRefusal,
  refusalToast,
  startCallSucceeded,
  type PeoplePickerSelection,
} from "@/components/video-call/video-call-people-picker";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import type { VideoCallPhase, VideoCallStore } from "@/lib/video-call/call-store";
import type { VideoCallStaffTexts, VideoCallTexts } from "@/lib/video-call/texts";

/**
 * «Новый звонок»: up to five people, at most one patient. A success closes the
 * dialog (the store opens the pre-join); a refusal keeps it open and names
 * who cannot be called.
 */
export function NewCallDialog({
  open,
  onClose,
  actions,
  texts,
  staffTexts,
  lang,
  loadErrorText,
  meId,
  phase,
}: {
  open: boolean;
  onClose: () => void;
  actions: Pick<VideoCallStore, "startCall" | "getSnapshot">;
  texts: VideoCallTexts;
  staffTexts: VideoCallStaffTexts;
  lang: "ru" | "de";
  loadErrorText: string;
  meId: string | null;
  /** This tab's call phase: anything but idle (an answered ring, my own pre-join) closes the dialog. */
  phase: VideoCallPhase;
}) {
  useEffect(() => {
    if (open && phase !== "idle") onClose();
  }, [open, phase]);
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
        <DialogTitle><SectionHeading icon={Video}>{staffTexts.new_call}</SectionHeading></DialogTitle>
        {/* Mounted only while open: every opening starts with an empty choice. */}
        {open ? (
          <NewCallForm
            actions={actions}
            texts={texts}
            staffTexts={staffTexts}
            lang={lang}
            loadErrorText={loadErrorText}
            meId={meId}
            onDone={onClose}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

function NewCallForm({
  actions,
  texts,
  staffTexts,
  lang,
  loadErrorText,
  meId,
  onDone,
}: {
  actions: Pick<VideoCallStore, "startCall" | "getSnapshot">;
  texts: VideoCallTexts;
  staffTexts: VideoCallStaffTexts;
  lang: "ru" | "de";
  loadErrorText: string;
  meId: string | null;
  onDone: () => void;
}) {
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
    setBusy(true);
    setRefused([]);
    setPatientRequired(false);
    setNotice(null);
    try {
      await actions.startCall({ userIds: selection.userIds, patientId: selection.patientId });
      if (startCallSucceeded(actions.getSnapshot())) onDone();
      else if (mounted.current) toast.error(texts.connect_failed);
    } catch (error) {
      const refusal = callRefusal(error, texts, staffTexts);
      if (!mounted.current) {
        const text = refusalToast(refusal, texts, staffTexts) ?? texts.connect_failed;
        toast.error(text);
        return;
      }
      if (refusal.kind === "refused") setRefused(refusal.userIds);
      else if (refusal.kind === "restricted" && selection.portalUserId) setRefused([selection.portalUserId]);
      else if (refusal.kind === "patient_required" && selection.portalHasPatientChoice) setPatientRequired(true);
      else if (refusal.kind === "message") setNotice(refusal.text);
      else toast.error(texts.connect_failed);
    } finally {
      setBusy(false);
    }
  };

  return (
    <VideoCallPeoplePicker
      mode="many"
      texts={staffTexts}
      lang={lang}
      excludeUserIds={meId ? [meId] : []}
      refused={refused}
      patientRequired={patientRequired}
      submitLabel={staffTexts.call_people}
      busy={busy}
      notice={notice}
      loadErrorText={loadErrorText}
      retryLabel={texts.retry}
      onSubmit={(selection) => void submit(selection)}
    />
  );
}
