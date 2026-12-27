import { mainDiagnosesFirst } from "@/pages/patients/model/diagnosis-order";

export type PortalDiagnosisTreeItem = {
  id: string;
  parent_id: string | null;
  kind?: string | null;
};

/**
 * Orders diagnoses as a flattened parent-before-children tree in O(N) time,
 * keeping main diagnoses before secondary ones within each sibling group.
 */
export function buildPortalDiagnosisTree<T extends PortalDiagnosisTreeItem>(
  entered: readonly T[],
): T[] {
  const items = mainDiagnosesFirst(entered);
  const ids = new Set(items.map((item) => item.id));
  const childrenByParent = new Map<string | null, T[]>();

  for (const item of items) {
    const parentKey = item.parent_id && ids.has(item.parent_id) ? item.parent_id : null;
    const bucket = childrenByParent.get(parentKey);
    if (bucket) {
      bucket.push(item);
    } else {
      childrenByParent.set(parentKey, [item]);
    }
  }

  const out: T[] = [];
  const visited = new Set<string>();
  const visit = (parent: string | null) => {
    const children = childrenByParent.get(parent);
    if (!children) return;
    for (const item of children) {
      if (visited.has(item.id)) continue;
      visited.add(item.id);
      out.push(item);
      visit(item.id);
    }
  };

  visit(null);
  return out;
}

export type PortalVitalRowKeyInput = {
  measured_at: string;
  bp_systolic?: number | null;
  bp_diastolic?: number | null;
  heart_rate?: number | null;
  temperature_c?: number | string | null;
  oxygen_saturation?: number | null;
  weight_kg?: number | string | null;
  bmi?: number | string | null;
  glucose_mmol?: number | null;
  steps?: number | null;
  sleep_hours?: number | null;
  waist_cm?: number | null;
};

/**
 * Reverses vitals into newest-first order and attaches deterministic domain keys
 * without relying on array indices.
 */
export function withPortalVitalRowKeys<T extends PortalVitalRowKeyInput>(
  items: readonly T[],
): Array<{ item: T; rowKey: string }> {
  const seen = new Map<string, number>();
  const reversed = [...items].reverse();
  return reversed.map((item) => {
    const signature = [
      item.measured_at,
      item.bp_systolic ?? "",
      item.bp_diastolic ?? "",
      item.heart_rate ?? "",
      item.temperature_c ?? "",
      item.oxygen_saturation ?? "",
      item.weight_kg ?? "",
      item.bmi ?? "",
      item.glucose_mmol ?? "",
      item.steps ?? "",
      item.sleep_hours ?? "",
      item.waist_cm ?? "",
    ].join("|");
    const count = (seen.get(signature) ?? 0) + 1;
    seen.set(signature, count);
    return { item, rowKey: count === 1 ? signature : `${signature}#${count}` };
  });
}
