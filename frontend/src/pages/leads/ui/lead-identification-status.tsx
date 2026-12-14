import { useState } from "react";
import { CircleAlert, Info, LoaderCircle } from "lucide-react";

import { StatusBadge } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { cn } from "@/lib/utils";

import {
  identificationLacksRepresentative,
  identificationPersons,
  identificationRuleText,
  noOwnAccountPaymentHint,
  ownAccountHintSubjects,
  ownAccountPaymentLabel,
  qualifiedSignatureLabel,
  type DeclaredPaymentRoute,
  type IdentificationLabel,
  type IdentificationSubject,
  type LeadIdentificationStatus,
  type Tx,
} from "../model/lead-identification";
import { runWithFinally } from "../model/async-runner";
import type { LeadIdentificationStatusState } from "../model/use-lead-identification-status";
import { PARENT_ROLE_CHIP_CLASS } from "./trusted-contact-role";

const LABEL_CLASS = "h-auto min-h-5 max-w-full shrink justify-start rounded-[10px] text-left leading-4 whitespace-normal";

function Label({ label, testId, step }: { label: IdentificationLabel; testId: string; step?: string }) {
  return (
    <span className="inline-flex min-w-0 max-w-full items-center gap-1.5">
      {step ? <span className="shrink-0 text-[11px] font-medium text-muted-foreground">{step}</span> : null}
      <span className="inline-flex min-w-0 max-w-full" data-testid={testId} data-tone={label.tone}>
        <StatusBadge tone={label.tone} className={LABEL_CLASS}>{label.text}</StatusBadge>
      </span>
    </span>
  );
}

