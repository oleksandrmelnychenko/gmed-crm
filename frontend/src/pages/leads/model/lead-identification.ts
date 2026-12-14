import type { StatusTone } from "@/components/ui-shell";
import { ApiRequestError } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";

export type Tx = (ru: string, de: string) => string;

export type RepresentativeSubject = `representative:${string}`;

export type IdentificationSubject = "contract_partner" | "payer" | RepresentativeSubject;

export function representativeSubject(id: string): RepresentativeSubject {
  return `representative:${id}`;
}

export function isRepresentativeSubject(value: unknown): value is RepresentativeSubject {
  return typeof value === "string" && value.startsWith("representative:") && value.length > "representative:".length;
}

export type QualifiedSignature = {
  signed_at: string;
  test_mode: boolean;
};

export type OwnAccountPayment = {
  confirmed_at: string;
  confirmed_by_name: string | null;
  note: string | null;
};

export type PersonIdentification = {
  qes: QualifiedSignature | null;
  own_account_payment: OwnAccountPayment | null;
};

export type PayerIdentification = PersonIdentification & {
  same_person_as: RepresentativeSubject | null;
};

export type RepresentativeIdentification = PersonIdentification & {
  id: string;
  subject: RepresentativeSubject;
  name: string;
  relation: string | null;
  has_email: boolean;
};

export type ActingPersonIdentification = RepresentativeIdentification & {
  slot: "agent" | "guardian";
  role: string | null;
};

export type LeadIdentificationStatus = {
  contract_partner: PersonIdentification;
  payer: PayerIdentification | null;
  minor: boolean;
  representatives: RepresentativeIdentification[];
  acting_persons: ActingPersonIdentification[];
};

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

const text = (value: unknown) => (typeof value === "string" && value.trim() ? value : null);

function normalizePerson(value: Record<string, unknown>): PersonIdentification {
  const qes = asRecord(value.qes);
  const payment = asRecord(value.own_account_payment);
  const signedAt = text(qes?.signed_at);
  const confirmedAt = text(payment?.confirmed_at);
  return {
    qes: qes && signedAt ? { signed_at: signedAt, test_mode: qes.test_mode === true } : null,
    own_account_payment: payment && confirmedAt
      ? {
          confirmed_at: confirmedAt,
          confirmed_by_name: text(payment.confirmed_by_name),
          note: text(payment.note),
        }
      : null,
  };
}

function normalizeRepresentative(item: unknown): RepresentativeIdentification | null {
  const record = asRecord(item);
  const id = text(record?.id)?.trim();
  if (!record || !id) return null;
  return {
    ...normalizePerson(record),
    id,
    subject: representativeSubject(id),
    name: text(record.name)?.trim() ?? "",
    relation: text(record.relation)?.trim() ?? null,
    has_email: record.has_email === true,
  };
}

function normalizeRepresentatives(value: unknown): RepresentativeIdentification[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => normalizeRepresentative(item) ?? []);
}

function normalizeActingPersons(value: unknown): ActingPersonIdentification[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    const person = normalizeRepresentative(item);
    const record = asRecord(item);
    const slot = text(record?.slot)?.trim();
    if (!person || (slot !== "agent" && slot !== "guardian")) return [];
    return [{ ...person, slot, role: text(record?.role)?.trim() ?? null }];
  });
}

export function normalizeLeadIdentificationStatus(value: unknown): LeadIdentificationStatus | null {
  const record = asRecord(value);
  const contractPartner = asRecord(record?.contract_partner);
  if (!record || !contractPartner) return null;
  const payer = asRecord(record.payer);
  const minor = record.minor === true;
  const representatives = normalizeRepresentatives(record.representatives);
  const actingPersons = minor ? [] : normalizeActingPersons(record.acting_persons);
  const samePersonAs = payer?.same_person_as;
  const samePerson = isRepresentativeSubject(samePersonAs)
    && representatives.some((person) => person.subject === samePersonAs)
    ? samePersonAs
    : null;
  return {
    contract_partner: normalizePerson(contractPartner),
    payer: payer ? { ...normalizePerson(payer), same_person_as: samePerson } : null,
    minor,
    representatives,
    acting_persons: actingPersons,
  };
}

