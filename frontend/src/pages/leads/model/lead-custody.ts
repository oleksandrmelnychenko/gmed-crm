import type { LeadRepresentation } from "../data/lead-portal-intake-api";
import { isLegalGuardianRelation } from "./lead-trusted-contacts";

export type SoleCustodyChoice = { id: string; name: string };

export function soleCustodyChoices(representation: Pick<LeadRepresentation, "representatives">): SoleCustodyChoice[] {
  return representation.representatives
    .filter((person) => person.role === "legal_representative" && !isLegalGuardianRelation(person.relation ?? ""))
    .map((person) => ({
      id: person.id,
      name: [person.first_name, person.last_name].map((part) => part?.trim() ?? "").filter(Boolean).join(" ") || "—",
    }));
}

export function soleCustodyNeedsChoice(choices: SoleCustodyChoice[]): boolean {
  return choices.length > 1;
}
