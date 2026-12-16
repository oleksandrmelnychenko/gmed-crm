import { useState } from "react";
import { Video } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NewCallDialog } from "@/components/video-call/new-call-dialog";
import { useVideoCall } from "@/components/video-call/video-call-provider";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { videoCallStaffTexts, videoCallTexts } from "@/lib/video-call/texts";

/** «Новый звонок» above the chat list: the same dialog as on «Видеозвонки», for several people at once. */
export function ChatNewCallButton() {
  const { user } = useAuth();
  const { lang, t } = useLang();
  const { snapshot, actions, enabled, isStaff, meId } = useVideoCall();
  const [open, setOpen] = useState(false);
  if (!enabled || !isStaff || !hasCapability(user, "video_calls.use")) return null;
  const staffLang = lang === "ru" ? "ru" : "de";
  const staffTexts = videoCallStaffTexts(staffLang);

  return (
    <>
      <Button
        type="button"
        size="sm"
        disabled={snapshot.phase !== "idle"}
        onClick={() => setOpen(true)}
        className="min-h-11 shrink-0 sm:min-h-0 pointer-coarse:min-h-11"
      >
        <Video aria-hidden="true" />
        {staffTexts.new_call}
      </Button>
      <NewCallDialog
        open={open}
        onClose={() => setOpen(false)}
        actions={actions}
        texts={videoCallTexts(lang)}
        staffTexts={staffTexts}
        lang={staffLang}
        loadErrorText={t.common_error}
        meId={meId}
        phase={snapshot.phase}
      />
    </>
  );
}
