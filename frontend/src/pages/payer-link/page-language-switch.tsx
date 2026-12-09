import { cn } from "@/lib/utils";

export type PageLanguageOption<L extends string> = { value: L; label: string; name: string };

/** DE · EN · UA · RU in the header of a page opened from a link (payer page, pay page). */
export function PageLanguageSwitch<L extends string>({
  lang,
  label,
  options,
  onChange,
  testId,
}: {
  lang: L;
  label: string;
  options: readonly PageLanguageOption<L>[];
  onChange: (lang: L) => void;
  testId: string;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="inline-flex shrink-0 rounded-lg border border-border bg-card p-0.5" data-testid={testId}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          aria-checked={lang === option.value}
          title={option.name}
          lang={option.value}
          className={cn(
            "min-h-11 min-w-11 rounded-md px-2.5 py-1 text-xs font-medium transition-colors lg:min-h-8 lg:min-w-9 lg:px-2 pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:px-2.5",
            lang === option.value ? "bg-[var(--brand)] text-white" : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
          )}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}
