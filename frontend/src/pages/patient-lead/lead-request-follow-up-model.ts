import type {
  EnhancedDetailsPatch,
  ExtraAnswers,
  ExtraQuestionAsks,
  FollowUpBlock,
  LeadRequest,
  LeadRequestFollowUp,
} from "./lead-request-api";

export const FOLLOW_UP_BLOCKS = ["K", "L", "R", "A", "B", "C", "F", "G", "H", "I", "J"] as const satisfies readonly FollowUpBlock[];
const BEFORE_SUBMIT_BLOCKS: ReadonlySet<FollowUpBlock> = new Set(["A", "F", "K", "L", "H", "J", "R"]);

export function followUpBeforeSubmit(request: Pick<LeadRequest, "follow_up"> & Partial<Pick<LeadRequest, "submitted_at">>): boolean {
  return !request.submitted_at && request.follow_up?.before_submit === true;
}

const FOLLOW_UP_BLOCK_SET: ReadonlySet<string> = new Set(FOLLOW_UP_BLOCKS);

function isFollowUpBlock(value: string): value is FollowUpBlock {
  return FOLLOW_UP_BLOCK_SET.has(value);
}

export function openFollowUpBlocks(request: Pick<LeadRequest, "follow_up"> & Partial<Pick<LeadRequest, "identification" | "submitted_at">>): FollowUpBlock[] {
  const followUp = request.follow_up;
  if (!followUp?.required) return [];
  const open = new Set(followUp.blocks.map((block) => block.trim().toUpperCase()).filter(isFollowUpBlock));
  return FOLLOW_UP_BLOCKS.filter((block) => open.has(block)
    && (!followUpBeforeSubmit(request) || BEFORE_SUBMIT_BLOCKS.has(block))
    && !(block === "H" && request.identification && request.identification.pep_self !== true && request.identification.pep_related !== true)
    && !(block === "J" && request.identification && request.identification.sanctions_links !== true));
}

export function followUpShown(request: Pick<LeadRequest, "follow_up" | "submitted_at"> & Partial<Pick<LeadRequest, "identification">>): boolean {
  return (Boolean(request.submitted_at) || followUpBeforeSubmit(request)) && openFollowUpBlocks(request).length > 0;
}

export function followUpMissing(request: Pick<LeadRequest, "follow_up"> & Partial<Pick<LeadRequest, "identification">>, block: FollowUpBlock): string[] {
  if (!openFollowUpBlocks(request).includes(block)) return [];
  return request.follow_up?.missing?.[block] ?? [];
}

export function followUpMissingAll(request: Pick<LeadRequest, "follow_up"> & Partial<Pick<LeadRequest, "identification">>): Array<{ block: FollowUpBlock; key: string }> {
  const missingByBlock = request.follow_up?.missing;
  if (!missingByBlock) return [];
  const result: Array<{ block: FollowUpBlock; key: string }> = [];
  for (const block of openFollowUpBlocks(request)) {
    const keys = missingByBlock[block];
    if (!keys) continue;
    for (const key of keys) result.push({ block, key });
  }
  return result;
}

export function followUpRequestedAgainAt(request: Pick<LeadRequest, "follow_up">): string | null {
  const followUp = request.follow_up;
  if (!followUp?.requested_at || followUp.answered_at) return null;
  return followUp.requested_at;
}

export function followUpAnswered(request: Pick<LeadRequest, "follow_up"> & Partial<Pick<LeadRequest, "identification">>): boolean {
  return Boolean(request.follow_up?.answered_at) && request.follow_up?.changed_since_answer !== true && followUpMissingAll(request).length === 0;
}

export function missingOfRefusal(body: Record<string, unknown> | null): Record<string, string[]> | null {
  const missing = body?.missing;
  if (!missing || typeof missing !== "object" || Array.isArray(missing)) return null;
  const result: Record<string, string[]> = {};
  for (const [block, keys] of Object.entries(missing as Record<string, unknown>)) {
    if (Array.isArray(keys)) result[block] = keys.filter((key): key is string => typeof key === "string");
  }
  return result;
}

const FAMILY_RELATIONSHIPS: ReadonlySet<string> = new Set(["spouse", "parent", "child", "sibling", "grandparent", "relative"]);

export function familyPayer(request: Pick<LeadRequest, "payer">): boolean {
  return FAMILY_RELATIONSHIPS.has(request.payer?.relationship_kind ?? "");
}

export function paymentReasonAskedWithPayer(request: Pick<LeadRequest, "payer">): boolean {
  const type = request.payer?.payer_type;
  return request.payer?.payer_kind === "third_party" && (type === "company" || type === "organisation" || type === "insurance");
}

export const STATED_FUNDS_SOURCES = ["income", "savings", "asset_sale", "inheritance_gift", "other"] as const;
export type StatedFundsSource = (typeof STATED_FUNDS_SOURCES)[number];

