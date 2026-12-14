import * as React from "react";

import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { moneyInputMessage, moneyInputProblem } from "@/lib/money";
import { cn } from "@/lib/utils";

type MoneyInputProps = Omit<React.ComponentProps<typeof Input>, "type" | "inputMode" | "min" | "step" | "value"> & {
  value: string;
  allowZero?: boolean;
  allowNegative?: boolean;
  hideMessage?: boolean;
  messageClassName?: string;
};

export function MoneyInput({
  value,
  allowZero = false,
  allowNegative = false,
  hideMessage = false,
  messageClassName,
  className,
  ref,
  "aria-invalid": ariaInvalid,
  ...props
}: MoneyInputProps) {
  const { lang } = useLang();
  const problem = moneyInputProblem(value, { allowZero, allowNegative });
  const message = problem ? moneyInputMessage(problem, lang) : "";
  const inputRef = React.useRef<HTMLInputElement | null>(null);

  React.useEffect(() => {
    inputRef.current?.setCustomValidity(message);
  }, [message]);

  const setRef = (element: HTMLInputElement | null) => {
    inputRef.current = element;
    if (typeof ref === "function") ref(element);
    else if (ref) (ref as React.RefObject<HTMLInputElement | null>).current = element;
  };

  return (
    <>
      <Input
        {...props}
        ref={setRef}
        type="text"
        inputMode="decimal"
        autoComplete="off"
        value={value}
        aria-invalid={problem ? true : ariaInvalid}
        className={cn("tabular-nums", className)}
      />
      {problem && !hideMessage ? (
        <span role="alert" data-testid="money-input-error" className={cn("block text-xs font-normal text-rose-700 dark:text-rose-400", messageClassName)}>
          {message}
        </span>
      ) : null}
    </>
  );
}
