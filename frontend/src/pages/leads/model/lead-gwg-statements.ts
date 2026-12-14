import { countryNameForDisplay } from "@/components/ui/country-select";
import { appDateKeyOf, formatAppDateTime } from "@/lib/app-time-zone";
import { formatMoneyLabel } from "@/lib/money";
import { trustedContactRelationLabel } from "./lead-trusted-contacts";

import type {
  LeadComplianceFlag,
  LeadCustody,
  LeadGwgIdentification,
  LeadPortalBilling,
  LeadPortalIntake,
  LeadPortalPayerLink,
  LeadPortalEnhancedDetails,
  LeadRepresentation,
  LeadRepresentative,
} from "../data/lead-portal-intake-api";
import type { LeadGwgFollowUpAnswers } from "./lead-risk-intake";
import type { ClientFormSection } from "./lead-client-form-steps";
import {
  PAYER_RELATIONSHIP_KINDS,
  invoiceTaxLine,
  invoiceToLabel,
  payerRelationshipKindLabel,
  type InvoiceTo,
  type PaymentMethod,
  type PayerRelationshipKind,
} from "./lead-payer";

const UNSENT_KEYS_BY_SECTION: Partial<Record<ClientFormSection, readonly string[]>> = {
  person: ["identification", "statements"],
  birth: ["identification", "statements"],
  identity: ["identification"],
  economic_interest: ["payer", "statements"],
  follow_up: ["statements"],
  legal: ["identification", "statements"],
  enhanced_details: ["enhanced_details"],
  representation: ["representation", "representative_questions"],
  billing: ["billing", "invoice_recipient"],
  payer_organisation: ["payer"],
};

export function unsentClientChange(
  unsent: readonly string[] | undefined,
  section: ClientFormSection,
  fields?: Readonly<Record<string, readonly string[]>>,
): boolean {
  if (!unsent?.length) return false;
  const unsentSet = new Set(unsent);
  return (UNSENT_KEYS_BY_SECTION[section] ?? []).some(
    (key) => unsentSet.has(key) && !(fields?.[key]?.length),
  );
}

export function unsentClientField(
  fields: Readonly<Record<string, readonly string[]>> | undefined,
  keys: readonly string[],
): boolean {
  if (!fields || keys.length === 0) return false;
  const keySet = new Set(keys);
  return Object.values(fields).some((changed) => changed.some((field) => keySet.has(field)));
}

function recipientRelationshipLabel(kind: string | null, words: string | null, tx: Tx): string {
  if (kind && kind !== "other" && (PAYER_RELATIONSHIP_KINDS as readonly string[]).includes(kind)) {
    return payerRelationshipKindLabel(kind as PayerRelationshipKind, tx);
  }
  return words?.trim() || "";
}

export type Tx = (ru: string, de: string) => string;

export const EMPTY_STATEMENT = "—";

export function payerOrganisationStatements(
  mask: { legal_form: string | null; register_number: string | null; contact_name: string | null },
  tx: Tx,
) {
  return [
    { key: "legal_form", label: tx("Правовая форма", "Rechtsform"), value: mask.legal_form?.trim() || "" },
    { key: "register_number", label: tx("Регистрационный номер", "Registernummer"), value: mask.register_number?.trim() || "" },
    { key: "contact_name", label: tx("Контактное лицо", "Ansprechperson"), value: mask.contact_name?.trim() || "" },
  ];
}

export function portalInvoiceTo(billing: LeadPortalBilling): InvoiceTo | null {
  if (billing.invoice_recipient === "self") return "self";
  if (billing.invoice_recipient === "third_party") {
    if (billing.invoice_recipient_is_payer === true) return "payer";
    if (billing.invoice_recipient_is_payer === false) return "other";
    return null;
  }
  return billing.invoice_recipient === undefined ? billing.invoice_to : null;
}

type GwgIntake = Pick<LeadPortalIntake, "identification" | "identification_updated_at" | "identity_documents">
  & Partial<
    Pick<LeadPortalIntake, "representation" | "representation_updated_at" | "billing" | "billing_updated_at" | "enhanced_details">
  >;

