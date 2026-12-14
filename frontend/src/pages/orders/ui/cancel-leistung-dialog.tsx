import { useEffect, useId, useState } from "react";
import { CircleX, LoaderCircle } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { BillingReversalNotice } from "@/components/billing-reversal-notice";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { toast } from "@/components/ui/toast";
import { Field, textareaClass } from "@/components/ui-shell";
import {
  type BillingReversalPreview,
  billingReversalBlockedMessage,
  billingReversalNeedsFinanceRole,
  billingReversalSuccessMessage,
} from "@/lib/billing-reversal";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { formatMoneyLabel } from "@/lib/money";
import { LeadConfirmDialog } from "@/pages/leads/ui/lead-confirm-dialog";

import {
  cancelOrderLeistung,
  fetchLeistungCancellationPreview,
  type CancelledOrderLeistung,
} from "../data/order-api";
import { runWithFinally } from "../model/async-task";
import {
  signedTermsChangeConfirmText,
  SignedTermsChangeCancelled,
  withSignedTermsConfirmation,
} from "../model/client-signature";
import {
  LEISTUNG_CANCEL_REASON_MAX,
  isStaleLeistungCancelError,
  isValidLeistungCancelReason,
  leistungCancelErrorMessage,
  leistungCancelReasonHint,
} from "../model/leistung-cancellation";

export type CancelLeistungTarget = {
  id: string;
  name: string;
};

type CancelLeistungDialogProps = {
  orderId: string | null;
  leistung: CancelLeistungTarget | null;
  lang: Lang;
  onClose: () => void;
  onCancelled: (result: CancelledOrderLeistung) => void;
  onStale: () => void;
};

export function CancelLeistungDialog(props: CancelLeistungDialogProps) {
  if (!props.leistung) return null;
  return (
    <CancelLeistungDialogContent
      key={`${props.orderId ?? ""}:${props.leistung.id}`}
      orderId={props.orderId}
      leistung={props.leistung}
      lang={props.lang}
      onClose={props.onClose}
      onCancelled={props.onCancelled}
      onStale={props.onStale}
    />
  );
}

