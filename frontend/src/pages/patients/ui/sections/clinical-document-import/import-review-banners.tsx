import type { RefObject } from "react";
import { AlertTriangle, CheckCircle2, Clock3 } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { CountrySelect } from "@/components/ui/country-select";
import { cn } from "@/lib/utils";
import type {
  ClinicalDocumentImport,
  clinicalDocumentTextPages,
} from "@/pages/patients/data/clinical-document-import";
import { isCanonicalClinicalImportSourceCountry } from "@/pages/patients/data/clinical-document-import-payloads";
import {
  clinicalDocumentIdentityConfirmationVisible,
  type checkClinicalDocumentSubject,
  type clinicalDocumentIdentityPrepareMode,
} from "@/pages/patients/data/clinical-document-subject";
import { ClinicalDocumentTranslationPanel } from "../clinical-document-translation";
import {
  appliedObjectCount,
  draftWarningLabels,
  formatImportDate,
  lostLabRowsText,
  type Bilingual,
  type BuilderTab,
} from "./constants-and-helpers";

type SourceTextPage = ReturnType<typeof clinicalDocumentTextPages>[number];
type SubjectCheck = ReturnType<typeof checkClinicalDocumentSubject>;
type IdentityPrepareMode = ReturnType<typeof clinicalDocumentIdentityPrepareMode>;