export function hasEnhancedDetailsStatements(details: LeadPortalEnhancedDetails | null | undefined): boolean {
  if (!details) return false;
  const answers = details.answers;
  return Boolean(
    details.updated_at
      || answers.funds_sources.length > 0
      || answers.funds_description
      || answers.payer_funds_source
      || answers.payer_funds_description
      || answers.occupation
      || answers.sector
      || details.funds_proof_documents.length > 0,
  );
}

export function enhancedDetailsShown(
  details: LeadPortalEnhancedDetails | null | undefined,
): details is LeadPortalEnhancedDetails {
  return Boolean(details && (details.required || hasEnhancedDetailsStatements(details)));
}

export function enhancedFundsProofMissing(details: LeadPortalEnhancedDetails | null | undefined): boolean {
  return Boolean(details?.asks.funds_proof && details.funds_proof_documents.length === 0);
}

export function enhancedFundsProofOutstanding(details: LeadPortalEnhancedDetails | null | undefined): boolean {
  if (!details || details.funds_proof_documents.length > 0) return false;
  return details.asks.funds_proof || details.asks.funds || details.answers.funds_sources.length > 0;
}

const BILLING_ANSWER_KEYS = [
  "invoice_to",
  "invoice_name",
  "invoice_address_supplement",
  "invoice_street",
  "invoice_zip",
  "invoice_city",
  "invoice_country",
  "invoice_email",
  "payment_method",
  "payment_method_details",
  "account_country",
  "account_holder",
  "bank_name",
  "via_third_party",
  "via_third_party_kind",
  "via_third_party_details",
] as const satisfies readonly (keyof LeadPortalBilling)[];

export function hasBillingStatements(
  intake: Partial<Pick<LeadPortalIntake, "billing" | "billing_updated_at">> | null | undefined,
): boolean {
  const billing = intake?.billing;
  if (!billing) return false;
  if (intake?.billing_updated_at) return true;
  if (billing.invoice_recipient) return true;
  return BILLING_ANSWER_KEYS.some((key) => {
    const value = billing[key];
    return typeof value === "boolean" || Boolean(value);
  });
}

export function hasRepresentationStatements(
  intake: Partial<Pick<LeadPortalIntake, "representation" | "representation_updated_at">> | null | undefined,
): boolean {
  const representation = intake?.representation;
  if (!representation) return false;
  if (intake?.representation_updated_at) return true;
  if (typeof representation.has_representative === "boolean" || typeof representation.under_guardianship === "boolean") {
    return true;
  }
  return representation.representatives.some(
    (person) => person.has_data || person.identity_documents.length > 0 || person.authority_documents.length > 0,
  );
}

export function hasGwgStatements(intake: GwgIntake | null | undefined): boolean {
  if (!intake) return false;
  if (intake.identification_updated_at || intake.identity_documents.length > 0) return true;
  if (hasRepresentationStatements(intake) || hasBillingStatements(intake)) return true;
  if (hasEnhancedDetailsStatements(intake.enhanced_details)) return true;
  return Object.values(intake.identification ?? {}).some((value) =>
    Array.isArray(value) ? value.length > 0 : typeof value === "boolean" || Boolean(value),
  );
}

function enumLabel(labels: Record<string, string>, value: string | null | undefined): string {
  if (!value) return "";
  return Object.hasOwn(labels, value) ? labels[value] : value;
}

export function declaredFollowUpDetails<T extends Pick<LeadGwgIdentification, "pep_self" | "pep_related" | "sanctions_links"> & LeadGwgFollowUpAnswers>(
  identification: T,
): T {
  const next = { ...identification };
  if (next.pep_self !== true && next.pep_related !== true) {
    next.pep_office = null;
    next.pep_country = null;
    next.pep_period = null;
    next.pep_wealth_origin = null;
  }
  if (next.pep_related !== true) next.pep_relationship = null;
  if (next.sanctions_links !== true) {
    next.sanctions_link_name = null;
    next.sanctions_link_kind = null;
    next.sanctions_link_since_extent = null;
  }
  return next;
}

export function salutationLabel(value: string | null | undefined, tx: Tx): string {
  return enumLabel(
    {
      mr: tx("Господин", "Herr"),
      ms: tx("Госпожа", "Frau"),
      none: tx("Без обращения", "Keine Anrede"),
    },
    value,
  );
}

export function idDocumentTypeLabel(value: string | null | undefined, tx: Tx): string {
  return enumLabel(
    {
      passport: tx("Паспорт", "Reisepass"),
      id_card: tx("Удостоверение личности", "Personalausweis"),
      residence_permit: tx("Вид на жительство", "Aufenthaltstitel"),
    },
    value,
  );
}

