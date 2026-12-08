import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, X } from "lucide-react";

import { formatAppDateTime } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import {
  CURRENT_CUSTOMER_RELEASE,
  localizeReleaseText,
} from "@/lib/release-notes";
import { cn } from "@/lib/utils";

export const BUILD_RELEASE_CHANNEL_LABEL =
  CURRENT_CUSTOMER_RELEASE.channel === "development" ? "DEV" : "PROD";

export function buildReleaseDialogTitle(lang: "de" | "ru") {
  return lang === "de" ? "Wichtige Neuerungen" : "Главные обновления";
}

export function BuildReleaseWidget({
  onOpen,
  open: controlledOpen,
  onOpenChange,
  triggerClassName,
}: {
  onOpen?: () => void;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  triggerClassName?: string;
}) {
  const { lang } = useLang();
  const [uncontrolledOpen, setUncontrolledOpen] = useState(false);
  const isControlled = controlledOpen !== undefined;
  const open = isControlled ? controlledOpen : uncontrolledOpen;
  const setOpen = useCallback(
    (next: boolean) => {
      if (!isControlled) setUncontrolledOpen(next);
      onOpenChange?.(next);
    },
    [isControlled, onOpenChange],
  );
  const [panelPosition, setPanelPosition] = useState<{ left: number; top: number } | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const panelRef = useRef<HTMLElement>(null);
  const release = CURRENT_CUSTOMER_RELEASE;
  const channelLabel = BUILD_RELEASE_CHANNEL_LABEL;
  const text = lang === "de"
    ? {
        button: "Neu",
        dialog: buildReleaseDialogTitle("de"),
        close: "Build-Informationen schließen",
        date: "Erstellt",
        unknownDate: "Zeitpunkt nicht verfügbar",
      }
    : {
        button: "Новое",
        dialog: buildReleaseDialogTitle("ru"),
        close: "Закрыть информацию о билде",
        date: "Собрано",
        unknownDate: "Время сборки не указано",
      };
  const buildTime = formatAppDateTime(release.builtAt) || text.unknownDate;

  useEffect(() => {
    if (!open) return;

    const closeOnPointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (
        !rootRef.current?.contains(target) &&
        !panelRef.current?.contains(target)
      ) {
        setOpen(false);
      }
    };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };

    document.addEventListener("pointerdown", closeOnPointerDown);
    document.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("pointerdown", closeOnPointerDown);
      document.removeEventListener("keydown", closeOnEscape);
    };
  }, [open, setOpen]);

  useEffect(() => {
    if (!open) return;

    const positionPanel = () => {
      const rect = rootRef.current?.getBoundingClientRect();
      if (!rect || (rect.width === 0 && rect.height === 0)) {
        setPanelPosition(null);
        return;
      }
      const panelWidth = Math.min(370, window.innerWidth - 24);
      setPanelPosition({
        left: Math.max(12, Math.min(rect.right - panelWidth, window.innerWidth - panelWidth - 12)),
        top: rect.bottom + 8,
      });
    };

    positionPanel();
    window.addEventListener("resize", positionPanel);
    window.addEventListener("orientationchange", positionPanel);
    return () => {
      window.removeEventListener("resize", positionPanel);
      window.removeEventListener("orientationchange", positionPanel);
    };
  }, [open]);

  const toggle = () => {
    const next = !open;
    if (next) onOpen?.();
    setOpen(next);
  };

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        aria-expanded={open}
        aria-haspopup="dialog"
        aria-label={`${text.dialog}: ${channelLabel}, ${release.build}, ${buildTime}`}
        title={`${channelLabel} · ${release.build} · ${buildTime}`}
        onClick={toggle}
        className={cn(
          "flex min-h-10 items-center gap-1.5 rounded-md bg-[#111111] px-2.5 font-mono text-[10.5px] font-semibold tracking-[0.02em] text-[#789487] transition-colors hover:bg-black hover:text-[#8fa99c] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 motion-reduce:transition-none lg:h-7 lg:min-h-0 pointer-coarse:min-h-11",
          triggerClassName,
        )}
      >
        <span>{channelLabel}</span>
        {/* Compact viewports show only the channel; the panel names the build time. */}
        <span aria-hidden="true" className="hidden text-[#566b62] lg:inline">·</span>
        <span className="hidden xl:inline">{text.button}</span>
        <span className="hidden tracking-normal lg:inline">{buildTime}</span>
      </button>

      {open ? createPortal(
        <>
          <button
            type="button"
            tabIndex={-1}
            aria-label={text.close}
            className="fixed inset-0 z-40 cursor-default touch-none border-0 bg-transparent p-0"
            onClick={() => setOpen(false)}
          />
          <section
            ref={panelRef}
            role="dialog"
            aria-label={text.dialog}
            style={panelPosition ? { left: panelPosition.left, top: panelPosition.top } : undefined}
            className={cn(
              "fixed z-40 flex max-h-[calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col overflow-hidden rounded-xl border border-border bg-card text-foreground shadow-xl",
              panelPosition
                ? "w-[min(370px,calc(100vw-1.5rem-var(--safe-area-left)-var(--safe-area-right)))]"
                : "left-[max(0.75rem,var(--safe-area-left))] right-[max(0.75rem,var(--safe-area-right))] top-[calc(3.5rem+var(--safe-area-top))] sm:left-auto sm:right-[max(1rem,var(--safe-area-right))] sm:w-[min(370px,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))]",
            )}
          >
            <div className="shrink-0 border-b border-border bg-card px-4 py-3.5 text-foreground">
              <div className="flex items-start justify-between gap-3">
                <div className="min-w-0">
                  <p className="flex items-center gap-2 font-mono text-[10px] font-medium text-muted-foreground">
                    <span className="text-[#587363]">{channelLabel}</span>
                    <span aria-hidden="true" className="text-border">·</span>
                    {text.dialog}
                  </p>
                  <h2 className="mt-1 text-[15px] font-semibold leading-5">
                    {localizeReleaseText(release.title, lang)}
                  </h2>
                </div>
                <button
                  type="button"
                  aria-label={text.close}
                  onClick={() => setOpen(false)}
                  className="flex size-10 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none lg:size-7 pointer-coarse:size-11"
                >
                  <X aria-hidden="true" className="size-4" />
                </button>
              </div>
              <div className="mt-2.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-[10.5px] text-muted-foreground">
                <span className="font-mono text-foreground">Build {release.build}</span>
                <span aria-hidden="true" className="size-1 rounded-full bg-border" />
                <span>{text.date}: {buildTime}</span>
              </div>
            </div>

            <div className="min-h-0 flex-1 divide-y divide-border overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] sm:max-h-[min(540px,calc(var(--vvh,100dvh)-9.5rem-var(--safe-area-top)-var(--safe-area-bottom)))]">
              {release.notes.map((note) => (
                <article key={`${note.commit}-${note.title.ru}`} className="flex gap-3 px-4 py-3.5">
                  <span className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full border border-border bg-card text-[var(--brand)]">
                    <Check aria-hidden="true" className="size-3.5" />
                  </span>
                  <div className="min-w-0">
                    <h3 className="text-[12.5px] font-semibold leading-5">
                      {localizeReleaseText(note.title, lang)}
                    </h3>
                    <p className="mt-0.5 text-[11.5px] leading-[18px] text-muted-foreground">
                      {localizeReleaseText(note.description, lang)}
                    </p>
                  </div>
                </article>
              ))}
            </div>
          </section>
        </>,
        document.body,
      ) : null}
    </div>
  );
}
