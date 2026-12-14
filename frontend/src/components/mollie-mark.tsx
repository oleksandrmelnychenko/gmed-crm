import { cn } from "@/lib/utils";

export function MollieMark({ className }: { className?: string }) {
  return (
    <span
      className={cn(
        "inline-flex h-5 items-center rounded-md bg-black px-1.5 align-middle font-sans text-[11px] font-bold lowercase leading-none tracking-tight text-white dark:bg-white dark:text-black",
        className,
      )}
      title="Mollie"
      data-testid="mollie-mark"
    >
      mollie
    </span>
  );
}

export function PaymentMethodWithMark({ method, label }: { method: string; label: string }) {
  if (method !== "mollie") return <>{label}</>;
  return (
    <span className="inline-flex items-center gap-1.5">
      {label}
      <MollieMark />
    </span>
  );
}
