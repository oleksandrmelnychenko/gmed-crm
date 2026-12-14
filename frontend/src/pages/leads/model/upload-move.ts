import type { LeadPortalIntake, LeadUploadSlotKind } from "../data/lead-portal-intake-api";
import type { Tx } from "./lead-payer";
import { representativeName } from "./lead-gwg-statements";

export type UploadMoveTarget = {
  value: string;
  kind: LeadUploadSlotKind;
  representativeId: string | null;
  label: string;
};

export function uploadMoveTargets(intake: Pick<LeadPortalIntake, "representation"> | null, tx: Tx): UploadMoveTarget[] {
  const targets: UploadMoveTarget[] = [
    { value: "identity", kind: "identity", representativeId: null, label: tx("Документ пациента", "Ausweis des Patienten") },
  ];
  for (const person of intake?.representation?.representatives ?? []) {
    const name = representativeName(person) || tx("представитель", "Vertreter/in");
    targets.push(
      {
        value: `representative_identity:${person.id}`,
        kind: "representative_identity",
        representativeId: person.id,
        label: `${tx("Документ", "Ausweis")} – ${name}`,
      },
      {
        value: `representative_authority:${person.id}`,
        kind: "representative_authority",
        representativeId: person.id,
        label: `${tx("Подтверждение полномочий", "Vertretungsnachweis")} – ${name}`,
      },
    );
  }
  targets.push(
    { value: "self_funds_proof", kind: "self_funds_proof", representativeId: null, label: tx("Подтверждение источника средств", "Nachweis der Mittelherkunft") },
    { value: "relationship_proof", kind: "relationship_proof", representativeId: null, label: tx("Подтверждение связи с плательщиком", "Nachweis der Beziehung zum Zahler") },
  );
  return targets;
}