export function blockAKey(key: string): string {
  if (key.startsWith("enhanced_")) return blockAKey(key.slice("enhanced_".length));
  if (key.startsWith("self_funds_")) return blockAKey(`funds_${key.slice("self_funds_".length)}`);
  if (key === "funds_sources") return "funds_source";
  if (key === "payer_funds_sources") return "payer_funds_source";
  return key;
}

const NO_ASKS: ExtraQuestionAsks = {
  payer_funds: false,
  funds: false,
  occupation: false,
  sector: false,
  funds_proof: false,
  payer_states_funds: false,
};

export function blockAAsks(request: Pick<LeadRequest, "follow_up" | "payer" | "payer_questionnaire"> & Partial<Pick<LeadRequest, "minor">>): ExtraQuestionAsks {
  const work: Partial<ExtraQuestionAsks> = request.minor ? {} : { occupation: true, sector: true };
  const sectorOnly: Partial<ExtraQuestionAsks> = request.minor ? {} : { sector: true };
  if (request.payer_questionnaire) return { ...NO_ASKS, ...sectorOnly, payer_states_funds: true };
  if (!request.payer) return { ...NO_ASKS, ...work };
  if (request.payer?.payer_kind === "third_party") {
    return { ...NO_ASKS, ...work, payer_states_funds: true };
  }
  if (request.payer?.payer_kind === "representative") return { ...NO_ASKS, ...sectorOnly };
  if (request.follow_up?.funds_asked === false) return { ...NO_ASKS, ...work };
  return { ...NO_ASKS, funds: true, ...work, funds_proof: true };
}

export type ExtraTextField = keyof ExtraAnswers;
export type ExtraSourceField = "funds_source" | "payer_funds_source";

export type ExtraDraft = Record<keyof ExtraAnswers, string>;

export const EXTRA_FIELDS: Array<keyof ExtraAnswers> = [
  "payer_funds_source",
  "payer_funds_description",
  "funds_source",
  "funds_description",
  "occupation",
  "sector",
];

const MULTILINE: ReadonlySet<keyof ExtraAnswers> = new Set(["funds_description", "payer_funds_description"]);

export function fundsSourceOptions(followUp: Pick<LeadRequestFollowUp, "funds_source_options"> | null | undefined): StatedFundsSource[] {
  const offered = followUp?.funds_source_options ?? [];
  const known = STATED_FUNDS_SOURCES.filter((source) => offered.includes(source));
  return known.length > 0 ? known : [...STATED_FUNDS_SOURCES];
}

export function draftFromExtra(followUp: Pick<LeadRequestFollowUp, "answers"> | null | undefined): ExtraDraft {
  const answers = followUp?.answers;
  return {
    funds_source: answers?.funds_source ?? "",
    funds_description: answers?.funds_description ?? "",
    payer_funds_source: answers?.payer_funds_source ?? "",
    payer_funds_description: answers?.payer_funds_description ?? "",
    occupation: answers?.occupation ?? "",
    sector: answers?.sector ?? "",
  };
}

export function extraValue(field: keyof ExtraAnswers, draft: ExtraDraft): string {
  const value = draft[field].trim();
  return MULTILINE.has(field) ? value : value.replace(/\s+/g, " ");
}

export function askedExtraFields(asks: ExtraQuestionAsks): Set<keyof ExtraAnswers> {
  const fields = new Set<keyof ExtraAnswers>();
  if (asks.payer_funds) {
    fields.add("payer_funds_source");
    fields.add("payer_funds_description");
  }
  if (asks.funds) {
    fields.add("funds_source");
    fields.add("funds_description");
  }
  if (asks.occupation) fields.add("occupation");
  if (asks.sector) fields.add("sector");
  return fields;
}

export function extraPatch(
  saved: ExtraDraft,
  draft: ExtraDraft,
  asked: ReadonlySet<keyof ExtraAnswers>,
  rejected: Partial<Record<keyof ExtraAnswers, string>> = {},
): EnhancedDetailsPatch {
  const patch: EnhancedDetailsPatch = {};
  for (const field of EXTRA_FIELDS) {
    if (!asked.has(field)) continue;
    const next = extraValue(field, draft);
    if (next === extraValue(field, saved) || rejected[field] === next) continue;
    patch[field] = next;
  }
  return patch;
}

const EXTRA_FIELD_SET: ReadonlySet<string> = new Set(EXTRA_FIELDS);

export function extraFieldOf(field: unknown): keyof ExtraAnswers | null {
  if (typeof field !== "string") return null;
  const key = blockAKey(field);
  return EXTRA_FIELD_SET.has(key) ? (key as keyof ExtraAnswers) : null;
}

export function fundsDescriptionRequired(sources: string | readonly string[]): boolean {
  return typeof sources === "string" ? sources === "other" : sources.includes("other");
}
