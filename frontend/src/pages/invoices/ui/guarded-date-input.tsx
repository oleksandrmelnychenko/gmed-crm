import { useEffect, useRef, useState, type ChangeEvent, type ComponentProps } from "react";

import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";

import { dateEntryRefusalText } from "../model/date-entry";

type GuardedDateInputProps = Omit<ComponentProps<typeof Input>, "type" | "onPickerValidation"> & {
  onRefusedChange: (refused: boolean) => void;
};

export function GuardedDateInput({
  onRefusedChange,
  onChange,
  ...inputProps
}: GuardedDateInputProps) {
  const { lang } = useLang();
  const formValue = inputProps.value;
  const [refusalState, setRefusalState] = useState<{
    forValue: GuardedDateInputProps["value"];
    reason: string | null;
  }>({ forValue: formValue, reason: null });
  const reportRef = useRef(onRefusedChange);
  const lastReportedRef = useRef(false);

  useEffect(() => {
    reportRef.current = onRefusedChange;
  }, [onRefusedChange]);

  useEffect(
    () => () => {
      if (lastReportedRef.current) {
        lastReportedRef.current = false;
        reportRef.current(false);
      }
    },
    [formValue],
  );

  function reportRefused(nextRefused: boolean) {
    if (lastReportedRef.current !== nextRefused) {
      lastReportedRef.current = nextRefused;
      reportRef.current(nextRefused);
    }
  }

  function handlePickerValidation(nextReason: string | null) {
    setRefusalState({ forValue: formValue, reason: nextReason });
    reportRefused(nextReason !== null);
  }

  function handleChange(event: ChangeEvent<HTMLInputElement>) {
    setRefusalState({ forValue: event.target.value, reason: null });
    reportRefused(false);
    onChange?.(event);
  }

  const refusal = refusalState.forValue === formValue ? refusalState.reason : null;
  const text = dateEntryRefusalText(refusal, lang, {
    min: typeof inputProps.min === "string" ? inputProps.min : null,
    max: typeof inputProps.max === "string" ? inputProps.max : null,
  });
  return (
    <>
      <Input
        {...inputProps}
        type="date"
        onChange={handleChange}
        onPickerValidation={handlePickerValidation}
      />
      {text ? (
        <span role="alert" className="text-xs text-rose-700" data-testid="date-entry-refused">
          {text}
        </span>
      ) : null}
    </>
  );
}
