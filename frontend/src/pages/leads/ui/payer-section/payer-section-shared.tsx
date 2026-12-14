import type { ReactNode } from "react";
import { BanknoteArrowDown, CircleDollarSign, HouseHeart } from "lucide-react";

import { checkboxClass, inputClass, selectClass, tokens } from "@/components/ui-shell";
import { CountrySelect, countryLabel } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import { formatAppDate } from "@/lib/app-time-zone";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { isKnownNoMailEmail } from "@/lib/email-domain-check";
import { isValidPersonPhone } from "@/lib/person-fields";
import { cn } from "@/lib/utils";

import type {
  PayerDeclaration,
  PayerDeclarationForm,
  PayerRepresentative,
  Tx,
} from "../../model/lead-payer";

export const PAYER_ICONS = {
  self: CircleDollarSign,
  representative: HouseHeart,
  third_party: BanknoteArrowDown,
};

export const MAX_EVIDENCE_FILE_SIZE = 25 * 1024 * 1024;

export type PayerFormPatch = <K extends keyof PayerDeclarationForm>(
  key: K,
  value: PayerDeclarationForm[K],
) => void;

export function payerDisplayName(declaration: PayerDeclaration): string {
  const organisation = declaration.organisation_name?.trim();
  if (organisation) return organisation;
  return [declaration.first_name, declaration.last_name]
    .map((part) => part?.trim() ?? "")
    .filter(Boolean)
    .join(" ");
}

export const payerEmailFormatInvalid = (form: PayerDeclarationForm) =>
  form.kind === "third_party" && Boolean(form.email.trim()) && !isValidEmailAddress(form.email);

export const payerPhoneInvalid = (form: PayerDeclarationForm) =>
  form.kind === "third_party" && Boolean(form.phone.trim()) && !isValidPersonPhone(form.phone);

export const payerEmailInvalid = (form: PayerDeclarationForm) =>
  payerEmailFormatInvalid(form) || (form.kind === "third_party" && isKnownNoMailEmail(form.email)) || payerPhoneInvalid(form);

export function PayerField({
  label,
  children,
  className,
  required: requiredProp,
}: {
  label: ReactNode;
  children: ReactNode;
  className?: string;
  required?: boolean;
}) {
  const required = requiredProp ?? false;
  return (
    <label data-wizard-field className={cn("min-w-0 space-y-1", className)}>
      <span className={cn(tokens.text.label, "block font-mono")}>
        {label}
        {required ? <span aria-hidden="true" className="ml-0.5 text-destructive">*</span> : null}
      </span>
      {children}
    </label>
  );
}

export function PayerCheckbox({
  id,
  checked,
  label,
  disabled,
  onChange,
}: {
  id?: string;
  checked: boolean;
  label: ReactNode;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="flex cursor-pointer items-start gap-2 py-1.5">
      <input
        id={id}
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
        className={cn(checkboxClass, "mt-0.5")}
      />
      <span className="text-[13px] leading-5 text-foreground">{label}</span>
    </label>
  );
}

export function PayerReadOnlyStatement({
  label,
  value,
  testId,
}: {
  label: string;
  value: string;
  testId: string;
}) {
  return (
    <div className="min-w-0" data-testid={testId}>
      <dt className="text-[11.5px] font-medium leading-snug text-muted-foreground">{label}</dt>
      <dd className="mt-0.5 break-words text-[13px] font-medium leading-5 text-foreground">{value || "—"}</dd>
    </div>
  );
}

export function PayerRepresentativeCard({
  person,
  lang,
  tx,
}: {
  person: PayerRepresentative;
  lang: string;
  tx: Tx;
}) {
  const rows: Array<[string, string, string]> = [
    ["name", tx("Имя и фамилия", "Vor- und Nachname"), person.name],
    ["date_of_birth", tx("Дата рождения", "Geburtsdatum"), person.date_of_birth ? formatAppDate(person.date_of_birth) : ""],
    ...(person.address_supplement?.trim() ? [["address_supplement", tx("Доп. строка адреса", "Adresszusatz"), person.address_supplement] as [string, string, string]] : []),
    ["street", tx("Улица и дом", "Straße und Hausnummer"), person.street ?? ""],
    ["zip", tx("Почтовый индекс", "Postleitzahl"), person.zip ?? ""],
    ["city", tx("Город", "Ort"), person.city ?? ""],
    ["country", tx("Страна проживания", "Wohnsitzland"), countryLabel(person.country, lang)],
    ["citizenships", tx("Гражданство", "Staatsangehörigkeit"), person.citizenships.map((code) => countryLabel(code, lang)).join(", ")],
  ];
  return (
    <div className="space-y-2 rounded-lg border border-border/60 bg-muted/20 px-3 py-2.5" data-testid="lead-payer-representative-card">
      <p className="text-[13px] font-medium text-foreground">
        {person.guardian
          ? tx("Платит законный представитель (опекун) — сторона договора", "Es zahlt der Vormund – Vertragspartei")
          : tx("Платит родитель — законный представитель и сторона договора", "Es zahlt ein Elternteil – gesetzlicher Vertreter und Vertragspartei")}
      </p>
      <dl className="grid gap-x-4 gap-y-2 sm:grid-cols-2 lg:grid-cols-3">
        {rows.map(([key, label, value]) => (
          <PayerReadOnlyStatement key={key} label={label} value={value} testId={`lead-payer-representative-${key}`} />
        ))}
      </dl>
    </div>
  );
}

export function PayerAddressFields({
  form,
  organisation,
  lang,
  readOnly,
  tx,
  patch,
}: {
  form: PayerDeclarationForm;
  organisation: boolean;
  lang: string;
  readOnly: boolean;
  tx: Tx;
  patch: PayerFormPatch;
}) {
  return (
    <>
      <PayerField label={tx("Доп. строка адреса", "Adresszusatz")}>
        <Input
          className={inputClass}
          value={form.addressSupplement}
          placeholder={tx("напр. название школы, клиника и отделение, c/o", "z. B. Internat, Klinik & Abteilung, c/o")}
          disabled={readOnly}
          onChange={(event) => patch("addressSupplement", event.target.value)}
        />
      </PayerField>
      <PayerField label={tx("Улица и дом", "Straße und Hausnummer")} required>
        <Input className={inputClass} value={form.street} disabled={readOnly} onChange={(event) => patch("street", event.target.value)} />
      </PayerField>
      <PayerField label={tx("Почтовый индекс", "Postleitzahl")} required>
        <Input className={inputClass} value={form.zip} disabled={readOnly} onChange={(event) => patch("zip", event.target.value)} />
      </PayerField>
      <PayerField label={tx("Город", "Ort")} required>
        <Input className={inputClass} value={form.city} disabled={readOnly} onChange={(event) => patch("city", event.target.value)} />
      </PayerField>
      <PayerField label={organisation ? tx("Страна", "Land") : tx("Страна проживания", "Wohnsitzland")} required>
        <CountrySelect
          value={form.country}
          lang={lang}
          className={selectClass}
          disabled={readOnly}
          aria-label={organisation
            ? tx("Страна юридического адреса плательщика", "Sitzland der zahlenden Organisation")
            : tx("Страна проживания плательщика", "Wohnsitzland der zahlenden Person")}
          onChange={(value) => patch("country", value ?? "")}
        />
      </PayerField>
    </>
  );
}
