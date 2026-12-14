import {
  Virtualizer,
  elementScroll,
  observeElementOffset,
  observeElementRect,
  type ScrollToOptions,
  type VirtualItem,
} from "@tanstack/react-virtual";
import { useEffect, useLayoutEffect, useReducer, useState, type RefObject } from "react";
import { flushSync } from "react-dom";

type VirtualKey = string | number | bigint;

const useIsomorphicLayoutEffect =
  typeof document !== "undefined" ? useLayoutEffect : useEffect;

type TableVirtualizerOptions = {
  count: number;
  scrollRef: RefObject<HTMLDivElement | null>;
  estimateSize: number;
  getItemKey: (index: number) => VirtualKey;
  overscan: number;
  enabled: boolean;
};

type TableVirtualizerSnapshot = {
  virtualRows: readonly VirtualItem[];
  totalSize: number;
};

type TableVirtualizerController = {
  instance: Virtualizer<HTMLDivElement, Element>;
  measureElement: (node: Element | null) => void;
  scrollToIndex: (index: number, options?: ScrollToOptions) => void;
  measure: () => void;
  syncAndReadSnapshot: (
    options: TableVirtualizerOptions,
    notify: () => void,
    version: number,
  ) => TableVirtualizerSnapshot;
};

function createTableVirtualizerController(
  initial: TableVirtualizerOptions,
): TableVirtualizerController {
  let notify: () => void = () => {};
  let measuringFromRef = false;
  let lastEstimateSize = initial.estimateSize;
  let lastVersion = -1;

  const buildOptions = (opts: TableVirtualizerOptions) => ({
    count: opts.count,
    enabled: opts.enabled,
    getScrollElement: () => opts.scrollRef.current,
    estimateSize: () => lastEstimateSize,
    getItemKey: opts.getItemKey,
    overscan: opts.overscan,
    observeElementRect,
    observeElementOffset,
    scrollToFn: elementScroll,
    onChange: (_instance: Virtualizer<HTMLDivElement, Element>, sync: boolean) => {
      if (sync && !measuringFromRef) {
        flushSync(notify);
      } else {
        notify();
      }
    },
  });

  const instance = new Virtualizer<HTMLDivElement, Element>(buildOptions(initial));
  const rawMeasureElement = instance.measureElement;

  const measureElement = (node: Element | null) => {
    measuringFromRef = true;
    try {
      rawMeasureElement(node);
    } finally {
      measuringFromRef = false;
    }
  };

  const scrollToIndex = (index: number, options?: ScrollToOptions) => {
    instance.scrollToIndex(index, options);
  };

  const measure = () => {
    instance.measure();
  };

  const syncAndReadSnapshot = (
    opts: TableVirtualizerOptions,
    nextNotify: () => void,
    version: number,
  ): TableVirtualizerSnapshot => {
    notify = nextNotify;
    lastEstimateSize = opts.estimateSize;
    lastVersion = version;
    instance.setOptions(buildOptions(opts));
    return {
      virtualRows: instance.getVirtualItems(),
      totalSize: instance.getTotalSize(),
    };
  };

  void lastVersion;

  return {
    instance,
    measureElement,
    scrollToIndex,
    measure,
    syncAndReadSnapshot,
  };
}

export function useTableVirtualizer(options: TableVirtualizerOptions) {
  const [version, bumpVersion] = useReducer((v: number) => v + 1, 0);
  const [controller] = useState(() => createTableVirtualizerController(options));

  const snapshot = controller.syncAndReadSnapshot(options, bumpVersion, version);

  useIsomorphicLayoutEffect(() => {
    return controller.instance._didMount();
  }, [controller]);

  useIsomorphicLayoutEffect(() => {
    return controller.instance._willUpdate();
  });

  useEffect(() => {
    controller.measure();
  }, [controller, options.estimateSize]);

  return {
    virtualRows: snapshot.virtualRows,
    totalSize: snapshot.totalSize,
    measureElement: controller.measureElement,
    scrollToIndex: controller.scrollToIndex,
  };
}
