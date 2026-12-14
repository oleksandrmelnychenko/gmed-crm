import { NativeComboboxSelect } from "@/components/ui/combobox-select";

import {
  ALLERGY_SEVERITIES,
  allergySeverityCode,
  allergySeverityLabel,
} from "../../model/allergy-severity";

export function AllergySeveritySelect({
  value,
  lang,
  className,
  onChange,
}: {
  value: string | null | undefined;
  lang: "ru" | "de";
  className?: string;
  onChange: (next: string | null) => void;
}) {
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const code = allergySeverityCode(value);
  const legacy = !code && value?.trim() ? value.trim() : null;
  return (
    <NativeComboboxSelect
      value={code ?? legacy ?? ""}
      aria-label={tx("Тяжесть", "Schweregrad")}
      className={className}
      onChange={(event) => onChange(event.target.value ? event.target.value : null)}
    >
      <option value="">{tx("— не указана —", "— nicht angegeben —")}</option>
      {ALLERGY_SEVERITIES.map((severity) => (
        <option key={severity} value={severity}>
          {allergySeverityLabel(severity, lang)}
        </option>
      ))}
      {legacy ? (
        <option value={legacy}>
          {legacy} ({tx("прежняя запись", "bisheriger Eintrag")})
        </option>
      ) : null}
    </NativeComboboxSelect>
  );
}