export function ImportReviewBanners({
  documentImport,
  lang,
  tx,
  appliedNoticeRef,
  medicationReviewTotal,
  selectedCount,
  identityPanelStatus,
  identityPrepareMode,
  subjectCheck,
  extractedSubjectSummary,
  patientIdentitySummary,
  patientIdentityConfirmed,
  onPatientIdentityConfirmedChange,
  hasCountryScopedCandidate,
  sourceCountry,
  snapshotReadOnly,
  onSourceCountryChange,
  selectedSourcePage,
  activeTab,
  onExpandTranslation,
}: {
  documentImport: ClinicalDocumentImport;
  lang: string;
  tx: Bilingual;
  appliedNoticeRef: RefObject<HTMLDivElement | null>;
  medicationReviewTotal: number;
  selectedCount: number;
  identityPanelStatus: SubjectCheck["status"] | "frozen";
  identityPrepareMode: IdentityPrepareMode;
  subjectCheck: SubjectCheck;
  extractedSubjectSummary: string;
  patientIdentitySummary: string;
  patientIdentityConfirmed: boolean;
  onPatientIdentityConfirmedChange: (confirmed: boolean) => void;
  hasCountryScopedCandidate: boolean;
  sourceCountry: string;
  snapshotReadOnly: boolean;
  onSourceCountryChange: (country: string) => void;
  selectedSourcePage: SourceTextPage | null;
  activeTab: BuilderTab;
  onExpandTranslation: () => void;
}) {
  return (
    <>
      {documentImport.status === "applied" ? (
        <div
          ref={appliedNoticeRef}
          role="status"
          aria-live="polite"
          tabIndex={-1}
          className="mb-4 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-emerald-200 bg-emerald-50 p-3 text-emerald-900 outline-none focus-visible:ring-2 focus-visible:ring-emerald-400 focus-visible:ring-offset-2"
        >
          <div className="flex items-center gap-2">
            <CheckCircle2 className="size-4" />
            <div>
              <p className="text-xs font-semibold">
                {tx("Снимок подтверждён и добавлен", "Snapshot bestätigt und übernommen")}
              </p>
              <p className="text-[11px] text-emerald-800/80">
                {documentImport.applied_at
                  ? formatImportDate(documentImport.applied_at)
                  : formatImportDate(documentImport.updated_at)}
              </p>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {medicationReviewTotal > 0 ? (
              <Badge variant="outline" className="border-emerald-300 bg-white/60 text-emerald-800">
                {tx("Медикаменты добавлены", "Medikamente übernommen")}: {documentImport.applied_counts.medications ?? 0}
              </Badge>
            ) : null}
            <Badge variant="outline" className="border-emerald-300 bg-white/60 text-emerald-800">
              {appliedObjectCount(documentImport)} {tx("объектов", "Objekte")}
            </Badge>
          </div>
        </div>
      ) : null}
      {documentImport.status === "applying" ? (
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-violet-200 bg-violet-50 p-3 text-violet-900">
          <div className="flex items-center gap-2">
            <Clock3 className="size-4" />
            <div>
              <p className="text-xs font-semibold">
                {tx("Проверенный выбор зафиксирован", "Geprüfte Auswahl ist eingefroren")}
              </p>
              <p className="text-[11px] text-violet-800/80">
                {tx(
                  "Редактирование отключено. Продолжите, чтобы безопасно завершить все записи.",
                  "Bearbeitung ist gesperrt. Fortsetzen, um alle Einträge sicher abzuschließen.",
                )}
              </p>
            </div>
          </div>
          <Badge variant="outline" className="border-violet-300 bg-white/60 text-violet-800">
            {selectedCount} {tx("выбрано", "ausgewählt")}
          </Badge>
        </div>
      ) : null}
      <div
        role={identityPanelStatus === "hard_mismatch" ? "alert" : "status"}
        className={cn(
          "mb-4 rounded-xl border p-3 text-xs",
          identityPanelStatus === "frozen"
            ? "border-violet-200 bg-violet-50 text-violet-900"
            : identityPanelStatus === "verified" || identityPanelStatus === "verified_variant"
              ? "border-emerald-200 bg-emerald-50 text-emerald-900"
              : identityPanelStatus === "hard_mismatch"
                ? "border-rose-300 bg-rose-50 text-rose-900"
                : "border-amber-200 bg-amber-50 text-amber-900",
        )}
      >
        <div className="flex items-start gap-2">
          {identityPanelStatus === "verified" || identityPanelStatus === "verified_variant" ? (
            <CheckCircle2 className="mt-0.5 size-4 shrink-0" />
          ) : identityPanelStatus === "frozen" ? (
            <Clock3 className="mt-0.5 size-4 shrink-0" />
          ) : (
            <AlertTriangle className="mt-0.5 size-4 shrink-0" />
          )}
          <div className="min-w-0 flex-1">
            <p className="font-semibold">
              {identityPanelStatus === "frozen"
                ? tx(
                    "Решение о пациенте зафиксировано",
                    "Patientenentscheidung ist eingefroren",
                  )
                : identityPanelStatus === "verified"
                  ? tx("Пациент в документе проверен", "Patient im Dokument verifiziert")
                  : identityPanelStatus === "verified_variant"
                    ? tx(
                        "Пациент подтверждён по немецкому варианту написания",
                        "Patient über eine deutsche Namensvariante bestätigt",
                      )
                    : identityPanelStatus === "hard_mismatch"
                      ? tx("Документ не соответствует этой карте", "Dokument passt nicht zu dieser Akte")
                      : identityPanelStatus === "confirmation_required"
                        ? tx("Нужно подтвердить личность пациента", "Patientenidentität muss bestätigt werden")
                        : identityPanelStatus === "profile_incomplete"
                          ? tx(
                              "В карточке нет корректного имени пациента",
                              "In der Akte fehlt ein verlässlicher Patientenname",
                            )
                          : tx(
                              "В документе недостаточно данных для проверки пациента",
                              "Dokument enthält zu wenig Daten zur Patientenprüfung",
                            )}
            </p>
            {extractedSubjectSummary ? (
              <p className="mt-1 break-words">
                {tx("В документе", "Im Dokument")}: {extractedSubjectSummary}
              </p>
            ) : null}
            {patientIdentitySummary ? (
              <p className="mt-0.5 break-words opacity-80">
                {tx("В карте", "In der Akte")}: {patientIdentitySummary}
              </p>
            ) : null}
            {identityPanelStatus === "hard_mismatch" ? (
              <p className="mt-1 font-medium">
                {tx(
                  "Импорт заблокирован. Проверьте документ и выбранную карту пациента.",
                  "Import gesperrt. Dokument und ausgewählte Patientenakte prüfen.",
                )}
              </p>
            ) : null}
            {identityPanelStatus === "verified_variant" ? (
              <p className="mt-1 font-medium">
                {tx(
                  "Имя совпадает после безопасной немецкой нормализации: ä/ae, ö/oe, ü/ue, ß/ss, титулы и пунктуация.",
                  "Der Name stimmt nach sicherer deutscher Normalisierung überein: ä/ae, ö/oe, ü/ue, ß/ss, Titel und Interpunktion.",
                )}
              </p>
            ) : null}
            {identityPanelStatus === "profile_incomplete" ? (
              <p className="mt-1 font-medium">
                {tx(
                  "Текущее имя выглядит как техническое значение. Исправьте профиль или проверьте личность по оригиналу.",
                  "Der aktuelle Name wirkt wie ein technischer Platzhalter. Profil korrigieren oder Identität im Original prüfen.",
                )}
              </p>
            ) : null}
            {clinicalDocumentIdentityConfirmationVisible(
              identityPrepareMode,
              subjectCheck.status,
            ) ? (
              <label className="mt-2 flex cursor-pointer items-start gap-2 rounded-lg border border-amber-300 bg-card/60 px-3 py-2">
                <input
                  type="checkbox"
                  checked={patientIdentityConfirmed}
                  className="mt-0.5 size-4 accent-amber-700"
                  onChange={(event) => onPatientIdentityConfirmedChange(event.target.checked)}
                />
                <span className="font-medium">
                  {subjectCheck.status === "unavailable" || subjectCheck.status === "profile_incomplete"
                    ? tx(
                        "Я вручную проверил(а) личность в оригинале документа и подтверждаю импорт именно в эту карту",
                        "Ich habe die Identität im Originaldokument manuell geprüft und bestätige den Import in genau diese Akte",
                      )
                    : tx(
                        "Я проверил(а) оригинал и подтверждаю импорт именно в эту карту",
                        "Ich habe das Original geprüft und bestätige den Import in genau diese Akte",
                      )}
                </span>
              </label>
            ) : null}
            {identityPanelStatus === "frozen" ? (
              <p className="mt-1 font-medium">
                {documentImport.prepared_patient_identity_confirmed
                  ? tx(
                      "Личность пациента была явно подтверждена при фиксации импорта.",
                      "Die Patientenidentität wurde beim Einfrieren des Imports ausdrücklich bestätigt.",
                    )
                  : tx(
                      "Проверка была пройдена при фиксации; последующие изменения профиля не меняют снимок.",
                      "Die Prüfung wurde beim Einfrieren bestanden; spätere Profiländerungen ändern den Snapshot nicht.",
                    )}
              </p>
            ) : null}
          </div>
        </div>
      </div>
      {hasCountryScopedCandidate ? (
        <section
          className={cn(
            "mb-4 grid gap-3 rounded-xl border p-3 sm:grid-cols-[minmax(0,1fr)_minmax(240px,360px)] sm:items-center",
            isCanonicalClinicalImportSourceCountry(sourceCountry)
              ? "border-border/70 bg-card"
              : "border-amber-300 bg-amber-50/70",
          )}
        >
          <div className="min-w-0">
            <p className="text-xs font-semibold text-foreground">
              {tx("Страна документа", "Ursprungsland des Dokuments")}
            </p>
          </div>
          <label className="space-y-1">
            <span className="sr-only">
              {tx("Страна документа", "Ursprungsland des Dokuments")}
            </span>
            <CountrySelect
              value={sourceCountry || null}
              lang={lang}
              required
              disabled={snapshotReadOnly}
              emptyLabel={tx("Выберите страну", "Land auswählen")}
              aria-label={tx("Страна документа", "Ursprungsland des Dokuments")}
              className="h-11 w-full bg-card"
              onChange={(country) => onSourceCountryChange(country ?? "")}
            />
          </label>
        </section>
      ) : null}
      {documentImport.draft.warnings.map((warning) => (
        <div key={warning} className="mb-3 flex gap-2 rounded-lg border border-amber-200 bg-amber-50 p-3 text-xs text-amber-900">
          <AlertTriangle className="size-4 shrink-0" />
          <span>
            {lostLabRowsText(warning, tx) ?? draftWarningLabels[warning]?.[lang === "de" ? "de" : "ru"] ?? warning}
          </span>
        </div>
      ))}

      {documentImport.draft.translation ? (
        <ClinicalDocumentTranslationPanel
          translation={documentImport.draft.translation}
          pageNumber={selectedSourcePage?.pageNumber ?? 1}
          textScope={selectedSourcePage?.textScope}
          expanded={activeTab === "source"}
          onExpand={onExpandTranslation}
          lang={lang}
        />
      ) : null}
    </>
  );
}
