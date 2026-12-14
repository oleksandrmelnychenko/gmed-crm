import { ApiRequestError } from "@/lib/api";
import type { DocumentItem } from "@/pages/documents/model/types";

export const GWG_IDENTIFICATION_TEMPLATE = "gwg_identification";

export type GwgRepresentativeSubject = `representative:${string}`;

export type GwgSheetSubject = "contract_partner" | "payer" | GwgRepresentativeSubject;

type Tx = (ru: string, de: string) => string;

const REPRESENTATIVE_PREFIX = "representative:";

export function gwgRepresentativeSubject(representativeId: string): GwgRepresentativeSubject {
  return `${REPRESENTATIVE_PREFIX}${representativeId}`;
}

function isRepresentativeSubject(value: unknown): value is GwgRepresentativeSubject {
  return typeof value === "string" && value.startsWith(REPRESENTATIVE_PREFIX) && value.length > REPRESENTATIVE_PREFIX.length;
}

export function gwgSheetSubject(document: Pick<DocumentItem, "generated_bindings">): GwgSheetSubject {
  const binding = document.generated_bindings?.gwg_identification;
  const subject = binding && typeof binding === "object" ? (binding as { subject?: unknown }).subject : null;
  if (isRepresentativeSubject(subject)) return subject;
  return subject === "payer" ? "payer" : "contract_partner";
}

export function currentGwgSheet(
  documents: readonly DocumentItem[],
  subject: GwgSheetSubject,
): DocumentItem | undefined {
  return documents
    .filter((document) =>
      document.generated_template_id === GWG_IDENTIFICATION_TEMPLATE
      && !document.file_deleted_at
      && document.is_latest_version !== false
      && gwgSheetSubject(document) === subject)
    .sort((a, b) => (b.created_at ?? "").localeCompare(a.created_at ?? ""))[0];
}

export function gwgSheetRequest(input: {
  leadId: string;
  subject: GwgSheetSubject;
  orderId?: string | null;
  orderNumber?: string | null;
  replaceDocument?: Pick<DocumentItem, "id" | "order_id"> | null;
}): Record<string, unknown> {
  const replaced = input.replaceDocument ?? null;
  const orderId = replaced ? replaced.order_id : (input.orderId ?? null);
  const orderNumber = orderId && orderId === input.orderId ? input.orderNumber : undefined;
  return {
    template_id: GWG_IDENTIFICATION_TEMPLATE,
    lead_id: input.leadId,
    order_id: orderId ?? undefined,
    replace_document_id: replaced?.id ?? undefined,
    language: "de",
    document_language: "de",
    document_direction: "outgoing",
    document_variant: "original",
    access_category: "patient",
    status: "active",
    bindings: {
      order_number: orderNumber ?? undefined,
      gwg_identification: { subject: input.subject },
    },
  };
}

const REPRESENTATIVE_UPLOAD_ARTS = new Set(["representative_identity", "representative_authority"]);

export function isRepresentativeUploadArt(art: string | null | undefined): boolean {
  return REPRESENTATIVE_UPLOAD_ARTS.has((art ?? "").trim().toLowerCase());
}

const PAYER_UPLOAD_ARTS = new Set(["payer_identity", "payer_funds_proof"]);

export function isOtherPersonUploadArt(art: string | null | undefined): boolean {
  const key = (art ?? "").trim().toLowerCase();
  return REPRESENTATIVE_UPLOAD_ARTS.has(key) || PAYER_UPLOAD_ARTS.has(key);
}

export type GwgSheetButton = {
  subject: GwgSheetSubject;
  personName: string;
  organisation?: true;
};

export const GWG_LEGAL_ENTITY_FORM = "legal_entity";

export function isGwgLegalEntitySheet(document: Pick<DocumentItem, "generated_bindings">): boolean {
  const binding = document.generated_bindings?.gwg_identification;
  const form = binding && typeof binding === "object" ? (binding as { form?: unknown }).form : null;
  return form === GWG_LEGAL_ENTITY_FORM;
}

const ADULT_ACTING_SLOTS = new Set(["agent", "guardian"]);

export function adultActingPersons<T extends { slot: string | null }>(
  representatives: readonly T[] | null | undefined,
): T[] {
  return (representatives ?? []).filter((person) => person.slot !== null && ADULT_ACTING_SLOTS.has(person.slot));
}

export type GwgSheetPlan = {
  buttons: GwgSheetButton[];
  lacksRepresentative: boolean;
  payerIsOrganisation: boolean;
  payerSamePersonName: string | null;
};

