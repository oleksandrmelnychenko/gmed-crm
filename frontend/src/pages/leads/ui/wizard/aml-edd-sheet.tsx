import type { FormEvent } from "react";
import {
  BadgeAlert,
  Cable,
  CircleAlert,
  Globe,
  Landmark,
  Radar,
  ShieldCheck,
  ShieldPlus,
  TriangleAlert,
} from "lucide-react";

import { AdminSectionTitle, AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { inputClass, textareaClass } from "@/components/ui-shell";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { StatusChip } from "@/components/ui/status-chip";
import type { Lang } from "@/lib/i18n";
import { AssetOriginEvidenceField } from "@/pages/documents/ui/asset-origin-evidence-field";

import { enhancedCheckRequirementLabel, enhancedCheckTitle } from "../../model/enhanced-check";
import type { AmlEnhancedDueDiligenceDraft, StepId, Tx } from "../../model/lead-wizard-types";
import type { PepPerson } from "../../model/pep-review";
import { LeadAmlPepReviews } from "../lead-aml-pep-reviews";
import { Field, ToggleRow } from "./wizard-form-controls";
import { WizardPayerDeclarationSection, type WizardPayerDeclarationProps } from "./wizard-payer-sections";

export type AmlEddSheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  aml: AmlEnhancedDueDiligenceDraft;
  hasExistingDocument: boolean;
  leadId: string | null;
  step: StepId;
  lang: Lang;
  tx: Tx;
  busy: string | null;
  isBusy: boolean;
  amlSheetError: string;
  amlRequired: boolean;
  amlRequiredText: string;
  amlHints: string[];
  amlPepPersons: PepPerson[];
  amlPepTriggered: boolean;
  amlCountryFieldsRequired: boolean;
  amlReviewers: { id: string; name: string }[];
  payerDeclarationProps: WizardPayerDeclarationProps | null;
  onSetPayerAmlSlot: (node: HTMLDivElement | null) => void;
  onPatchAml: <K extends keyof AmlEnhancedDueDiligenceDraft>(key: K, value: AmlEnhancedDueDiligenceDraft[K]) => void;
  onHandleAmlPepChange: (key: "pepContractPartner" | "pepBeneficialOwner" | "pepStatusChecked", checked: boolean) => void;
  onHandleAmlPepReviewChange: (subject: string, patch: { checked?: boolean; isPep?: boolean }) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
};

