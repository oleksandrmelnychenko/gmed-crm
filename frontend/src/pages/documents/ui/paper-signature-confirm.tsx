import { useEffect, useState } from "react";
import { FileCheck2, CheckCheck } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { ApiRequestError, isLocalizedApiError } from "@/lib/api";
import { cn } from "@/lib/utils";
import { fetchSignatureState, recordPaperSignature, signatureErrorText } from "../data/document-signature-api";
import { runWithErrorHandling } from "../model/async-runner";
import { PaperSignatureSection } from "./paper-signature-section";

type Props = {
  documentId: string;
  title: string;
  lang: "de" | "ru";
  disabled?: boolean;
  label?: string;
  size?: "xs" | "sm";
  errorText?: (error: unknown) => string | null;
  onDone?: (result: { documentId: string; replacedDocumentId: string; signedAt: string }) => void;
  errorAction?: (error: unknown) => { label: string; onClick: () => void } | null;
  consentChoiceForm?: boolean;
};

export function ConsentChoiceChangedNote({ documentId, lang, className }: { documentId: string; lang: "de" | "ru"; className?: string }) {
  const [changed, setChanged] = useState(false);
  useEffect(() => {
    let cancelled = false;
    void fetchSignatureState(documentId)
      .then((state) => { if (!cancelled) setChanged(state.ineligible_reason === "consent_choice_changed"); })
      .catch(() => undefined);
    return () => { cancelled = true; };
  }, [documentId]);
  if (!changed) return null;
  return (
    <p className={cn("text-xs leading-5 text-amber-800 dark:text-amber-300", className)} data-testid="consent-choice-changed-note">
      {signatureErrorText("consent_choice_changed", (ru, de) => (lang === "de" ? de : ru))}
    </p>
  );
}

export function PaperSignatureConfirmButton(props: Props) {
  const {
    documentId,
    title,
    lang,
    label,
    errorText,
    onDone,
    errorAction,
  } = props;
  const disabled = props.disabled ?? false;
  const size = props.size ?? "xs";
  const consentChoiceForm = props.consentChoiceForm ?? false;
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [errorJump, setErrorJump] = useState<{ label: string; onClick: () => void } | null>(null);

  const describe = (reason: unknown) => {
    const specific = errorText?.(reason);
    if (specific) return specific;
    if (isLocalizedApiError(reason)) return reason.message;
    const code = reason instanceof ApiRequestError
      ? (reason.body?.error as string | undefined) ?? reason.code
      : undefined;
    return signatureErrorText(code, tx);
  };

  return (
    <>
      <Button
        type="button"
        variant="default"
        size={size}
        disabled={disabled}
        data-paper-signature-confirm={documentId}
        onClick={() => {
          setError(null);
          setErrorJump(null);
          setOpen(true);
        }}
      >
        <FileCheck2 aria-hidden="true" className="size-3.5" />
        {label ?? tx("Подтвердить подпись", "Unterschrift bestätigen")}
      </Button>
      {open ? (
        <Dialog open onOpenChange={setOpen}>
          <AdminDialogScaffold
            icon={CheckCheck}
            title={tx("Подтверждение подписи", "Unterschrift bestätigen")}
            description={title}
            maxWidthClassName="sm:max-w-2xl"
          >
            {error ? (
              <div role="alert" className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs leading-5 text-destructive">
                <span className="min-w-0 flex-1">{error}</span>
                {errorJump ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="xs"
                    data-testid="paper-signature-error-jump"
                    onClick={() => {
                      const jump = errorJump;
                      setOpen(false);
                      jump.onClick();
                    }}
                  >
                    {errorJump.label}
                  </Button>
                ) : null}
              </div>
            ) : null}
            {consentChoiceForm ? <ConsentChoiceChangedNote documentId={documentId} lang={lang} /> : null}
            <PaperSignatureSection
              lang={lang}
              onSubmit={async (scan, signedOn) => {
                setError(null);
                let ok = false;
                await runWithErrorHandling(
                  async () => {
                    const stored = await recordPaperSignature(documentId, scan, signedOn);
                    setOpen(false);
                    onDone?.({
                      documentId: stored.document_id,
                      replacedDocumentId: stored.replaced_document_id,
                      signedAt: stored.signed_at,
                    });
                    ok = true;
                  },
                  (reason) => {
                    setError(describe(reason));
                    setErrorJump(errorAction?.(reason) ?? null);
                  },
                );
                return ok;
              }}
            />
          </AdminDialogScaffold>
        </Dialog>
      ) : null}
    </>
  );
}
