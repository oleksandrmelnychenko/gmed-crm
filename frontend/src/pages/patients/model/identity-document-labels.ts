type PassportDictionary = Partial<
  Record<
    | "patient_profile_editor_passport"
    | "patient_profile_editor_passport_number"
    | "patient_passport_expired"
    | "patient_passport_expiring",
    string
  >
>;

export type IdentityDocumentLabels = {
  title: string;
  number: string;
  expired: string;
  expiring: string;
};

export function identityDocumentLabels(
  documentType: string | null | undefined,
  lang: string,
  dictionary: PassportDictionary,
): IdentityDocumentLabels {
  const de = lang === "de";
  const type = documentType?.trim() ?? "";
  if (type === "" || type === "passport") {
    return {
      title: dictionary.patient_profile_editor_passport ?? (de ? "Reisepass" : "Паспорт"),
      number:
        dictionary.patient_profile_editor_passport_number ?? (de ? "Passnummer" : "Номер паспорта"),
      expired: dictionary.patient_passport_expired ?? (de ? "Reisepass abgelaufen" : "Паспорт просрочен"),
      expiring:
        dictionary.patient_passport_expiring ??
        (de ? "Reisepass läuft bald ab" : "Паспорт скоро истекает"),
    };
  }
  return de
    ? {
        title: "Ausweisdokument",
        number: "Dokumentnummer",
        expired: "Dokument abgelaufen",
        expiring: "Dokument läuft bald ab",
      }
    : {
        title: "Документ, удостоверяющий личность",
        number: "Номер документа",
        expired: "Документ просрочен",
        expiring: "Документ скоро истекает",
      };
}