export function contactChannelsLabel(values: readonly string[] | null | undefined, tx: Tx): string {
  const labels: Record<string, string> = {
    email: tx("E-mail", "E-Mail"),
    phone: tx("Телефон", "Telefon"),
    messenger: tx("Мессенджер", "Messenger"),
  };
  const order = Object.keys(labels);
  const rank = (value: string) => (order.includes(value) ? order.indexOf(value) : order.length);
  return Array.from(new Set(values ?? []))
    .sort((left, right) => rank(left) - rank(right))
    .map((value) => enumLabel(labels, value))
    .join(", ");
}

export function answerLabel(value: boolean | null | undefined, tx: Tx): string {
  if (value === true) return tx("Да", "Ja");
  if (value === false) return tx("Нет", "Nein");
  return tx("Не отвечено", "Nicht beantwortet");
}

export type IdDocumentValidity = "valid" | "expired" | "missing";

export function idDocumentValidity(validUntil: string | null | undefined, today: string): IdDocumentValidity {
  const key = appDateKeyOf(validUntil);
  if (!key) return "missing";
  return key < today ? "expired" : "valid";
}

export type GwgLegalAnswerKey = "pep_self" | "pep_related" | "high_risk_country" | "sanctions_links";

export type GwgLegalAnswer = {
  key: GwgLegalAnswerKey;
  question: string;
  answer: boolean | null;
  details: string;
};

export type GwgLegalAnswerSource = Pick<
  LeadGwgIdentification,
  | "pep_self"
  | "pep_self_details"
  | "pep_related"
  | "pep_related_details"
  | "high_risk_country"
  | "high_risk_country_code"
  | "sanctions_links"
  | "sanctions_links_details"
>;

export function gwgLegalAnswers(identification: GwgLegalAnswerSource, tx: Tx, lang: string): GwgLegalAnswer[] {
  const details = (answer: boolean | null, text: string | null | undefined) => (answer === true ? (text ?? "").trim() : "");
  const rows: GwgLegalAnswer[] = [
    {
      key: "pep_self",
      question: tx(
        "Занимает или занимал за последние 12 месяцев высокую государственную должность (PEP)",
        "Bekleidet ein wichtiges öffentliches Amt oder hat es in den letzten 12 Monaten bekleidet (PEP)",
      ),
      answer: identification.pep_self,
      details: details(identification.pep_self, identification.pep_self_details),
    },
    {
      key: "pep_related",
      question: tx(
        "Близкий родственник или близкое лицо — PEP",
        "Familienmitglied oder nahestehende Person ist PEP",
      ),
      answer: identification.pep_related,
      details: details(identification.pep_related, identification.pep_related_details),
    },
    {
      key: "high_risk_country",
      question: tx(
        "Проживание или место нахождения в стране высокого риска (список ЕС)",
        "Wohnsitz oder Sitz in einem Hochrisiko-Drittstaat (EU-Liste)",
      ),
      answer: identification.high_risk_country,
      details: details(
        identification.high_risk_country,
        countryNameForDisplay(identification.high_risk_country_code, lang),
      ),
    },
    {
      key: "sanctions_links",
      question: tx(
        "Связи с лицами или компаниями под санкциями",
        "Verbindungen zu sanktionierten Personen oder Unternehmen",
      ),
      answer: identification.sanctions_links,
      details: details(identification.sanctions_links, identification.sanctions_links_details),
    },
  ];
  return rows.filter((row) => row.key !== "high_risk_country" || (row.answer !== null && row.answer !== undefined));
}

export type GwgPayerStatement = {
  payer_representative_id?: string | null;
  payer_kind?: "self" | "third_party" | "representative" | null;
  relationship_kind?: string | null;
  relationship?: string | null;
  acts_on_own_account?: boolean | null;
  own_account_answered?: boolean | null;
  beneficial_owner?: string | null;
  beneficial_owner_name?: string | null;
  beneficial_owner_note?: string | null;
};

