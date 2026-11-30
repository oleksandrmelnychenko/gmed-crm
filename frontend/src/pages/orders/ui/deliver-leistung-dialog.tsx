import { useEffect, useId, useState } from "react";
import { CheckCircle2, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { Field } from "@/components/ui-shell";
import { appDateKey } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { GuardedDateInput } from "@/pages/invoices/ui/guarded-date-input";

import { deliverOrderLeistung, setOrderLeistungServiceDate } from "../data/order-api";

export type DeliverLeistungTarget = {
  id: string;
  /** Display name of the service line. */
  name: string;
  /**
   * Set for a service already marked delivered: the dialog corrects its day
   * (`YYYY-MM-DD`, empty when none was stated) instead of marking it.
   */
  correctDate?: string;
};

/**
 * «Отметить как оказанную» asks for the day the service was rendered (owner
 * 2026-11-28): a service without a visit or an interpreter report has no
 * other source for the «Datum» of its invoice position. Today is proposed; a
 * day still ahead is refused.
 */
export function DeliverLeistungDialog({
  orderId,
  leistung,
  lang,
  onClose,
  onDelivered,
}: {
  orderId: string | null;
  /** The service line to mark; `null` closes the dialog. */
  leistung: DeliverLeistungTarget | null;
  lang: Lang;
  onClose: () => void;
  onDelivered: () => void;
}) {
  const de = lang === "de";
  const fieldId = useId();
  const today = appDateKey(new Date());
  const [serviceDate, setServiceDate] = useState(today);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The field shows a typed date it did not take (a day ahead, half a date):
  // nothing is sent while it does, never the previous date (QA 2026-11-30 E-1).
  const [dateRefused, setDateRefused] = useState(false);
  const leistungId = leistung?.id ?? null;

  const correcting = leistung?.correctDate !== undefined;
  const initialDate = leistung?.correctDate || "";
  useEffect(() => {
    if (!leistungId) return;
    setServiceDate(initialDate || appDateKey(new Date()));
    setError(null);
  }, [initialDate, leistungId]);

  const valid = /^\d{4}-\d{2}-\d{2}$/.test(serviceDate) && serviceDate <= today && !dateRefused;

  async function submit() {
    if (!orderId || !leistung || !valid || dateRefused || busy) return;
    setBusy(true);
    setError(null);
    try {
      if (correcting) {
        await setOrderLeistungServiceDate(orderId, leistung.id, serviceDate);
      } else {
        await deliverOrderLeistung(orderId, leistung.id, serviceDate);
      }
      onDelivered();
      onClose();
    } catch (reason) {
      setError(
        reason instanceof Error
          ? reason.message
          : correcting
            ? de
              ? "Das Leistungsdatum wurde nicht gespeichert"
              : "Дата оказания не сохранена"
            : de
              ? "Die Leistung konnte nicht als erbracht markiert werden"
              : "Не удалось отметить услугу как оказанную",
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog open={Boolean(leistung)} onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent className="sm:max-w-md" data-testid="deliver-leistung-dialog">
        <DialogHeader>
          <DialogTitle>
            <SectionHeading icon={CheckCircle2}>
              {correcting
                ? de ? "Leistungsdatum" : "Дата оказания"
                : de ? "Als erbracht markieren" : "Отметить как оказанную"}
            </SectionHeading>
          </DialogTitle>
        </DialogHeader>
        <p className="break-words text-sm font-medium text-foreground">{leistung?.name}</p>
        <Field htmlFor={fieldId} label={de ? "Leistungsdatum" : "Дата оказания"}>
          <GuardedDateInput
            id={fieldId}
            max={today}
            value={serviceDate}
            disabled={busy}
            aria-invalid={!valid || undefined}
            onChange={(event) => setServiceDate(event.target.value)}
            onRefusedChange={setDateRefused}
          />
        </Field>
        {serviceDate > today ? (
          <p role="alert" className="text-xs text-destructive">
            {de ? "Das Datum darf nicht in der Zukunft liegen." : "Дата не может быть в будущем."}
          </p>
        ) : null}
        {error ? (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        ) : null}
        <DialogFooter>
          <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
            {de ? "Abbrechen" : "Отмена"}
          </Button>
          <Button
            type="button"
            disabled={!valid || busy}
            data-testid="deliver-leistung-confirm"
            onClick={() => void submit()}
          >
            {busy ? <LoaderCircle className="size-4 animate-spin" /> : <CheckCircle2 className="size-4" />}
            {correcting
              ? de ? "Speichern" : "Сохранить"
              : de ? "Als erbracht markieren" : "Отметить как оказанную"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
