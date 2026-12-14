const PASSPORT_NAME = /^[\p{Script=Latin}\p{M}\s'’.-]*$/u;
const HAS_LETTER_RE = /\p{L}/u;
const CYRILLIC_RE = /\p{Script=Cyrillic}/u;
const WORD_SPLIT_RE = /(\s+|-)/;
const SEPARATOR_RE = /^(\s+|-)$/;

export function nameNeedsLatinSpelling(value: string): boolean {
  const trimmed = value.trim();
  return trimmed.length > 0 && (!PASSPORT_NAME.test(trimmed) || !HAS_LETTER_RE.test(trimmed));
}

const RUSSIAN: Record<string, string> = {
  а: "a", б: "b", в: "v", г: "g", д: "d", е: "e", ё: "e", ж: "zh", з: "z", и: "i", й: "i",
  к: "k", л: "l", м: "m", н: "n", о: "o", п: "p", р: "r", с: "s", т: "t", у: "u", ф: "f",
  х: "kh", ц: "ts", ч: "ch", ш: "sh", щ: "shch", ъ: "ie", ы: "y", ь: "", э: "e", ю: "iu", я: "ia",
  і: "i", ї: "i", є: "ie", ґ: "g",
};

const UKRAINIAN: Record<string, string> = {
  а: "a", б: "b", в: "v", г: "h", ґ: "g", д: "d", е: "e", є: "ie", ж: "zh", з: "z", и: "y",
  і: "i", ї: "i", й: "i", к: "k", л: "l", м: "m", н: "n", о: "o", п: "p", р: "r", с: "s",
  т: "t", у: "u", ф: "f", х: "kh", ц: "ts", ч: "ch", ш: "sh", щ: "shch", ь: "", ю: "iu", я: "ia",
  "'": "", "’": "", ʼ: "",
  ё: "e", ъ: "", ы: "y", э: "e",
};

const UKRAINIAN_WORD_START: Record<string, string> = { є: "ye", ї: "yi", й: "y", ю: "yu", я: "ya" };

function capitalise(latin: string, source: string): string {
  if (!latin) return latin;
  return source === source.toUpperCase() && source !== source.toLowerCase()
    ? latin.charAt(0).toUpperCase() + latin.slice(1)
    : latin;
}

function transliterateWord(word: string, ukrainian: boolean): string {
  const chars = Array.from(word);
  const allUpper = word.length > 1 && word === word.toUpperCase() && word !== word.toLowerCase();
  let out = "";
  chars.forEach((char, index) => {
    const lower = char.toLowerCase();
    const atStart = index === 0;
    let latin: string | undefined;
    if (ukrainian) {
      if (lower === "г" && chars[index - 1]?.toLowerCase() === "з") latin = "gh";
      else latin = atStart && UKRAINIAN_WORD_START[lower] ? UKRAINIAN_WORD_START[lower] : UKRAINIAN[lower];
    } else {
      latin = RUSSIAN[lower];
    }
    out += latin === undefined ? char : capitalise(latin, char);
  });
  return allUpper ? out.toUpperCase() : out;
}

export function suggestPassportSpelling(value: string, lang: string | null | undefined): string | null {
  const trimmed = value.trim();
  if (!CYRILLIC_RE.test(trimmed)) return null;
  const ukrainian = lang === "uk" || lang === "ua";
  const latin = trimmed
    .split(WORD_SPLIT_RE)
    .map((part) => (SEPARATOR_RE.test(part) ? part : transliterateWord(part, ukrainian)))
    .join("");
  return nameNeedsLatinSpelling(latin) ? null : latin;
}
