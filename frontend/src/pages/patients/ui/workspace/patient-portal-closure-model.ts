import type { Lang } from "@/lib/i18n";

/** Item kinds of the closed cabinet, in the order the dialog groups them. */
export const PORTAL_CLOSURE_KINDS = [
  "document",
  "invoice",
  "order",
  "appointment",
  "recommendation",
  "clinical",
  "chat",
] as const;

export type PortalClosureKind = (typeof PORTAL_CLOSURE_KINDS)[number];

export type PortalClosureItem = {
  kind: string;
  id: string;
  label?: string | null;
  date?: string | null;
  detail?: string | null;
};

export type PortalClosureState = {
  patient_id: string;
  closed: boolean;
  closed_at?: string | null;
  closed_by_name?: string | null;
  keep_visible: { kind: string; id: string }[];
  can_manage: boolean;
  items: PortalClosureItem[] | null;
};

const KIND_LABELS: Record<PortalClosureKind, [string, string]> = {
  document: ["Документы", "Dokumente"],
  invoice: ["Счета и платежи", "Rechnungen und Zahlungen"],
  order: ["Заказы и планы", "Aufträge und Pläne"],
  appointment: ["Приёмы", "Termine"],
  recommendation: ["Рекомендации", "Empfehlungen"],
  clinical: ["Медицинская карта", "Krankenakte"],
  chat: ["Чат", "Chat"],
};

const CLINICAL_SECTION_LABELS: Record<string, [string, string]> = {
  diagnoses: ["Диагнозы", "Diagnosen"],
  allergies: ["Аллергии", "Allergien"],
  medications: ["Медикаменты", "Medikamente"],
  procedures: ["Процедуры", "Eingriffe"],
  examinations: ["Обследования", "Untersuchungen"],
  lab_results: ["Лабораторные показатели", "Laborwerte"],
  vitals: ["Показатели здоровья", "Vitalwerte"],
  vaccination: ["Вакцинация", "Impfstatus"],
  doctors: ["Врачи", "Ärzte"],
};

function pick([ru, de]: [string, string], lang: Lang) {
  return lang === "de" ? de : ru;
}

export function portalClosureKindLabel(kind: string, lang: Lang): string {
  const labels = KIND_LABELS[kind as PortalClosureKind];
  return labels ? pick(labels, lang) : kind;
}

export function portalClosureItemLabel(item: PortalClosureItem, lang: Lang): string {
  if (item.kind === "clinical") {
    const labels = CLINICAL_SECTION_LABELS[item.id];
    if (labels) return pick(labels, lang);
  }
  const label = item.label?.trim();
  return label || "—";
}

export function portalClosureItemKey(item: { kind: string; id: string }): string {
  return `${item.kind}:${item.id.toLowerCase()}`;
}

/** Items grouped by kind in the dialog's order; empty groups are left out. */
export function groupPortalClosureItems(
  items: PortalClosureItem[],
): { kind: string; items: PortalClosureItem[] }[] {
  const order = new Map<string, number>(PORTAL_CLOSURE_KINDS.map((kind, index) => [kind, index]));
  const groups = new Map<string, PortalClosureItem[]>();
  for (const item of items) {
    const list = groups.get(item.kind) ?? [];
    list.push(item);
    groups.set(item.kind, list);
  }
  return [...groups.entries()]
    .sort(
      ([a], [b]) =>
        (order.get(a) ?? PORTAL_CLOSURE_KINDS.length) - (order.get(b) ?? PORTAL_CLOSURE_KINDS.length),
    )
    .map(([kind, list]) => ({ kind, items: list }));
}
