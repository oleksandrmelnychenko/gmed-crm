import { useEffect, useRef, useState, type ComponentProps } from "react";

import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";

import { dateEntryRefusalText } from "../model/date-entry";

type GuardedDateInputProps = Omit<ComponentProps<typeof Input>, "type" | "onPickerValidation"> & {
  onRefusedChange: (refused: boolean) => void;
};

export function GuardedDateInput({ onRefusedChange, ...inputProps }: GuardedDateInputProps) {
  const { lang } = useLang();
  const [refusal, setRefusal] = useState<string | null>(null);
  const reportRef = useRef(onRefusedChange);

  useEffect(() => {
    reportRef.current = onRefusedChange;
  }, [onRefusedChange]);

  useEffect(() => {
    reportRef.current(refusal !== null);
  }, [refusal]);

  useEffect(() => () => reportRef.current(false), []);

  const formValue = inputProps.value;
  useEffect(() => {
    setRefusal(null);
  }, [formValue]);

  const text = dateEntryRefusalText(refusal, lang, {
    min: typeof inputProps.min === "string" ? inputProps.min : null,
    max: typeof inputProps.max === "string" ? inputProps.max : null,
  });
  return (
    <>
      <Input {...inputProps} type="date" onPickerValidation={setRefusal} />
      {text ? (
        <span role="alert" className="text-xs text-rose-700" data-testid="date-entry-refused">
          {text}
        </span>
      ) : null}
    </>
  );
}
