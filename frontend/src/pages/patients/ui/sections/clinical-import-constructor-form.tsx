import { useEffect, useRef, useState, type ReactNode } from "react";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Plus, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import type {
  ClinicalDocumentImportCandidate,
  ClinicalDocumentImportTarget,
} from "../../data/clinical-document-import";
import {
  constructorFieldSpecs,
  missingConstructorFields,
  type ConstructorFields,
} from "../../data/clinical-import-constructor";

const controlClass =
  "w-full rounded-lg border border-border bg-field px-3 text-base lg:text-sm pointer-coarse:text-base outline-none focus:border-ring focus:ring-2 focus:ring-ring aria-[invalid=true]:border-destructive";

const DETAIL_FIELDS: Partial<Record<ClinicalDocumentImportTarget, ReadonlySet<string>>> = {
  examination: new Set(["title", "performed_on"]),
  diagnosis: new Set(["certainty", "kind", "icd_code", "diagnosed_on"]),
};

export function ClinicalImportCandidateDetails({
  candidate,
  lang,
  disabled,
  onChange,
}: {
  candidate: ClinicalDocumentImportCandidate;
  lang: string;
  disabled: boolean;
  onChange: (normalized: Record<string, unknown>) => void;
}) {
  const keys = DETAIL_FIELDS[candidate.target];
  if (!keys) return null;
  const de = lang === "de";
  const specs = constructorFieldSpecs[candidate.target].filter((spec) => keys.has(spec.key));
  const value = (key: string) => {
    const raw = candidate.normalized[key];
    if (key === "certainty") return raw === "verdacht" ? "verdacht" : "bestaetigt";
    if (key === "kind") return raw === "main" ? "main" : "secondary";
    return typeof raw === "string" ? raw : "";
  };
  const update = (key: string, next: string) => {
    const patch: Record<string, unknown> = { [key]: next.trim() ? next : null };
    if (key === "certainty") {
      patch.certainty = next;
      patch.assertion = next === "verdacht" ? "suspected" : "confirmed";
    }
    if (key === "kind") patch.kind = next;
    if (key === "icd_code") patch.icd_code = next.trim() ? next.trim().toUpperCase() : null;
    onChange({ ...candidate.normalized, ...patch });
  };
  return (
    <div
      data-clinical-import-candidate-details
      className="mt-2 grid gap-2 sm:grid-cols-2 xl:grid-cols-4"
      onClick={(event) => event.stopPropagation()}
    >
      {specs.map((spec) => (
        <label key={spec.key} className={cn("space-y-1", candidate.target === "examination" && spec.key === "title" && "sm:col-span-2 xl:col-span-3")}>
          <span className="text-[10px] font-semibold text-muted-foreground">
            {spec.label[de ? "de" : "ru"]}
          </span>
          {spec.kind === "select" ? (
            <NativeComboboxSelect
              value={value(spec.key)}
              disabled={disabled}
              className={cn(controlClass, "h-9 disabled:opacity-100")}
              onChange={(event) => update(spec.key, event.target.value)}
            >
              {spec.options?.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label[de ? "de" : "ru"]}
                </option>
              ))}
            </NativeComboboxSelect>
          ) : (
            <Input
              type={spec.kind === "date" ? "date" : "text"}
              value={value(spec.key)}
              disabled={disabled}
              className={cn(controlClass, "h-9")}
              onChange={(event) => update(spec.key, event.target.value)}
            />
          )}
        </label>
      ))}
    </div>
  );
}

