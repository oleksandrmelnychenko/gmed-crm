import { useId } from "react";
import { Video } from "lucide-react";

import { Button } from "@/components/ui/button";
import { callerOf, participantRoleLabel, type CallScreen } from "@/lib/video-call/view-model";

import { useCallScreen } from "./use-call-screen";

/**
 * A call ringing for me, top right above the page. It is announced but does
 * not take the focus, so a form being typed in keeps it. «Ответить» claims
 * the call for this tab (other tabs stop ringing) and opens the pre-join.
 */
export function IncomingVideoCallView({ screen }: { screen: CallScreen }) {
  const { snapshot, actions, texts } = screen;
  const titleId = useId();
  const callerId = useId();
  // Also over the camera check of another call; the store offers none while entering or connected.
  const call = snapshot.phase === "idle" || snapshot.phase === "prejoin" ? snapshot.incoming[0] : undefined;
  if (!call) return null;

  const caller = callerOf(call, screen.meId);
  const role = participantRoleLabel(caller, screen);

  return (
    <div
      role="alertdialog"
      aria-modal="false"
      aria-live="assertive"
      aria-labelledby={titleId}
      aria-describedby={callerId}
      data-testid="incoming-video-call"
      className="fixed right-[max(0.75rem,var(--safe-area-right))] top-[calc(4rem+var(--safe-area-top))] z-[60] w-[min(22rem,calc(100vw-1.5rem))] rounded-xl border border-border bg-card p-4 text-card-foreground shadow-lg"
    >
      <p id={titleId} className="flex items-center gap-2 text-sm font-semibold text-foreground">
        <Video aria-hidden="true" className="size-4 shrink-0" />
        {screen.portal ? texts.call_with_gmed : texts.call}
      </p>
      <p id={callerId} className="mt-1.5 flex min-w-0 flex-wrap items-baseline gap-x-2 text-sm">
        <span className="truncate font-medium text-foreground">{caller?.name ?? "GMED"}</span>
        {role ? <span className="text-muted-foreground">{role}</span> : null}
      </p>
      <div className="mt-3 flex justify-end gap-2">
        <Button type="button" variant="outline" size="lg" aria-label={texts.decline} onClick={() => void actions.decline(call.id)}>
          {texts.decline}
        </Button>
        <Button type="button" size="lg" aria-label={texts.answer} onClick={() => void actions.openPrejoin(call.id)}>
          {texts.answer}
        </Button>
      </div>
    </div>
  );
}

export function IncomingVideoCall() {
  const screen = useCallScreen();
  if (!screen) return null;
  return <IncomingVideoCallView screen={screen} />;
}
