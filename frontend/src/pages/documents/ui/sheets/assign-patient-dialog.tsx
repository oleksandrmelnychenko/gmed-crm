import type { FormEvent } from "react";
import { LoaderCircle, UserRoundCheck } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import type { Lang } from "@/lib/i18n";
import { documentSelectClassName as selectClassName } from "../../appearance/document-tones";
import { patientOptionLabel } from "../../model/document-model";
import type {
  DocumentsPageText,
  DocumentsPageTranslations,
} from "../../model/document-page-helpers";
import type { PatientOption } from "../../model/types";
import { Banner, Field } from "../shared/document-page-primitives";

export type AssignPatientDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  assignPatientId: string;
  onAssignPatientIdChange: (value: string) => void;
  assignPatientBusy: boolean;
  assignPatientError: string;
  selectedDocumentCount: number;
  patients: PatientOption[];
  lang: Lang;
  t: DocumentsPageTranslations;
  text: Pick<DocumentsPageText, "selectedDocuments">;
};

export function AssignPatientDialog({
  open,
  onOpenChange,
  onSubmit,
  assignPatientId,
  onAssignPatientIdChange,
  assignPatientBusy,
  assignPatientError,
  selectedDocumentCount,
  patients,
  lang,
  t,
  text,
}: AssignPatientDialogProps) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <AdminDialogScaffold
        icon={UserRoundCheck}
        title={lang === "de" ? "Patient zuordnen" : "Привязать к пациенту"}
        description={text.selectedDocuments(selectedDocumentCount)}
        onSubmit={onSubmit}
        maxWidthClassName="sm:max-w-md"
        footer={
          <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-3">
            <Button
              type="button"
              variant="outline"
              disabled={assignPatientBusy}
              onClick={() => onOpenChange(false)}
            >
              {t.common_close}
            </Button>
            <Button
              type="submit"
              disabled={assignPatientBusy || !assignPatientId || selectedDocumentCount === 0}
            >
              {assignPatientBusy ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <UserRoundCheck className="size-4" />
              )}
              {lang === "de" ? "Zuordnen" : "Привязать"}
            </Button>
          </div>
        }
      >
        <Field label={t.orders_patient}>
          <NativeComboboxSelect
            value={assignPatientId}
            onChange={(event) => onAssignPatientIdChange(event.target.value)}
            className={selectClassName}
          >
            <option value="">{t.documents_no_patient}</option>
            {patients.map((patient) => (
              <option key={patient.id} value={patient.id}>
                {patientOptionLabel(patient)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        {assignPatientError ? <Banner tone="error">{assignPatientError}</Banner> : null}
      </AdminDialogScaffold>
    </Dialog>
  );
}

export default AssignPatientDialog;
