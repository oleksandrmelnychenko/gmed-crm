import { FileText } from "lucide-react";

import { StatusChip } from "@/components/ui/status-chip";
import type { Lang } from "@/lib/i18n";
import type { DocumentItem } from "@/pages/documents/model/types";

import type { LeadRepresentative } from "../../data/lead-portal-intake-api";
import type { RepresentativeUploadKind } from "../../data/lead-risk-api";
import type { Tx } from "../../model/lead-wizard-types";
import { representativeFileOrigin } from "../lead-representative-uploads";
import { WizardDocumentRows } from "./wizard-document-rows";

export interface RepresentativeFileRowsOptions {
  person: LeadRepresentative;
  kind: RepresentativeUploadKind;
  documents: readonly DocumentItem[];
  lang: Lang;
  busy: string | null;
  disabled: boolean;
  tx: Tx;
  onOpen: (document: DocumentItem) => void;
  onDownload: (document: DocumentItem) => void;
  onDelete: (document: DocumentItem) => void;
  onChanged: () => void;
}

export function renderRepresentativeFileRows({
  person,
  kind,
  documents,
  lang,
  busy,
  disabled,
  tx,
  onOpen,
  onDownload,
  onDelete,
  onChanged,
}: RepresentativeFileRowsOptions) {
  const uploads = kind === "authority" ? person.authority_documents : person.identity_documents;
  const byId = new Map(uploads.map((item) => [item.id, item]));
  const files = documents.filter((item) => byId.has(item.id) && !item.file_deleted_at);
  const fromRecord = uploads.filter(
    (item) => (item.from_patient_record || item.from_earlier_request) && !files.some((file) => file.id === item.id),
  );
  if (files.length === 0 && fromRecord.length === 0) return null;
  return (
    <>
      {fromRecord.map((item) => (
        <div
          key={item.id}
          className="flex flex-wrap items-center gap-2 rounded-lg border border-border/60 bg-card px-3 py-2 text-sm"
          data-testid={item.from_earlier_request ? "representative-file-from-earlier-request" : "representative-file-from-patient-record"}
        >
          <FileText aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
          <span className="min-w-0 break-all">{item.file_name || tx("Документ", "Dokument")}</span>
          <StatusChip tone="success">
            {item.from_earlier_request
              ? tx("Из прежней заявки", "Aus der früheren Anfrage")
              : tx("Из карточки пациента", "Aus der Patientenakte")}
          </StatusChip>
        </div>
      ))}
      {files.length > 0 ? (
        <WizardDocumentRows
          documents={files}
          emptyLabel=""
          lang={lang}
          busy={busy}
          disabled={disabled}
          tx={tx}
          onOpen={onOpen}
          onDownload={onDownload}
          onDelete={onDelete}
          onChanged={onChanged}
          documentNote={(document) => {
            const upload = byId.get(document.id);
            return upload ? <StatusChip tone="neutral">{representativeFileOrigin(upload, tx)}</StatusChip> : null;
          }}
        />
      ) : null}
    </>
  );
}