export type IdentificationLabel = { tone: StatusTone; text: string };

export function qualifiedSignatureLabel(person: PersonIdentification, tx: Tx): IdentificationLabel {
  if (!person.qes) {
    return {
      tone: "neutral",
      text: tx("Квалифицированной подписи ещё нет", "Noch keine qualifizierte Signatur"),
    };
  }
  const signed = `${tx("Квалифицированная подпись", "Qualifizierte Signatur")} · ${formatAppDate(person.qes.signed_at)}`;
  return person.qes.test_mode
    ? { tone: "info", text: `${signed} · ${tx("тест", "Test")}` }
    : { tone: "success", text: signed };
}

export function ownAccountPaymentLabel(
  person: PersonIdentification,
  tx: Tx,
  expected = true,
  paidByThirdParty = false,
): IdentificationLabel {
  const payment = person.own_account_payment;
  if (!payment && !expected) {
    return {
      tone: "neutral",
      text: paidByThirdParty
        ? tx(
          "Платёж с собственного счёта не ожидается (платит третье лицо)",
          "Keine Zahlung vom eigenen Konto erwartet (Zahlung durch Dritte)",
        )
        : tx("Платёж с собственного счёта не ожидается", "Keine Zahlung vom eigenen Konto zu erwarten"),
    };
  }
  if (!payment) {
    return {
      tone: "warning",
      text: tx("Ожидается платёж с собственного счёта", "Zahlung vom eigenen Konto ausstehend"),
    };
  }
  return {
    tone: "success",
    text: [
      tx("Платёж с собственного счёта подтверждён", "Zahlung vom eigenen Konto bestätigt"),
      formatAppDate(payment.confirmed_at),
      payment.confirmed_by_name,
    ]
      .filter(Boolean)
      .join(" · "),
  };
}

export type IdentificationPerson = {
  subject: IdentificationSubject;
  role: string;
  detail: string;
  person: PersonIdentification;
  canConfirm: boolean;
  paymentExpected: boolean;
  paidByThirdParty: boolean;
  wide: boolean;
  note: string;
};

function representativeRelationLabel(relation: string | null, tx: Tx): string {
  const key = relation?.trim().toLowerCase();
  if (key === "parent") return tx("родитель", "Elternteil");
  if (key === "mother") return tx("мать", "Mutter");
  if (key === "father") return tx("отец", "Vater");
  if (key === "guardian") return tx("опекун", "Vormund");
  return tx("законный представитель", "gesetzliche/r Vertreter/in");
}

function actingPersonRoleLabel(person: ActingPersonIdentification, tx: Tx): string {
  return person.slot === "guardian"
    ? tx("опекун (Betreuer)", "Betreuer/in")
    : tx("уполномоченный представитель", "bevollmächtigte Person");
}

function missingEmailNote(person: RepresentativeIdentification, tx: Tx): string {
  return person.has_email
    ? ""
    : tx("нет e-mail — подпись не засчитается", "keine E-Mail – die Signatur wird nicht angerechnet");
}

