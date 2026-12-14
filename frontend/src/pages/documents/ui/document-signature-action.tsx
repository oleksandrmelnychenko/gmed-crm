import { Suspense, lazy, useContext, useRef, useState, type ReactNode } from "react";
import { FileSearch } from "lucide-react";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { useSignatureSummary } from "../data/use-signature-summary";
import type { DocumentSignatureScope } from "./document-signature-dialog";
import { OutdatedSignatureDocuments, signaturePresentation } from "./signature-status";

const LazyDocumentSignatureDialog = lazy(
  () => import("./document-signature-dialog"),
);

export const SIGNING_ROLES: string[] = ["ceo", "patient_manager"];

type Props = {
  title: string;
  showRequestDetails?: boolean;
  iconOnly?: boolean;
  disabled?: boolean;
  signed?: boolean;
  onDone?: () => void;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  hideTrigger?: boolean;
  prefillSignersFrom?: string;
  headerExtra?: ReactNode;
} & (
  | { documentId: string; scope?: never }
  | { documentId?: never; scope: DocumentSignatureScope }
);

export function DocumentSignatureAction(props: Props) {
  const {
    documentId,
    scope,
    title,
    showRequestDetails,
    iconOnly,
    disabled,
    onDone,
    open: controlledOpen,
    onOpenChange,
    prefillSignersFrom,
    headerExtra,
  } = props;
  const signed = props.signed ?? false;
  const hideTrigger = props.hideTrigger ?? false;

  const { user } = useAuth();
  const { lang } = useLang();
  const [uncontrolledOpen, setUncontrolledOpen] = useState(false);
  const open = controlledOpen ?? uncontrolledOpen;
  const setOpen = (nextOpen: boolean) => {
    setUncontrolledOpen(nextOpen);
    onOpenChange?.(nextOpen);
  };
  const [dirty, setDirty] = useState(false);
  const changed = useRef(false);
  const summary = useSignatureSummary(
    user && SIGNING_ROLES.includes(user.role) ? user.id : undefined,
    documentId,
  );
  const outdated = useContext(OutdatedSignatureDocuments).includes(documentId ?? "");
  const presentation = signaturePresentation(summary, lang, signed, outdated);
  if (!user || !SIGNING_ROLES.includes(user.role)) return null;
  if (!documentId && !scope?.patientId && !scope?.orderId && !scope?.leadId) return null;
  const label = lang === "de" ? "Elektronische Unterschrift" : "Электронная подпись";
  const requestAction = lang === "de" ? "Anfrage öffnen" : "Открыть запрос";
  const TriggerIcon = showRequestDetails ? FileSearch : presentation.Icon;

  function changeOpen(nextOpen: boolean) {
    setOpen(nextOpen);
    if (!nextOpen) {
      setDirty(false);
      if (changed.current) {
        changed.current = false;
        onDone?.();
      }
    }
  }

  function finishSend(testMode: boolean) {
    changed.current = true;
    changeOpen(false);
    const message =
      lang === "de"
        ? "Skribble hat die Signaturanfrage angenommen."
        : "Skribble принял запрос на подпись.";
    toast.success(testMode ? `DEMO · ${message}` : message);
  }

  return (
    <>
      {hideTrigger ? null : (
        <Button
          type="button"
          variant={iconOnly ? "ghost" : "default"}
          size={iconOnly ? "icon-sm" : "sm"}
          title={presentation.label}
          aria-label={`${showRequestDetails ? requestAction : label}: ${title}`}
          disabled={disabled}
          aria-description={summary ? presentation.label : undefined}
          className={
            iconOnly
              ? `${presentation.className ?? ""} min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0`.trim()
              : "min-h-10 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
          }
          data-signature-status={
            outdated
              ? "document-outdated"
              : signed
                ? "document-signed"
                : summary?.status ?? "none"
          }
          data-document-signature-id={documentId}
          onClick={(event) => {
            event.stopPropagation();
            setOpen(true);
          }}
          onKeyDown={(event) => event.stopPropagation()}
        >
          <TriggerIcon aria-hidden="true" className="size-4" />
          {!iconOnly && (showRequestDetails ? requestAction : presentation.label)}
        </Button>
      )}
      {open ? (
        <Suspense fallback={null}>
          <LazyDocumentSignatureDialog
            documentId={documentId}
            scope={scope}
            title={title}
            label={label}
            prefillSignersFrom={prefillSignersFrom}
            headerExtra={headerExtra}
            dirty={dirty}
            onDirtyChange={setDirty}
            onOpenChange={changeOpen}
            onSent={finishSend}
            onDone={() => {
              changed.current = true;
            }}
          />
        </Suspense>
      ) : null}
    </>
  );
}
