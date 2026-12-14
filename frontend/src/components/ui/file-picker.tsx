import { Upload } from "lucide-react";
import * as React from "react";

import { readOnlyDisables, useReadOnly, type ReadOnlyExemptProps } from "@/components/read-only-scope";
import { buttonVariants } from "@/components/ui/button";
import { formatUiText, useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

export type FilePickerTexts = {
  choose: string;
  chooseMultiple: string;
  none: string;
  count: string;
};

export function filePickerSummary(files: readonly File[], texts: FilePickerTexts): string {
  if (files.length === 0) return texts.none;
  if (files.length === 1) return files[0].name;
  return formatUiText(texts.count, { count: files.length });
}

function asFileList(selected: readonly File[] | File | null | undefined): File[] | undefined {
  if (selected === undefined) return undefined;
  if (selected === null) return [];
  if (selected instanceof File) return [selected];
  return [...selected];
}

export type FilePickerProps = Omit<
  React.InputHTMLAttributes<HTMLInputElement>,
  "type" | "value" | "defaultValue" | "children" | "className"
> &
  ReadOnlyExemptProps & {
    ref?: React.Ref<HTMLInputElement>;
    selected?: readonly File[] | File | null;
    showSelection?: boolean;
    buttonLabel?: string;
    emptyLabel?: string;
    className?: string;
    buttonClassName?: string;
  };

export function FilePicker({
  ref,
  id,
  selected,
  showSelection = true,
  buttonLabel,
  emptyLabel,
  className,
  buttonClassName,
  multiple,
  disabled,
  onChange,
  ...props
}: FilePickerProps) {
  const { t } = useLang();
  const generatedId = React.useId();
  const inputId = id ?? `file-picker-${generatedId}`;
  const readOnly = useReadOnly();
  const isDisabled =
    Boolean(disabled) ||
    readOnlyDisables(readOnly, { "data-readonly": props["data-readonly"], type: "file" });
  const [chosen, setChosen] = React.useState<File[]>([]);
  const shown = asFileList(selected) ?? chosen;
  const texts: FilePickerTexts = {
    choose: t.file_picker_choose,
    chooseMultiple: t.file_picker_choose_multiple,
    none: emptyLabel ?? t.file_picker_none,
    count: t.file_picker_count,
  };
  const label = buttonLabel ?? (multiple ? texts.chooseMultiple : texts.choose);

  return (
    <div data-slot="file-picker" className={cn("flex min-w-0 flex-wrap items-center gap-2", className)}>
      <input
        {...props}
        ref={ref}
        id={inputId}
        type="file"
        multiple={multiple}
        disabled={isDisabled}
        className="peer sr-only"
        onChange={(event) => {
          setChosen(Array.from(event.currentTarget.files ?? []));
          onChange?.(event);
        }}
      />
      <label
        htmlFor={inputId}
        data-slot="file-picker-button"
        className={cn(
          buttonVariants({ variant: "outline", size: "default" }),
          "max-sm:h-auto max-sm:min-h-11 max-sm:px-3.5 max-sm:py-2 max-sm:whitespace-normal max-sm:text-left",
          "peer-focus-visible:border-ring peer-focus-visible:ring-3 peer-focus-visible:ring-ring/50",
          "peer-disabled:pointer-events-none peer-disabled:cursor-not-allowed peer-disabled:opacity-50",
          buttonClassName,
        )}
      >
        <Upload aria-hidden />
        {label}
      </label>
      {showSelection ? (
        <span
          data-slot="file-picker-selection"
          aria-live="polite"
          className={cn(
            "min-w-0 flex-1 break-words text-sm sm:truncate",
            shown.length ? "text-foreground" : "text-muted-foreground",
          )}
        >
          {filePickerSummary(shown, texts)}
        </span>
      ) : null}
    </div>
  );
}
