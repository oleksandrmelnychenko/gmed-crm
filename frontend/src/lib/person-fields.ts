export const PERSON_NAME_MAX = 100;
export const PERSON_CITY_MAX = 120;
export const PERSON_PHONE_MAX = 40;
export const PERSON_PHONE_MIN_DIGITS = 6;

export function oneLine(value: string | null | undefined): string {
  return (value ?? "").trim().replace(/\s+/g, " ");
}

export function isValidPersonPhone(value: string | null | undefined): boolean {
  const phone = oneLine(value);
  return [...phone].length <= PERSON_PHONE_MAX
    && /^[0-9+\-()/. ]*$/.test(phone)
    && phone.replace(/\D/g, "").length >= PERSON_PHONE_MIN_DIGITS;
}

export function personPhoneAcceptable(value: string | null | undefined, stored: string | null | undefined): boolean {
  const phone = oneLine(value);
  return !phone || phone === oneLine(stored) || isValidPersonPhone(phone);
}

export function isAdultOn(birthDate: string, today: string): boolean {
  const born = /^(\d{4})-(\d{2})-(\d{2})$/.exec(birthDate.trim());
  const now = /^(\d{4})-(\d{2})-(\d{2})$/.exec(today.trim());
  if (!born || !now) return true;
  const eighteenth = `${String(Number(born[1]) + 18).padStart(4, "0")}-${born[2]}-${born[3]}`;
  return eighteenth <= today.trim();
}