export function gwgStatementsTitle(
  intake: {
    identification: ({ declared_correct_at?: string | null; id_data_entered_at?: string | null; id_data_entered_by_name?: string | null }) | null;
    identification_updated_at?: string | null;
    marker_kinds?: Record<string, string>;
  },
  tx: (ru: string, de: string) => string,
): string {
  const identification = intake.identification;
  const byPatient = intake.marker_kinds?.identification !== "staff"
    && Boolean(intake.identification_updated_at || identification?.declared_correct_at);
  const byStaff = Boolean(identification?.id_data_entered_at || identification?.id_data_entered_by_name);
  if (byStaff && !byPatient) return tx("Внесено сотрудником", "Von Mitarbeitenden erfasst");
  if (byStaff) return tx("Данные от пациента и сотрудника", "Angaben des Patienten und der Mitarbeitenden");
  return tx("Данные от пациента", "Angaben des Patienten");
}

export function ownAccountStatement(payer: GwgPayerStatement | null | undefined): {
  answer: boolean | null;
  beneficialOwner: string;
} {
  const answer =
    typeof payer?.acts_on_own_account === "boolean" && payer.own_account_answered !== false
      ? payer.acts_on_own_account
      : null;
  if (answer !== false) return { answer, beneficialOwner: "" };
  const single = payer?.beneficial_owner?.trim();
  const beneficialOwner = single
    || [payer?.beneficial_owner_name, payer?.beneficial_owner_note]
      .map((part) => part?.trim())
      .filter(Boolean)
      .join(" · ");
  return { answer, beneficialOwner };
}

export function representativeName(person: Pick<LeadRepresentative, "first_name" | "last_name">): string {
  return [person.first_name, person.last_name]
    .map((part) => part?.trim())
    .filter(Boolean)
    .join(" ");
}

export function custodyLabel(custody: LeadCustody | null | undefined, tx: Tx): string {
  return enumLabel(
    {
      joint: tx("Оба родителя совместно", "Beide Eltern gemeinsam"),
      sole_parent: tx("Один родитель (единоличная опека)", "Ein Elternteil allein (alleiniges Sorgerecht)"),
      guardian: tx("Опекун или попечитель", "Vormund oder Pfleger"),
    },
    custody,
  );
}

export function custodyStatement(
  representation: Pick<LeadRepresentation, "custody" | "custody_stated">,
  tx: Tx,
): string {
  return representation.custody_stated && representation.custody
    ? custodyLabel(representation.custody, tx)
    : tx("не указано — оба родителя", "nicht angegeben – beide Eltern");
}

export function representativeRoleLabel(person: Pick<LeadRepresentative, "role" | "relation">, tx: Tx): string {
  if (person.role === "authorised_representative") {
    return tx("Уполномоченный представитель", "Bevollmächtigte Person");
  }
  if (person.role === "legal_guardian") return tx("Опекун (Betreuer)", "Betreuer/in");
  const relation = person.relation?.trim().toLowerCase();
  if (relation && ["mother", "father", "mutter", "vater", "мать", "мати", "отец", "батько"].includes(relation)) return trustedContactRelationLabel(relation, tx);
  if (relation === "parent") return tx("Родитель", "Elternteil");
  if (relation === "guardian") return tx("Опекун", "Vormund");
  return tx("Законный представитель", "Gesetzliche/r Vertreter/in");
}

export function representativeAddress(
  person: Pick<LeadRepresentative, "address_supplement" | "street" | "zip" | "city" | "country">,
  lang: string,
): string {
  return [
    person.address_supplement,
    person.street,
    [person.zip, person.city].map((part) => part?.trim()).filter(Boolean).join(" "),
    countryNameForDisplay(person.country, lang),
  ]
    .map((part) => part?.trim())
    .filter(Boolean)
    .join(", ");
}

export type RepresentationWarning = "no_representative" | "single_custody_several" | "joint_custody_incomplete";

export function representationWarnings(
  representation: Pick<LeadRepresentation, "custody" | "representatives"> | null | undefined,
  minor: boolean,
): RepresentationWarning[] {
  if (!representation || !minor) return [];
  const count = representation.representatives.length;
  if (count === 0) return ["no_representative"];
  const joint = (representation.custody ?? "joint") === "joint";
  if (joint) return count < 2 ? ["joint_custody_incomplete"] : [];
  return count > 1 ? ["single_custody_several"] : [];
}

