import { createContext, useContext, type ReactNode } from "react";

import { Button } from "@/components/ui/button";

export type WizardDocumentRowErrorState = {
  documentId: string;
  text: string;
  action?: { label: string; onClick: () => void } | null;
} | null;

const WizardDocumentRowErrorContext = createContext<WizardDocumentRowErrorState>(null);

export function WizardDocumentRowErrorProvider({
  value,
  children,
}: {
  value: WizardDocumentRowErrorState;
  children: ReactNode;
}) {
  return <WizardDocumentRowErrorContext.Provider value={value}>{children}</WizardDocumentRowErrorContext.Provider>;
}

export function WizardDocumentRowError({ documentId }: { documentId: string }) {
  const error = useContext(WizardDocumentRowErrorContext);
  if (!error || error.documentId !== documentId) return null;
  return (
    <div
      role="alert"
      data-document-row-error={documentId}
      className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1.5 rounded-lg border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs leading-5 text-destructive"
    >
      <span className="min-w-0 flex-1" data-document-row-error-text>{error.text}</span>
      {error.action ? (
        <Button type="button" variant="outline" size="xs" data-document-row-error-action onClick={error.action.onClick}>
          {error.action.label}
        </Button>
      ) : null}
    </div>
  );
}
