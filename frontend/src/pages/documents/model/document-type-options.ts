import { uiText, type Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";

import { isUnspecificDocumentArt } from "./document-model";

/** The document types staff pick from when they classify a document. */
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

/** A type stored as a code (`framework_contract`) rather than a name typed by staff. */
const SYSTEM_CODE = /^[a-z0-9_]+$/;

/**
 * The type suggestions: the standard types and the types already in use
 * (`arts` of the document lookups), each by its label (QA 2026-10-11: no raw
 * codes). `specificOnly` leaves out the generic upload types, which keep a
 * document in the intake queue, and the system codes of generated or
 * compliance documents (`identity`, `framework_contract` …), by which the
 * lead wizard files a document as a form or offers it for signature.
 */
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
