import { textParagraphs } from "@/lib/text-paragraphs";
import { cn } from "@/lib/utils";

/** Free text with its paragraphs (blank lines) and line breaks kept. */
export function ParagraphText({
  text,
  className,
  paragraphClassName,
  id,
  hidden,
  lang,
}: {
  text: string | null | undefined;
  className?: string;
  paragraphClassName?: string;
  id?: string;
  hidden?: boolean;
  lang?: string;
}) {
  const paragraphs = textParagraphs(text);
  if (paragraphs.length === 0) return null;
  return (
    <div id={id} hidden={hidden} lang={lang} className={cn("min-w-0 max-w-full space-y-2", className)}>
      {paragraphs.map((paragraph, index) => (
        <p key={index} className={cn("whitespace-pre-line break-words", paragraphClassName)}>
          {paragraph}
        </p>
      ))}
    </div>
  );
}