export function LeadIdentificationStatusView({
  status,
  canEdit,
  disabled,
  busy,
  errorMessage,
  tx,
  paymentRoute: paymentRouteProp,
  onSetOwnAccountPayment,
}: {
  status: LeadIdentificationStatus;
  canEdit: boolean;
  disabled: boolean;
  busy: IdentificationSubject | null;
  errorMessage: string;
  tx: Tx;
  paymentRoute?: DeclaredPaymentRoute | null;
  onSetOwnAccountPayment: (subject: IdentificationSubject, confirmed: boolean) => void;
}) {
  const paymentRoute = paymentRouteProp ?? null;
  const hinted = ownAccountHintSubjects(status, paymentRoute);
  const namedLines = status.minor || status.acting_persons.length > 0;
  const persons = identificationPersons(status, tx);
  const paymentPending = persons.some(({ subject, person, paymentExpected }) => (
    person.qes !== null && !person.own_account_payment && paymentExpected && !hinted.has(subject)
  ));
  return (
    <div className="space-y-3 rounded-xl border border-border/70 bg-muted/20 p-3.5" data-testid="lead-identification-status">
      <div className="space-y-1">
        <div className="text-xs font-semibold text-foreground">
          {tx("Идентификация по квалифицированной подписи", "Identifizierung per qualifizierter Signatur")}
        </div>
        <p className="flex items-start gap-1.5 text-xs leading-5 text-muted-foreground" data-testid="lead-identification-rule" data-pending={paymentPending ? "true" : "false"}>
          <Info aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
          <span>{identificationRuleText(tx)}</span>
        </p>
      </div>
      {status.minor ? (
        <p data-testid="lead-identification-minor">
          <StatusChip tone="warning" className="items-start whitespace-normal text-left">
            <CircleAlert aria-hidden="true" className="mt-0.5" />
            <span>
              {tx(
                "Пациент несовершеннолетний: подписывают и идентифицируются законные представители, ребёнок — нет; платёж подтверждается только у того, кто платит.",
                "Der Patient ist minderjährig: Es unterschreiben und werden identifiziert die gesetzlichen Vertreter, nicht das Kind; die Zahlung wird nur bei der zahlenden Person bestätigt.",
              )}
            </span>
          </StatusChip>
        </p>
      ) : null}
      {identificationLacksRepresentative(status) ? (
        <p className="text-xs font-medium leading-5 text-amber-700 dark:text-amber-300" data-testid="lead-identification-no-representative">
          {tx(
            "Добавьте родителя или законного представителя",
            "Bitte einen Elternteil oder eine gesetzliche Vertreterin / einen gesetzlichen Vertreter hinzufügen",
          )}
        </p>
      ) : null}
      <ul className="space-y-2">
        {persons.map(({ subject, role, detail, person, canConfirm, paymentExpected, paidByThirdParty, wide, note }) => {
          const confirmed = Boolean(person.own_account_payment);
          const signature = qualifiedSignatureLabel(person, tx);
          const expected = paymentExpected && !hinted.has(subject);
          return (
            <li
              key={subject}
              className="flex flex-wrap items-center gap-x-2 gap-y-2 rounded-lg border border-border/70 bg-card p-2.5 shadow-xs"
              data-testid={`lead-identification-${subject}`}
            >
              <span
                className={cn(
                  "inline-flex w-full flex-wrap items-center gap-1.5 text-[13px] font-semibold text-foreground",
                  wide ? "" : namedLines ? "sm:w-44 sm:shrink-0" : "sm:w-28 sm:shrink-0",
                )}
              >
                {role}
                {detail ? <StatusChip className={cn(PARENT_ROLE_CHIP_CLASS, "whitespace-normal")}>{detail}</StatusChip> : null}
              </span>
              <Label step={tx("1 · Подпись КЭП", "1 · QES")} label={signature} testId={`lead-identification-qes-${subject}`} />
              <Label step={tx("2 · Платёж со своего счёта", "2 · Zahlung vom eigenen Konto")} label={ownAccountPaymentLabel(person, tx, expected, paidByThirdParty)} testId={`lead-identification-payment-${subject}`} />
              {person.qes && confirmed ? (
                <StatusBadge tone="success" className={LABEL_CLASS} data-testid={`lead-identification-done-${subject}`}>
                  {tx("Идентифицирован по КЭП", "Per QES identifiziert")}
                </StatusBadge>
              ) : null}
              {canEdit && canConfirm && (confirmed || expected) ? (
                <Button
                  type="button"
                  variant={confirmed ? "ghost" : "default"}
                  size="xs"
                  disabled={disabled || busy !== null}
                  aria-label={`${confirmed ? tx("Отменить", "Zurücknehmen") : tx("Подтвердить платёж", "Zahlung bestätigen")} — ${role}`}
                  onClick={() => onSetOwnAccountPayment(subject, !confirmed)}
                >
                  {busy === subject ? <LoaderCircle className="size-3 animate-spin" /> : null}
                  {confirmed ? tx("Отменить", "Zurücknehmen") : tx("Подтвердить платёж", "Zahlung bestätigen")}
                </Button>
              ) : null}
              {note ? (
                <span
                  className="w-full text-xs font-medium text-amber-700 dark:text-amber-300"
                  data-testid={`lead-identification-note-${subject}`}
                >
                  {note}
                </span>
              ) : null}
              {hinted.has(subject) ? (
                <span
                  className="w-full text-xs leading-5 text-amber-700 dark:text-amber-300"
                  data-testid={`lead-identification-own-account-hint-${subject}`}
                >
                  {noOwnAccountPaymentHint(tx)}
                </span>
              ) : null}
            </li>
          );
        })}
      </ul>
      {errorMessage ? (
        <p role="alert" className="text-xs text-destructive" data-testid="lead-identification-error">{errorMessage}</p>
      ) : null}
    </div>
  );
}

export function LeadIdentificationStatus({
  identification,
  canEdit,
  disabled,
  tx,
  errorText,
  paymentRoute: paymentRouteProp,
}: {
  identification: Pick<LeadIdentificationStatusState, "status" | "setOwnAccountPayment">;
  canEdit: boolean;
  disabled: boolean;
  tx: Tx;
  errorText: (error: unknown) => string;
  paymentRoute?: DeclaredPaymentRoute | null;
}) {
  const paymentRoute = paymentRouteProp ?? null;
  const { status, setOwnAccountPayment } = identification;
  const [busy, setBusy] = useState<IdentificationSubject | null>(null);
  const [errorMessage, setErrorMessage] = useState("");

  if (!status) return null;

  async function change(subject: IdentificationSubject, confirmed: boolean) {
    setBusy(subject);
    setErrorMessage("");
    await runWithFinally(
      async () => {
        try {
          await setOwnAccountPayment(subject, confirmed);
        } catch (error) {
          setErrorMessage(errorText(error));
        }
      },
      () => {
        setBusy(null);
      },
    );
  }

  return (
    <LeadIdentificationStatusView
      status={status}
      canEdit={canEdit}
      disabled={disabled}
      busy={busy}
      errorMessage={errorMessage}
      tx={tx}
      paymentRoute={paymentRoute}
      onSetOwnAccountPayment={(subject, confirmed) => void change(subject, confirmed)}
    />
  );
}
