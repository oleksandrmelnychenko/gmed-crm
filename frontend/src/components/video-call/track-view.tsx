import { useEffect, useRef } from "react";

import { cn } from "@/lib/utils";
import { initialsOf } from "@/lib/video-call/view-model";

/**
 * One picture of the call: the tile's video while there is one, the person's
 * initials otherwise. Sound never plays here (the room plays it from hidden
 * elements of its own), so the video element is always muted.
 */
export function TrackView({
  trackKey,
  bindKey,
  showVideo,
  name,
  attach,
  mirrored = false,
  fit = "cover",
  className,
}: {
  trackKey: string;
  /** Changes whenever the room changes (a new connection), so the video is bound again. */
  bindKey: string;
  showVideo: boolean;
  name: string;
  attach: (trackKey: string, element: HTMLMediaElement) => () => void;
  mirrored?: boolean;
  fit?: "cover" | "contain";
  className?: string;
}) {
  const videoRef = useRef<HTMLVideoElement>(null);

  useEffect(() => {
    const element = videoRef.current;
    if (!showVideo || !element) return undefined;
    const updateAspect = () => {
      element.toggleAttribute("data-wide", element.videoWidth > element.videoHeight);
    };
    element.addEventListener("resize", updateAspect);
    const detach = attach(trackKey, element);
    updateAspect();
    return () => {
      element.removeEventListener("resize", updateAspect);
      detach();
    };
  }, [attach, bindKey, showVideo, trackKey]);

  return (
    <div className={cn("relative flex size-full items-center justify-center overflow-hidden bg-muted", className)}>
      {showVideo ? (
        <video
          ref={videoRef}
          autoPlay
          playsInline
          muted
          className={cn(
            "size-full",
            fit === "contain" ? "object-contain" : "object-cover",
            mirrored && "-scale-x-100",
          )}
        />
      ) : (
        <span
          aria-hidden="true"
          className="flex size-14 items-center justify-center rounded-full bg-background text-lg font-semibold text-foreground"
        >
          {initialsOf(name)}
        </span>
      )}
    </div>
  );
}
