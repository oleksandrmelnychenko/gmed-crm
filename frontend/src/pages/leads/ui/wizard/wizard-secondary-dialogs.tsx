import { Archive, LoaderCircle, Plus, Trash2 } from "lucide-react";

import { selectClass, textareaClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import type { LeadDetail } from "@/lib/api/types";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import type { StepId as ClientFormStepId } from "@/pages/patient-lead/lead-request-steps";

import type { ProspectDuplicateCandidate } from "../../data/leads-api";
import {
  LEAD_FAILURE_REASONS,
  LEAD_FAILURE_REASON_MAX_LENGTH,
  LEAD_FAILURE_REASON_OTHER,
  leadFailureReasonLabel,
  leadFailureReasonOtherLabel,
  type LeadFailureReasonDraft,
} from "../../model/lead-failure-reasons";
import {
  emptyTrustedContact,
  prospectDuplicateQuestion,
  prospectMatchLabel,
} from "../../model/lead-wizard-helpers";
import type { TrustedContactDraft, Tx } from "../../model/lead-wizard-types";
import { LeadClientFormDialog } from "../lead-client-form-dialog";
import { LeadConfirmDialog } from "../lead-confirm-dialog";
import { PortalCredentialsDialog, type PortalCredentials } from "../lead-portal-access";
import { StaffTrustedPersonDialog, type StaffTrustedPersonTarget } from "../lead-staff-trusted-person-dialog";
import { Field } from "./wizard-form-controls";

export type WizardSecondaryDialogsProps = {
  leadId: string | null;
  lead: LeadDetail | null;
  lang: Lang;
  tx: Tx;
  busy: string | null;
  clientForm: { open: boolean; step: ClientFormStepId; version: number };
  onCloseClientForm: () => void;
  deleteServiceLine: ServiceLine | null;
  onCancelDeleteServiceLine: () => void;
  onConfirmDeleteServiceLine: (lineId: string) => void;
  deleteDocument: DocumentItem | null;
  deleteReason: string;
  deleteError: string;
  onCloseDeleteDocument: () => void;
  onDeleteReasonChange: (value: string) => void;
  onSubmitDeleteDocument: () => void;
  issuedPortalAccess: (PortalCredentials & { language: string }) | null;
  onCloseIssuedPortalAccess: () => void;
  staffPersonTarget: (StaffTrustedPersonTarget & { fromContact?: TrustedContactDraft }) | null;
  onCloseStaffPersonTarget: () => void;
  onStaffPersonAsContact: (contact: TrustedContactDraft) => void;
  onStaffPersonSaved: (replaced?: TrustedContactDraft) => void;
  trustedContactRemoval: TrustedContactDraft | null;
  onConfirmTrustedContactRemoval: (contact: TrustedContactDraft) => void;
  onCancelTrustedContactRemoval: () => void;
  gwgDataRemoval: TrustedContactDraft | null;
  onConfirmGwgDataRemoval: (contact: TrustedContactDraft) => void;
  onCancelGwgDataRemoval: () => void;
  signedTermsAsk: { text: string; resolve: (yes: boolean) => void } | null;
  onResolveSignedTermsAsk: (accepted: boolean) => void;
  notQualifiedReason: LeadFailureReasonDraft | null;
  notQualifiedError: string;
  onCloseNotQualified: () => void;
  onChangeNotQualifiedChoice: (choice: LeadFailureReasonDraft["choice"]) => void;
  onChangeNotQualifiedText: (text: string) => void;
  onConfirmNotQualified: () => void;
  archiveConfirmOpen: boolean;
  onArchiveConfirmOpenChange: (open: boolean) => void;
  onConfirmArchive: () => void;
  prospectCandidates: ProspectDuplicateCandidate[] | null;
  prospectResolutionBusy: boolean;
  onCancelProspectCandidates: () => void;
  onAttachProspectCandidate: (candidateId: string) => void;
  onForceCreateProspect: () => void;
};

export function WizardSecondaryDialogs({
  leadId,
  lead,
  lang,
  tx,
  busy,
  clientForm,
  onCloseClientForm,
  deleteServiceLine,
  onCancelDeleteServiceLine,
  onConfirmDeleteServiceLine,
  deleteDocument,
  deleteReason,
  deleteError,
  onCloseDeleteDocument,
  onDeleteReasonChange,
  onSubmitDeleteDocument,
  issuedPortalAccess,
  onCloseIssuedPortalAccess,
  staffPersonTarget,
  onCloseStaffPersonTarget,
  onStaffPersonAsContact,
  onStaffPersonSaved,
  trustedContactRemoval,
  onConfirmTrustedContactRemoval,
  onCancelTrustedContactRemoval,
  gwgDataRemoval,
  onConfirmGwgDataRemoval,
  onCancelGwgDataRemoval,
  signedTermsAsk,
  onResolveSignedTermsAsk,
  notQualifiedReason,
  notQualifiedError,
  onCloseNotQualified,
  onChangeNotQualifiedChoice,
  onChangeNotQualifiedText,
  onConfirmNotQualified,
  archiveConfirmOpen,
  onArchiveConfirmOpenChange,
  onConfirmArchive,
  prospectCandidates,
  prospectResolutionBusy,
  onCancelProspectCandidates,
  onAttachProspectCandidate,
  onForceCreateProspect,
}: WizardSecondaryDialogsProps) {
  return (
    <>
      {leadId && clientForm.open ? (
        <LeadClientFormDialog
          leadId={leadId}
          open={clientForm.open}
          step={clientForm.step}
          version={clientForm.version}
          tx={tx}
          onClose={onCloseClientForm}
        />
      ) : null}

      <Dialog
        open={Boolean(deleteServiceLine)}
        allowImplicitDismissal
        onOpenChange={(nextOpen) => {
          if (!nextOpen) onCancelDeleteServiceLine();
        }}
      >
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{tx("Удалить позицию заказа?", "Auftragsposition entfernen?")}</DialogTitle>
            <DialogDescription>
              {tx(
                "Позиция будет удалена, а итоговая сумма заказа пересчитается.",
                "Die Position wird entfernt und die Auftragssumme neu berechnet.",
              )}
            </DialogDescription>
          </DialogHeader>
          <div className="min-w-0 rounded-lg border border-border bg-muted/35 px-3 py-2 text-sm font-medium text-foreground">
            <span className="block truncate" title={deleteServiceLine?.description || undefined}>
              {deleteServiceLine?.description}
            </span>
          </div>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={onCancelDeleteServiceLine}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              onClick={() => {
                if (deleteServiceLine) onConfirmDeleteServiceLine(deleteServiceLine.id);
              }}
            >
              <Trash2 aria-hidden="true" className="size-3.5" />
              {tx("Удалить", "Entfernen")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog
        open={Boolean(deleteDocument)}
        allowImplicitDismissal
        onOpenChange={(nextOpen) => {
          if (!nextOpen) onCloseDeleteDocument();
        }}
      >
        <DialogContent className="min-w-0 overflow-hidden sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{tx("Удалить файл?", "Datei löschen?")}</DialogTitle>
            <DialogDescription className="min-w-0 break-all [overflow-wrap:anywhere]">
              {deleteDocument?.original_filename || deleteDocument?.auto_name}
            </DialogDescription>
          </DialogHeader>
          <form
            className="min-w-0 space-y-4"
            onSubmit={(event) => {
              event.preventDefault();
              onSubmitDeleteDocument();
            }}
          >
            <Field
              required
              label={tx("Причина удаления", "Löschgrund")}
              error={deleteError || undefined}
              errorId="lead-wizard-delete-reason-error"
            >
              <textarea
                className={cn(textareaClass, "min-h-20", deleteError && "border-destructive")}
                value={deleteReason}
                aria-invalid={Boolean(deleteError)}
                aria-describedby={deleteError ? "lead-wizard-delete-reason-error" : undefined}
                onChange={(event) => onDeleteReasonChange(event.target.value)}
              />
            </Field>
            <DialogFooter>
              <Button type="button" variant="outline" disabled={busy?.startsWith("delete-")} onClick={onCloseDeleteDocument}>
                {tx("Отмена", "Abbrechen")}
              </Button>
              <Button type="submit" variant="destructive" disabled={busy?.startsWith("delete-")}>
                {busy?.startsWith("delete-") ? <LoaderCircle className="size-3.5 animate-spin" /> : <Trash2 className="size-3.5" />}
                {tx("Удалить файл", "Datei löschen")}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <PortalCredentialsDialog
        credentials={issuedPortalAccess}
        created
        lang={lang}
        defaultLanguage={issuedPortalAccess?.language}
        onClose={onCloseIssuedPortalAccess}
      />

      {staffPersonTarget && leadId ? (
        <StaffTrustedPersonDialog
          leadId={leadId}
          target={staffPersonTarget}
          lang={lang}
          tx={tx}
          onClose={onCloseStaffPersonTarget}
          onAsContact={staffPersonTarget.kind === "add" && !staffPersonTarget.fromContact ? (person) => {
            onStaffPersonAsContact({
              ...emptyTrustedContact(),
              name: person.name,
              phone: person.phone,
              birthDate: person.birthDate,
            });
          } : undefined}
          onSaved={() => onStaffPersonSaved(staffPersonTarget.fromContact)}
        />
      ) : null}

      <LeadConfirmDialog
        open={Boolean(trustedContactRemoval)}
        testId="lead-contact-remove-dialog"
        title={tx(
          `Удалить «${trustedContactRemoval?.name ?? ""}» из обращения?`,
          `„${trustedContactRemoval?.name ?? ""}“ aus der Anfrage entfernen?`,
        )}
        description={tx(
          "Доступ этого контакта к заявке будет отозван.",
          "Der Zugang dieses Kontakts zur Anfrage wird widerrufen.",
        )}
        confirmLabel={tx("Удалить", "Entfernen")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        destructive
        busy={Boolean(trustedContactRemoval && busy === `remove-contact-${trustedContactRemoval.id}`)}
        onConfirm={() => {
          if (trustedContactRemoval) onConfirmTrustedContactRemoval(trustedContactRemoval);
        }}
        onCancel={onCancelTrustedContactRemoval}
      />

      <LeadConfirmDialog
        open={Boolean(gwgDataRemoval)}
        testId="lead-gwg-data-remove-dialog"
        title={tx(
          `Убрать данные GwG у контакта «${gwgDataRemoval?.name ?? ""}»?`,
          `GwG-Angaben von „${gwgDataRemoval?.name ?? ""}“ entfernen?`,
        )}
        description={tx(
          "Сам контакт и документы останутся.",
          "Der Kontakt und die Dokumente bleiben erhalten.",
        )}
        confirmLabel={tx("Убрать данные GwG", "GwG-Angaben entfernen")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        destructive
        busy={Boolean(gwgDataRemoval && busy === `remove-gwg-data-${gwgDataRemoval.id}`)}
        onConfirm={() => {
          if (gwgDataRemoval) onConfirmGwgDataRemoval(gwgDataRemoval);
        }}
        onCancel={onCancelGwgDataRemoval}
      />

      <LeadConfirmDialog
        open={Boolean(signedTermsAsk)}
        testId="lead-signed-terms-change-dialog"
        title={tx("Изменить подписанные условия заказа?", "Unterschriebene Auftragsbedingungen ändern?")}
        description={signedTermsAsk?.text}
        confirmLabel={tx("Изменить, подпись сбросится", "Ändern, Unterschrift entfällt")}
        cancelLabel={tx("Отмена", "Abbrechen")}
        destructive
        onConfirm={() => onResolveSignedTermsAsk(true)}
        onCancel={() => onResolveSignedTermsAsk(false)}
      />

      <Dialog
        open={notQualifiedReason !== null}
        onOpenChange={(nextOpen) => {
          if (!nextOpen && busy !== "not_qualified") onCloseNotQualified();
        }}
      >
        <DialogContent className="sm:max-w-md" data-testid="lead-not-qualified-dialog">
          <DialogHeader>
            <DialogTitle>{tx("Обращение не подходит?", "Lead nicht geeignet?")}</DialogTitle>
          </DialogHeader>
          {notQualifiedReason ? (
            <div className="space-y-3">
              <Field label={tx("Причина", "Grund")} required htmlFor="lead-not-qualified-reason">
                <NativeComboboxSelect
                  id="lead-not-qualified-reason"
                  value={notQualifiedReason.choice}
                  className={selectClass}
                  disabled={busy === "not_qualified"}
                  onChange={(event) => onChangeNotQualifiedChoice(event.target.value as LeadFailureReasonDraft["choice"])}
                >
                  <option value="">{tx("Выберите причину", "Grund auswählen")}</option>
                  {LEAD_FAILURE_REASONS.map((reason) => (
                    <option key={reason.code} value={reason.code}>{tx(reason.ru, reason.de)}</option>
                  ))}
                  <option value={LEAD_FAILURE_REASON_OTHER}>{leadFailureReasonOtherLabel(tx)}</option>
                </NativeComboboxSelect>
              </Field>
              {notQualifiedReason.choice === LEAD_FAILURE_REASON_OTHER ? (
                <Field label={tx("Опишите причину", "Grund beschreiben")} required htmlFor="lead-not-qualified-reason-text">
                  <textarea
                    id="lead-not-qualified-reason-text"
                    className={cn(textareaClass, "min-h-20")}
                    maxLength={LEAD_FAILURE_REASON_MAX_LENGTH}
                    disabled={busy === "not_qualified"}
                    value={notQualifiedReason.text}
                    onChange={(event) => onChangeNotQualifiedText(event.target.value)}
                  />
                </Field>
              ) : null}
              {notQualifiedError ? (
                <p role="alert" className="text-xs leading-4 text-destructive">{notQualifiedError}</p>
              ) : null}
            </div>
          ) : null}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={busy === "not_qualified"}
              onClick={onCloseNotQualified}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={busy === "not_qualified"}
              onClick={onConfirmNotQualified}
            >
              {busy === "not_qualified" ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
              {tx("Не подходит", "Nicht geeignet")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={archiveConfirmOpen} onOpenChange={onArchiveConfirmOpenChange}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{tx("Переместить обращение в архив?", "Lead archivieren?")}</DialogTitle>
            {leadFailureReasonLabel(lead?.failed_outcome?.reason, tx) ? (
              <DialogDescription data-testid="lead-archive-reason">
                {`${tx("Причина", "Grund")}: ${leadFailureReasonLabel(lead?.failed_outcome?.reason, tx)}`}
              </DialogDescription>
            ) : null}
          </DialogHeader>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={busy === "archive"}
              onClick={() => onArchiveConfirmOpenChange(false)}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              variant="destructive"
              disabled={busy === "archive"}
              onClick={onConfirmArchive}
            >
              {busy === "archive" ? <LoaderCircle className="size-3.5 animate-spin" /> : <Archive className="size-3.5" />}
              {tx("Архивировать", "Archivieren")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog
        open={prospectCandidates != null}
        onOpenChange={(nextOpen) => {
          if (!nextOpen && !prospectResolutionBusy) onCancelProspectCandidates();
        }}
      >
        <DialogContent className="sm:max-w-2xl">
          <DialogHeader>
            <DialogTitle>
              {tx("Найден существующий пациент", "Vorhandener Patient gefunden")}
            </DialogTitle>
            <DialogDescription>
              {prospectDuplicateQuestion(prospectCandidates, tx)}
            </DialogDescription>
          </DialogHeader>
          <div className="space-y-2">
            {(prospectCandidates ?? []).map((candidate) => (
              <div
                key={candidate.id}
                className="flex items-center justify-between gap-3 rounded-lg border border-border p-3"
              >
                <div className="min-w-0">
                  <div className="truncate text-sm font-medium">
                    {candidate.first_name} {candidate.last_name}
                  </div>
                  <div className="truncate text-xs text-muted-foreground">
                    {candidate.patient_id}
                    {candidate.birth_date ? ` · ${formatAppDate(candidate.birth_date) || candidate.birth_date}` : ""}
                    {candidate.email ? ` · ${candidate.email}` : ""}
                  </div>
                  <div className="text-xs text-muted-foreground" data-testid="lead-prospect-candidate-match">
                    {tx("Совпадает", "Übereinstimmung")}: {prospectMatchLabel(candidate.matched_on, tx)}
                  </div>
                </div>
                {candidate.matched_on?.includes("name_birth_date") !== false && candidate.accessible !== false ? (
                  <Button
                    type="button"
                    size="sm"
                    disabled={prospectResolutionBusy}
                    onClick={() => onAttachProspectCandidate(candidate.id)}
                  >
                    {tx("Привязать", "Verknüpfen")}
                  </Button>
                ) : null}
              </div>
            ))}
          </div>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={prospectResolutionBusy}
              onClick={onCancelProspectCandidates}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              disabled={prospectResolutionBusy}
              onClick={onForceCreateProspect}
            >
              {prospectResolutionBusy
                ? <LoaderCircle className="size-3.5 animate-spin" />
                : <Plus className="size-3.5" />}
              {tx("Создать нового пациента", "Neuen Patienten anlegen")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
