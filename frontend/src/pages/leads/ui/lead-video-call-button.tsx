import { useRef, useState } from "react";
import { Video } from "lucide-react";

import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { useVideoCall } from "@/components/video-call/video-call-provider";
import { useAuth } from "@/lib/auth";
import { hasCapability, type Actor } from "@/lib/permissions";
import { cn } from "@/lib/utils";
import { errorCode } from "@/lib/video-call/call-store";

import type { LeadVideoCallTarget } from "../model/types";

export type LeadVideoCallTranslator = (ru: string, de: string) => string;

export function canStartLeadVideoCall(actor: Actor, videoEnabled: boolean): boolean {
  return (
    videoEnabled &&
    hasCapability(actor, "leads.edit") &&
    hasCapability(actor, "video_calls.use")
  );
}

export function hasLeadVideoCallTargets(
  targets: readonly LeadVideoCallTarget[] | null | undefined,
): boolean {
  return Array.isArray(targets) && targets.length > 0;
}

function leadVideoCallErrorMessage(error: unknown, tx: LeadVideoCallTranslator): string {
  if (errorCode(error) === "video_call_lead_no_portal_access") {
    return tx(
      "У лида нет действующего входа в кабинет",
      "Der Lead hat keinen aktiven Portalzugang",
    );
  }
  return tx("Не удалось подключиться к звонку", "Verbindung zum Anruf fehlgeschlagen");
}

export function LeadVideoCallButton({
  leadId,
  videoCallTargets,
  disabled = false,
  tx,
  className,
}: {
  leadId: string;
  videoCallTargets?: readonly LeadVideoCallTarget[] | null;
  disabled?: boolean;
  tx: LeadVideoCallTranslator;
  className?: string;
}) {
  const { user } = useAuth();
  const { enabled, snapshot, startLeadCall } = useVideoCall();
  const [starting, setStarting] = useState(false);
  const inFlightRef = useRef(false);

  if (!canStartLeadVideoCall(user, enabled)) return null;

  const label = tx("Видеозвонок", "Videoanruf");
  const hasTargets = hasLeadVideoCallTargets(videoCallTargets);
  const isDisabled = disabled || !hasTargets || starting || snapshot.phase !== "idle";

  const handleClick = async () => {
    if (isDisabled || inFlightRef.current) return;
    inFlightRef.current = true;
    setStarting(true);
    try {
      await startLeadCall(leadId);
    } catch (error) {
      toast.error(leadVideoCallErrorMessage(error, tx));
    } finally {
      inFlightRef.current = false;
      setStarting(false);
    }
  };

  return (
    <Button
      type="button"
      variant="outline"
      size="sm"
      data-testid="lead-video-call-button"
      aria-label={label}
      title={label}
      disabled={isDisabled}
      onClick={() => void handleClick()}
      className={cn("shrink-0 pointer-coarse:min-h-11", className)}
    >
      <Video aria-hidden="true" className="size-3.5" />
      <span>{label}</span>
    </Button>
  );
}
