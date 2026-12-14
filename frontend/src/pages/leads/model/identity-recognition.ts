import { countryLabel } from "@/components/ui/country-select";
import { formatAppDate } from "@/lib/app-time-zone";

import { idDocumentTypeLabel } from "./lead-gwg-statements";
import type { IdentityRecognition } from "./identity-recognition-result";
import { normalizeDocumentNumber, type IdentityDocumentDraft } from "./lead-identity-document-data";
import type { Tx } from "./lead-payer";

export {
  normalizeIdentityRecognition,
  type IdentityRecognition,
  type IdentityRecognitionChecks,
  type IdentityRecognitionHolder,
  type IdentityRecognitionStatus,
} from "./identity-recognition-result";

export type RecognizedDocumentField = "type" | "number" | "authority" | "country" | "issuedOn" | "validUntil";
export const RECOGNIZED_DOCUMENT_FIELDS: readonly RecognizedDocumentField[] = ["type", "number", "authority", "country", "issuedOn", "validUntil"];
export const PRINTED_DOCUMENT_FIELDS: readonly RecognizedDocumentField[] = ["authority", "issuedOn"];

export type RecognitionRowState = "fill" | "same" | "differs";

export type RecognitionRow<Field extends string> = {
  field: Field;
  label: string;
  current: string;
  proposed: string;
  value: string;
  state: RecognitionRowState;
  verified: boolean;
};

const rowState = (current: string, proposed: string): RecognitionRowState =>
  !current ? "fill" : current === proposed ? "same" : "differs";

export function recognitionDocumentRows(
  result: IdentityRecognition,
  draft: IdentityDocumentDraft,
  tx: Tx,
  lang: string,
): RecognitionRow<RecognizedDocumentField>[] {
  const all = result.status === "verified";
  const show: Record<RecognizedDocumentField, (value: string) => string> = {
    type: (value) => idDocumentTypeLabel(value, tx),
    number: (value) => value,
    authority: (value) => value,
    country: (value) => countryLabel(value, lang) || value,
    issuedOn: (value) => formatAppDate(value),
    validUntil: (value) => formatAppDate(value),
  };
  const labels: Record<RecognizedDocumentField, string> = {
    type: tx("Вид документа", "Art des Dokuments"),
    number: tx("Номер документа", "Dokumentnummer"),
    authority: tx("Кем выдан", "Ausstellende Behörde"),
    country: tx("Страна выдачи", "Ausstellungsland"),
    issuedOn: tx("Дата выдачи", "Ausstellungsdatum"),
    validUntil: tx("Действителен до", "Gültig bis"),
  };
  const verified: Record<RecognizedDocumentField, boolean> = {
    type: all,
    country: all,
    number: result.checks.document_number,
    validUntil: result.checks.valid_until,
    authority: all && result.visual.authorityConfident,
    issuedOn: result.checks.valid_until && result.visual.issuedOnConfirmed,
  };
  const current: Record<RecognizedDocumentField, string> = {
    type: draft.type,
    number: normalizeDocumentNumber(draft.number),
    authority: draft.authority.trim(),
    country: draft.country.trim().toUpperCase(),
    issuedOn: draft.issuedOn,
    validUntil: draft.validUntil,
  };
  return RECOGNIZED_DOCUMENT_FIELDS.flatMap((field) => {
    const value = result.document[field];
    if (!value) return [];
    return [
      {
        field,
        label: labels[field],
        current: current[field] ? show[field](current[field]) : "",
        proposed: show[field](value),
        value,
        state: rowState(current[field], value),
        verified: verified[field],
      },
    ];
  });
}

export function onlyFields<Field extends string>(
  rows: RecognitionRow<Field>[],
  fields: readonly Field[] | undefined,
): RecognitionRow<Field>[] {
  if (!fields) return rows;
  const fieldSet = new Set(fields);
  return rows.filter((row) => fieldSet.has(row.field));
}

export function defaultRecognitionSelection<Field extends string>(rows: readonly RecognitionRow<Field>[]): Field[] {
  return rows.filter((row) => row.state === "fill" && row.verified).map((row) => row.field);
}

export function recognitionDocumentPatch(
  rows: readonly RecognitionRow<RecognizedDocumentField>[],
  selected: ReadonlySet<RecognizedDocumentField>,
): Partial<IdentityDocumentDraft> {
  const patch: Partial<IdentityDocumentDraft> = {};
  for (const row of rows) {
    if (row.state === "same" || !selected.has(row.field)) continue;
    patch[row.field] = row.value;
  }
  return patch;
}

export type RecognitionHolderCurrent = {
  lastName?: string | null;
  firstName?: string | null;
  birthDate?: string | null;
  legalSex?: string | null;
  citizenships?: readonly string[] | null;
};

export type RecognizedHolderField = "lastName" | "firstName" | "birthDate" | "legalSex" | "citizenship";

export function comparableName(value: string | null | undefined): string {
  return (value ?? "")
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/ß/g, "ss")
    .toUpperCase()
    .replace(/[^A-Z0-9]+/g, " ")
    .trim();
}

const sexLabel = (value: string, tx: Tx) =>
  value === "female" ? tx("Женский", "Weiblich") : value === "male" ? tx("Мужской", "Männlich") : value;