export function identificationPersons(status: LeadIdentificationStatus, tx: Tx): IdentificationPerson[] {
  const payingParent = payerSamePerson(status);
  const payerKnown = status.payer !== null;
  const thirdPartyPays = payerKnown && !payingParent;
  const persons: IdentificationPerson[] = status.minor
    ? status.representatives.map((representative) => {
        const pays = payingParent ? payingParent.subject === representative.subject : !payerKnown;
        const relation = representativeRelationLabel(representative.relation, tx);
        return {
          subject: representative.subject,
          role: representative.name || tx("Законный представитель", "Gesetzliche/r Vertreter/in"),
          detail: payingParent && pays ? `${relation} · ${tx("плательщик", "Zahler/in")}` : relation,
          person: { qes: representative.qes, own_account_payment: representative.own_account_payment },
          canConfirm: true,
          paymentExpected: pays,
          paidByThirdParty: !pays && thirdPartyPays,
          wide: false,
          note: missingEmailNote(representative, tx),
        };
      })
    : [
        {
          subject: "contract_partner",
          role: tx("Пациент", "Patient/in"),
          detail: "",
          person: status.contract_partner,
          canConfirm: true,
          paymentExpected: !thirdPartyPays,
          paidByThirdParty: thirdPartyPays,
          wide: false,
          note: "",
        },
        ...status.acting_persons.map((acting) => ({
          subject: acting.subject,
          role: acting.name || (acting.slot === "guardian"
            ? tx("Опекун (Betreuer)", "Betreuer/in")
            : tx("Уполномоченный представитель", "Bevollmächtigte Person")),
          detail: actingPersonRoleLabel(acting, tx),
          person: { qes: acting.qes, own_account_payment: acting.own_account_payment },
          canConfirm: true,
          paymentExpected: false,
          paidByThirdParty: thirdPartyPays,
          wide: false,
          note: missingEmailNote(acting, tx),
        })),
      ];
  const payer = status.payer;
  if (!payer || payingParent) return persons;
  persons.push({
    subject: "payer",
    role: tx("Плательщик", "Zahler/in"),
    detail: "",
    person: { qes: payer.qes, own_account_payment: payer.own_account_payment },
    canConfirm: true,
    paymentExpected: true,
    paidByThirdParty: false,
    wide: false,
    note: "",
  });
  return persons;
}

export type DeclaredPaymentRoute = {
  payment_route_by: "patient" | "payer";
  payment_method: string | null;
  via_third_party: boolean | null;
};

export function declaresNoOwnAccountPayment(route: DeclaredPaymentRoute | null | undefined): boolean {
  if (!route) return false;
  return route.payment_method === "cash" || route.payment_method === "crypto" || route.via_third_party === true;
}

export function ownAccountHintSubjects(
  status: LeadIdentificationStatus,
  route: DeclaredPaymentRoute | null | undefined,
): Set<IdentificationSubject> {
  if (!declaresNoOwnAccountPayment(route)) return new Set();
  const payer = status.payer;
  const samePerson = payerSamePerson(status);
  if (samePerson) return new Set([samePerson.subject]);
  if (route?.payment_route_by === "payer" && payer) return new Set(["payer"]);
  if (status.minor) return new Set(status.representatives.map((representative) => representative.subject));
  return new Set(["contract_partner"]);
}

export function noOwnAccountPaymentHint(tx: Tx): string {
  return tx(
    "Оплата не с собственного счёта (наличные / через третье лицо) — подтверждение платежа не ожидается",
    "Keine Zahlung vom eigenen Konto angegeben (bar / über Dritte) – keine Zahlungsbestätigung zu erwarten",
  );
}

export function identificationRuleText(tx: Tx): string {
  return tx(
    "Способ идентификации без копии документа: нужны оба шага — 1) квалифицированная электронная подпись (КЭП) и 2) платёж со счёта на имя этого человека (правило GMED, ориентир § 12 Abs. 1 GwG). Работу не блокирует.",
    "Identifizierung ohne Ausweiskopie: Beide Schritte sind nötig – 1) qualifizierte elektronische Signatur (QES) und 2) Zahlung von einem Konto auf den Namen dieser Person (GMED-Regel, Orientierung § 12 Abs. 1 GwG). Blockiert die Arbeit nicht.",
  );
}

export function identificationLacksRepresentative(status: LeadIdentificationStatus): boolean {
  return status.minor && status.representatives.length === 0;
}

export function identificationErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  if (![error.body?.code, error.body?.error, error.code].includes("identification_subject_minor")) return null;
  return tx(
    "Пациент несовершеннолетний: платёж подтверждается у законного представителя, а не у ребёнка. Обновите страницу",
    "Der Patient ist minderjährig: Die Zahlung wird bei der gesetzlichen Vertretung bestätigt, nicht beim Kind. Bitte die Seite aktualisieren",
  );
}

export function payerSamePerson(
  status: LeadIdentificationStatus | null | undefined,
): RepresentativeIdentification | null {
  const subject = status?.payer?.same_person_as;
  if (!status || !subject) return null;
  return status.representatives.find((representative) => representative.subject === subject) ?? null;
}
