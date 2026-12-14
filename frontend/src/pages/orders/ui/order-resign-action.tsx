import { useState } from "react";
import { FilePlus2, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { useAuth } from "@/lib/auth";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { fetchDocuments, generateDocument } from "@/pages/documents/data/document-api";
import { regenerateOutdatedDocument } from "@/pages/documents/data/regenerate-document-version";
import { isOutdatedCurrentVersion } from "@/pages/documents/model/outdated-document-version";

import { runWithFinally } from "../model/async-task";

const GENERATING_ROLES = new Set(["ceo", "patient_manager"]);

export function OrderResignAction({
  orderId,
  patientId,
  leadId,
  lang,
}: {
  orderId: string;
  patientId: string | null | undefined;
  leadId: string | null | undefined;
  lang: string;
}) {
  const { user } = useAuth();
  const { staffGo } = useStaffNavigate();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const de = lang === "de";
  if (!GENERATING_ROLES.has(user?.role ?? "") || (!patientId && !leadId)) return null;

  async function regenerate() {
    setBusy(true);
    setError(null);
    await runWithFinally(
      async () => {
        try {
          const documents = await fetchDocuments(`/documents?order_id=${encodeURIComponent(orderId)}`);
          const previous = documents.find(
            (doc) =>
              doc.order_id === orderId &&
              doc.generated_template_id === "single_order" &&
              doc.is_latest_version &&
              doc.status !== "archived",
          );
          const created = await generateDocument({
            template_id: "single_order",
            order_id: orderId,
            ...(patientId ? { patient_id: patientId } : { lead_id: leadId }),
            language: "de",
            replace_document_id: previous?.id,
          });
          const outdatedEstimate = patientId
            ? documents.find(
                (doc) =>
                  doc.order_id === orderId &&
                  doc.generated_template_id === "order_cost_estimate" &&
                  isOutdatedCurrentVersion(doc),
              )
            : undefined;
          if (outdatedEstimate) {
            try {
              await regenerateOutdatedDocument(outdatedEstimate.id);
            } catch (cause) {
              const reason = cause instanceof Error ? cause.message : String(cause);
              toast.error(
                de
                  ? `Der Kostenvoranschlag wurde nicht erneuert: ${reason}`
                  : `Смету обновить не удалось: ${reason}`,
              );
            }
          }
          staffGo(
            `/documents?order_id=${encodeURIComponent(orderId)}&document=${encodeURIComponent(created.id)}`,
          );
        } catch (cause) {
          setError(cause instanceof Error ? cause.message : String(cause));
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  return (
    <div className="space-y-1.5" data-testid="order-resign-action">
      <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => void regenerate()}>
        {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <FilePlus2 aria-hidden="true" className="size-3.5" />}
        {de ? "Neue Auftragsversion zur Unterschrift erstellen" : "Создать новую версию заказа на подпись"}
      </Button>
      {error ? (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      ) : null}
    </div>
  );
}
