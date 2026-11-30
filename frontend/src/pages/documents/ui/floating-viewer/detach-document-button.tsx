import { PictureInPicture2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useOptionalAuthUser } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { openDetachedDocument, type DetachedDocumentRef } from "./detached-document-store";

/**
 * «Открепить окно»: the document moves to the movable window over the whole
 * screen; `onDetached` closes the preview it came from.
 */
export function DetachDocumentButton({
  documentId,
  title,
  list,
  onDetached,
  variant = "outline",
  className,
  disabled,
}: {
  documentId: string;
  title: string;
  list?: readonly DetachedDocumentRef[] | null;
  onDetached?: () => void;
  variant?: "outline" | "ghost";
  className?: string;
  disabled?: boolean;
}) {
  const { lang } = useLang();
  const user = useOptionalAuthUser();
  // The window lives in the staff app only; patient and lead cabinets have none.
  if (user?.role === "patient") return null;
  const label = lang === "de" ? "Fenster lösen" : "Открепить окно";
  return (
    <Button
      type="button"
      variant={variant}
      size="icon-sm"
      title={label}
      aria-label={label}
      className={cn("shrink-0", className)}
      disabled={disabled}
      data-testid="document-preview-detach"
      onClick={() => {
        openDetachedDocument({ documentId, title, list });
        onDetached?.();
      }}
    >
      <PictureInPicture2 aria-hidden="true" className="size-3.5" />
    </Button>
  );
}
