import { ApiRequestError } from "@/lib/api";

export const LEAD_SELF_DISCLOSURE_TEMPLATE = "lead_self_disclosure";

type Tx = (ru: string, de: string) => string;

type CabinetIntake = {
  submitted_at: string | null;
  changed_since_submit?: boolean | null;
  fill_mode?: string | null;
} | null | undefined;

export function leadSelfDisclosureRecordedByGmed(intake: CabinetIntake): boolean {
  return Boolean(intake) && !intake?.submitted_at && intake?.fill_mode !== "patient";
}

export function leadSelfDisclosureAvailable(intake: CabinetIntake): boolean {
  if (intake?.submitted_at) return !intake.changed_since_submit;
  return leadSelfDisclosureRecordedByGmed(intake);
}

export function leadSelfDisclosureSourceNote(intake: CabinetIntake, tx: Tx): string {
  if (leadSelfDisclosureRecordedByGmed(intake)) {
    return tx(
      "Анкета из данных, внесённых сотрудником («Angaben aufgenommen durch GMED»).",
      "Formular aus den von GMED erfassten Angaben („Angaben aufgenommen durch GMED“).",
    );
  }
  return tx(
    "Ответы из анкеты клиента.",
    "Angaben aus dem Portal.",
  );
}

export function leadSelfDisclosureUnavailableHint(intake: CabinetIntake, tx: Tx): string | null {
  if (leadSelfDisclosureAvailable(intake)) return null;
  if (intake?.changed_since_submit) {
    return tx(
      "Анкета заполняется из данных кабинета. Пациент изменил заявку — анкету можно создать после повторной отправки изменений.",
      "Das Formular wird aus den Angaben im Kundenkabinett erstellt. Der Patient hat die Anfrage geändert – das Formular kann nach dem erneuten Senden erstellt werden.",
    );
  }
  return tx(
    "Анкета заполняется из данных кабинета. Пациент ещё не отправил заявку — после отправки можно создать анкету. Если данные вносите вы сами, выберите «Заполняю сам» на шаге 1: анкета создастся из ваших данных.",
    "Das Formular wird aus den Angaben im Kundenkabinett erstellt. Der Patient hat die Anfrage noch nicht gesendet – danach kann das Formular erstellt werden. Erfassen Sie die Angaben selbst, wählen Sie in Schritt 1 „Ich fülle aus“: Das Formular wird dann aus Ihren Angaben erstellt.",
  );
}

export function leadSelfDisclosureRequirement(
  checks: readonly { key: string; required?: boolean }[] | null | undefined,
): "required" | "optional" | null {
  const required = checks?.find((check) => check.key === "self_disclosure_signed")?.required;
  if (required === undefined) return null;
  return required ? "required" : "optional";
}

export function leadSelfDisclosureRequirementLabel(requirement: "required" | "optional", tx: Tx): string {
  return requirement === "required"
    ? tx("Обязательно: первичное оформление нового пациента", "Pflicht: Erstaufnahme eines neuen Patienten")
    : tx("Необязательно: повторный заказ", "Optional: Folgeauftrag");
}

export function leadSelfDisclosureErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  const codes = [error.body?.code, error.body?.error, error.code];
  if (codes.includes("lead_request_changed_since_submit")) {
    return tx(
      "Пациент изменил заявку после отправки. Анкету можно создать после повторной отправки изменений из кабинета.",
      "Die Anfrage wurde nach dem Senden geändert. Das Patientenformular kann erstellt werden, sobald die Änderungen im Kundenkabinett erneut gesendet wurden.",
    );
  }
  if (codes.includes("lead_request_not_sent")) {
    return tx(
      "Анкету пациента можно создать только после того, как пациент отправил заявку в кабинете (или выберите «Заполняю сам» на шаге 1)",
      "Das Patientenformular kann erst erstellt werden, wenn der Patient die Anfrage im Kundenkabinett gesendet hat (oder wählen Sie in Schritt 1 „Ich fülle aus“)",
    );
  }
  return null;
}
