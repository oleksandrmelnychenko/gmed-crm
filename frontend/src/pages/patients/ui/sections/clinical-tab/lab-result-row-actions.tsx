import { CheckCircle2, Pencil, Trash2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import { formatAppDateTime } from "@/lib/app-time-zone";
import type { PatientLabResult } from "../../../model/detail-resource-types";

import type { Bilingual } from "./helpers";

function formatCorrectionTimestamp(value: string) {
  return formatAppDateTime(value) || value;
}

export function isPatientLabMerge(item: Pick<PatientLabResult, "analyte_name" | "correction_note">) {
  const note = item.correction_note?.trim() ?? "";
  const name = item.analyte_name?.trim() ?? "";
  return Boolean(name) && note.endsWith(` → ${name}`) && note.length > name.length + 3;
}

export function PatientLabCorrectionMetadata({
  item,
  tx,
}: {
  item: PatientLabResult;
  tx: Bilingual;
}) {
  if (!item.corrected_at) return null;
  const when = formatCorrectionTimestamp(item.corrected_at);
  const details = [when, item.corrected_by_name, item.correction_note].filter(Boolean).join(" · ");
  return (
    <span
      className="inline-flex shrink-0 items-center gap-1 font-medium text-amber-700"
      title={details}
    >
      <CheckCircle2 className="size-3" aria-hidden="true" />
      {isPatientLabMerge(item)
        ? tx("Объединено", "Zusammengeführt")
        : tx("Исправлено", "Korrigiert")}{" "}
      {when}
    </span>
  );
}

export function PatientLabResultEditAction({
  label,
  onEdit,
}: {
  label: string;
  onEdit: () => void;
}) {
  return (
    <Button
      type="button"
      size="icon-sm"
      variant="ghost"
      className="size-7 rounded-md p-0"
      aria-label={label}
      title={label}
      onClick={onEdit}
    >
      <Pencil className="size-3.5" />
    </Button>
  );
}

export function PatientLabResultDeleteAction({
  label,
  onDelete,
}: {
  label: string;
  onDelete: () => void;
}) {
  return (
    <Button
      type="button"
      size="icon-sm"
      variant="ghost"
      className="size-7 rounded-md p-0 text-destructive hover:text-destructive"
      aria-label={label}
      title={label}
      onClick={onDelete}
    >
      <Trash2 className="size-3.5" />
    </Button>
  );
}
