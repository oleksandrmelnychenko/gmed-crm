import { uiText, type Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";

import { isUnspecificDocumentArt } from "./document-model";

export const DOCUMENT_TYPES = [
  "Arztbrief",
  "Entlassungsbrief",
  "Befund",
  "Befundbericht",
  "Laborbefund",
  "Radiologischer Befund",
  "Histologischer Befund",
  "Pathologischer Befund",
  "OP-Bericht",
  "Gutachten",
  "Verordnung",
  "Überweisung",
  "Untersuchungsplan",
  "Medikationsplan",
  "Rechnung",
  "Kostenvoranschlag",
  "Zahlungsbeleg",
  "Versicherungsunterlage",
  "Korrespondenz",
  "Reisepass",
  "Vertrag",
  "Einverständniserklärung",
  "Terminbestätigung",
  "Übersetzung",
  "Sonstiges",
] as const;

export type DocumentTypeOption = { value: string; label: string };

const SYSTEM_CODE = /^[a-z0-9_]+$/;

export function documentTypeOptions(
  arts: readonly string[],
  lang: Lang,
  { specificOnly = false }: { specificOnly?: boolean } = {},
): DocumentTypeOption[] {
  return Array.from(new Set([...DOCUMENT_TYPES, ...arts].filter(Boolean)))
    .filter((art) => !specificOnly || (!isUnspecificDocumentArt(art) && !SYSTEM_CODE.test(art)))
    .sort()
    .map((art) => ({
      value: art,
      label: localizeDocumentCode(art, (key) => uiText(key, lang)),
    }));
}