export function representationWarningText(warning: RepresentationWarning, tx: Tx): string {
  switch (warning) {
    case "no_representative":
      return tx(
        "Добавьте родителя или законного представителя",
        "Bitte einen Elternteil oder eine gesetzliche Vertreterin / einen gesetzlichen Vertreter hinzufügen",
      );
    case "single_custody_several":
      return tx(
        "Ребёнка представляет один человек, но указано несколько представителей — проверьте, кто действует за ребёнка",
        "Das Kind wird von einer Person allein vertreten, es sind aber mehrere Vertreter erfasst – bitte prüfen, wer für das Kind handelt",
      );
    case "joint_custody_incomplete":
      return tx(
        "Ребёнка представляют оба родителя, но указан только один — нужны данные и подпись второго родителя",
        "Das Kind wird von beiden Eltern vertreten, es ist aber nur ein Elternteil erfasst – Angaben und Unterschrift des zweiten Elternteils fehlen",
      );
  }
}

export type RepresentationStatements =
  | {
      kind: "minor";
      custody: string;
      persons: LeadRepresentative[];
      warnings: RepresentationWarning[];
    }
  | {
      kind: "adult";
      hasRepresentative: boolean | null;
      underGuardianship: boolean | null;
      persons: LeadRepresentative[];
    };

export function representationStatements(
  intake: Pick<LeadPortalIntake, "minor" | "representation"> | null | undefined,
  tx: Tx,
): RepresentationStatements | null {
  const representation = intake?.representation;
  if (!intake || !representation) return null;
  if (intake.minor) {
    return {
      kind: "minor",
      custody: custodyStatement(representation, tx),
      persons: representation.representatives,
      warnings: representationWarnings(representation, true),
    };
  }
  return {
    kind: "adult",
    hasRepresentative: representation.has_representative,
    underGuardianship: representation.under_guardianship,
    persons: representation.representatives,
  };
}

export function paymentMethodLabel(value: PaymentMethod | string | null | undefined, tx: Tx): string {
  return enumLabel(
    {
      bank_transfer: tx("Банковский перевод", "Überweisung"),
      card: tx("Банковская карта", "Karte"),
      cash: tx("Наличные", "Bar"),
      crypto: tx("Криптовалюта", "Kryptowährung"),
      other: tx("Иной способ", "Sonstiges"),
    },
    value,
  );
}

export function complianceFlagLabel(flag: LeadComplianceFlag | string, tx: Tx): string {
  return enumLabel(
    {
      cash_payment: tx("наличные", "Barzahlung"),
      crypto_payment: tx("криптовалюта", "Kryptowährung"),
      other_method: tx("иной способ оплаты", "sonstiger Zahlungsweg"),
      third_party_payment: tx("платёж через третье лицо", "Zahlung über Dritte"),
    },
    flag,
  );
}

export function complianceFlagsLine(flags: readonly string[], tx: Tx): string {
  if (flags.length === 0) return "";
  return tx("Требуется проверка комплаенса: ", "Compliance-Prüfung erforderlich: ")
    + flags.map((flag) => complianceFlagLabel(flag, tx)).join(", ");
}

const FLAGGED_METHODS: readonly string[] = ["cash", "crypto", "other"];

export type BillingStatementKey =
  | "invoice_recipient"
  | "invoice_recipient_is_payer"
  | "recipient_relationship"
  | "recipient_reason"
  | "recipient_legal_form"
  | "recipient_contact_name"
  | "recipient_phone"
  | "recipient_address"
  | "invoice_to"
  | "invoice_name"
  | "invoice_address"
  | "invoice_email"
  | "invoice_tax"
  | "payment_method"
  | "account_country"
  | "account_holder"
  | "bank_name"
  | "via_third_party"
  | "via_third_party_kind"
  | "expected_total";

export type BillingStatement = {
  key: BillingStatementKey;
  label: string;
  value: string;
  details: string;
  warning: boolean;
};

export type BillingStatements = {
  invoice: BillingStatement[];
  payment: BillingStatement[];
  byPayer: boolean;
  complianceLine: string;
};

