type Bilingual = (ru: string, de: string) => string;

function missingConsentNames(privacy: boolean, healthcare: boolean, tx: Bilingual): string[] {
  return [
    privacy ? null : tx("согласие на обработку запроса", "Einwilligung zur Bearbeitung der Anfrage"),
    healthcare ? null : tx("согласие на обработку медицинских данных", "Einwilligung zu Gesundheitsdaten"),
  ].filter((name): name is string => Boolean(name));
}

export function requestConsentStatus(privacy: boolean, healthcare: boolean, tx: Bilingual): string {
  if (privacy && healthcare) return tx("Отмечены в этом обращении", "In dieser Anfrage bestätigt");
  if (!privacy && !healthcare) {
    return tx(
      "Не отмечены: согласия из карточки не переносятся",
      "Nicht bestätigt: Einwilligungen werden nicht aus der Akte übernommen",
    );
  }
  return `${tx("Ещё не отмечено", "Noch nicht bestätigt")}: ${missingConsentNames(privacy, healthcare, tx).join(", ")}`;
}

export function repeatConsentNote(privacy: boolean, healthcare: boolean, tx: Bilingual): string {
  if (!privacy && !healthcare) {
    return tx(
      "Согласия из карточки пациента не переносятся: подтвердите их с клиентом для этого обращения.",
      "Einwilligungen werden nicht aus der Patientenakte übernommen: bitte für diese Anfrage mit dem Kunden bestätigen.",
    );
  }
  return `${tx(
    "Согласия из карточки не переносятся — для этого обращения ещё не отмечено",
    "Einwilligungen werden nicht aus der Akte übernommen – für diese Anfrage noch nicht bestätigt",
  )}: ${missingConsentNames(privacy, healthcare, tx).join(", ")}.`;
}
