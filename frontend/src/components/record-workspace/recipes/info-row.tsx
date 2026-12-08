import { type ReactNode } from "react";

import { Pencil } from "lucide-react";

import { useReadOnly } from "@/components/read-only-scope";
import { formatUiText, useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { tokens } from "../primitives/design-tokens";

export function InfoRow({
  label,
  value,
  onEdit,
  editLabel,
  className,
}: {
  label: ReactNode;
  value: ReactNode;
  onEdit?: () => void;
  editLabel?: string;
  className?: string;
}) {
  const { t } = useLang();
  const readOnly = useReadOnly();
  const resolvedEditLabel =
    editLabel ??
    (typeof label === "string"
      ? formatUiText(t.uiText.common_edit_label, { label })
      : t.common_edit);

  const canEdit = Boolean(onEdit && !readOnly);

  return (
    <div
      className={cn(
        "group relative flex flex-col gap-1",
        canEdit && "pr-11 sm:pr-8 pointer-coarse:pr-12",
        className,
      )}
    >
      <span className={tokens.text.label}>{label}</span>
      <span className={tokens.text.body}>{value}</span>
      {canEdit ? (
        <button
          type="button"
          onClick={onEdit}
          aria-label={resolvedEditLabel}
          className="absolute top-0 right-0 inline-flex size-10 items-center justify-center rounded-md text-muted-foreground/70 opacity-0 transition group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [@media(hover:none)]:opacity-100 pointer-coarse:opacity-100 hover:bg-muted hover:text-foreground sm:size-7 pointer-coarse:size-11 motion-reduce:transition-none"
        >
          <Pencil aria-hidden="true" className={tokens.control.iconButton} />
        </button>
      ) : null}
    </div>
  );
}