export function billingStatements(
  billing: LeadPortalBilling,
  tx: Tx,
  lang: string,
  payerAnswered = false,
  minor = false,
  paymentBackground: string | null = null,
  recipientByStaff = false,
  payerLegalForm: string | null = null,
  payerRelation: {
    relationship_kind?: string | null;
    relationship?: string | null;
    payer_representative_id?: string | null;
  } | null = null,
): BillingStatements {
  const country = (code: string | null) => countryNameForDisplay(code, lang);
  const statement = (
    key: BillingStatementKey,
    label: string,
    value: string | null,
    options: { details?: string | null; warning?: boolean } = {},
  ): BillingStatement => ({
    key,
    label,
    value: value?.trim() ?? "",
    details: options.details?.trim() ?? "",
    warning: options.warning === true,
  });

  const invoice: BillingStatement[] = [];
  const invoiceTo = portalInvoiceTo(billing);
  const party = billing.invoice_recipient === "third_party" ? billing.recipient ?? null : null;
  const recipientAddress = party ? representativeAddress(party, lang) : "";
  if (billing.invoice_recipient !== undefined) {
    const third = billing.invoice_recipient === "third_party";
    const organisation = party?.type === "organisation";
    const parent = billing.invoice_recipient === "self" && minor ? billing.recipient ?? null : null;
    const parentName = parent?.name?.trim();
    const who =
      billing.invoice_recipient === "self"
        ? minor
          ? parentName
            ? `${tx("Родитель / законный представитель", "Elternteil / gesetzliche Vertretung")}: ${parentName}`
            : recipientByStaff
              ? tx("Родитель / законный представитель (внёс сотрудник)", "Elternteil / gesetzliche Vertretung (von Mitarbeitenden eingetragen)")
              : tx("Родитель / законный представитель, заполнявший кабинет", "Elternteil / gesetzliche Vertretung, die das Portal ausgefüllt hat")
          : tx("Пациент (сам / законные представители)", "Patient/in (selbst / gesetzliche Vertretung)")
        : third
          ? [
              organisation
                ? tx("Организация", "Organisation")
                : party?.type === "person"
                  ? tx("Физическое лицо", "Privatperson")
                  : tx("Третье лицо", "Dritte"),
              party?.name ?? "",
            ]
              .filter(Boolean)
              .join(": ")
          : "";
    invoice.push(
      statement("invoice_recipient", tx("Получатель счёта", "Rechnungsempfänger"), who),
      statement(
        "invoice_recipient_is_payer",
        tx("Получатель счёта — плательщик", "Rechnungsempfänger ist Zahler"),
        answerLabel(
          parent?.representative_id && parent.representative_id === payerRelation?.payer_representative_id
            ? true
            : billing.invoice_recipient_is_payer ?? null,
          tx,
        ),
      ),
    );
    if (third && party) {
      if (organisation) {
        invoice.push(
          statement(
            "recipient_legal_form",
            tx("Правовая форма", "Rechtsform"),
            party.legal_form || (billing.invoice_recipient_is_payer !== false ? payerLegalForm : null),
          ),
          statement("recipient_contact_name", tx("Контактное лицо", "Ansprechperson"), party.contact_name),
          statement(
            "recipient_reason",
            tx("Почему через организацию", "Warum über die Organisation"),
            party.payment_reason || (billing.invoice_recipient_is_payer !== false ? paymentBackground : null),
          ),
        );
      } else {
        invoice.push(
          statement(
            "recipient_relationship",
            tx("Кем приходится пациенту", "Beziehung zur Patientin / zum Patienten"),
            payerRelation && billing.invoice_recipient_is_payer !== false
              ? recipientRelationshipLabel(payerRelation.relationship_kind ?? null, payerRelation.relationship ?? null, tx)
              : recipientRelationshipLabel(party.relationship_kind, party.relationship, tx),
          ),
        );
      }
      if (party.phone) invoice.push(statement("recipient_phone", tx("Телефон получателя", "Telefon des Empfängers"), party.phone));
      if (invoiceTo !== "other" && recipientAddress) {
        invoice.push(statement("recipient_address", tx("Адрес получателя счёта", "Anschrift des Rechnungsempfängers"), recipientAddress));
      }
    }
  }
  invoice.push(statement("invoice_to", tx("Счёт направляется", "Rechnung geht an"), invoiceToLabel(invoiceTo, tx, minor)));
  if (invoiceTo === "other") {
    invoice.push(
      ...(party ? [] : [statement("invoice_name", tx("Имя на счёте", "Name auf der Rechnung"), billing.invoice_name)]),
      statement(
        "invoice_address",
        tx("Адрес для счёта", "Rechnungsanschrift"),
        party ? recipientAddress : representativeAddress(
          { address_supplement: billing.invoice_address_supplement, street: billing.invoice_street, zip: billing.invoice_zip, city: billing.invoice_city, country: billing.invoice_country },
          lang,
        ),
      ),
    );
  }
  invoice.push(statement("invoice_email", tx("E-mail для счетов", "E-Mail für Rechnungen"), party ? party.email : billing.invoice_email));
  const taxLine = invoiceTaxLine(billing);
  if (taxLine) invoice.push(statement("invoice_tax", "USt-IdNr. / Steuernummer", taxLine));

  const byPayer = billing.payment_route_by === "payer";
  const method = billing.payment_method;
  const payment: BillingStatement[] = [];
  if (!byPayer || payerAnswered) {
    payment.push(
      statement("payment_method", tx("Предпочитаемый способ оплаты счетов", "Bevorzugte Zahlungsart für Rechnungen"), paymentMethodLabel(method, tx), {
        details: method === "other" ? billing.payment_method_details : null,
        warning: method !== null && FLAGGED_METHODS.includes(method),
      }),
    );
    const blockAnswered = billing.via_third_party !== null || Boolean(billing.account_country) || Boolean(billing.bank_name);
    if ((method === null || method === "bank_transfer" || method === "card") && blockAnswered) {
      payment.push(
        statement("account_country", tx("Страна счёта", "Land des Kontos"), country(billing.account_country)),
        statement("account_holder", tx("Владелец счёта", "Kontoinhaber/in"), billing.account_holder),
        statement("bank_name", tx("Банк", "Bank"), billing.bank_name),
      );
    }
    if (billing.via_third_party !== null) {
      payment.push(
        statement(
          "via_third_party",
          tx("Платёж через третье лицо / платёжного провайдера", "Zahlung über Dritte / Zahlungsdienstleister"),
          answerLabel(billing.via_third_party, tx),
          {
            details: billing.via_third_party === true ? billing.via_third_party_details : null,
            warning: billing.via_third_party === true,
          },
        ),
      );
      if (billing.via_third_party === true && billing.via_third_party_kind) {
        payment.push(statement(
          "via_third_party_kind",
          tx("Через кого проходит оплата", "Über wen erfolgt die Zahlung"),
          billing.via_third_party_kind === "person"
            ? tx("Физическое лицо", "Privatperson")
            : tx("Платёжный провайдер", "Zahlungsdienstleister"),
          { warning: true },
        ));
      }
    }
  }
  const expectedTotal = expectedTotalLabel(billing.expected_total_eur);
  if (expectedTotal) {
    payment.push(statement("expected_total", tx("Ожидаемая общая сумма (старый ответ)", "Voraussichtlicher Gesamtbetrag (alte Angabe)"), expectedTotal));
  }

  return { invoice, payment, byPayer, complianceLine: complianceFlagsLine(billing.compliance_flags, tx) };
}

