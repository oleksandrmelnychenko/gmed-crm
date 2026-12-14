import { useId } from "react";
import { Keyboard } from "lucide-react";
import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";

type PatientsShortcutsDialogProps = {
  open: boolean;
  closeLabel: string;
  t: Record<string, string> & { uiText?: Record<string, string> };
  onClose: () => void;
};

export function PatientsShortcutsDialog({
  open,
  closeLabel,
  t,
  onClose,
}: PatientsShortcutsDialogProps) {
  const titleId = useId();
  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-foreground/30">
      <button
        type="button"
        aria-label={closeLabel}
        className="absolute inset-0 cursor-default"
        onClick={onClose}
      />
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="w-full max-w-md rounded-lg border border-border bg-card p-4 shadow-xl"
      >
        <h2 id={titleId} className="mb-3 text-sm font-semibold">
          <SectionHeading icon={Keyboard}>{t.patients_shortcuts_title}</SectionHeading>
        </h2>
        <ul className="space-y-1.5 text-xs">
          <li>
            <kbd className="rounded border border-border px-1.5 py-0.5">/</kbd>{" "}
            {t.patients_shortcuts_focus_search}
          </li>
          <li>
            <kbd className="rounded border border-border px-1.5 py-0.5">
              {t.uiText?.keyboard_key_up ?? ""}
            </kbd>{" "}
            /{" "}
            <kbd className="rounded border border-border px-1.5 py-0.5">
              {t.uiText?.keyboard_key_down ?? ""}
            </kbd>{" "}
            {t.patients_shortcuts_navigate_rows}
          </li>
          <li>
            <kbd className="rounded border border-border px-1.5 py-0.5">
              {t.uiText?.keyboard_key_enter ?? ""}
            </kbd>{" "}
            {t.patients_shortcuts_open_split_pane}
          </li>
          <li>
            <kbd className="rounded border border-border px-1.5 py-0.5">
              {t.uiText?.keyboard_key_shift ?? ""}
            </kbd>{" "}
            + {t.patients_shortcuts_multi_sort}
          </li>
          <li>
            <kbd className="rounded border border-border px-1.5 py-0.5">
              {t.uiText?.keyboard_key_esc ?? ""}
            </kbd>{" "}
            {t.patients_shortcuts_close_pane}
          </li>
        </ul>
        <div className="mt-3 flex justify-end">
          <Button type="button" variant="outline" size="sm" onClick={onClose}>
            {closeLabel}
          </Button>
        </div>
      </div>
    </div>
  );
}