export function gwgSheetPlan(input: {
  minor: boolean;
  representatives: ReadonlyArray<{ id: string; name: string }>;
  actingPersons?: ReadonlyArray<{ id: string; name: string }>;
  payer: { payer_kind?: string | null; payer_type?: string | null } | null | undefined;
  payerSamePersonName?: string | null;
  payerSamePersonUnknown?: boolean;
}): GwgSheetPlan {
  const representativeButton = (person: { id: string; name: string }): GwgSheetButton => ({
    subject: gwgRepresentativeSubject(person.id),
    personName: person.name.trim(),
  });
  const buttons: GwgSheetButton[] = input.minor
    ? input.representatives.map(representativeButton)
    : [
        { subject: "contract_partner", personName: "" },
        ...(input.actingPersons ?? []).map(representativeButton),
      ];
  const thirdParty = input.payer?.payer_kind === "third_party";
  const payerIsOrganisation = thirdParty && (input.payer?.payer_type ?? "person") !== "person";
  const privatePayer = thirdParty && !payerIsOrganisation;
  const samePerson = privatePayer && input.minor ? input.payerSamePersonName ?? null : null;
  const undecided = input.minor && input.payerSamePersonUnknown === true;
  if (privatePayer && samePerson === null && !undecided) {
    buttons.push({ subject: "payer", personName: "" });
  }
  if (payerIsOrganisation) {
    buttons.push({ subject: "payer", personName: "", organisation: true });
  }
  return {
    buttons,
    lacksRepresentative: input.minor && input.representatives.length === 0,
    payerIsOrganisation,
    payerSamePersonName: samePerson,
  };
}

export const PAYER_DETAILS_INCOMPLETE = "payer_details_incomplete";

export function gwgSheetErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  const codes = [error.body?.code, error.body?.error, error.code];
  if (codes.includes("minor_sheet_per_representative")) {
    return tx(
      "Пациент несовершеннолетний: лист формируется на каждого законного представителя, а не на ребёнка. Обновите страницу и выберите представителя",
      "Der Patient ist minderjährig: Der Bogen wird je gesetzlicher Vertreterin / gesetzlichem Vertreter erstellt, nicht für das Kind. Bitte die Seite aktualisieren und die Vertretung auswählen",
    );
  }
  if (codes.includes("representative_sheet_not_available")) {
    return tx(
      "Для этого человека лист сформировать нельзя: он не числится законным представителем несовершеннолетнего. Представителем или опекуном (Betreuer) взрослого пациента в кабинете он тоже не указан. Обновите страницу и проверьте данные о представителях",
      "Für diese Person kann kein Bogen erstellt werden: Sie ist nicht als gesetzliche Vertretung eines Minderjährigen erfasst. Als Vertreter/in oder Betreuer/in eines volljährigen Patienten ist sie im Kundenkabinett ebenfalls nicht angegeben. Bitte die Seite aktualisieren und die Angaben zur Vertretung prüfen",
    );
  }
  if (codes.includes("payer_is_representative")) {
    return tx(
      "Платит родитель / законный представитель ребёнка: он идентифицируется на листе представителя, отдельного листа плательщика нет",
      "Es zahlt ein Elternteil / gesetzlicher Vertreter des Kindes: Er wird auf seinem Vertreterbogen identifiziert, ein eigener Zahlerbogen entfällt",
    );
  }
  if (codes.includes("payer_is_not_a_natural_person")) {
    return tx(
      "Для организации лист для физических лиц не формируется",
      "Für Organisationen wird der Bogen für natürliche Personen nicht erstellt",
    );
  }
  if (codes.includes(PAYER_DETAILS_INCOMPLETE)) {
    return error.body?.scope === PAYER_PERSON_SCOPE
      ? gwgPersonPayerSheetMissingText(error.body?.missing, tx)
      : gwgPayerSheetMissingText(error.body?.missing, tx);
  }
  return null;
}

export const PAYER_PERSON_SCOPE = "payer_person";

export function gwgPersonPayerSheetMissingLabels(missing: unknown, tx: Tx): string[] {
  const person: Record<string, [string, string]> = {
    id_document_type: ["вид документа", "Ausweisart"],
  };
  const labels: string[] = [];
  const seen = new Set<string>();
  for (const key of Array.isArray(missing) ? missing : []) {
    if (typeof key !== "string") continue;
    const field = key.startsWith("payer_") ? key.slice("payer_".length) : key;
    const pair = person[field] ?? PAYER_SHEET_FIELD_LABELS[field];
    const label = pair ? tx(...pair) : field.replaceAll("_", " ");
    if (!seen.has(label)) {
      seen.add(label);
      labels.push(label);
    }
  }
  return labels;
}

export function gwgPersonPayerSheetHint(tx: Tx): string {
  return tx(
    "Внесите данные со скана в карточке «Документ плательщика» (раздел «Кто платит»), затем сформируйте лист заново.",
    "Daten aus der Kopie im Feld „Ausweis des Zahlers“ (Bereich „Wer zahlt“) erfassen, danach den Bogen neu erstellen.",
  );
}

