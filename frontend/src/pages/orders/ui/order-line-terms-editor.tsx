import { useState } from "react";
import { LoaderCircle } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { parseDiscountPercent } from "@/lib/money";
import { cn } from "@/lib/utils";
import { runWithFinally } from "../model/async-task";
import type { PositionTaxProfile } from "../model/order-model";
import { taxProfileLabel, taxProfilesForLine } from "./order-catalog-services-table";

export type OrderLineTermsPayload = { discount_percent: number; tax_profile_id: string | null };

export function OrderLineTermsEditor({ discountPercent, taxProfileId, isCostPassthrough, profiles, lang, onSave }: {
  discountPercent: unknown;
  taxProfileId: string | null | undefined;
  isCostPassthrough: boolean;
  profiles: readonly PositionTaxProfile[];
  lang: "de" | "ru";
  onSave: (payload: OrderLineTermsPayload) => Promise<void>;
}) {
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const initialDiscount = Number(discountPercent ?? 0) > 0 ? String(Number(discountPercent)).replace(".", ",") : "";
  const [discount, setDiscount] = useState(initialDiscount);
  const [profileId, setProfileId] = useState(taxProfileId ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const parsed = isCostPassthrough ? 0 : parseDiscountPercent(discount);
  const changed = discount !== initialDiscount || profileId !== (taxProfileId ?? "");
  const choices = taxProfilesForLine({ isCostPassthrough }, profiles);

  async function save() {
    if (parsed === null) return;
    setBusy(true);
    setError(null);
    await runWithFinally(
      async () => {
        try {
          await onSave({ discount_percent: parsed, tax_profile_id: profileId || null });
        } catch (saveError) {
          setError(
            saveError instanceof Error
              ? saveError.message
              : tx("Не удалось сохранить", "Speichern fehlgeschlagen"),
          );
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  return (
    <div className="flex flex-wrap items-end gap-2.5 border-t border-border/60 bg-muted/10 px-3.5 py-2" data-testid="order-line-terms-editor">
      <label className="flex flex-col gap-0.5 text-[11px] text-muted-foreground">
        {tx("Скидка, %", "Rabatt, %")}
        <Input
          inputMode="decimal"
          autoComplete="off"
          aria-invalid={parsed === null || undefined}
          className={cn("h-9 w-20 bg-field px-2 text-right font-mono text-base pointer-coarse:text-base lg:h-7 lg:text-xs", parsed === null && "border-destructive")}
          value={isCostPassthrough ? "" : discount}
          placeholder="0"
          disabled={busy || isCostPassthrough}
          onChange={(event) => setDiscount(event.target.value)}
        />
      </label>
      <label className="flex min-w-0 flex-1 flex-col gap-0.5 text-[11px] text-muted-foreground sm:flex-none">
        {tx("Налоговый профиль", "Steuerprofil")}
        <NativeComboboxSelect
          className="min-h-9 w-full max-w-full px-2 text-xs pointer-coarse:min-h-11 sm:w-60 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
          value={profileId}
          disabled={busy || choices.length === 0}
          onChange={(event) => setProfileId(event.target.value)}
        >
          <option value="">{tx("По каталогу", "Standard des Katalogs")}</option>
          {choices.map((profile) => <option key={profile.id} value={profile.id}>{taxProfileLabel(profile, lang)}</option>)}
        </NativeComboboxSelect>
      </label>
      {changed || busy ? (
        <Button type="button" size="sm" className="min-h-9 rounded-md px-2.5 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0" disabled={busy || parsed === null} onClick={() => void save()}>
          {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
          {tx("Сохранить", "Speichern")}
        </Button>
      ) : null}
      {error ? <p role="alert" className="w-full text-xs text-destructive">{error}</p> : null}
    </div>
  );
}
