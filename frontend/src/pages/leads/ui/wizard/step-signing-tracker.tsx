import { Check, CircleAlert, Clock3, ShieldCheck, UserRound } from "lucide-react";

import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { cn } from "@/lib/utils";

import type { Tx } from "../../model/lead-payer";

export type SigningPartyCard = {
  key: "client" | "payer" | "agency";
  title: string;
  statusLabel: string;
  tone: StatusChipTone;
  detail: string;
};

/**
 * Clean top-of-Step-5 visual tracker showing the exact server-enforced signing
 * sequence: Client (or Parents/Guardian) → [Third-party Payer, only when applicable] → GMED.
 */
export function WizardSigningTracker({
  isMinor,
  hasThirdPartyPayer,
  clientSigned,
  contractSigned,
  payerSigned,
  payerRequired,
  agencySigned,
  riskHeld,
  demoChecks,
  tx,
}: {
  isMinor: boolean;
  hasThirdPartyPayer: boolean;
  clientSigned: boolean;
  contractSigned: boolean;
  payerSigned: boolean;
  payerRequired: boolean;
  agencySigned: boolean;
  riskHeld: boolean;
  demoChecks: readonly string[];
  tx: Tx;
}) {
  const clientDemo = demoChecks.includes("order_signed_patient") || demoChecks.includes("contract_signed");
  const agencyDemo = demoChecks.includes("order_signed_agency");
  const payerDemo = demoChecks.includes("cost_assumption_signed");

  const clientDone = (clientSigned || clientDemo) && (contractSigned || demoChecks.includes("contract_signed"));
  const payerDone = !payerRequired || payerSigned || payerDemo;
  const agencyDone = agencySigned || agencyDemo;

  const parties: SigningPartyCard[] = [
    {
      key: "client",
      title: isMinor
        ? tx("1. Родители / опекун", "1. Eltern / Vormund")
        : tx("1. Клиент", "1. Kunde"),
      statusLabel: clientDone
        ? clientDemo
          ? tx("DEV · DEMO-подпись", "DEV · DEMO-Unterschrift")
          : tx("Подписано", "Unterzeichnet")
        : riskHeld
          ? tx("Удержано оценкой риска", "Durch Risikobewertung gesperrt")
          : tx("Ожидает подписи", "Unterschrift offen"),
      tone: clientDone ? (clientDemo ? "info" : "success") : riskHeld ? "error" : "warning",
      detail: clientDone
        ? tx("Рамочный договор и заказ подписаны.", "Rahmenvertrag und Auftrag unterzeichnet.")
        : tx("Нужны подписи договора, заказа и согласий.", "Unterschriften für Vertrag, Auftrag und Einwilligungen erforderlich."),
    },
  ];

  if (hasThirdPartyPayer || payerRequired) {
    parties.push({
      key: "payer",
      title: tx("2. Сторонний плательщик", "2. Dritter Zahler"),
      statusLabel: payerDone
        ? payerDemo
          ? tx("DEV · DEMO-подпись", "DEV · DEMO-Unterschrift")
          : tx("Подписано", "Unterzeichnet")
        : riskHeld
          ? tx("Удержано оценкой риска", "Durch Risikobewertung gesperrt")
          : tx("Ожидает подписи", "Unterschrift offen"),
      tone: payerDone ? (payerDemo ? "info" : "success") : riskHeld ? "error" : "warning",
      detail: payerDone
        ? tx("Заявление о принятии расходов (Kostenübernahme) подписано.", "Kostenübernahmeerklärung unterzeichnet.")
        : tx("Подписывает пакет плательщика и Kostenübernahmeerklärung.", "Unterzeichnet Zahlerpaket und Kostenübernahmeerklärung."),
    });
  }

  const agencyTone: StatusChipTone = agencyDone
    ? (agencyDemo ? "info" : "success")
    : !clientSigned || !payerDone
      ? "neutral"
      : "warning";

  parties.push({
    key: "agency",
    title: hasThirdPartyPayer || payerRequired
      ? tx("3. GMED", "3. GMED")
      : tx("2. GMED", "2. GMED"),
    statusLabel: agencyDone
      ? agencyDemo
        ? tx("DEV · DEMO-подпись", "DEV · DEMO-Unterschrift")
        : tx("Подтверждено", "Bestätigt")
      : !clientSigned || !payerDone
        ? tx("После предыдущих сторон", "Nach den vorherigen Parteien")
        : tx("Готово к подтверждению", "Bereit zur Bestätigung"),
    tone: agencyTone,
    detail: agencyDone
      ? tx("Агентство подтвердило заказ.", "Agentur hat den Auftrag bestätigt.")
      : tx("GMED подтверждает заказ последним — после клиента и плательщика.", "GMED bestätigt zuletzt – nach Kunde und Zahler."),
  });

  return (
    <section
      className="min-w-0 rounded-xl border border-border/60 bg-card p-3.5 space-y-2.5"
      data-testid="lead-wizard-signing-tracker"
    >
      <div className="flex flex-wrap items-center gap-2">
        <span aria-hidden="true" className="size-2 shrink-0 rounded-full bg-orange-500" />
        <h3 className="text-sm font-semibold text-foreground">
          {tx("Статус сторон подписания", "Status der Unterzeichner")}
        </h3>
      </div>
      <div className={cn("grid gap-2.5", parties.length === 3 ? "md:grid-cols-3" : "md:grid-cols-2")}>
        {parties.map((party) => (
          <div
            key={party.key}
            data-testid={`signing-party-${party.key}`}
            className="flex flex-col gap-1.5 rounded-xl border border-border/60 bg-muted/20 p-3"
          >
            <div className="flex items-center justify-between gap-2">
              <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-foreground">
                {party.key === "agency" ? (
                  <ShieldCheck aria-hidden="true" className="size-3.5 text-muted-foreground" />
                ) : (
                  <UserRound aria-hidden="true" className="size-3.5 text-muted-foreground" />
                )}
                {party.title}
              </span>
            </div>
            <StatusChip tone={party.tone}>
              {party.tone === "success" ? <Check aria-hidden="true" />
                : party.tone === "error" || party.tone === "warning" ? <CircleAlert aria-hidden="true" />
                  : <Clock3 aria-hidden="true" />}
              {party.statusLabel}
            </StatusChip>
            <p className="text-xs leading-5 text-muted-foreground">{party.detail}</p>
          </div>
        ))}
      </div>
    </section>
  );
}
