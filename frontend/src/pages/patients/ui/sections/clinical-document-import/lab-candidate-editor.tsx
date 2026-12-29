import { useState } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { ClinicalDocumentImportCandidate } from "@/pages/patients/data/clinical-document-import";
import type { LabFillField } from "../../../data/lab-field-fill";
import { LabCategorySelect } from "../../lab-category-select";
import {
  labCandidateDisplay,
  localizedLabNumber,
  type Bilingual,
} from "./constants-and-helpers";

export function LabCandidateEditor({
  candidate,
  candidateSelected,
  snapshotReadOnly,
  selectionBlocked,
  tx,
  onFocus,
  onPatch,
  fillCounts,
  onFill,
}: {
  candidate: ClinicalDocumentImportCandidate;
  candidateSelected: boolean;
  snapshotReadOnly: boolean;
  selectionBlocked: boolean;
  tx: Bilingual;
  onFocus: () => void;
  onPatch: (patch: Partial<ClinicalDocumentImportCandidate>) => void;
  fillCounts: Record<LabFillField, number>;
  onFill: (field: LabFillField) => void;
}) {
  const [noteOpen, setNoteOpen] = useState(false);
  const noteShown = noteOpen || Boolean(String(candidate.normalized.interpretation_note ?? "").trim());
  const fillButton = (field: LabFillField) =>
    !snapshotReadOnly && candidate.selected && fillCounts[field] > 0 ? (
      <Button
        type="button"
        size="sm"
        variant="outline"
        className="h-7 w-full text-xs"
        data-testid={`lab-fill-${field}`}
        onClick={() => onFill(field)}
      >
        {tx("Применить ко всем", "Für alle übernehmen")} ({fillCounts[field]})
      </Button>
    ) : null;
  return (
    <div
      data-clinical-import-candidate-editor
      className="grid gap-x-2 gap-y-1.5 sm:grid-cols-2 lg:grid-cols-4"
      onClick={(event) => event.stopPropagation()}
    >
      {([
        ["analyte_name", tx("Показатель", "Parameter")],
        ["result_text", tx("Значение", "Wert")],
        ["unit", tx("Единица", "Einheit")],
        ["reference_text", tx("Референс", "Referenz")],
      ] as const).map(([field, label]) => {
        const inputId = `clinical-import-${candidate.id}-${field}`;
        return (
          <div key={field} className="space-y-0.5">
            <label
              htmlFor={inputId}
              className="block text-[10px] font-semibold text-muted-foreground"
            >
              {label}
            </label>
            <div className="flex items-center gap-2">
              {field === "analyte_name" ? (
                <input
                  type="checkbox"
                  className="size-4 shrink-0 rounded border-border accent-orange-500"
                  checked={candidateSelected}
                  disabled={snapshotReadOnly || selectionBlocked}
                  onChange={(event) =>
                    onPatch({ selected: event.target.checked })
                  }
                  aria-label={tx("Импортировать запись", "Eintrag importieren")}
                />
              ) : null}
              <Input
                id={inputId}
                value={typeof candidate.normalized[field] === "string" ? candidate.normalized[field] as string : ""}
                disabled={snapshotReadOnly || !candidate.selected}
                className="h-8 min-w-0 flex-1 bg-field disabled:text-foreground disabled:opacity-100"
                onFocus={onFocus}
                onChange={(event) => {
                  const nextNormalized = { ...candidate.normalized, [field]: event.target.value };
                  if (field === "result_text") {
                    nextNormalized.numeric_result = localizedLabNumber(event.target.value.replace(/^(?:<=|>=|<|>|=)\s*/, ""));
                    nextNormalized.comparator = event.target.value.match(/^(<=|>=|<|>|=)/)?.[1] ?? null;
                  }
                  if (field === "reference_text") {
                    nextNormalized.reference_low = null;
                    nextNormalized.reference_high = null;
                    nextNormalized.abnormal_flag = "unknown";
                  }
                  onPatch({
                    normalized: nextNormalized,
                    value: labCandidateDisplay(nextNormalized),
                  });
                }}
              />
            </div>
          </div>
        );
      })}
      <div className="space-y-1">
        <label className="block space-y-0.5">
          <span className="text-[10px] font-semibold text-muted-foreground">{tx("Лаборатория", "Labor")}</span>
          <Input
            value={typeof candidate.normalized.laboratory_name === "string" ? candidate.normalized.laboratory_name : ""}
            disabled={snapshotReadOnly || !candidate.selected}
            className="h-8 bg-field disabled:text-foreground disabled:opacity-100"
            maxLength={160}
            placeholder={tx("Например: SYNLAB Berlin", "Zum Beispiel: SYNLAB Berlin")}
            onFocus={onFocus}
            onChange={(event) => {
              const nextNormalized = { ...candidate.normalized, laboratory_name: event.target.value };
              onPatch({ normalized: nextNormalized });
            }}
          />
        </label>
        {fillButton("laboratory_name")}
      </div>
      <div className="space-y-1">
        <label className="block space-y-0.5">
          <span className="text-[10px] font-semibold text-muted-foreground">{tx("Дата", "Datum")}</span>
          <Input
            type="date"
            value={typeof candidate.normalized.measured_on === "string" ? candidate.normalized.measured_on : ""}
            disabled={snapshotReadOnly || !candidate.selected}
            className="h-8 bg-field !text-foreground !opacity-100 [&_[data-slot=picker-sections]]:!text-foreground [&_[data-slot=picker-segment]]:!text-foreground"
            onChange={(event) => {
              const nextNormalized = { ...candidate.normalized, measured_on: event.target.value };
              onPatch({ normalized: nextNormalized });
            }}
          />
        </label>
        {fillButton("measured_on")}
      </div>
      <label className="block space-y-0.5">
        <span className="text-[10px] font-semibold text-muted-foreground">{tx("Категория", "Kategorie")}</span>
        <LabCategorySelect
          analyteName={typeof candidate.normalized.analyte_name === "string" ? candidate.normalized.analyte_name : ""}
          unit={typeof candidate.normalized.unit === "string" ? candidate.normalized.unit : null}
          panel={typeof candidate.normalized.panel === "string" ? candidate.normalized.panel : null}
          disabled={snapshotReadOnly || !candidate.selected}
          className="!h-8 !min-h-8"
        />
      </label>
      <label className="block space-y-0.5">
        <span className="text-[10px] font-semibold text-muted-foreground">{tx("Статус", "Status")}</span>
        <NativeComboboxSelect
          value={typeof candidate.normalized.abnormal_flag === "string" ? candidate.normalized.abnormal_flag : "unknown"}
          disabled={snapshotReadOnly || !candidate.selected}
          className="!h-8 !min-h-8 w-full rounded-md border border-input bg-field px-3 text-sm disabled:text-foreground disabled:opacity-100"
          onChange={(event) => {
            const nextNormalized = { ...candidate.normalized, abnormal_flag: event.target.value };
            onPatch({ normalized: nextNormalized });
          }}
        >
          <option value="unknown">{tx("Не определён", "Unbekannt")}</option>
          <option value="normal">{tx("Норма", "Normal")}</option>
          <option value="low">{tx("Ниже", "Niedrig")}</option>
          <option value="high">{tx("Выше", "Hoch")}</option>
          <option value="abnormal">{tx("Отклонение", "Auffällig")}</option>
        </NativeComboboxSelect>
      </label>
      {noteShown ? (
        <label className="block space-y-0.5 sm:col-span-2 lg:col-span-4">
          <span className="text-[10px] font-semibold text-muted-foreground">
            {tx("Примечание и дерево референсов", "Hinweis und Referenzstruktur")}
          </span>
          <textarea
            value={typeof candidate.normalized.interpretation_note === "string" ? candidate.normalized.interpretation_note : ""}
            disabled={snapshotReadOnly || !candidate.selected}
            rows={2}
            maxLength={4000}
            className="min-h-9 w-full resize-y rounded-md border border-input bg-field px-2.5 py-1.5 text-base lg:text-sm pointer-coarse:text-base leading-5 text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default disabled:text-foreground disabled:opacity-100"
            placeholder={tx(
              "Пороговые значения, группы риска и пояснения лаборатории",
              "Grenzwerte, Risikogruppen und Laborhinweise",
            )}
            onFocus={onFocus}
            onChange={(event) => {
              const nextNormalized = { ...candidate.normalized, interpretation_note: event.target.value };
              onPatch({ normalized: nextNormalized });
            }}
          />
        </label>
      ) : !snapshotReadOnly && candidate.selected ? (
        <button
          type="button"
          className="w-fit text-xs font-medium text-muted-foreground hover:text-foreground sm:col-span-2 lg:col-span-4"
          onClick={() => setNoteOpen(true)}
        >
          + {tx("Примечание", "Hinweis")}
        </button>
      ) : null}
    </div>
  );
}
