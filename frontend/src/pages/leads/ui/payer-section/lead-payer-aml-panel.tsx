import { FileBadge, FileText, LoaderCircle, Upload } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import { formatAppDate } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";

import type { LeadPortalEnhancedDetails } from "../../data/lead-portal-intake-api";
import {
  SOURCE_OF_FUNDS,
  STATED_FUNDS_SOURCES,
  sourceOfFundsLabel,
  statedFundsSourceLabel,
  statedFundsSourcesLabel,
  type PayerDeclarationForm,
  type PayerDeclarationResponse,
  type SourceOfFunds,
  type Tx,
} from "../../model/lead-payer";
import { payerFundsSourceLabel } from "../../model/lead-payer-link";
import { PatientFieldBadge } from "../lead-wizard-portal-intake";
import { PayerField, type PayerFormPatch } from "./payer-section-shared";

export type LeadSelfFundsInfo = {
  proofDocuments: LeadPortalEnhancedDetails["funds_proof_documents"] | null;
  proofRequired: boolean;
  updatedAt: string | null;
};

export function LeadPayerAmlPanel({
  leadId,
  form,
  readOnly,
  canEdit,
  busyUpload,
  amlSlot,
  ownFunds,
  ownFundsAuthor,
  payerAnswered,
  payerFunds,
  payingParent,
  payerStatementOnFile,
  patientAboutPayer,
  sourceRequired,
  evidenceName,
  staffProofLabel,
  leadSelfFunds,
  selfFundsShown,
  tx,
  patch,
  onUploadEvidence,
  onClearEvidence,
}: {
  leadId: string;
  form: PayerDeclarationForm;
  readOnly: boolean;
  canEdit: boolean;
  busyUpload: boolean;
  amlSlot: HTMLElement | null;
  ownFunds: boolean;
  ownFundsAuthor: string | null;
  payerAnswered: boolean;
  payerFunds: NonNullable<PayerDeclarationResponse["funds"]>["payer"] | null;
  payingParent: boolean;
  payerStatementOnFile: boolean;
  patientAboutPayer: NonNullable<PayerDeclarationResponse["funds"]>["payer_stated_by_patient"] | null;
  sourceRequired: boolean;
  evidenceName: string;
  staffProofLabel: string;
  leadSelfFunds: LeadSelfFundsInfo | null;
  selfFundsShown: boolean;
  tx: Tx;
  patch: PayerFormPatch;
  onUploadEvidence: (file: File | undefined) => void;
  onClearEvidence: () => void;
}) {
  return (
    <div className="space-y-2" data-testid="lead-payer-aml-part">
      <div
        role="radiogroup"
        aria-label={tx(
          "Пациент действует в собственных экономических интересах",
          "Der Patient handelt im eigenen wirtschaftlichen Interesse",
        )}
        className="flex flex-wrap items-center gap-x-4 gap-y-2 border-b border-border/60 py-2.5"
        data-testid="lead-payer-own-account"
      >
        <span className="min-w-0 text-[13px] leading-5 text-foreground">
          {tx(
            "Пациент действует в собственных экономических интересах",
            "Der Patient handelt im eigenen wirtschaftlichen Interesse",
          )}
        </span>
        {([
          [true, tx("Да", "Ja")],
          [false, tx("Нет", "Nein")],
        ] as const).map(([value, label]) => (
          <label key={String(value)} className="flex cursor-pointer items-center gap-1.5 text-[13px]">
            <input
              type="radio"
              name={`lead-payer-own-account-${leadId}`}
              aria-label={label}
              className="size-3.5 shrink-0 accent-[var(--brand)]"
              checked={form.actsOnOwnAccount === value}
              disabled={readOnly}
              onChange={() => patch("actsOnOwnAccount", value)}
            />
            {label}
          </label>
        ))}
        {form.actsOnOwnAccount === null ? (
          <StatusChip tone="warning">{tx("Не отвечено", "Nicht beantwortet")}</StatusChip>
        ) : null}
      </div>
      {form.actsOnOwnAccount === false ? (
        <div className="wizard-form-grid grid gap-x-3 gap-y-2 sm:grid-cols-2">
          <PayerField label={tx("В чьих интересах (экономический бенефициар)", "Wirtschaftlich Berechtigter (GwG)")} required>
            <Input
              className={inputClass}
              value={form.beneficialOwnerName}
              disabled={readOnly}
              onChange={(event) => patch("beneficialOwnerName", event.target.value)}
            />
          </PayerField>
          <PayerField label={tx("Примечание", "Anmerkung")}>
            <textarea
              className={textareaClass}
              rows={2}
              value={form.beneficialOwnerNote}
              disabled={readOnly}
              onChange={(event) => patch("beneficialOwnerNote", event.target.value)}
            />
          </PayerField>
        </div>
      ) : null}

      {ownFunds ? (
        <div className="space-y-2" data-testid="lead-payer-own-funds">
          {ownFundsAuthor ? (
            <StatusChip tone="neutral" data-testid="lead-payer-own-funds-author">
              {ownFundsAuthor === "staff"
                ? tx("Внесено сотрудником", "Von GMED erfasst")
                : tx("Указал пациент в кабинете", "Angabe des Patienten im Portal")}
            </StatusChip>
          ) : null}
          <div className="wizard-form-grid grid gap-x-3 gap-y-2 sm:grid-cols-2">
            <PayerField label={tx("Источник средств пациента", "Herkunft der Mittel des Patienten")} required={sourceRequired}>
              <NativeComboboxSelect
                value={form.selfFundsSource}
                className={selectClass}
                disabled={readOnly}
                aria-label={tx("Источник средств пациента", "Herkunft der Mittel des Patienten")}
                onChange={(event) => patch("selfFundsSource", event.target.value)}
              >
                <option value="">{tx("Выберите", "Auswählen")}</option>
                {STATED_FUNDS_SOURCES.map((value) => (
                  <option key={value} value={value}>{statedFundsSourceLabel(value, tx)}</option>
                ))}
              </NativeComboboxSelect>
            </PayerField>
            <PayerField label={tx("Описание", "Beschreibung")} required={form.selfFundsSource === "other"}>
              <textarea
                className={textareaClass}
                rows={2}
                aria-label={tx("Описание источника средств пациента", "Beschreibung der Herkunft der Mittel des Patienten")}
                value={form.selfFundsDescription}
                disabled={readOnly}
                onChange={(event) => patch("selfFundsDescription", event.target.value)}
              />
            </PayerField>
          </div>
        </div>
      ) : payerAnswered && payerFunds ? (
        <div className="space-y-1.5 text-xs" data-testid="lead-payer-payer-funds">
          <StatusChip tone="neutral">{tx("Указал плательщик", "Angabe der zahlenden Person")}</StatusChip>
          <p>
            <span className="text-muted-foreground">
              {form.kind === "representative" || payingParent
                ? tx("Источник средств родителя / представителя", "Herkunft der Mittel des zahlenden Elternteils / Vertreters")
                : tx("Источник средств плательщика", "Herkunft der Mittel der zahlenden Person")}
              {": "}
            </span>
            {payerFunds.sources.map((source) => payerFundsSourceLabel(source, tx)).join(", ") || "—"}
          </p>
          {payerFunds.description ? (
            <p className="whitespace-pre-line">
              <span className="text-muted-foreground">{tx("Описание", "Beschreibung")}: </span>
              {payerFunds.description}
            </p>
          ) : null}
        </div>
      ) : (
        <div className="wizard-form-grid grid gap-x-3 gap-y-2 sm:grid-cols-2">
          <PayerField
            label={`${form.kind === "representative" || payingParent
              ? tx("Источник средств родителя / представителя", "Herkunft der Mittel des zahlenden Elternteils / Vertreters")
              : tx("Источник средств плательщика", "Herkunft der Mittel der zahlenden Person")}${payerStatementOnFile
              ? ""
              : tx(" (пока плательщик не ответил)", " (bis zur eigenen Angabe)")}`}
            required={sourceRequired}
          >
            <NativeComboboxSelect
              value={form.sourceOfFunds}
              className={selectClass}
              disabled={readOnly}
              aria-label={tx("Источник средств", "Herkunft der Mittel")}
              onChange={(event) => patch("sourceOfFunds", event.target.value as SourceOfFunds | "")}
            >
              <option value="">{tx("Выберите", "Auswählen")}</option>
              {SOURCE_OF_FUNDS.map((value) => (
                <option key={value} value={value}>{sourceOfFundsLabel(value, tx)}</option>
              ))}
            </NativeComboboxSelect>
          </PayerField>
          <PayerField label={tx("Описание", "Beschreibung")} required={form.sourceOfFunds === "other"}>
            <Input
              className={inputClass}
              value={form.sourceOfFundsDescription}
              disabled={readOnly}
              onChange={(event) => patch("sourceOfFundsDescription", event.target.value)}
            />
          </PayerField>
        </div>
      )}
      {patientAboutPayer && (patientAboutPayer.sources.length > 0 || patientAboutPayer.description) ? (
        <p className="text-xs" data-testid="lead-payer-funds-patient-statement">
          <span className="text-muted-foreground">{tx("Со слов пациента", "Angabe des Patienten")}: </span>
          {[statedFundsSourcesLabel(patientAboutPayer.sources, tx), patientAboutPayer.description].filter(Boolean).join(" – ")}
        </p>
      ) : null}
      <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <StatusChip tone={form.sourceOfFundsDocumentId ? "success" : leadSelfFunds?.proofRequired ? "warning" : "neutral"}>
          <FileText aria-hidden="true" />
          {form.sourceOfFundsDocumentId
            ? `${tx("Подтверждение приложено", "Nachweis beigefügt")}${evidenceName ? `: ${evidenceName}` : ""}`
            : amlSlot
              ? tx("Подтверждение загружается ниже в этой форме", "Der Nachweis wird weiter unten in diesem Formular hochgeladen")
              : staffProofLabel}
        </StatusChip>
        {canEdit && !amlSlot ? (
          <label className={cn("inline-flex cursor-pointer items-center gap-1 rounded-md border border-border px-2 py-1 text-foreground hover:bg-muted/40", readOnly && "pointer-events-none opacity-50")}>
            {busyUpload ? <LoaderCircle className="size-3.5 animate-spin" /> : <Upload className="size-3.5" />}
            {tx("Загрузить", "Hochladen")}
            <input
              type="file"
              className="sr-only"
              accept="application/pdf,image/*"
              disabled={readOnly}
              onChange={(event) => {
                onUploadEvidence(event.target.files?.[0]);
                event.target.value = "";
              }}
            />
          </label>
        ) : null}
        {form.sourceOfFundsDocumentId && canEdit && !amlSlot ? (
          <Button type="button" variant="ghost" size="xs" disabled={readOnly} onClick={onClearEvidence}>
            {tx("Убрать", "Entfernen")}
          </Button>
        ) : null}
      </div>

      {leadSelfFunds && selfFundsShown ? (
        <div className="space-y-1.5 border-t border-border/60 pt-3 text-xs" data-testid="lead-payer-self-funds">
          <div className="flex flex-wrap items-center gap-2">
            <AdminSectionTitle icon={FileBadge} variant="mono">
              {tx("Подтверждение источника средств — загрузил пациент в кабинете", "Nachweis der Herkunft der Mittel – vom Patienten im Portal hochgeladen")}
            </AdminSectionTitle>
            {leadSelfFunds.updatedAt ? (
              <PatientFieldBadge marker={{ at: leadSelfFunds.updatedAt, access_kind: null }} markerKey="enhanced_details" tx={tx} />
            ) : null}
          </div>
          {leadSelfFunds.proofDocuments ? (
            <div className="flex flex-wrap items-center gap-2" data-testid="lead-payer-self-funds-proof">
              <StatusChip tone={leadSelfFunds.proofDocuments.length > 0 ? "success" : leadSelfFunds.proofRequired ? "warning" : "neutral"}>
                {tx("Подтверждение", "Nachweis")}
                {" · "}
                {leadSelfFunds.proofRequired
                  ? tx("обязательно (усиленная проверка)", "erforderlich (verstärkte Prüfung)")
                  : tx("необязательно", "optional")}
                {leadSelfFunds.proofDocuments.length === 0 ? `: ${tx("не загружено", "nicht hochgeladen")}` : null}
              </StatusChip>
              {leadSelfFunds.proofDocuments.length > 0
                ? <span className="text-foreground">{leadSelfFunds.proofDocuments
                  .map((document) => [
                    document.file_name || "—",
                    document.uploaded_at ? formatAppDate(document.uploaded_at) : "",
                    document.reviewed ? tx("просмотрен", "geprüft") : "",
                  ].filter(Boolean).join(" · "))
                  .join(", ")}</span>
                : null}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
