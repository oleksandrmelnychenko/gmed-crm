const UUID = /\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/gi;
const ISO_DATE = /\b(\d{4})-(\d{2})-(\d{2})\b/g;
const TECHNICAL_LINE = /^(katalogschlüssel|catalog key|service key)\s*:/i;

export function readableServiceLineNotes(
  notes: string | null | undefined,
  lang?: "de" | "ru",
): string | null {
  if (!notes) return null;
  const lines = notes
    .split(/\r?\n/)
    .filter((line) => !TECHNICAL_LINE.test(line.trim()))
    .map((line) =>
      line
        .replace(UUID, "")
        .replace(ISO_DATE, (_match, year: string, month: string, day: string) => `${day}.${month}.${year}`)
        .replace(/\s{2,}/g, " ")
        .replace(/\s+([.,;:])/g, "$1")
        .trim(),
    )
    .filter((line) => line !== "" && !/^[^:]{1,40}:$/.test(line))
    .map((line) => (lang ? localizeSystemNoteLine(line, lang) : line));
  return lines.length > 0 ? lines.join("\n") : null;
}

function decimalComma(value: string): string {
  return value.replace(/^(\d+)\.(\d+)$/, "$1,$2");
}

type NoteRule = {
  pattern: RegExp;
  de?: (match: RegExpMatchArray) => string;
  ru: (match: RegExpMatchArray) => string;
};

const HEADLINE_RULES: NoteRule[] = [
  {
    pattern: /^Automatisch aus (dem )?abgeschlossene[mn] medizinische[mn] Termin erstellt$/,
    ru: () => "Автоматически начислено по завершённому медицинскому приёму",
  },
  {
    pattern: /^Geplante Leistung durch den abgeschlossenen medizinischen Termin erbracht$/,
    ru: () => "Запланированная услуга оказана на завершённом медицинском приёме",
  },
  {
    pattern: /^Menge auf 1 ergänzt \(geplant waren ([\d.,]+)\): ein Termin ist eine Einheit$/,
    ru: (match) => `Количество дополнено до 1 (в плане было ${decimalComma(match[1])}): один приём — одна единица`,
  },
  {
    pattern: /^Automatisch aus (dem )?freigegebene[mn] Dolmetscherbericht erstellt$/,
    ru: () => "Автоматически начислено по утверждённому отчёту переводчика",
  },
  {
    pattern: /^Geplante Leistung \(([\d.,]+) Std\.\) durch den freigegebenen Dolmetscherbericht mit den tatsächlichen Stunden ersetzt$/,
    de: (match) =>
      `Geplante Leistung (${decimalComma(match[1])} Std.) durch den freigegebenen Dolmetscherbericht mit den tatsächlichen Stunden ersetzt`,
    ru: (match) =>
      `Запланированная услуга (${decimalComma(match[1])} ч) заменена фактическими часами из утверждённого отчёта переводчика`,
  },
  { pattern: /^Genehmigte Betragsänderung$/, ru: () => "Одобренное изменение суммы" },
  {
    pattern: /^Nachträglich abgerechnete genehmigte Betragsänderung$/,
    ru: () => "Одобренное изменение суммы, начисленное позже",
  },
  {
    pattern: /^(Generated from multi-doctor service group|Aus der Leistungsgruppe mit mehreren Ärzten erstellt)$/,
    de: () => "Aus der Leistungsgruppe mit mehreren Ärzten erstellt",
    ru: () => "Создано из группы услуг нескольких врачей",
  },
];

const LABELS_RU: Record<string, string> = {
  Termin: "Приём",
  Datum: "Дата",
  Anbieter: "Провайдер",
  Arzt: "Врач",
  Dolmetscher: "Переводчик",
  Stunden: "Часы",
  Bericht: "Отчёт",
  Report: "Отчёт",
};

function localizeSystemNoteLine(line: string, lang: "de" | "ru"): string {
  for (const rule of HEADLINE_RULES) {
    const match = line.match(rule.pattern);
    if (match) return lang === "ru" ? rule.ru(match) : rule.de ? rule.de(match) : line;
  }
  const hours = line.match(/^Stunden:\s*([\d.,]+)$/);
  if (hours) return `${lang === "ru" ? "Часы" : "Stunden"}: ${decimalComma(hours[1])}`;
  if (lang === "de") return line;
  const visit = line.match(/^Termin:\s*(.+) am (\d{2}\.\d{2}\.\d{4})$/);
  if (visit) return `Приём: ${visit[1]}, ${visit[2]}`;
  const labelled = line.match(/^([A-Za-zÄÖÜäöüß]+):\s*(.*)$/);
  if (labelled && LABELS_RU[labelled[1]]) return `${LABELS_RU[labelled[1]]}: ${labelled[2]}`;
  return line;
}
