export type RussianPluralForms = { one: string; few: string; many: string };

export function russianPluralForm(count: number): keyof RussianPluralForms {
  const value = Math.abs(Math.trunc(count));
  const lastTwo = value % 100;
  const last = value % 10;
  if (last === 1 && lastTwo !== 11) return "one";
  if (last >= 2 && last <= 4 && (lastTwo < 12 || lastTwo > 14)) return "few";
  return "many";
}

export function pluralRu(count: number, forms: RussianPluralForms): string {
  return forms[russianPluralForm(count)];
}

export function pluralDe(count: number, one: string, other: string): string {
  return Math.abs(count) === 1 ? one : other;
}
