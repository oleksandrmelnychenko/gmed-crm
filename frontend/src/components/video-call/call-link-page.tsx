import { useEffect, useRef } from "react";
import { useParams } from "react-router-dom";

import { toast } from "@/components/ui/toast";
import { useStaffNavigate } from "@/lib/use-staff-navigate";

import { useCallScreen } from "./video-call-provider";

/**
 * `/call/:id` (the link of an invitation, a notice or an e-mail): opens the
 * pre-join of that call over the start page. An ended or unknown call says
 * «Звонок завершён». A signed-out visitor reaches this page again after the
 * sign-in through the shell's usual return to a deep link.
 */
export function CallLinkPage() {
  const { id } = useParams();
  const { staffGo } = useStaffNavigate();
  const screen = useCallScreen();
  const actions = screen?.actions ?? null;
  const ended = screen?.texts.ended ?? null;
  const handledRef = useRef<string | null>(null);

  useEffect(() => {
    staffGo("/", { replace: true });
    if (!actions || !id || handledRef.current === id) return;
    handledRef.current = id;
    const before = actions.getSnapshot();
    void actions.openPrejoin(id).then(() => {
      const after = actions.getSnapshot();
      // `openPrejoin` is silent for an unknown call; an ended one sets a
      // notice (said by the layer). Never a word while a call is running.
      if (after.phase === "idle" && after.notice === before.notice && ended) toast.info(ended);
    });
  }, [actions, ended, id, staffGo]);

  return null;
}
