import { cn } from "@/lib/utils";

export type PageLanguageOption<L extends string> = { value: L; label: string; name: string };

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
            "min-h-8 min-w-9 rounded-md px-2 py-1 text-xs font-medium transition-colors sm:min-h-7",
            lang === option.value
              ? "bg-muted font-semibold text-foreground ring-1 ring-inset ring-border"
              : "text-muted-foreground hover:bg-muted/60 hover:text-foreground",
          )}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}
