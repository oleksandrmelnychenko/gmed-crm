import { LoaderCircle } from "lucide-react";

import { Input } from "@/components/ui/input";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { documentDateState } from "@/pages/documents/model/document-date-reading";
import type { DocumentItem } from "@/pages/documents/model/types";

export function DocumentDateInput({
  id,
  value,
  document,
  lang,
  className,
  onChange,
}: {
  id?: string;
  value: string;
  document: DocumentItem | null;
  lang: Lang;
  className?: string;
  onChange: (value: string) => void;
}) {
  const state = documentDateState(value, document);
  return (
    <div className="space-y-1">
      <Input
        id={id}
        type="date"
        value={value}
        data-testid="document-date-input"
        data-date-state={state}
        className={cn(
          className,
          state === "missing" && "!border-amber-500 !bg-amber-50 ring-1 ring-amber-500/40",
        )}
        onChange={(event) => onChange(event.target.value)}
      />
      <p role="status" className={cn("flex items-center gap-1.5 text-xs", state === "known" && "hidden")}>
        {state === "reading" ? (
          <span className="flex items-center gap-1.5 text-muted-foreground">
            <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
            {lang === "de" ? "Datum wird gelesen …" : "Дата считывается…"}
          </span>
        ) : null}
        {state === "missing" ? (
          <span className="text-amber-700">
            {lang === "de" ? "Datum nicht erkannt" : "Дата не распознана"}
          </span>
        ) : null}
      </p>
    </div>
  );
}