function CancelLeistungDialogContent({
  orderId,
  leistung,
  lang,
  onClose,
  onCancelled,
  onStale,
}: Omit<CancelLeistungDialogProps, "leistung"> & { leistung: CancelLeistungTarget }) {
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const reasonId = useId();
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [submitError, setSubmitError] = useState("");
  const [previewState, setPreviewState] = useState<{
    data: BillingReversalPreview | null;
    error: string;
    loaded: boolean;
  }>(() => ({ data: null, error: "", loaded: !orderId }));
  const [signedTermsAsk, setSignedTermsAsk] = useState<{
    text: string;
    resolve: (yes: boolean) => void;
  } | null>(null);
  const leistungId = leistung.id;

  useEffect(() => {
    if (!orderId) return;
    let active = true;
    const translate = (ru: string, de: string) => (lang === "de" ? de : ru);
    fetchLeistungCancellationPreview(orderId, leistungId)
      .then((value) => {
        if (active) setPreviewState({ data: value, error: "", loaded: true });
      })
      .catch((cause) => {
        if (active) {
          setPreviewState({
            data: null,
            error: leistungCancelErrorMessage(cause, translate),
            loaded: true,
          });
        }
      });
    return () => {
      active = false;
    };
  }, [orderId, leistungId, lang]);

  const preview = previewState.data;
  const previewLoading = Boolean(orderId) && !previewState.loaded;
  const error = submitError || previewState.error;
  const reasonValid = isValidLeistungCancelReason(reason);
  const canIssueCreditNote = preview?.can_issue_credit_note ?? false;
  const blockedMessage = preview ? billingReversalBlockedMessage(preview, tx) : null;
  const blocked = preview
    ? Boolean(blockedMessage) || billingReversalNeedsFinanceRole(preview, canIssueCreditNote)
    : true;
  const showReversalNotice = Boolean(preview && (preview.status !== "planned" || blockedMessage));

  async function submit() {
    if (!orderId || busy || !preview || blocked) return;
    if (!reasonValid) {
      setSubmitError(leistungCancelReasonHint(tx));
      return;
    }
    setBusy(true);
    setSubmitError("");
    await runWithFinally(
      async () => {
        try {
          const result = await withSignedTermsConfirmation(
            (confirmSignatureReset) =>
              cancelOrderLeistung(
                orderId,
                leistung.id,
                reason.trim(),
                preview.requires_credit_note,
                confirmSignatureReset,
              ),
            (refusal) =>
              new Promise<boolean>((resolve) =>
                setSignedTermsAsk({
                  text: signedTermsChangeConfirmText(refusal, null),
                  resolve,
                }),
              ),
          );
          toast.success(billingReversalSuccessMessage(result.credit_notes ?? [], tx));
          onClose();
          onCancelled(result);
        } catch (cause) {
          if (cause instanceof SignedTermsChangeCancelled) {
            setSubmitError(cause.message);
            return;
          }
          setSubmitError(leistungCancelErrorMessage(cause, tx));
          if (isStaleLeistungCancelError(cause)) onStale();
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  return (
    <Dialog
      dirty={reason.trim().length > 0 && !busy}
      open
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogContent className="sm:max-w-[500px]">
        <DialogHeader>
          <DialogTitle>
            <SectionHeading icon={CircleX}>
              {tx("Отменить услугу", "Leistung stornieren")}
            </SectionHeading>
          </DialogTitle>
          <DialogDescription>
            {tx(
              "Отменённая услуга больше не учитывается в предложениях и счетах.",
              "Die stornierte Leistung zählt nicht mehr für Angebote und Rechnungen.",
            )}
          </DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            void submit();
          }}
        >
          <p className="rounded-lg border border-border bg-muted/30 px-3 py-2 text-sm font-medium break-words text-foreground">
            {leistung.name}
          </p>
          {previewLoading ? (
            <p className="flex items-center gap-2 text-sm text-muted-foreground">
              <LoaderCircle className="size-4 animate-spin" />
              {tx("Проверяем счета…", "Rechnungen werden geprüft …")}
            </p>
          ) : showReversalNotice && preview ? (
            <BillingReversalNotice
              preview={preview}
              canIssueCreditNote={canIssueCreditNote}
              tx={tx}
            />
          ) : null}
          {preview?.prepayment_above_total ? (
            <p
              role="status"
              data-testid="leistung-cancel-prepayment-warning"
              className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900"
            >
              {tx(
                `После отмены предоплата ${formatMoneyLabel(preview.prepayment_above_total.prepayment, preview.currency)} будет больше суммы заказа ${formatMoneyLabel(preview.prepayment_above_total.new_total, preview.currency)}. Скорректируйте предоплату: иначе новое предложение не создать.`,
                `Nach der Stornierung liegt die Vorauszahlung von ${formatMoneyLabel(preview.prepayment_above_total.prepayment, preview.currency)} über der Auftragssumme von ${formatMoneyLabel(preview.prepayment_above_total.new_total, preview.currency)}. Bitte die Vorauszahlung anpassen, sonst lässt sich kein neues Angebot erstellen.`,
              )}
            </p>
          ) : null}
          <Field label={tx("Причина отмены", "Stornogrund")} htmlFor={reasonId} required>
            <textarea
              id={reasonId}
              className={cn(textareaClass, "min-h-24")}
              value={reason}
              maxLength={LEISTUNG_CANCEL_REASON_MAX}
              disabled={busy || blocked}
              aria-invalid={Boolean(error) && !reasonValid}
              onChange={(event) => setReason(event.target.value)}
            />
          </Field>
          {error ? (
            <div
              role="alert"
              className="rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-sm text-destructive"
            >
              <p>{error}</p>
            </div>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="submit"
              variant="destructive"
              disabled={busy || blocked || !reasonValid}
            >
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
              {preview?.requires_credit_note
                ? tx("Выставить кредит-ноту и отменить", "Gutschrift ausstellen und stornieren")
                : tx("Отменить услугу", "Leistung stornieren")}
            </Button>
          </DialogFooter>
        </form>
        {signedTermsAsk ? (
          <LeadConfirmDialog
            open
            testId="leistung-signed-terms-change-dialog"
            title={tx("Изменить подписанные условия заказа?", "Unterschriebene Auftragsbedingungen ändern?")}
            description={signedTermsAsk.text}
            confirmLabel={tx("Изменить, подпись сбросится", "Ändern, Unterschrift entfällt")}
            cancelLabel={tx("Отмена", "Abbrechen")}
            destructive
            onConfirm={() => {
              signedTermsAsk.resolve(true);
              setSignedTermsAsk(null);
            }}
            onCancel={() => {
              signedTermsAsk.resolve(false);
              setSignedTermsAsk(null);
            }}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  );
}
