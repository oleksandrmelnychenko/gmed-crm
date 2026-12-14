import { uiText, type Lang } from "@/lib/i18n";

export const BLOCKED_MEDICAL_SLOT_TITLE = "Blocked medical slot";

export function localizeBlockedAppointmentTitle<
  T extends { title: string; is_blocked?: boolean | null },
>(item: T, lang?: Lang): T {
  if (!item.is_blocked || item.title !== BLOCKED_MEDICAL_SLOT_TITLE) return item;
  return { ...item, title: uiText("appointments_blocked_slot", lang) };
}
