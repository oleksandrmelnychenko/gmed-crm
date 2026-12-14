import { useState } from "react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { selectClass } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";

import {
  markDocumentSigned,
  type DocumentComplianceKind,
} from "../data/document-api";
import { signatureGateErrorText } from "../data/document-signature-api";
import { runWithErrorHandling } from "../model/async-runner";
import { signatureNeedsProof } from "../model/signature-proof";
import type { DocumentItem } from "../model/types";
import { PaperSignatureConfirmButton } from "./paper-signature-confirm";

type Bilingual = (ru: string, de: string) => string;

const KINDS: readonly DocumentComplianceKind[] = [
  "dsgvo",
  "confidentiality_release",
  "identity",
  "framework_contract",
  "enhanced_due_diligence",
  "cost_coverage_declaration",
  "other",
];

function kindLabel(kind: DocumentComplianceKind, tx: Bilingual): string {
  switch (kind) {
    case "dsgvo":
      return tx("Согласие на обработку ПДн (DSGVO)", "Datenverarbeitung (DSGVO)");
    case "confidentiality_release":
      return tx("Освобождение от врачебной тайны", "Schweigepflichtentbindung");
    case "identity":
      return tx("Подтверждение личности", "Identitätsnachweis");
    case "framework_contract":
      return tx("Рамочный договор", "Rahmenvertrag");
    case "enhanced_due_diligence":
      return tx("Усиленная AML-проверка", "Verstärkte AML-Sorgfaltsprüfung");
    case "cost_coverage_declaration":
      return tx("Заявление о принятии расходов (Kostenübernahmeerklärung)", "Kostenübernahmeerklärung");
    case "other":
      return tx("Другое", "Sonstiges");
  }
}

const KIND_BY_DOCUMENT_CODE: Record<string, DocumentComplianceKind> = {
  privacy_consents: "dsgvo",
  consent_data_release: "dsgvo",
  consent_data_release_child: "dsgvo",
  consent_data_release_single: "dsgvo",
  dsgvo: "dsgvo",
  confidentiality_release: "confidentiality_release",
  schweigepflicht_release: "confidentiality_release",
  framework_contract: "framework_contract",
  enhanced_due_diligence: "enhanced_due_diligence",
  cost_coverage_declaration: "cost_coverage_declaration",
  passport_scan: "identity",
  identity_document: "identity",
  id_card: "identity",
};

export function defaultComplianceKind(
  document?: Partial<Pick<DocumentItem, "compliance_kind" | "generated_template_id" | "art">> | null,
): DocumentComplianceKind {
  const candidates = [document?.compliance_kind, document?.generated_template_id, document?.art];
  for (const candidate of candidates) {
    const code = candidate?.trim().toLowerCase();
    if (!code) continue;
    if ((KINDS as readonly string[]).includes(code) && code !== "other") {
      return code as DocumentComplianceKind;
    }
    const kind = KIND_BY_DOCUMENT_CODE[code];
    if (kind) return kind;
  }
  return "dsgvo";
}

export function MarkComplianceSignedControl({
  documentId,
  patientId,
  document,
  onDone,
}: {
  documentId: string;
  patientId: string | null;
  document?: Pick<DocumentItem, "generated_template_id" | "signed_at" | "auto_name" | "original_filename">
    & Partial<Pick<DocumentItem, "art" | "compliance_kind">>;
  onDone?: () => void;
}) {
  const { lang } = useLang();
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);

  const [kind, setKind] = useState<DocumentComplianceKind>(() => defaultComplianceKind(document));
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [error, setError] = useState("");
  const needsProof = Boolean(document && signatureNeedsProof(document, kind));

  async function submit() {
    setBusy(true);
    setError("");
    await runWithErrorHandling(
      async () => {
        await markDocumentSigned(documentId, kind);
        setDone(true);
        onDone?.();
      },
      (nextError) => {
        setError(
          signatureGateErrorText(nextError, tx)
            ?? (nextError instanceof Error
              ? nextError.message
              : tx("Не удалось отметить", "Konnte nicht erfassen")),
        );
      },
      () => {
        setBusy(false);
      },
    );
  }

  return (
    <div className="rounded-xl border border-border/60 bg-muted/20 p-4">
      <h4 className="text-sm font-semibold text-foreground">
        {tx("Подписанный документ (комплаенс)", "Unterzeichnetes Dokument (Compliance)")}
      </h4>
      <div className="mt-3 flex flex-wrap items-center gap-2">
        <NativeComboboxSelect
          value={kind}
          className={selectClass}
          onChange={(event) => setKind(event.target.value as DocumentComplianceKind)}
        >
          {KINDS.map((option) => (
            <option key={option} value={option}>
              {kindLabel(option, tx)}
            </option>
          ))}
        </NativeComboboxSelect>
        {needsProof && !done ? (
          <PaperSignatureConfirmButton
            documentId={documentId}
            title={document?.original_filename || document?.auto_name || ""}
            lang={lang === "de" ? "de" : "ru"}
            size="sm"
            onDone={() => {
              setDone(true);
              onDone?.();
            }}
          />
        ) : (
          <Button type="button" onClick={submit} disabled={busy || done}>
            {done
              ? tx("Отмечено ✓", "Erfasst ✓")
              : tx("Отметить подписанным", "Als unterzeichnet markieren")}
          </Button>
        )}
      </div>
      {!patientId ? (
        <p className="mt-2 text-xs text-amber-600">
          {tx(
            "Документ не привязан к пациенту — флаг комплаенса не будет установлен.",
            "Nicht mit Patient verknüpft — kein Compliance-Flag wird gesetzt.",
          )}
        </p>
      ) : null}
      {error ? <p className="mt-2 text-xs text-rose-600">{error}</p> : null}
    </div>
  );
}
