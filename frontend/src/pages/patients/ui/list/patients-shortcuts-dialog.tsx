import { Keyboard } from "lucide-react";
import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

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
  if (!open) return null;

  return (
    <Dialog open={open} onOpenChange={(nextOpen) => { if (!nextOpen) onClose(); }}>
      <DialogContent className="w-full max-w-md p-4">
        <DialogHeader>
          <DialogTitle className="text-sm font-semibold">
            <SectionHeading icon={Keyboard}>{t.patients_shortcuts_title}</SectionHeading>
          </DialogTitle>
        </DialogHeader>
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
        <DialogFooter>
          <Button type="button" variant="outline" size="sm" onClick={onClose}>
            {closeLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