export function gwgPersonPayerSheetMissingText(missing: unknown, tx: Tx): string {
  const labels = gwgPersonPayerSheetMissingLabels(missing, tx);
  const base = tx(
    "Подтвердить подпись нельзя: данные документа плательщика не внесены",
    "Die Unterschrift kann nicht bestätigt werden: Ausweisdaten des Zahlers fehlen",
  );
  const hint = gwgPersonPayerSheetHint(tx);
  return labels.length > 0 ? `${base}: ${labels.join(", ")}. ${hint}` : `${base}. ${hint}`;
}

const PAYER_SHEET_FIELD_LABELS: Record<string, [string, string]> = {
  statement_not_submitted: ["плательщик ещё не отправил ответы по своей ссылке", "Angaben der zahlenden Person über den eigenen Zugang fehlen"],
  not_an_organisation: ["плательщик больше не организация — сформируйте лист заново", "der Zahler ist keine Organisation mehr – Bogen neu erstellen"],
  organisation_name: ["название", "Firma / Name"],
  legal_form: ["правовая форма", "Rechtsform"],
  seat_address: ["юридический адрес", "Sitz / Anschrift"],
  representative_name: ["представитель организации", "vertretungsberechtigte Person"],
  id_document_type: ["вид документа представителя", "Ausweisart der vertretungsberechtigten Person"],
  id_document_number: ["номер документа", "Ausweisnummer"],
  id_issuing_authority: ["кем выдан документ", "ausstellende Behörde"],
  id_issuing_country: ["страна выдачи документа", "Ausstellungsland"],
  id_valid_until: ["срок действия документа", "gültig bis"],
  id_document_expired: ["документ просрочен — нужен действующий", "Ausweis abgelaufen – ein gültiger ist nötig"],
  id_document_unreadable: ["документ нечитаем — нужен новый скан", "Ausweis unleserlich – neuer Scan nötig"],
  id_document_number_invalid: ["номер документа в неверном формате", "Ausweisnummer im falschen Format"],
  id_issuing_country_invalid: ["страна выдачи не из списка", "Ausstellungsland nicht aus der Liste"],
  id_dates_invalid: ["даты документа не сходятся", "Ausweisdaten passen nicht zusammen"],
  id_upload: ["скан документа представителя", "Ausweiskopie der vertretungsberechtigten Person"],
  beneficial_owners: ["бенефициары (или ответ «нет лиц с долей более 25 %»)", "wirtschaftlich Berechtigte (oder „keine Person über 25 %“)"],
  payment_reason: ["причина оплаты", "Zweck der Zahlung"],
  pep: ["ответы о PEP", "Angaben zu PEP"],
  sanctions_links: ["ответ о связях с санкциями", "Angabe zu Sanktionsverbindungen"],
  funds: ["источник средств", "Herkunft der Mittel"],
};

export function gwgPayerSheetMissingText(missing: unknown, tx: Tx): string {
  const labels = gwgPayerSheetMissingLabels(missing, tx);
  const base = tx(
    "Подтвердить подпись нельзя: не хватает данных организации-плательщика",
    "Die Unterschrift kann nicht bestätigt werden: Es fehlen Angaben der zahlenden Organisation",
  );
  const hint = gwgPayerSheetHint(tx);
  return labels.length > 0 ? `${base}: ${labels.join(", ")}. ${hint}` : `${base}. ${hint}`;
}

export function gwgPayerSheetMissingLabels(missing: unknown, tx: Tx): string[] {
  const labels: string[] = [];
  const seen = new Set<string>();
  for (const key of Array.isArray(missing) ? missing : []) {
    if (typeof key !== "string") continue;
    const field = key.startsWith("payer_") ? key.slice("payer_".length) : key;
    const pair = PAYER_SHEET_FIELD_LABELS[field];
    const label = pair ? tx(...pair) : field.replaceAll("_", " ");
    if (!seen.has(label)) {
      seen.add(label);
      labels.push(label);
    }
  }
  return labels;
}

export function gwgPayerSheetHint(tx: Tx): string {
  return tx(
    "Эти данные организация-плательщик вносит по своей ссылке, либо их вносит сотрудник с подписанной бумажной анкеты («Анкета плательщика» → «На бумаге» в разделе «Кто платит»); затем сформируйте лист заново.",
    "Diese Angaben macht die zahlende Organisation über ihren Link, oder GMED erfasst sie aus dem unterschriebenen Papierfragebogen („Fragebogen des Zahlers“ → „Auf Papier“ unter „Wer zahlt“); danach den Bogen neu erstellen.",
  );
}

export function isGwgPayerSheetIncomplete(error: unknown): boolean {
  if (!(error instanceof ApiRequestError)) return false;
  return [error.body?.code, error.body?.error, error.code].includes(PAYER_DETAILS_INCOMPLETE);
}