export function AmlEddSheet({
  open,
  onOpenChange,
  aml,
  hasExistingDocument,
  leadId,
  step,
  lang,
  tx,
  busy,
  isBusy,
  amlSheetError,
  amlRequired,
  amlRequiredText,
  amlHints,
  amlPepPersons,
  amlPepTriggered,
  amlCountryFieldsRequired,
  amlReviewers,
  payerDeclarationProps,
  onSetPayerAmlSlot,
  onPatchAml,
  onHandleAmlPepChange,
  onHandleAmlPepReviewChange,
  onSubmit,
}: AmlEddSheetProps) {
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full max-w-none gap-0 border-l border-border p-0 sm:max-w-3xl"
      >
        <form className="flex min-h-0 flex-1 flex-col" onSubmit={onSubmit}>
          <AdminSheetScaffold
            title={enhancedCheckTitle(tx)}
            footer={(
              <SheetFormFooter
                cancelLabel={tx("Отмена", "Abbrechen")}
                submitLabel={hasExistingDocument
                  ? tx("Сохранить и создать новую версию", "Speichern und neue Version erstellen")
                  : tx("Сохранить и создать документ", "Speichern und Dokument erstellen")}
                submittingLabel={tx("Создание документа", "Dokument wird erstellt")}
                submitting={busy === "generate-enhanced_due_diligence"}
                error={amlSheetError || undefined}
                onCancel={() => onOpenChange(false)}
              />
            )}
            bodyClassName="bg-muted/40"
            bodyWrapperClassName="space-y-3"
          >
            <div
              className="space-y-2 rounded-xl border border-border/50 bg-card p-3.5"
              data-testid="lead-aml-sheet-requirement"
            >
              <StatusChip tone={amlRequired ? "error" : "neutral"}>
                <ShieldCheck aria-hidden="true" />
                {enhancedCheckRequirementLabel(amlRequired, tx)}
              </StatusChip>
              {amlRequiredText ? (
                <p className="text-xs leading-5 text-muted-foreground">{amlRequiredText}</p>
              ) : null}
              {amlHints.map((hint) => (
                <StatusChip key={hint} tone="warning">
                  <CircleAlert aria-hidden="true" />
                  <span>{hint}</span>
                </StatusChip>
              ))}
            </div>

            <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
              <AdminSectionTitle icon={TriangleAlert}>
                {tx("1. Установление повышенного риска", "1. Feststellung eines erhöhten Geldwäscherisikos")}
              </AdminSectionTitle>
              <div className="border-y border-border/70">
                <ToggleRow
                  checked={aml.internalRiskAnalysis}
                  disabled={isBusy}
                  onChange={(checked) => onPatchAml("internalRiskAnalysis", checked)}
                  label={tx("Внутренний анализ рисков", "Interne Risikoanalyse")}
                />
                <ToggleRow
                  checked={aml.individualReview}
                  disabled={isBusy}
                  onChange={(checked) => onPatchAml("individualReview", checked)}
                  label={tx("Индивидуальная оценка конкретного случая", "Individuelle Prüfung des konkreten Einzelfalls")}
                />
              </div>
              <Field required label={tx("Обоснование повышенного риска", "Begründung des erhöhten Risikos")}>
                <textarea
                  className={textareaClass}
                  required
                  rows={3}
                  value={aml.riskReason}
                  onChange={(event) => onPatchAml("riskReason", event.target.value)}
                />
              </Field>
              <div className="space-y-3 rounded-lg border border-border/60 bg-muted/20 p-3" data-testid="lead-aml-asset-origin-card">
                <span className="text-[13px] font-medium text-foreground">{tx("Экономические интересы и происхождение средств", "Wirtschaftliches Interesse und Herkunft der Mittel")}</span>
                <div ref={onSetPayerAmlSlot} data-testid="lead-wizard-payer-aml-slot" />
                {step !== "payer_compliance" && payerDeclarationProps ? (
                  <WizardPayerDeclarationSection {...payerDeclarationProps} amlPartOnly />
                ) : null}
                <div className="border-t border-border/60 pt-3">
                  <AssetOriginEvidenceField
                    value={aml.assetOriginEvidence}
                    subject={{ leadId }}
                    lang={lang}
                    disabled={isBusy}
                    onChange={(next) => onPatchAml("assetOriginEvidence", next)}
                  />
                </div>
              </div>
            </section>

            <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
              <AdminSectionTitle icon={Landmark}>
                {tx("Политически значимое лицо (PEP)", "Politisch exponierte Person (PeP)")}
              </AdminSectionTitle>
              <LeadAmlPepReviews
                persons={amlPepPersons}
                patient={aml}
                disabled={isBusy}
                tx={tx}
                Toggle={ToggleRow}
                onPatientChange={onHandleAmlPepChange}
                onReviewChange={onHandleAmlPepReviewChange}
              />
              <div className="grid gap-4 md:grid-cols-2">
                <Field required={amlPepTriggered} label={tx("Должность / функция", "Amt / Funktion")}>
                  <Input
                    className={inputClass}
                    required={amlPepTriggered}
                    value={aml.pepOfficeFunction}
                    onChange={(event) => onPatchAml("pepOfficeFunction", event.target.value)}
                  />
                </Field>
                <Field required={amlPepTriggered} label={tx("Происхождение активов PEP", "Herkunft der Vermögenswerte der PeP")}>
                  <Input
                    className={inputClass}
                    required={amlPepTriggered}
                    value={aml.pepAssetOrigin}
                    onChange={(event) => onPatchAml("pepAssetOrigin", event.target.value)}
                  />
                </Field>
              </div>
            </section>

            <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
              <AdminSectionTitle icon={Cable}>
                {tx("Связи с лицами под санкциями", "Verbindungen zu sanktionierten Personen")}
              </AdminSectionTitle>
              <Field label={tx("Сведения о связях с лицами под санкциями", "Angaben zu Verbindungen zu sanktionierten Personen")}>
                <textarea
                  className={textareaClass}
                  rows={2}
                  data-testid="lead-aml-sanctions-links"
                  value={aml.sanctionsLinks}
                  onChange={(event) => onPatchAml("sanctionsLinks", event.target.value)}
                />
              </Field>
            </section>

            <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
              <AdminSectionTitle icon={Globe}>
                {tx("Третья страна с высоким риском", "Drittstaat mit hohem Risiko")}
              </AdminSectionTitle>
              <div className="border-y border-border/70">
                <ToggleRow
                  checked={aml.highRiskCountryTransaction}
                  disabled={isBusy}
                  onChange={(checked) => onPatchAml("highRiskCountryTransaction", checked)}
                  label={tx("Операция связана с третьей страной высокого риска", "Transaktion steht im Zusammenhang mit einem Drittstaat mit hohem Risiko")}
                />
                <ToggleRow
                  checked={aml.highRiskCountryResident}
                  disabled={isBusy}
                  onChange={(checked) => onPatchAml("highRiskCountryResident", checked)}
                  label={tx("Контрагент проживает или зарегистрирован в такой стране", "Vertragspartner ist dort niedergelassen oder wohnhaft")}
                />
              </div>
              <Field required={amlCountryFieldsRequired} label={tx("Затронутая третья страна", "Betroffener Drittstaat")}>
                <Input
                  className={inputClass}
                  required={amlCountryFieldsRequired}
                  value={aml.affectedThirdCountry}
                  onChange={(event) => onPatchAml("affectedThirdCountry", event.target.value)}
                />
              </Field>
              <div className="grid gap-4 md:grid-cols-2">
                <Field required={amlCountryFieldsRequired} label={tx("Дополнительная информация о контрагенте", "Zusätzliche Informationen zum Vertragspartner")}>
                  <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={aml.additionalContractPartnerInfo} onChange={(event) => onPatchAml("additionalContractPartnerInfo", event.target.value)} />
                </Field>
                <Field label={tx("Дополнительная информация о бенефициаре", "Zusätzliche Informationen zum wirtschaftlich Berechtigten")}>
                  <textarea className={textareaClass} rows={3} value={aml.additionalBeneficialOwnerInfo} onChange={(event) => onPatchAml("additionalBeneficialOwnerInfo", event.target.value)} />
                </Field>
                <Field required={amlCountryFieldsRequired} label={tx("Планируемый характер деловых отношений", "Angestrebte Art der Geschäftsbeziehung")}>
                  <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={aml.intendedBusinessRelationshipInfo} onChange={(event) => onPatchAml("intendedBusinessRelationshipInfo", event.target.value)} />
                </Field>
                <Field required={amlCountryFieldsRequired} label={tx("Активы контрагента", "Vermögenswerte des Vertragspartners")}>
                  <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={aml.contractPartnerAssetInfo} onChange={(event) => onPatchAml("contractPartnerAssetInfo", event.target.value)} />
                </Field>
                <Field label={tx("Активы бенефициарного владельца", "Vermögenswerte des wirtschaftlich Berechtigten")}>
                  <textarea className={textareaClass} rows={3} value={aml.beneficialOwnerAssetInfo} onChange={(event) => onPatchAml("beneficialOwnerAssetInfo", event.target.value)} />
                </Field>
                <Field required={amlCountryFieldsRequired} label={tx("Причины конкретной операции", "Gründe der konkreten Transaktion")}>
                  <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={aml.transactionReasons} onChange={(event) => onPatchAml("transactionReasons", event.target.value)} />
                </Field>
                <Field required={amlCountryFieldsRequired} label={tx("Планируемое использование активов", "Geplante Verwendung der eingesetzten Vermögenswerte")}>
                  <textarea className={textareaClass} required={amlCountryFieldsRequired} rows={3} value={aml.plannedAssetUse} onChange={(event) => onPatchAml("plannedAssetUse", event.target.value)} />
                </Field>
                <Field required label={tx("Согласовавший руководитель", "Zustimmende Führungskraft")}>
                  <Input className={inputClass} required list="lead-aml-managers" autoComplete="off" data-testid="lead-aml-manager" value={aml.managerApprovalName} onChange={(event) => onPatchAml("managerApprovalName", event.target.value)} />
                  <datalist id="lead-aml-managers">
                    {amlReviewers.map((reviewer) => <option key={reviewer.id} value={reviewer.name} />)}
                  </datalist>
                </Field>
              </div>
            </section>

            <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
              <AdminSectionTitle icon={BadgeAlert}>
                {tx("Необычная операция", "Ungewöhnliche Transaktion")}
              </AdminSectionTitle>
              <div className="border-y border-border/70">
                <ToggleRow checked={aml.unusualComplexOrLarge} disabled={isBusy} onChange={(checked) => onPatchAml("unusualComplexOrLarge", checked)} label={tx("Сложная или необычно крупная операция", "Komplexe oder ungewöhnlich große Transaktion")} />
                <ToggleRow checked={aml.unusualPattern} disabled={isBusy} onChange={(checked) => onPatchAml("unusualPattern", checked)} label={tx("Необычная схема операции", "Ungewöhnliches Transaktionsmuster")} />
                <ToggleRow checked={aml.noLawfulPurpose} disabled={isBusy} onChange={(checked) => onPatchAml("noLawfulPurpose", checked)} label={tx("Нет очевидной законной цели", "Kein offensichtlicher rechtmäßiger Zweck")} />
              </div>
              <Field label={tx("Результаты проверки", "Ergebnisse der Untersuchung")}>
                <textarea className={textareaClass} rows={3} value={aml.investigationResults} onChange={(event) => onPatchAml("investigationResults", event.target.value)} />
              </Field>
            </section>

            <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
              <AdminSectionTitle icon={Radar}>
                {tx("2. Усиленный мониторинг", "2. Verstärkte kontinuierliche Überwachung")}
              </AdminSectionTitle>
              <Field required label={tx("Меры постоянного мониторинга", "Maßnahmen der kontinuierlichen Überwachung")}>
                <textarea className={textareaClass} required rows={3} value={aml.continuousMonitoring} onChange={(event) => onPatchAml("continuousMonitoring", event.target.value)} />
              </Field>
            </section>

            <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
              <AdminSectionTitle icon={ShieldPlus}>
                {tx("3. Дополнительные меры", "3. Weitere verstärkte Sorgfaltspflichten")}
              </AdminSectionTitle>
              <Field label={tx("Принятые дополнительные меры", "Zusätzliche getroffene Maßnahmen")}>
                <textarea className={textareaClass} rows={3} value={aml.additionalMeasures} onChange={(event) => onPatchAml("additionalMeasures", event.target.value)} />
              </Field>
              <div className="grid gap-4 md:grid-cols-2">
                <Field required label={tx("Проверил", "Bearbeiter/in")}>
                  <Input className={inputClass} required list="lead-aml-reviewers" autoComplete="off" data-testid="lead-aml-reviewer" value={aml.reviewerName} onChange={(event) => onPatchAml("reviewerName", event.target.value)} />
                  <datalist id="lead-aml-reviewers">
                    {amlReviewers.map((reviewer) => <option key={reviewer.id} value={reviewer.name} />)}
                  </datalist>
                </Field>
                <Field required label={tx("Дата проверки", "Prüfdatum")} htmlFor="lead-aml-review-date">
                  <Input id="lead-aml-review-date" className={inputClass} type="date" required value={aml.reviewDate} onChange={(event) => onPatchAml("reviewDate", event.target.value)} />
                </Field>
              </div>
            </section>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
