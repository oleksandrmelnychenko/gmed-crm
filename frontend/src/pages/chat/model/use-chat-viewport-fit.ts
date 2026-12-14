import { useLayoutEffect, useState, type RefObject } from "react";

export function useChatViewportFit({
  workspaceRef,
  activePeer,
}: {
  workspaceRef: RefObject<HTMLDivElement | null>;
  activePeer: string | null;
}) {
  const [phoneWorkspaceHeight, setPhoneWorkspaceHeight] = useState<number | null>(null);
  const [composerNeedsSafeArea, setComposerNeedsSafeArea] = useState(false);

  useLayoutEffect(() => {
    const node = workspaceRef.current;
    const main = node?.closest("main");
    if (!node || !main || typeof window.matchMedia !== "function") return;
    const touchViewportMedia = window.matchMedia("(max-width: 767px), (pointer: coarse)");
    const fit = () => {
      if (main.clientHeight <= 0) return;
      const mainRect = main.getBoundingClientRect();
      const nodeRect = node.getBoundingClientRect();
      const paddingBottom = Number.parseFloat(getComputedStyle(main).paddingBottom) || 0;
      const offsetInMain = nodeRect.top - mainRect.top + main.scrollTop;
      const mainAvailable = Math.floor(main.clientHeight - offsetInMain - paddingBottom);
      const tabbar = document.querySelector<HTMLElement>('[data-testid="patient-mobile-tabbar"]');
      const tabbarVisible = Boolean(tabbar && tabbar.getBoundingClientRect().height > 0);
      if (touchViewportMedia.matches && window.visualViewport) {
        const vv = window.visualViewport;
        const vvBottom = vv.offsetTop + vv.height;
        const keyboardOpen =
          vvBottom < mainRect.bottom - 16 || window.innerHeight - vv.height > 130;
        const effectiveBottom = Math.min(mainRect.bottom, vvBottom);
        const bottomInset = keyboardOpen ? 8 : paddingBottom;
        const viewportAvailable = Math.floor(effectiveBottom - nodeRect.top - bottomInset);
        const nextHeight = keyboardOpen
          ? viewportAvailable
          : Math.min(mainAvailable, viewportAvailable);
        const minHeight = vv.height < 420 || window.innerHeight < 420 ? 160 : 220;
        setPhoneWorkspaceHeight(Math.max(minHeight, nextHeight));
        setComposerNeedsSafeArea(!tabbarVisible && !keyboardOpen);
        return;
      }
      const minHeight = window.innerHeight < 420 ? 160 : 240;
      setPhoneWorkspaceHeight(Math.max(minHeight, mainAvailable));
      setComposerNeedsSafeArea(!tabbarVisible);
    };
    fit();
    const observer = typeof ResizeObserver === "function" ? new ResizeObserver(fit) : null;
    if (observer) {
      observer.observe(main);
      if (main.parentElement) observer.observe(main.parentElement);
      for (const child of Array.from(main.children)) observer.observe(child);
    }
    const vv = window.visualViewport;
    window.addEventListener("resize", fit);
    vv?.addEventListener("resize", fit);
    vv?.addEventListener("scroll", fit);
    touchViewportMedia.addEventListener?.("change", fit);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", fit);
      vv?.removeEventListener("resize", fit);
      vv?.removeEventListener("scroll", fit);
      touchViewportMedia.removeEventListener?.("change", fit);
    };
  }, [activePeer, workspaceRef]);

  return {
    phoneWorkspaceHeight,
    composerNeedsSafeArea,
  };
}
