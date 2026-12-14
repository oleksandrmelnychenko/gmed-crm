import { useEffect, useRef, type RefObject } from "react";

import type { Lang } from "@/lib/i18n";

import type { StepId } from "../../model/lead-wizard-types";
import { leadWizardStepScroller } from "./lead-wizard-shell";

export interface UseWizardStepPillParams {
  open: boolean;
  step: StepId;
  lang: Lang;
  stepNavRef: RefObject<HTMLElement | null>;
  stepPanelRef: RefObject<HTMLElement | null>;
  stepTabsRef: RefObject<HTMLDivElement | null>;
  stepPillRef: RefObject<HTMLSpanElement | null>;
}

export function useWizardStepPill({
  open,
  step,
  lang,
  stepNavRef,
  stepPanelRef,
  stepTabsRef,
  stepPillRef,
}: UseWizardStepPillParams) {
  const stepPillReadyRef = useRef(false);

  useEffect(() => {
    if (!open) {
      stepPillReadyRef.current = false;
      if (stepTabsRef.current) delete stepTabsRef.current.dataset.pillReady;
      return;
    }
    const stepNav = stepNavRef.current;
    const stepTabs = stepTabsRef.current;
    const stepPill = stepPillRef.current;
    if (!stepNav || !stepTabs || !stepPill) return;

    const activeStep = () =>
      stepTabs.querySelector<HTMLElement>(`[data-step="${step}"]`);
    const movePill = (animate: boolean) => {
      const active = activeStep();
      if (!active) return;
      if (!animate) {
        const previousTransition = stepPill.style.transition;
        stepPill.style.transition = "none";
        stepPill.style.transform = `translateX(${active.offsetLeft}px)`;
        stepPill.style.width = `${active.offsetWidth}px`;
        void stepPill.offsetWidth;
        stepPill.style.transition = previousTransition;
        return;
      }
      stepPill.style.transform = `translateX(${active.offsetLeft}px)`;
      stepPill.style.width = `${active.offsetWidth}px`;
    };

    const reduceMotion = window.matchMedia(
      "(prefers-reduced-motion: reduce)",
    ).matches;
    const animationFrame = window.requestAnimationFrame(() => {
      movePill(stepPillReadyRef.current && !reduceMotion);
      stepPillReadyRef.current = true;
      stepTabs.dataset.pillReady = "true";

      centerActiveStep(reduceMotion ? "auto" : "smooth");
    });

    function centerActiveStep(behavior: ScrollBehavior) {
      const active = activeStep();
      if (!active || !stepNav) return;
      const navRect = stepNav.getBoundingClientRect();
      const activeRect = active.getBoundingClientRect();
      stepNav.scrollTo({
        behavior,
        left:
          stepNav.scrollLeft +
          activeRect.left -
          navRect.left -
          (stepNav.clientWidth - activeRect.width) / 2,
      });
    }

    let resizeFrame = 0;
    const handleResize = () => {
      window.cancelAnimationFrame(resizeFrame);
      resizeFrame = window.requestAnimationFrame(() => {
        resizeFrame = window.requestAnimationFrame(() => {
          movePill(false);
          centerActiveStep("auto");
        });
      });
    };
    window.addEventListener("resize", handleResize);

    let initialSizesReported = false;
    const tabsObserver =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(() => {
            if (!initialSizesReported) {
              initialSizesReported = true;
              return;
            }
            if (stepPillReadyRef.current) {
              movePill(false);
              centerActiveStep("auto");
            }
          });
    tabsObserver?.observe(stepTabs);
    for (const tab of stepTabs.querySelectorAll<HTMLElement>("[data-step]")) {
      tabsObserver?.observe(tab);
    }

    return () => {
      window.cancelAnimationFrame(animationFrame);
      window.cancelAnimationFrame(resizeFrame);
      window.removeEventListener("resize", handleResize);
      tabsObserver?.disconnect();
    };
  }, [lang, open, step, stepNavRef, stepPillRef, stepTabsRef]);

  useEffect(() => {
    const panel = stepPanelRef.current;
    if (panel) leadWizardStepScroller(panel).scroller.scrollTo({ top: 0 });
  }, [open, step, stepPanelRef]);
}
