import { lazy, Suspense, useState } from "react";
import { FileUp } from "lucide-react";

import { Button } from "@/components/ui/button";
import { useLang } from "@/lib/i18n";
import type { ConfirmMedicationBmpImportResult } from "@/lib/api/medication-bmp-import";

const LazyMedicationBmpImportSheet = lazy(async () => {
  const mod = await import("../medication-bmp-import-sheet");
  return { default: mod.MedicationBmpImportSheet };
});

export function MedicationBmpImportAction(props: {
  patientId: string;
  disabled?: boolean;
  onImported?: (result: ConfirmMedicationBmpImportResult) => void;
}) {
  const { patientId, onImported } = props;
  const disabled = props.disabled ?? false;
  const { lang } = useLang();
  const [open, setOpen] = useState(false);

  return (
    <>
      <Button
        type="button"
        size="sm"
        variant="outline"
        className="h-8 rounded-lg"
        disabled={disabled}
        onClick={() => setOpen(true)}
      >
        <FileUp className="size-3.5" />
        {lang === "de" ? "BMP-XML importieren" : "Импорт BMP-XML"}
      </Button>

      {open ? (
        <Suspense fallback={null}>
          <LazyMedicationBmpImportSheet
            patientId={patientId}
            open={open}
            onOpenChange={setOpen}
            onImported={onImported}
          />
        </Suspense>
      ) : null}
    </>
  );
}