export function expectedTotalLabel(value: string | null | undefined): string {
  const amount = Number(value?.trim() || Number.NaN);
  if (!Number.isFinite(amount)) return "";
  return formatMoneyLabel(amount);
}

export function paymentRouteByPayerNote(tx: Tx): string {
  return tx(
    "Способ оплаты укажет плательщик по своей ссылке",
    "Den Zahlungsweg gibt der Zahler selbst über den eigenen Link an",
  );
}

export function paymentRouteByPayerLine(
  payerLink: Pick<LeadPortalPayerLink, "submitted_at" | "entered_by_staff" | "payment_route_by_staff"> | null | undefined,
  tx: Tx,
): string {
  if (!payerLink) return paymentRouteByPayerNote(tx);
  if (payerLink.payment_route_by_staff || payerLink.entered_by_staff) {
    return tx("Способ оплаты: внёс сотрудник (раздел «Кто платит»)", "Zahlungsweg: von GMED erfasst (Abschnitt „Wer zahlt“)");
  }
  if (payerLink.submitted_at) {
    const at = formatAppDateTime(payerLink.submitted_at);
    return tx(`Способ оплаты: указал плательщик ${at}`, `Zahlungsweg: angegeben vom Zahler am ${at}`);
  }
  return tx("Способ оплаты: укажет плательщик по ссылке", "Zahlungsweg: gibt der Zahler über den Link an");
}
