import type { LeadRepresentation } from "../data/lead-portal-intake-api";
import { isLegalGuardianRelation } from "./lead-trusted-contacts";

/** A parent staff may name as the one who keeps the custody alone. */
export type SoleCustodyChoice = { id: string; name: string };

/**
 * The child's parents staff choose from when one parent alone keeps the custody
 * (QA 2026-11-30, B-3): every legal representative on file but a guardian (Vormund).
 */
export function soleCustodyChoices(representation: Pick<LeadRepresentation, "representatives">): SoleCustodyChoice[] {
  return representation.representatives
    .filter((person) => person.role === "legal_representative" && !isLegalGuardianRelation(person.relation ?? ""))
    .map((person) => ({
      id: person.id,
      name: [person.first_name, person.last_name].map((part) => part?.trim() ?? "").filter(Boolean).join(" ") || "—",
    }));
}

/**
 * Whether switching to "one parent alone" asks staff which parent keeps the custody: only
 * when two or more parents are on file. The choice is never made silently.
 */
export function soleCustodyNeedsChoice(choices: SoleCustodyChoice[]): boolean {
  return choices.length > 1;
}
