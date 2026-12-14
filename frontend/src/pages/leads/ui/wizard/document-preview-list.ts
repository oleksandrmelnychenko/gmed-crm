import type { DocumentItem } from "@/pages/documents/model/types";

let pending: readonly DocumentItem[] | null = null;

export function rememberPreviewList(list: readonly DocumentItem[]) {
  pending = list;
}

export function takePreviewList(): readonly DocumentItem[] | null {
  const list = pending;
  pending = null;
  return list;
}
