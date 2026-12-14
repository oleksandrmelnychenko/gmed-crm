import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import type { ClinicalDocumentImportCandidate } from "@/pages/patients/data/clinical-document-import";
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
}: {
  candidate: ClinicalDocumentImportCandidate;
  candidateSelected: boolean;
  snapshotReadOnly: boolean;
  selectionBlocked: boolean;
  tx: Bilingual;
  onFocus: () => void;
  onPatch: (patch: Partial<ClinicalDocumentImportCandidate>) => void;
}) {
  return (
    <div
      data-clinical-import-candidate-editor
      className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4"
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
          <div key={field} className="space-y-1">
            <label
              htmlFor={inputId}
              className="block min-h-4 text-[10px] font-semibold text-muted-foreground"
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
                className="h-10 min-w-0 flex-1 bg-field disabled:text-foreground disabled:opacity-100"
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
      <label className="space-y-1 sm:col-span-2 xl:col-span-2">
        <span className="text-[10px] font-semibold text-muted-foreground">{tx("Лаборатория", "Labor")}</span>
        <Input
          value={typeof candidate.normalized.laboratory_name === "string" ? candidate.normalized.laboratory_name : ""}
          disabled={snapshotReadOnly || !candidate.selected}
          className="h-10 bg-field disabled:text-foreground disabled:opacity-100"
          maxLength={160}
          placeholder={tx("Например: SYNLAB Berlin", "Zum Beispiel: SYNLAB Berlin")}
          onFocus={onFocus}
          onChange={(event) => {
            const nextNormalized = { ...candidate.normalized, laboratory_name: event.target.value };
            onPatch({ normalized: nextNormalized });
          }}
        />
      </label>
      <label className="space-y-1 sm:col-span-1">
        <span className="text-[10px] font-semibold text-muted-foreground">{tx("Дата", "Datum")}</span>
        <Input
          type="date"
          value={typeof candidate.normalized.measured_on === "string" ? candidate.normalized.measured_on : ""}
          disabled={snapshotReadOnly || !candidate.selected}
          className="h-10 bg-field !text-foreground !opacity-100 [&_.MuiPickersInputBase-sectionContent]:!text-foreground [&_.MuiPickersInputBase-sectionsContainer]:!text-foreground [&_.MuiPickersSectionList-section]:!text-foreground"
          onChange={(event) => {
            const nextNormalized = { ...candidate.normalized, measured_on: event.target.value };
            onPatch({ normalized: nextNormalized });
          }}
        />
      </label>
      <label className="space-y-1 sm:col-span-1 xl:col-span-2">
        <span className="text-[10px] font-semibold text-muted-foreground">{tx("Группа", "Laborgruppe")}</span>
        <Input
          value={typeof candidate.normalized.panel === "string" ? candidate.normalized.panel : ""}
          disabled={snapshotReadOnly || !candidate.selected}
          className="h-10 bg-field disabled:text-foreground disabled:opacity-100"
          onChange={(event) => {
            const nextNormalized = { ...candidate.normalized, panel: event.target.value };
            onPatch({ normalized: nextNormalized });
          }}
        />
      </label>
      <label className="space-y-1">
        <span className="text-[10px] font-semibold text-muted-foreground">{tx("Статус", "Status")}</span>
        <NativeComboboxSelect
          value={typeof candidate.normalized.abnormal_flag === "string" ? candidate.normalized.abnormal_flag : "unknown"}
          disabled={snapshotReadOnly || !candidate.selected}
          className="h-10 w-full rounded-md border border-input bg-field px-3 text-sm disabled:text-foreground disabled:opacity-100"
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
      <label className="space-y-1 sm:col-span-2 xl:col-span-4">
        <span className="text-[10px] font-semibold text-muted-foreground">
          {tx("Примечание и дерево референсов", "Hinweis und Referenzstruktur")}
        </span>
        <textarea
          value={typeof candidate.normalized.interpretation_note === "string" ? candidate.normalized.interpretation_note : ""}
          disabled={snapshotReadOnly || !candidate.selected}
          maxLength={4000}
          className="min-h-20 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base leading-5 text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-default disabled:text-foreground disabled:opacity-100"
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
    </div>
  );
}
