import { useState } from "react";
import { Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { EmailDomainWarning } from "@/components/email-domain-warning";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { useLang } from "@/lib/i18n";
import type { Signer, SignerPolicy, SignerRole } from "../data/document-signature-api";

/** Roles a signer can take for the package's signer policy. */
export function rolesForPolicy(policy: SignerPolicy = "flexible"): SignerRole[] {
  if (policy === "agency_only") return ["agency"];
  if (policy === "client_only") return ["client", "minor"];
  if (policy === "both_parties") return ["client", "minor", "agency"];
  if (policy === "payer_and_agency" || policy === "payer_package") return ["payer", "agency"];
  return ["client", "minor", "agency", "other"];
}

export function SignatureSignerFields({ signer, index, disabled, agencyOnly, embedded, policy, onChange, onRemove }: {
  signer: Signer; index: number; disabled?: boolean; agencyOnly?: boolean; embedded?: boolean; policy?: SignerPolicy;
  onChange: (patch: Partial<Signer>) => void; onRemove?: () => void;
}) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;
  const labels: Record<SignerRole, string> = {
    client: tx("Пациент / законный представитель", "Patient/in / gesetzliche Vertretung"),
    minor: tx("Несовершеннолетний пациент (с ~14 лет, по желанию)", "Minderjährige/r Patient/in (ab ca. 14 J., optional)"),
    payer: tx("Плательщик (принимает расходы)", "Zahler/in"),
    agency: tx("Представитель агентства", "Agenturvertretung"),
    other: tx("Другая сторона", "Weitere Partei"),
  };
  const roles = rolesForPolicy(policy);
  // Sending stays disabled while an address is invalid (validSigners); this
  // says why once the field has been left.
  const [emailTouched, setEmailTouched] = useState(false);
  const emailInvalid = emailTouched && Boolean(signer.email.trim()) && !isValidEmailAddress(signer.email);
  return <fieldset disabled={disabled} className={embedded ? "grid min-w-0 gap-3" : "grid min-w-0 gap-3 rounded-lg border border-border/70 bg-muted/10 p-3"}>
    <legend className={embedded ? "sr-only" : "px-2 text-xs font-semibold"}>{agencyOnly ? tx("Представитель GMED", "GMED-Vertretung") : tx("Подписант", "Unterzeichnende Person")} {index + 1}</legend>
    <div className="grid min-w-0 gap-3 sm:grid-cols-2">
      <label className="grid min-w-0 gap-1.5 font-mono text-xs font-medium text-foreground/75">{tx("Имя", "Vorname")}<Input className="h-10 bg-field font-sans text-base font-normal text-foreground lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base" maxLength={120} autoComplete="off" value={signer.first_name} onChange={e => onChange({ first_name: e.target.value })} /></label>
      <label className="grid min-w-0 gap-1.5 font-mono text-xs font-medium text-foreground/75">{tx("Фамилия", "Nachname")}<Input className="h-10 bg-field font-sans text-base font-normal text-foreground lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base" maxLength={120} autoComplete="off" value={signer.last_name} onChange={e => onChange({ last_name: e.target.value })} /></label>
    </div>
    <label className="grid min-w-0 gap-1.5 font-mono text-xs font-medium text-foreground/75">E-Mail<Input className="h-10 bg-field font-sans text-base font-normal text-foreground lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base" type="email" maxLength={254} autoComplete="off" value={signer.email} aria-invalid={emailInvalid || undefined} onBlur={() => setEmailTouched(true)} onChange={e => onChange({ email: e.target.value })} />{emailInvalid ? <span role="alert" className="font-normal text-destructive">{tx("Электронная почта указана неверно. Пример: name@example.de.", "Die E-Mail-Adresse ist ungültig. Beispiel: name@example.de.")}</span> : null}<EmailDomainWarning email={signer.email} lang={lang} enabled={!emailInvalid} /></label>
    {!agencyOnly && roles.length > 1 ? <label className="grid min-w-0 gap-1.5 font-mono text-xs font-medium text-foreground/75">{tx("Роль", "Rolle")}<NativeComboboxSelect className="h-10 bg-field font-sans text-base font-normal text-foreground lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base" value={signer.role} onChange={e => onChange({ role: e.target.value as SignerRole })}>
      {roles.map(role => <option key={role} value={role}>{labels[role]}</option>)}
    </NativeComboboxSelect></label> : null}
    {onRemove ? <div className="flex justify-end border-t border-border/60 pt-2"><Button type="button" variant="ghost" size="sm" className="min-h-10 text-destructive hover:text-destructive pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0" onClick={onRemove}><Trash2 aria-hidden="true" className="size-3.5" />{tx("Удалить подписанта", "Person entfernen")}</Button></div> : null}
  </fieldset>;
}
