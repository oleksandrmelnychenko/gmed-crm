import { createContext, type ComponentProps, type ReactNode } from "react";
import { Check } from "lucide-react";

import { Section as WorkspaceSection, checkboxClass, tokens } from "@/components/ui-shell";
import { cn } from "@/lib/utils";

import { WIZARD_DOCUMENT_SECTION_CLASS } from "../../model/lead-wizard-types";
import { Step1PortalFieldNote, useStep1PortalField } from "../lead-wizard-portal-intake";

export function Section({ className, ...props }: ComponentProps<typeof WorkspaceSection>) {
  return <WorkspaceSection {...props} className={cn(WIZARD_DOCUMENT_SECTION_CLASS, className)} />;
}

export function Field({
  label,
  children,
  className,
  keepMarkerInline: keepMarkerInlineProp,
  error,
  errorId,
  required: requiredProp,
  portalField,
  htmlFor,
  note,
}: {
  label: ReactNode;
  children: ReactNode;
  note?: ReactNode;
  keepMarkerInline?: boolean;
  className?: string;
  error?: string;
  errorId?: string;
  required?: boolean;
  portalField?: string;
  htmlFor?: string;
}) {
  const keepMarkerInline = keepMarkerInlineProp ?? false;
  const required = requiredProp ?? false;
  const { patientFills, marker } = useStep1PortalField(errorId, portalField);
  const singleLine = keepMarkerInline && Boolean(marker);
  const caption = (
    <>
      {label}
      {required && (!patientFills || Boolean(error)) ? <span aria-hidden="true" className="ml-0.5 text-destructive">*</span> : null}
    </>
  );
  const content = (
    <>
      <span className={singleLine ? "contents" : "flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1"}>
        {htmlFor ? (
          <label htmlFor={htmlFor} data-wizard-field-label className={cn(tokens.text.label, "block font-mono", singleLine && "wizard-provenance-label tracking-tight")}>{caption}</label>
        ) : (
          <span data-wizard-field-label className={cn(tokens.text.label, "block font-mono")}>{caption}</span>
        )}
        <span className={cn("ml-auto flex min-w-0 flex-wrap items-center justify-end gap-x-2 gap-y-1", singleLine && "wizard-provenance-note")}>
          {note}
          <Step1PortalFieldNote errorId={errorId} portalField={portalField} compact={singleLine} />
        </span>
      </span>
      {singleLine ? <div className="wizard-provenance-control min-w-0">{children}</div> : children}
      {error ? (
        <span id={errorId} role="alert" className="block text-xs leading-4 text-destructive">
          {error}
        </span>
      ) : null}
    </>
  );
  return htmlFor ? (
    <div data-wizard-field className={cn("min-w-0", singleLine ? "@container" : "space-y-1", className)}>
      {singleLine ? <div className="wizard-provenance-layout">{content}</div> : content}
    </div>
  ) : (
    <label data-wizard-field className={cn("min-w-0 space-y-1", className)}>{content}</label>
  );
}

export function StateMark({ done, label }: { done: boolean; label: string }) {
  return (
    <span className={cn("inline-flex items-center gap-1 text-xs", done ? "text-emerald-700" : "text-muted-foreground")}>
      {done ? <Check className="size-3.5" /> : <span className="size-3.5 rounded-full border border-current" />}
      {label}
    </span>
  );
}

export function ToggleRow({
  id,
  checked,
  label,
  onChange,
  disabled,
  withDivider: withDividerProp,
}: {
  id?: string;
  checked: boolean;
  label: string;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  withDivider?: boolean;
}) {
  const withDivider = withDividerProp ?? true;
  return (
    <label className={cn(
      "flex min-h-10 items-center gap-2 py-2",
      disabled ? "cursor-not-allowed" : "cursor-pointer",
      withDivider && "border-b border-border/70 last:border-b-0",
    )}>
      <input id={id} type="checkbox" aria-label={label} checked={checked} disabled={disabled} onChange={(event) => onChange(event.target.checked)} className={checkboxClass} />
      <span className="min-w-0">
        <span className="block text-sm text-foreground">{label}</span>
      </span>
    </label>
  );
}

export type WizardSignatureJump = (error: unknown) => { label: string; onClick: () => void } | null;
export const WizardSignatureJumpContext = createContext<WizardSignatureJump | null>(null);
