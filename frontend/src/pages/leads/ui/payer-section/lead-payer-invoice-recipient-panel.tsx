import { Mailbox } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { inputClass } from "@/components/ui-shell";
import { Input } from "@/components/ui/input";

import type { PayerDeclarationForm, Tx } from "../../model/lead-payer";
import { ClientFormEditButton } from "../lead-client-form-dialog";
import { PatientFieldBadge } from "../lead-wizard-portal-intake";
import {
  PayerField,
  PayerReadOnlyStatement,
  type PayerFormPatch,
} from "./payer-section-shared";

export function LeadPayerInvoiceRecipientPanel({
  recipientStatements,
  recipientUpdatedAt,
  invoiceTaxEditable,
  form,
  readOnly,
  vatIdWarning,
  taxNumberWarning,
  tx,
  patch,
}: {
  recipientStatements: ReadonlyArray<{ key: string; label: string; value: string }>;
  recipientUpdatedAt?: string | null;
  invoiceTaxEditable: boolean;
  form: PayerDeclarationForm;
  readOnly: boolean;
  vatIdWarning: string | null;
  taxNumberWarning: string | null;
  tx: Tx;
  patch: PayerFormPatch;
}) {
  if (recipientStatements.length === 0 && !invoiceTaxEditable) return null;

  return (
    <div className="space-y-3 rounded-xl border border-border/60 bg-muted/20 p-3" data-testid="lead-payer-invoice-recipient">
      <div className="flex flex-wrap items-center gap-2">
        <AdminSectionTitle icon={Mailbox} variant="mono">
          {tx("Получатель счёта (из анкеты клиента)", "Rechnungsempfänger (aus dem Kundenformular)")}
        </AdminSectionTitle>
        {recipientUpdatedAt ? (
          <span className="inline-flex" data-testid="lead-payer-recipient-updated">
            <PatientFieldBadge marker={{ at: recipientUpdatedAt, access_kind: null }} markerKey="invoice_recipient" tx={tx} />
          </span>
        ) : null}
        <ClientFormEditButton section="billing" className="ml-auto" />
      </div>
      {recipientStatements.length > 0 ? (
        <dl className="grid gap-x-5 gap-y-2.5 sm:grid-cols-2 lg:grid-cols-3" data-testid="lead-payer-recipient-snapshot">
          {recipientStatements.map((row) => (
            <PayerReadOnlyStatement key={row.key} label={row.label} value={row.value} testId={`lead-payer-recipient-${row.key}`} />
          ))}
        </dl>
      ) : null}
      {invoiceTaxEditable ? (
        <div className="wizard-form-grid grid gap-x-3 gap-y-2 sm:grid-cols-2">
          <PayerField label={tx("USt-IdNr. получателя счёта", "USt-IdNr. des Rechnungsempfängers")}>
            <Input
              className={inputClass}
              value={form.invoiceVatId}
              maxLength={20}
              disabled={readOnly}
              autoComplete="off"
              onChange={(event) => patch("invoiceVatId", event.target.value)}
            />
            {vatIdWarning ? (
              <span className="block text-xs text-amber-700 dark:text-amber-300" data-testid="lead-payer-vat-id-warning">
                {vatIdWarning}
              </span>
            ) : null}
          </PayerField>
          <PayerField label={tx("Steuernummer получателя счёта", "Steuernummer des Rechnungsempfängers")}>
            <Input
              className={inputClass}
              value={form.invoiceTaxNumber}
              maxLength={30}
              disabled={readOnly}
              autoComplete="off"
              onChange={(event) => patch("invoiceTaxNumber", event.target.value)}
            />
            {taxNumberWarning ? (
              <span className="block text-xs text-amber-700 dark:text-amber-300" data-testid="lead-payer-tax-number-warning">
                {taxNumberWarning}
              </span>
            ) : null}
          </PayerField>
        </div>
      ) : null}
    </div>
  );
}
