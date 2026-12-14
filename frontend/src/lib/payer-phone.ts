import { isValidPersonPhone, personPhoneAcceptable } from "./person-fields";

export function isValidPayerPhone(value: string): boolean {
  return isValidPersonPhone(value);
}

export function payerPhoneAcceptable(value: string | null | undefined, stored: string | null | undefined): boolean {
  return personPhoneAcceptable(value, stored);
}