export function ClinicalImportConstructorForm({
  target,
  targetLabel,
  fields,
  onFieldsChange,
  lang,
  prescriber,
  onSubmit,
  onCancel,
}: {
  target: ClinicalDocumentImportTarget;
  targetLabel: string;
  fields: ConstructorFields;
  onFieldsChange: (fields: ConstructorFields) => void;
  lang: string;
  /** Provider and doctor of a medication. */
  prescriber?: ReactNode;
  onSubmit: (fields: ConstructorFields) => void;
  onCancel: () => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [showMissing, setShowMissing] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);
  useEffect(() => {
    formRef.current?.scrollIntoView?.({ block: "nearest", behavior: "smooth" });
  }, []);
  const missing = missingConstructorFields(target, fields);
  const missingSet = new Set(missing);
  const specs = constructorFieldSpecs[target];
  const wide = (kind: string) => kind === "textarea";

  function submit() {
    if (missing.length > 0) {
      setShowMissing(true);
      return;
    }
    onSubmit(fields);
  }

  return (
    <form
      ref={formRef}
      data-clinical-import-constructor-form={target}
      className="space-y-4 rounded-xl border border-orange-200 bg-orange-50/30 p-4"
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") onCancel();
      }}
    >
      <div className="flex items-start justify-between gap-3">
        <h5 className="min-w-0 text-sm font-semibold">{tx(`Новый блок: ${targetLabel}`, `Neuer Block: ${targetLabel}`)}</h5>
        <Button type="button" size="icon" variant="ghost" className="size-8 shrink-0" data-inline-cancel onClick={onCancel} aria-label={tx("Отмена", "Abbrechen")}>
          <X className="size-4" />
        </Button>
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        {specs.map((spec, index) => {
          const value = fields[spec.key] ?? "";
          const invalid = showMissing && missingSet.has(spec.key);
          const label = spec.label[de ? "de" : "ru"];
          const placeholder = spec.placeholder?.[de ? "de" : "ru"];
          const update = (next: string) => onFieldsChange({ ...fields, [spec.key]: next });
          return (
            <label key={spec.key} className={cn("space-y-1", wide(spec.kind) && "sm:col-span-2")}>
              <span className="text-xs font-medium">
                {label}
                {spec.required ? <span className="text-destructive"> *</span> : null}
              </span>
              {spec.kind === "textarea" ? (
                <textarea
                  autoFocus={index === 0}
                  value={value}
                  aria-invalid={invalid}
                  placeholder={placeholder}
                  className={cn(controlClass, "min-h-40 max-h-[calc(var(--vvh,100dvh)*0.45)] resize-y py-2 leading-6 [field-sizing:content] sm:min-h-48")}
                  onChange={(event) => update(event.target.value)}
                />
              ) : spec.kind === "select" ? (
                <NativeComboboxSelect value={value} aria-invalid={invalid} className={cn(controlClass, "h-10")} onChange={(event) => update(event.target.value)}>
                  {spec.optional ? <option value="">—</option> : null}
                  {spec.options?.map((option) => (
                    <option key={option.value} value={option.value}>
                      {option.label[de ? "de" : "ru"]}
                    </option>
                  ))}
                </NativeComboboxSelect>
              ) : (
                <Input
                  autoFocus={index === 0}
                  type={spec.kind === "date" ? "date" : "text"}
                  inputMode={spec.kind === "number" ? "decimal" : undefined}
                  value={value}
                  aria-invalid={invalid}
                  placeholder={placeholder}
                  className={cn(controlClass, "h-10")}
                  onChange={(event) => update(event.target.value)}
                />
              )}
            </label>
          );
        })}
        {prescriber ? <div className="sm:col-span-2">{prescriber}</div> : null}
      </div>

      {showMissing && missing.length > 0 ? (
        <p role="alert" className="text-xs text-destructive">
          {target === "vital" && missingSet.has("bp_systolic")
            ? tx("Укажите дату и хотя бы один показатель.", "Datum und mindestens einen Messwert angeben.")
            : tx("Заполните обязательные поля.", "Pflichtfelder ausfüllen.")}
        </p>
      ) : null}

      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" className="h-9" data-inline-cancel onClick={onCancel}>
          {tx("Отмена", "Abbrechen")}
        </Button>
        <Button type="submit" className="h-9 gap-1.5">
          <Plus className="size-4" />
          {tx("Добавить в черновик", "Zum Entwurf hinzufügen")}
        </Button>
      </div>
    </form>
  );
}
