import type { PortalConciergeServiceItem } from "./portal-shared";

export type PortalServiceNote = {
  kind: "own" | "care_team";
  text: string;
};

export function portalServiceNotes(
  item: Pick<PortalConciergeServiceItem, "patient_note" | "patient_visible_note">,
): PortalServiceNote[] {
  const notes: PortalServiceNote[] = [];
  const own = item.patient_note?.trim();
  if (own) notes.push({ kind: "own", text: own });
  const careTeam = item.patient_visible_note?.trim();
  if (careTeam) notes.push({ kind: "care_team", text: careTeam });
  return notes;
}
