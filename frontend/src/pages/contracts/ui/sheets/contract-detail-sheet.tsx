import type { SetStateAction } from "react";
import {
  ClipboardCheck,
  ClipboardList,
  FolderOpen,
  Link2,
  ListTodo,
  LoaderCircle,
  NotebookPen,
  ScrollText,
  Trash2,
} from "lucide-react";

import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import { Banner as ShellBanner } from "@/components/record-workspace/recipes";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { inputClass as shellInputClassName, tokens } from "@/components/ui-shell";
import type { User } from "@/lib/auth";
import type { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { DocumentSignatureAction, SIGNING_ROLES } from "@/pages/documents/ui/document-signature-action";

import { contractStatusClassName } from "../../appearance/status-appearance";
import {
  CONTRACT_MANUAL_STATUSES,
  canDeleteContractStatus,
  canTerminateContractStatus,
  contractConditionsText,
  formatDate,
  formatDateTime,
} from "../../model/contracts-model";
import {
  buildSubjectLinks,
  detailCardClassName,
  selectClassName,
  subjectReference,
  textareaClassName,
  type ContractsPageText,
} from "../../model/contracts-page-helpers";
import type {
  ContractItem,
  ContractStatus,
  ContractStatusFormState,
} from "../../model/types";
import {
  ContractSummaryLine,
  EmptyState,
  Field,
  LinkedRecordLinks,
  LoadingState,
} from "../shared/contracts-primitives";
import { ContractTerminationNote } from "../terminate-contract-dialog";

export function ContractDetailSheet({
  open,
  contractDetail,
  contractDetailLoading,
  contractDetailError,
  contractStatusForm,
  contractStatusDirty,
  contractClosed,
  contractStatusBusy,
  contractStatusError,
  contractDeleteBusy,
  canManageContract,
  canDeleteContract,
  canTerminateContract,
  user,
  lang,
  locale,
  t,
  text,
  contractStatusLabel,
  onStatusFormChange,
  onClose,
  onSaveStatus,
  onOpenDeleteConfirm,
  onOpenTerminate,
}: {
  open: boolean;
  contractDetail: ContractItem | null;
  contractDetailLoading: boolean;
  contractDetailError: string | null;
  contractStatusForm: ContractStatusFormState;
  contractStatusDirty: boolean;
  contractClosed: boolean;
  contractStatusBusy: boolean;
  contractStatusError: string | null;
  contractDeleteBusy: boolean;
  canManageContract: boolean;
  canDeleteContract: boolean;
  canTerminateContract: boolean;
  user: User | null;
  lang: "de" | "ru";
  locale: string;
  t: ReturnType<typeof useLang>["t"];
  text: ContractsPageText;
  contractStatusLabel: (status: string) => string;
  onStatusFormChange: (nextValue: SetStateAction<ContractStatusFormState>) => void;
  onClose: () => void;
  onSaveStatus: () => void;
  onOpenDeleteConfirm: () => void;
  onOpenTerminate: (contract: ContractItem) => void;
}) {
  const contractLinks = contractDetail ? [
    ...buildSubjectLinks(contractDetail, user, t),
    ...(contractDetail.patient_id ? [
      { label: text.orders, href: `/orders?patient=${contractDetail.patient_id}`, icon: ClipboardList },
      { label: text.documents, href: `/documents?patient=${contractDetail.patient_id}`, icon: FolderOpen },
    ] : []),
  ] : [];
  const showContractLinks = contractLinks.length > 0
    || Boolean(user && SIGNING_ROLES.includes(user.role) && (contractDetail?.patient_id || contractDetail?.lead_id));

  return (
    <Sheet
      dirty={contractStatusDirty && !contractClosed && canManageContract}
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-3xl">
        <AdminSheetScaffold
          icon={ScrollText}
          title={contractDetail ? `${contractDetail.contract_number} / ${contractDetail.patient_name}` : t.contracts_framework}
          description={text.contractSheetDescription}
        >
          <div className="space-y-4 rounded-xl">
            {contractDetailLoading ? (
              <LoadingState label={t.common_loading} />
            ) : contractDetailError ? (
              <ShellBanner tone="error">{contractDetailError}</ShellBanner>
            ) : !contractDetail ? (
              <EmptyState title={t.common_not_set} description={t.contracts_subtitle} />
            ) : (
              <>
                <section className={detailCardClassName}>
                  <div className="flex items-start justify-between gap-4">
                    <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ClipboardCheck}>{text.basicData}</SectionHeading></h2>
                    <Badge variant="outline" className={cn("rounded-full", contractStatusClassName(contractDetail.status))}>
                      {contractStatusLabel(contractDetail.status)}
                    </Badge>
                  </div>
                  <div className="space-y-5">
                    <div className="grid gap-x-8 gap-y-1 md:grid-cols-2">
                      <ContractSummaryLine
                        label={contractDetail.lead_id && !contractDetail.patient_id ? t.activity_entity_lead : t.contracts_patient}
                        value={subjectReference(contractDetail) || t.common_not_set}
                      />
                      <ContractSummaryLine
                        label={t.patients_created}
                        value={formatDateTime(contractDetail.created_at, locale, t.common_not_set)}
                      />
                      <ContractSummaryLine
                        label={text.updatedAt}
                        value={formatDateTime(contractDetail.updated_at, locale, t.common_not_set)}
                      />
                      <ContractSummaryLine
                        label={t.contracts_valid_from}
                        value={formatDate(contractDetail.valid_from, locale, t.common_not_set)}
                      />
                      <ContractSummaryLine
                        label={t.contracts_signed_at}
                        value={formatDateTime(contractDetail.signed_at, locale, t.common_not_set)}
                      />
                    </div>
                    <ContractTerminationNote contract={contractDetail} lang={lang} />
                    <div className="space-y-2.5">
                      <h2 className={tokens.text.sectionTitle}><SectionHeading icon={NotebookPen}>{t.contracts_notes}</SectionHeading></h2>
                      <pre className="rounded-xl border border-border bg-background/60 p-4 font-mono text-xs leading-relaxed text-muted-foreground whitespace-pre-wrap break-words">
                        {contractConditionsText(contractDetail.conditions) || t.common_not_set}
                      </pre>
                    </div>
                  </div>
                </section>

                {showContractLinks ? (
                  <section className={detailCardClassName}>
                    <h2 className={tokens.text.sectionTitle}><SectionHeading icon={Link2}>{text.linkedData}</SectionHeading></h2>
                    <LinkedRecordLinks records={contractLinks} />
                    <div>
                      <DocumentSignatureAction
                        scope={{
                          patientId: contractDetail.patient_id,
                          leadId: contractDetail.patient_id ? undefined : contractDetail.lead_id,
                        }}
                        title={contractDetail.contract_number}
                      />
                    </div>
                  </section>
                ) : null}

                <section className={detailCardClassName}>
                  <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ListTodo}>{t.contracts_status}</SectionHeading></h2>
                  <div className="space-y-4">
                    {contractStatusError && !contractClosed ? <ShellBanner tone="error">{contractStatusError}</ShellBanner> : null}
                    <div className="grid gap-4 sm:grid-cols-2">
                      <Field label={t.users_status}>
                        <NativeComboboxSelect
                          value={contractStatusForm.status}
                          disabled={contractClosed || !canManageContract}
                          onChange={(event) =>
                            onStatusFormChange((current) => ({
                              ...current,
                              status: event.target.value as ContractStatus,
                            }))
                          }
                          className={selectClassName}
                        >
                          {(contractClosed
                            ? [contractDetail.status as ContractStatus]
                            : CONTRACT_MANUAL_STATUSES
                          ).map((status) => (
                            <option key={status} value={status}>
                              {contractStatusLabel(status)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                      <Field label={t.contracts_signed_at}>
                        <Input
                          type="datetime-local"
                          className={shellInputClassName}
                          disabled={contractClosed || !canManageContract}
                          value={contractStatusForm.signedAt}
                          onChange={(event) =>
                            onStatusFormChange((current) => ({ ...current, signedAt: event.target.value }))
                          }
                        />
                      </Field>
                      <Field label={t.contracts_notes} className="sm:col-span-2">
                        <textarea
                          className={textareaClassName}
                          disabled={contractClosed || !canManageContract}
                          value={contractStatusForm.conditionsText}
                          onChange={(event) =>
                            onStatusFormChange((current) => ({
                              ...current,
                              conditionsText: event.target.value,
                            }))
                          }
                        />
                      </Field>
                    </div>
                    <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                      {canDeleteContract && canDeleteContractStatus(contractDetail) ? (
                        <Button
                          type="button"
                          variant="destructive"
                          data-testid="delete-framework-contract-btn"
                          className="h-9 rounded-lg px-3.5"
                          disabled={contractDeleteBusy || contractStatusBusy}
                          onClick={onOpenDeleteConfirm}
                        >
                          {contractDeleteBusy ? (
                            <LoaderCircle className="size-4 animate-spin" />
                          ) : (
                            <Trash2 className="size-4" />
                          )}
                          {text.deleteContract}
                        </Button>
                      ) : (
                        <span />
                      )}
                      <div className="flex flex-wrap justify-end gap-2">
                        {canTerminateContract && canTerminateContractStatus(contractDetail.status) ? (
                          <Button
                            type="button"
                            variant="outline"
                            className="h-9 rounded-lg px-3.5 text-destructive hover:text-destructive"
                            disabled={contractStatusBusy || contractDeleteBusy}
                            onClick={() => onOpenTerminate(contractDetail)}
                          >
                            {lang === "de" ? "Vertrag kündigen" : "Расторгнуть договор"}
                          </Button>
                        ) : null}
                        <Button
                          type="button"
                          className="h-9 rounded-lg px-3.5"
                          onClick={onSaveStatus}
                          disabled={contractStatusBusy || contractDeleteBusy || contractClosed || !canManageContract || !contractStatusDirty}
                        >
                          {contractStatusBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                          {text.saveContract}
                        </Button>
                      </div>
                    </div>
                  </div>
                </section>
              </>
            )}
          </div>
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}