export function recognitionHolderRows(
  result: IdentityRecognition,
  current: RecognitionHolderCurrent,
  tx: Tx,
  lang: string,
): RecognitionRow<RecognizedHolderField>[] {
  const all = result.status === "verified";
  const holder = result.holder;
  const rows: RecognitionRow<RecognizedHolderField>[] = [];
  const name = (field: "lastName" | "firstName", label: string, proposed: string | null, stored: string | null | undefined) => {
    if (!proposed) return;
    const now = (stored ?? "").trim();
    rows.push({
      field,
      label,
      current: now,
      proposed,
      value: proposed,
      state: !now ? "fill" : comparableName(now) === comparableName(proposed) ? "same" : "differs",
      verified: all,
    });
  };
  name("lastName", tx("Фамилия", "Nachname"), holder.last_name, current.lastName);
  name("firstName", tx("Имя", "Vorname"), holder.first_name, current.firstName);
  if (holder.date_of_birth) {
    const now = (current.birthDate ?? "").slice(0, 10);
    rows.push({
      field: "birthDate",
      label: tx("Дата рождения", "Geburtsdatum"),
      current: now ? formatAppDate(now) : "",
      proposed: formatAppDate(holder.date_of_birth),
      value: holder.date_of_birth,
      state: rowState(now, holder.date_of_birth),
      verified: result.checks.birth_date,
    });
  }
  if (holder.legal_sex && current.legalSex !== undefined) {
    const now = (current.legalSex ?? "").trim();
    rows.push({
      field: "legalSex",
      label: tx("Пол", "Geschlecht"),
      current: now ? sexLabel(now, tx) : "",
      proposed: sexLabel(holder.legal_sex, tx),
      value: holder.legal_sex,
      state: rowState(now, holder.legal_sex),
      verified: all,
    });
  }
  if (holder.citizenship) {
    const codes = (current.citizenships ?? []).map((code) => code.trim().toUpperCase()).filter(Boolean);
    rows.push({
      field: "citizenship",
      label: tx("Гражданство", "Staatsangehörigkeit"),
      current: codes.map((code) => countryLabel(code, lang) || code).join(", "),
      proposed: countryLabel(holder.citizenship, lang) || holder.citizenship,
      value: holder.citizenship,
      state: codes.length === 0 ? "fill" : codes.includes(holder.citizenship) ? "same" : "differs",
      verified: all,
    });
  }
  return rows;
}

export type RecognitionHolderPatch = {
  lastName?: string;
  firstName?: string;
  birthDate?: string;
  legalSex?: string;
  citizenship?: string;
};

export function recognitionHolderPatch(
  rows: readonly RecognitionRow<RecognizedHolderField>[],
  selected: ReadonlySet<RecognizedHolderField>,
): RecognitionHolderPatch {
  const patch: RecognitionHolderPatch = {};
  for (const row of rows) {
    if (row.state === "same" || !selected.has(row.field)) continue;
    patch[row.field] = row.value;
  }
  return patch;
}

export function recognitionFailedChecks(result: IdentityRecognition, tx: Tx): string[] {
  const failed: string[] = [];
  if (!result.checks.document_number) failed.push(tx("номер документа", "Dokumentnummer"));
  if (!result.checks.birth_date) failed.push(tx("дата рождения", "Geburtsdatum"));
  if (!result.checks.valid_until) failed.push(tx("срок действия", "Gültigkeitsdatum"));
  if (failed.length === 0 && !result.checks.composite) failed.push(tx("общая контрольная цифра", "Gesamtprüfziffer"));
  return failed;
}

export function recognitionErrorText(code: string | null | undefined, tx: Tx): string {
  switch (code) {
    case "unsupported_file":
      return tx(
        "Содержимое файла не читается как PDF или изображение (возможно, файл повреждён). Введите данные вручную или загрузите скан заново.",
        "Der Inhalt der Datei ist kein lesbares PDF oder Bild (die Datei ist möglicherweise beschädigt). Bitte manuell eingeben oder den Scan neu hochladen.",
      );
    case "not_an_identity_document":
      return tx("Распознаются только документы, удостоверяющие личность.", "Nur Ausweisdokumente werden gelesen.");
    case "recognition_unavailable":
      return tx("Распознавание на этом сервере недоступно. Введите данные вручную.", "Die Erkennung ist auf diesem Server nicht verfügbar. Bitte manuell eingeben.");
    case "recognition_busy":
    case "rate_limit_exceeded":
      return tx(
        "Сервер сейчас занят распознаванием других документов. Подождите немного и попробуйте ещё раз.",
        "Der Server ist gerade mit der Erkennung anderer Dokumente ausgelastet. Bitte kurz warten und erneut versuchen.",
      );
    case "timeout":
      return tx(
        "Распознавание заняло слишком много времени. Попробуйте ещё раз или загрузите более чёткий скан страницы с фото.",
        "Die Erkennung hat zu lange gedauert. Bitte erneut versuchen oder einen klareren Scan der Datenseite hochladen.",
      );
    default:
      return tx("Не удалось распознать документ. Введите данные вручную.", "Das Dokument konnte nicht gelesen werden. Bitte manuell eingeben.");
  }
}
