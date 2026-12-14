import type { CSSProperties } from "react";

import type { ColumnDef } from "./types";

export const SELECTION_COLUMN_WIDTH = 40;

export type ComputedColumnLayout<T> = {
  col: ColumnDef<T>;
  effectivePinned: "left" | "right" | undefined;
  isPinned: boolean;
  pinClassName?: string;
  pinStyle?: CSSProperties;
  align: "left" | "right";
  isActionsColumn: boolean;
};

export function columnAlign<T>(col: ColumnDef<T>): "left" | "right" {
  return col.align ?? (col.filterType === "number" ? "right" : "left");
}

export function columnWidth<T>(col: ColumnDef<T>): number | null {
  if (col.width) return col.width;
  return col.pinned ? 160 : null;
}

export function computeColumnLayouts<T>(
  visibleCols: readonly ColumnDef<T>[],
  selectionEnabled: boolean,
  stickyPinningEnabled: boolean,
): ComputedColumnLayout<T>[] {
  const count = visibleCols.length;
  const layouts = new Array<ComputedColumnLayout<T>>(count);
  let leftOffset = selectionEnabled ? SELECTION_COLUMN_WIDTH : 0;

  for (let i = 0; i < count; i += 1) {
    const col = visibleCols[i];
    const effectivePinned = stickyPinningEnabled ? col.pinned : undefined;
    const isPinned = Boolean(effectivePinned);
    let pinClassName: string | undefined;
    let pinStyle: { left?: number; right?: number } | undefined;
    if (effectivePinned === "left") {
      pinClassName = "sticky z-20";
      pinStyle = { left: leftOffset };
      leftOffset += columnWidth(col) ?? 120;
    }
    layouts[i] = {
      col,
      effectivePinned,
      isPinned,
      pinClassName,
      pinStyle,
      align: columnAlign(col),
      isActionsColumn: col.id === "actions" || col.id.endsWith("_actions"),
    };
  }

  if (stickyPinningEnabled) {
    let rightOffset = 0;
    for (let i = count - 1; i >= 0; i -= 1) {
      const layout = layouts[i];
      if (layout.effectivePinned === "right") {
        layout.pinClassName = "sticky z-20";
        layout.pinStyle = { right: rightOffset };
        rightOffset += columnWidth(layout.col) ?? 120;
      }
    }
  }

  return layouts;
}
