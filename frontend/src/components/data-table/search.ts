type FieldAccessor<T> = (row: T) => unknown;

export type SearchContext<T> = {
  fields: readonly FieldAccessor<T>[];
};

const HAS_DE_UMLAUT_RE = /[äöüß]/;
const DE_UMLAUT_RE = /[äöüß]/g;
const NON_DIGIT_RE = /\D/g;
const WHITESPACE_SPLIT_RE = /\s+/u;
const DE_UMLAUT_MAP: Record<string, string> = {
  ä: "ae",
  ö: "oe",
  ü: "ue",
  ß: "ss",
};

type PreparedToken = {
  text: string;
  digits: string;
};

export function deNormalize(value: string): string {
  const lower = value.toLowerCase();
  if (!HAS_DE_UMLAUT_RE.test(lower)) return lower;
  return lower.replace(DE_UMLAUT_RE, (ch) => DE_UMLAUT_MAP[ch] ?? ch);
}

export function tokenize(query: string): string[] {
  const trimmed = query.trim();
  if (!trimmed) return [];
  return deNormalize(trimmed)
    .split(WHITESPACE_SPLIT_RE)
    .filter(Boolean);
}

function digitsOnly(value: string): string {
  return value.replace(NON_DIGIT_RE, "");
}

function prepareTokens(
  tokens: readonly string[],
  alreadyNormalized: boolean,
): { prepared: PreparedToken[]; needsDigits: boolean } {
  const prepared: PreparedToken[] = [];
  let needsDigits = false;
  for (let i = 0; i < tokens.length; i += 1) {
    const token = tokens[i];
    const text = alreadyNormalized ? token : deNormalize(token);
    const rawDigits = digitsOnly(token);
    const digits = rawDigits.length >= 3 ? rawDigits : "";
    if (digits !== "") needsDigits = true;
    prepared.push({ text, digits });
  }
  return { prepared, needsDigits };
}

function matchesPreparedTokens(
  blob: string,
  digitBlob: string,
  prepared: readonly PreparedToken[],
): boolean {
  for (let i = 0; i < prepared.length; i += 1) {
    const token = prepared[i];
    if (
      !blob.includes(token.text) &&
      (token.digits === "" || !digitBlob.includes(token.digits))
    ) {
      return false;
    }
  }
  return true;
}

function valueToSearchString(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string") return deNormalize(value);
  if (Array.isArray(value)) return value.map(valueToSearchString).join(" ");
  if (typeof value === "number" || typeof value === "boolean") return deNormalize(String(value));
  return "";
}

function buildSearchBlob<T>(row: T, ctx: SearchContext<T>): string {
  const { fields } = ctx;
  const len = fields.length;
  if (len === 0) return "";
  let blob = valueToSearchString(fields[0](row));
  for (let i = 1; i < len; i += 1) {
    blob += " " + valueToSearchString(fields[i](row));
  }
  return blob;
}

export function matchesSearch<T>(row: T, tokens: readonly string[], ctx: SearchContext<T>): boolean {
  if (tokens.length === 0) return true;
  const { prepared, needsDigits } = prepareTokens(tokens, false);
  const blob = buildSearchBlob(row, ctx);
  const digitBlob = needsDigits ? digitsOnly(blob) : "";
  return matchesPreparedTokens(blob, digitBlob, prepared);
}

export function applySearch<T>(
  rows: readonly T[],
  query: string,
  ctx: SearchContext<T>,
): T[] {
  const tokens = tokenize(query);
  if (tokens.length === 0) return rows.slice();
  const { prepared, needsDigits } = prepareTokens(tokens, true);
  const matched: T[] = [];
  for (let i = 0; i < rows.length; i += 1) {
    const row = rows[i];
    const blob = buildSearchBlob(row, ctx);
    const digitBlob = needsDigits ? digitsOnly(blob) : "";
    if (matchesPreparedTokens(blob, digitBlob, prepared)) {
      matched.push(row);
    }
  }
  return matched;
}

export type SearchIndex<T> = Array<{ row: T; blob: string; digitBlob: string }>;

export function buildSearchIndex<T>(
  rows: readonly T[],
  ctx: SearchContext<T>,
): SearchIndex<T> {
  const index: SearchIndex<T> = [];
  for (let i = 0; i < rows.length; i += 1) {
    const row = rows[i];
    const blob = buildSearchBlob(row, ctx);
    index.push({ row, blob, digitBlob: digitsOnly(blob) });
  }
  return index;
}

export function searchWithIndex<T>(
  index: SearchIndex<T>,
  query: string,
): T[] {
  const tokens = tokenize(query);
  if (tokens.length === 0) return index.map((entry) => entry.row);
  const { prepared } = prepareTokens(tokens, true);
  const rows: T[] = [];
  for (let i = 0; i < index.length; i += 1) {
    const entry = index[i];
    if (matchesPreparedTokens(entry.blob, entry.digitBlob, prepared)) {
      rows.push(entry.row);
    }
  }
  return rows;
}
