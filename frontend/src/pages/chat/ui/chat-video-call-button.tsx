import { useState } from "react";
import { Video } from "lucide-react";

import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { useVideoCall } from "@/components/video-call/video-call-provider";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { errorCode } from "@/lib/video-call/call-store";
import { videoCallTexts } from "@/lib/video-call/texts";

export function ChatVideoCallButton({
  peerId,
  patientId,
  onPatientRequired,
}: {
  peerId: string;
  patientId: string | undefined;
  onPatientRequired: () => void;
}) {
  const { user } = useAuth();
  const { lang } = useLang();
  const { snapshot, actions, enabled, isStaff } = useVideoCall();
  const [starting, setStarting] = useState(false);
  if (!enabled || !isStaff || !hasCapability(user, "video_calls.use")) return null;
  const texts = videoCallTexts(lang);

  const start = async () => {
    setStarting(true);
    try {
      await actions.startCall({ peerUserId: peerId, patientId: patientId ?? null });
    } catch (error) {
      if (errorCode(error) === "patient_context_required") onPatientRequired();
      else toast.error(texts.connect_failed);
    } finally {
      setStarting(false);
    }
  };

  return (
    <Button
      type="button"
      size="sm"
      title={texts.call}
      aria-label={texts.call}
      disabled={starting || snapshot.phase !== "idle"}
      onClick={() => void start()}
      className="min-h-11 shrink-0 sm:min-h-0 pointer-coarse:min-h-11"
    >
      <Video aria-hidden="true" />
      <span className="hidden sm:inline">{texts.call}</span>
    </Button>
  );
}
