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
      if (element.videoWidth && element.videoHeight) {
        element.style.setProperty("--picture-ratio", String(element.videoWidth / element.videoHeight));
      }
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
    <div className={cn("relative flex size-full items-center justify-center overflow-hidden bg-muted",
      fit === "contain" && "[container-type:size]", className)}>
      {showVideo ? (
        <video
          ref={videoRef}
          autoPlay
          playsInline
          muted
          className={cn(
            // The box is exactly the picture, so its rounding cuts the corners a shared window sends as black.
            fit === "contain"
              ? "aspect-(--picture-ratio) h-auto w-[min(100cqw,calc(100cqh*var(--picture-ratio)))] rounded-[max(4px,1.4cqw)] object-contain"
              : "size-full object-cover",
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
