import type { DocumentItem } from "@/pages/documents/model/types";

// The list a document was opened from, for paging in the preview
// (owner 2026-11-30: many uploaded images, each opened on its own).
let pending: readonly DocumentItem[] | null = null;

export function rememberPreviewList(list: readonly DocumentItem[]) {
  pending = list;
}

/** The list remembered by the last click, once. */
export function takePreviewList(): readonly DocumentItem[] | null {
  const list = pending;
  pending = null;
  return list;
}
