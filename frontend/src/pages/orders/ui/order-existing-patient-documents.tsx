import { useEffect } from "react";
import { Eye, FolderArchive, LoaderCircle, CircleAlert } from "lucide-react";
import { StatusChip } from "@/components/ui/status-chip";

import type { Lang } from "@/lib/i18n";
import type { DocumentItem } from "@/pages/documents/model/types";
import {
  DocumentPortalVisibilityBadge,
  documentPortalVisibilityPresentation,
} from "@/pages/documents/ui/document-source-institution-field";
import { useRepeatPatientReview } from "@/pages/leads/model/use-repeat-patient-review";
import { defaultOrderContractId } from "../model/order-document-review";
import { isContractUsable } from "../model/order-intake";
import { OrderExistingContractsTable, OrderPatientDocumentReview } from "./order-patient-document-review";
import { OrderWizardSection } from "./order-wizard-tables";

export function OrderPatientDocumentsPortalSummary({
  documents,
  lang,
}: {
  documents: DocumentItem[];
  lang: Lang;
}) {
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const currentDocs = documents.filter(
    (doc) => doc.is_latest_version !== false && doc.status !== "archived",
  );
  if (currentDocs.length === 0) return null;

  let releasedCount = 0;
  let pendingPortalCount = 0;
  let internalCount = 0;
  for (const doc of currentDocs) {
    const { kind } = documentPortalVisibilityPresentation(doc, lang);
    if (kind === "released") releasedCount += 1;
    else if (kind === "internal_only") internalCount += 1;
    else pendingPortalCount += 1;
  }

  return (
    <OrderWizardSection
      flush
      icon={Eye}
      title={tx("Документы пациента и портал", "Patientendokumente & Portal")}
      accessory={
        <div className="flex flex-wrap items-center gap-1.5 text-[11px] font-medium text-muted-foreground">
          <span>
            {tx("В портале", "Im Portal")}: {releasedCount}
          </span>
          {pendingPortalCount > 0 ? (
            <span>
              · {tx("Не переданы", "Nicht im Portal")}: {pendingPortalCount}
            </span>
          ) : null}
          {internalCount > 0 ? (
            <span>
              · {tx("Только GMED", "Nur intern")}: {internalCount}
            </span>
          ) : null}
        </div>
      }
    >
      <ul
        data-order-documents-portal-list
        className="max-h-56 divide-y divide-border/60 overflow-y-auto"
      >
        {currentDocs.map((doc) => (
          <li
            key={doc.id}
            className="flex items-center justify-between gap-3 px-3 py-2 text-xs"
          >
            <span className="min-w-0 truncate font-medium text-foreground">
              {doc.original_filename || doc.auto_name}
            </span>
            <DocumentPortalVisibilityBadge
              document={doc}
              lang={lang}
              className="shrink-0"
            />
          </li>
        ))}
      </ul>
    </OrderWizardSection>
  );
}

/**
 * What the patient already has on file when a new order is created: the
 * signed consents, the confidentiality release, the identity document with
 * the passport validity, and the framework contracts. Nothing here has to be
 * created again; the order is attached to the selected signed contract.
 */
export function OrderExistingPatientDocuments({ patientId, lang, selectedContractId, onSelectContract, onOpenPatient }: {
  patientId: string;
  lang: Lang;
  /** The contract chosen for the order; `null` until the default is known. */
  selectedContractId: string | null;
  onSelectContract: (id: string | null) => void;
  onOpenPatient: () => void;
}) {
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const review = useRepeatPatientReview(patientId);
  const fallbackId = defaultOrderContractId(review.contracts);
  const chosen = review.contracts.some(contract => contract.id === selectedContractId && isContractUsable(contract))
    ? selectedContractId
    : fallbackId;
  // The order is created with what the table shows as selected.
  useEffect(() => {
    if (chosen !== selectedContractId) onSelectContract(chosen);
  }, [chosen, selectedContractId, onSelectContract]);

  if (!review.readiness) {
    return review.error
      ? <p role="alert" className="text-sm text-destructive">{tx("Не удалось загрузить документы пациента.", "Die Dokumente des Patienten konnten nicht geladen werden.")}</p>
      : <p role="status" className="flex items-center gap-2 text-sm text-muted-foreground"><LoaderCircle className="size-4 animate-spin" />{tx("Загрузка документов пациента…", "Patientendokumente werden geladen…")}</p>;
  }
  return <div data-order-existing-patient-documents className="space-y-4">
    <OrderPatientDocumentReview readiness={review.readiness} documents={review.documents} dateTo={null} lang={lang} busy={review.loading} compact
      onRefresh={() => { void review.refresh().catch(() => undefined); }} onOpenDocuments={onOpenPatient} onSaveExpiry={review.saveExpiry} />
    <OrderPatientDocumentsPortalSummary documents={review.documents} lang={lang} />
    <OrderWizardSection flush icon={FolderArchive} title={tx("Сохранённые договоры пациента", "Gespeicherte Patientenverträge")}>
      <OrderExistingContractsTable contracts={review.contracts} selectedId={chosen} lang={lang} busy={review.loading} onSelect={onSelectContract} />
      {chosen ? null : <div className="border-t border-border/60 px-3 py-2.5"><StatusChip role="status" tone="warning" className="flex items-start"><CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" /><span>
        {tx("Подписанного рамочного договора нет: сначала оформите и подпишите договор.", "Es gibt keinen unterzeichneten Rahmenvertrag: Erstellen und unterzeichnen Sie zuerst einen Vertrag.")}
      </span></StatusChip></div>}
    </OrderWizardSection>
  </div>;
}
