import { ArrowRight, Check, Clock3, LockKeyhole } from "lucide-react";

import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { useAuth } from "@/lib/auth";
import { useSignatureSummary } from "@/pages/documents/data/use-signature-summary";
import { signatureStatusText } from "@/pages/documents/ui/signature-status";

import type { Tx } from "../../model/lead-payer";

export type ReleaseSignatureItem = {
  key: "client" | "payer" | "agency";
  label: string;
  state: "done" | "demo" | "pending" | "blocked";
  /** Jumps to the place where this signature is recorded. */
  onOpen?: () => void;
};

const STATE_TONE: Record<ReleaseSignatureItem["state"], StatusChipTone> = {
  done: "success",
  demo: "info",
  pending: "warning",
  blocked: "neutral",
};

/**
 * Step 5: the signing order as one line of status chips. An open signature
 * leads to its document row in step 4; nothing is signed or sent here.
 */
export function WizardReleaseSignatures({
  items,
  packageDocumentId,
  disabled,
  tx,
  onOpenPackage,
}: {
  items: readonly ReleaseSignatureItem[];
  /** The document the e-signature package is sent from: its request status is one more chip. */
  packageDocumentId?: string;
  disabled: boolean;
  tx: Tx;
  onOpenPackage?: () => void;
}) {
  const { user } = useAuth();
  const summary = useSignatureSummary(
    user && ["ceo", "patient_manager"].includes(user.role) ? user.id : undefined,
    packageDocumentId,
  );
  const request = summary && summary.document_id === packageDocumentId ? summary : undefined;
  const lang = tx("ru", "de");
  return (
    <div
      className="flex flex-wrap items-center gap-2"
      data-testid="lead-release-signatures"
      aria-label={tx("Порядок подписания", "Reihenfolge der Unterschriften")}
    >
      {items.map((item, index) => {
        const chip = (
          <StatusChip
            tone={STATE_TONE[item.state]}
            className="whitespace-normal"
            data-signature-step={item.key}
            data-step-state={item.state}
          >
            {item.state === "done" || item.state === "demo" ? <Check aria-hidden="true" />
              : item.state === "blocked" ? <LockKeyhole aria-hidden="true" /> : <Clock3 aria-hidden="true" />}
            {item.label}
          </StatusChip>
        );
        return (
          <span key={item.key} className="inline-flex items-center gap-2">
            {index > 0 ? <ArrowRight aria-hidden="true" className="size-3.5 text-muted-foreground" /> : null}
            {item.onOpen && item.state !== "done" && item.state !== "demo" ? (
              <button
                type="button"
                className="rounded-full underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-60"
                disabled={disabled}
                onClick={item.onOpen}
              >
                {chip}
              </button>
            ) : chip}
          </span>
        );
      })}
      {request ? (
        <button
          type="button"
          className="rounded-full focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-60"
          disabled={disabled || !onOpenPackage}
          onClick={onOpenPackage}
          data-testid="lead-release-package-status"
        >
          <StatusChip
            tone={request.status === "completed" ? "success" : ["declined", "error", "needs_review"].includes(request.status) ? "error" : "warning"}
            className="whitespace-normal"
          >
            {tx("Электронный пакет", "Elektronisches Paket")}: {request.test_mode ? "DEMO · " : ""}{signatureStatusText(request.status, lang)}
          </StatusChip>
        </button>
      ) : null}
    </div>
  );
}
