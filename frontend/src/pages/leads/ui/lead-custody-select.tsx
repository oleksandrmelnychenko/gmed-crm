import { useState } from "react";
import { LoaderCircle } from "lucide-react";

import { selectClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ApiRequestError } from "@/lib/api";

import {
  LEAD_CUSTODY_VALUES,
  type LeadCustody,
  type LeadRepresentation,
} from "../data/lead-portal-intake-api";
import { setLeadCustody } from "../data/lead-representation-api";
import { soleCustodyChoices, soleCustodyNeedsChoice } from "../model/lead-custody";
import { custodyLabel, type Tx } from "../model/lead-gwg-statements";

/**
 * "Кто представляет ребёнка" in the wizard section of a minor's parents: both
 * parents, one parent alone, or a guardian. The parent states it in the
 * cabinet and staff may state it here; the last change stands. It is saved at
 * once (it is not part of the wizard draft) and removes nobody: how many
 * representatives the cabinet asks for follows from it. "One parent alone"
 * with two parents on file asks which parent keeps the custody and is
 * confirmed (QA 2026-11-30, B-3).
 */
export function LeadCustodySelect({
  leadId,
  representation,
  disabled,
  tx,
  errorText,
  beforeSave,
  onSaved,
}: {
  leadId: string;
  /** Who represents the lead as the server last answered it. */
  representation: Pick<LeadRepresentation, "custody" | "custody_stated"> & Partial<Pick<LeadRepresentation, "representatives">>;
  disabled: boolean;
  tx: Tx;
  errorText: (error: unknown) => string;
  /** Runs before the custody is sent (the wizard saves the date of birth first); false cancels. */
  beforeSave?: () => Promise<boolean>;
  /** The representation the server answered with; null when the answer was not one. */
  onSaved: (representation: LeadRepresentation | null) => void;
}) {
  const [saving, setSaving] = useState<LeadCustody | null>(null);
  const [errorMessage, setErrorMessage] = useState("");
  // "One parent alone": which parent keeps the custody, asked before it is sent.
  const [choosing, setChoosing] = useState(false);
  const [custodian, setCustodian] = useState<string | null>(null);
  const stated = representation.custody_stated && representation.custody !== null;
  const value = saving ?? (stated ? representation.custody ?? "" : "");
  const label = tx("Кто представляет ребёнка", "Wer vertritt das Kind");
  const choices = soleCustodyChoices({ representatives: representation.representatives ?? [] });

  async function change(next: LeadCustody, custodianId: string | null = null) {
    setSaving(next);
    setErrorMessage("");
    try {
      if (beforeSave && !(await beforeSave())) return;
      onSaved(await setLeadCustody(leadId, next, custodianId));
      setChoosing(false);
    } catch (error) {
      setChoosing(false);
      // The server refuses a lead who is not a minor, and leaving "guardian"
      // while a contact is still marked as guardian (its own translated text).
      setErrorMessage(
        error instanceof ApiRequestError && error.status === 422
          && error.code !== "relation_guardian_needs_custody" && error.code !== "custodian_not_a_parent"
          ? tx(
              "Кто представляет ребёнка, указывается только для несовершеннолетнего. Проверьте дату рождения",
              "Wer das Kind vertritt, wird nur für Minderjährige angegeben. Bitte das Geburtsdatum prüfen",
            )
          : errorText(error),
      );
    } finally {
      setSaving(null);
    }
  }

  function pick(next: LeadCustody) {
    if (next === "sole_parent" && soleCustodyNeedsChoice(choices)) {
      setErrorMessage("");
      setCustodian(null);
      setChoosing(true);
      return;
    }
    void change(next, next === "sole_parent" ? choices[0]?.id ?? null : null);
  }

  return (
    <div className="max-w-md space-y-1.5" data-testid="lead-custody">
      <label className="block space-y-1.5">
        {/* Visible: without a caption staff read "Оба родителя совместно" as a value without a question (QA 2026-10-22). */}
        <span data-wizard-field-label className="block font-mono text-xs font-medium text-muted-foreground">{label}</span>
        <NativeComboboxSelect
          value={value}
          className={selectClass}
          disabled={disabled || saving !== null || choosing}
          aria-label={label}
          onChange={(event) => {
            const next = LEAD_CUSTODY_VALUES.find((item) => item === event.target.value);
            if (next && next !== value) pick(next);
          }}
        >
          {/* Without an answer the sheets assume both parents, but the default is no answer:
              the release list keeps asking until staff or the cabinet choose (QA 2026-10-25). */}
          {stated ? null : <option value="">{tx("Выберите", "Bitte wählen")}</option>}
          {LEAD_CUSTODY_VALUES.map((item) => (
            <option key={item} value={item}>{custodyLabel(item, tx)}</option>
          ))}
        </NativeComboboxSelect>
      </label>
      {errorMessage ? (
        <p role="alert" className="text-xs text-destructive" data-testid="lead-custody-error">{errorMessage}</p>
      ) : null}
      <Dialog
        open={choosing}
        onOpenChange={(open) => {
          if (!open && saving === null) setChoosing(false);
        }}
      >
        <DialogContent className="sm:max-w-md" data-testid="lead-custody-sole-dialog">
          <DialogHeader>
            <DialogTitle>{tx("Кто из родителей сохраняет опеку?", "Welcher Elternteil behält das Sorgerecht?")}</DialogTitle>
          </DialogHeader>
          <fieldset className="space-y-2" aria-label={tx("Родитель", "Elternteil")}>
            {choices.map((choice) => (
              <label key={choice.id} className="flex items-center gap-2 text-sm">
                <input
                  type="radio"
                  name={`lead-custody-sole-${leadId}`}
                  value={choice.id}
                  checked={custodian === choice.id}
                  disabled={saving !== null}
                  onChange={() => setCustodian(choice.id)}
                />
                <span>{choice.name}</span>
              </label>
            ))}
          </fieldset>
          <p className="text-sm text-muted-foreground">
            {tx("Доступ другого родителя к заявке будет закрыт.", "Der Zugang des anderen Elternteils zur Anfrage wird beendet.")}
          </p>
          <DialogFooter>
            <Button type="button" variant="outline" disabled={saving !== null} onClick={() => setChoosing(false)}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              disabled={saving !== null || custodian === null}
              data-testid="lead-custody-sole-confirm"
              onClick={() => {
                if (custodian) void change("sole_parent", custodian);
              }}
            >
              {saving !== null ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {tx("Подтвердить", "Bestätigen")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
