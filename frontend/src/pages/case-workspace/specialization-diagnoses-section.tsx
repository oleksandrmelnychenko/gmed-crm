import { specializationIcons } from "@/lib/specialization-icons";
import { SectionHeading } from "@/components/ui/section-heading";
import { Microscope, NotebookPen, Stethoscope } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { localizeChecklistAnswerText } from "@/pages/patients/data/specialization-checklist";
import { specializationLabelForItem } from "@/pages/providers/model/specialization-labels";

import {
  clinicalRecordHasSpecialization,
  diagnosesForSpecialization,
} from "./case-specializations";
import { useCaseWorkspace } from "./context";
import { Panel } from "./primitives";
import { useCaseSpecializations } from "./subject-store";

const LABELS = {
  de: {
    empty: "Für diesen Fall sind noch keine passenden klinischen Einträge erfasst.",
    diagnoses: "Diagnosen",
    examinations: "Befunde",
    narratives: "Anamnese",
    main: "Hauptdiagnose",
    secondary: "Nebendiagnose",
    prozedur: "Prozedur",
    diagnosedOn: "Diagnosedatum",
  },
  ru: {
    empty: "В этом кейсе пока нет подходящих клинических записей.",
    diagnoses: "Диагнозы",
    examinations: "Обследования",
    narratives: "Анамнез",
    main: "Основной диагноз",
    secondary: "Сопутствующий диагноз",
    prozedur: "Процедура",
    diagnosedOn: "Дата диагноза",
  },
} as const;

function withUniqueKeys<T>(
  items: readonly T[],
  baseKey: (item: T) => string,
): Array<{ key: string; item: T }> {
  const seen = new Map<string, number>();
  return items.map((item) => {
    const raw = baseKey(item);
    const count = seen.get(raw) ?? 0;
    seen.set(raw, count + 1);
    return { key: count === 0 ? raw : `${raw}#${count}`, item };
  });
}

export function SpecializationDiagnosesSection({
  specializationId,
}: {
  specializationId: string;
}) {
  const { lang } = useLang();
  const {
    caseId,
    clinicalDiagnoses,
    clinicalExaminations,
    clinicalNarratives,
  } = useCaseWorkspace();
  const specializations = useCaseSpecializations(caseId);
  const labelLang = lang === "de" ? "de" : "ru";
  const labels = LABELS[labelLang];
  const specialization = specializations.find(
    (item) => item.id === specializationId,
  );
  const diagnoses = withUniqueKeys(
    diagnosesForSpecialization(clinicalDiagnoses, specializationId),
    (diagnosis) =>
      diagnosis.id ??
      diagnosis.cid ??
      `${diagnosis.kind}:${diagnosis.label}:${diagnosis.icd_code ?? ""}:${diagnosis.diagnosed_on ?? ""}`,
  );
  const examinations = withUniqueKeys(
    clinicalExaminations.filter((item) =>
      clinicalRecordHasSpecialization(item, specializationId),
    ),
    (examination) =>
      examination.id ??
      `${examination.title}:${examination.performed_on ?? ""}:${examination.result ?? ""}`,
  );
  const narratives = withUniqueKeys(
    clinicalNarratives.filter((item) =>
      clinicalRecordHasSpecialization(item, specializationId),
    ),
    (narrative) =>
      narrative.id ??
      `${narrative.anamnese_at ?? ""}:${narrative.anamnese_aktuelle ?? ""}`,
  );
  const hasEntries =
    diagnoses.length + examinations.length + narratives.length > 0;

  if (!specialization) return null;

  return (
    <Panel
      icon={specializationIcons.get(specialization.code)}
      title={specializationLabelForItem(specialization, labelLang)}
    >
      {!hasEntries ? (
        <div className="rounded-lg border border-dashed border-border/60 bg-muted/20 px-4 py-8 text-center text-sm text-muted-foreground">
          {labels.empty}
        </div>
      ) : (
        <div className="space-y-5">
          {diagnoses.length > 0 ? (
            <section className="space-y-2">
              <h3 className="text-xs font-semibold text-muted-foreground">
                <SectionHeading icon={Stethoscope}>
                  {labels.diagnoses}
                </SectionHeading>
              </h3>
              {diagnoses.map(({ key, item: diagnosis }) => (
                <article
                  key={key}
                  className="rounded-lg border border-border/60 bg-card px-3.5 py-3 [content-visibility:auto] [contain-intrinsic-size:auto_96px]"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <p className="break-words text-sm font-semibold text-foreground">
                        {diagnosis.label}
                      </p>
                      <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                        <Badge
                          variant="outline"
                          className="rounded-full border-border/60 bg-muted/25 text-[10px] text-muted-foreground"
                        >
                          {labels[diagnosis.kind]}
                        </Badge>
                        {diagnosis.icd_code ? (
                          <Badge
                            variant="outline"
                            className="rounded-full border-border/60 bg-muted/25 font-mono text-[10px] text-foreground"
                          >
                            ICD {diagnosis.icd_code}
                          </Badge>
                        ) : null}
                      </div>
                    </div>
                    {diagnosis.diagnosed_on ? (
                      <span className="shrink-0 text-xs tabular-nums text-muted-foreground">
                        {labels.diagnosedOn}:{" "}
                        {formatAppDate(diagnosis.diagnosed_on) ||
                          diagnosis.diagnosed_on}
                      </span>
                    ) : null}
                  </div>
                  {diagnosis.note?.trim() ? (
                    <p className="mt-2 whitespace-pre-wrap text-xs leading-relaxed text-muted-foreground">
                      {diagnosis.note}
                    </p>
                  ) : null}
                </article>
              ))}
            </section>
          ) : null}

          {examinations.length > 0 ? (
            <section className="space-y-2">
              <h3 className="text-xs font-semibold text-muted-foreground">
                <SectionHeading icon={Microscope}>
                  {labels.examinations}
                </SectionHeading>
              </h3>
              {examinations.map(({ key, item: examination }) => (
                <article
                  key={key}
                  className="rounded-lg border border-border/60 bg-card px-3.5 py-3 [content-visibility:auto] [contain-intrinsic-size:auto_96px]"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <p className="break-words text-sm font-semibold text-foreground">
                      {examination.title}
                    </p>
                    {examination.performed_on ? (
                      <span className="shrink-0 text-xs tabular-nums text-muted-foreground">
                        {examination.performed_on}
                      </span>
                    ) : null}
                  </div>
                  {examination.result ? (
                    <p className="mt-2 whitespace-pre-wrap text-xs leading-relaxed text-muted-foreground">
                      {examination.result}
                    </p>
                  ) : null}
                  {examination.red_flags ? (
                    <p className="mt-2 rounded-md border border-rose-200 bg-rose-50 px-2 py-1 text-xs text-rose-800">
                      <span className="font-semibold">Red flags:</span>{" "}
                      {examination.red_flags}
                    </p>
                  ) : null}
                </article>
              ))}
            </section>
          ) : null}

          {narratives.length > 0 ? (
            <section className="space-y-2">
              <h3 className="text-xs font-semibold text-muted-foreground">
                <SectionHeading icon={NotebookPen}>
                  {labels.narratives}
                </SectionHeading>
              </h3>
              {narratives.map(({ key, item: narrative }) => {
                const details = narrative.specializations?.find(
                  (item) => item.id === specializationId,
                );
                return (
                  <article
                    key={key}
                    className="rounded-lg border border-border/60 bg-card px-3.5 py-3 [content-visibility:auto] [contain-intrinsic-size:auto_112px]"
                  >
                    {narrative.anamnese_at ? (
                      <p className="text-xs tabular-nums text-muted-foreground">
                        {formatAppDateTime(narrative.anamnese_at) ||
                          narrative.anamnese_at}
                      </p>
                    ) : null}
                    {details?.narrative_text ? (
                      <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                        {localizeChecklistAnswerText(
                          details.narrative_text,
                          lang,
                        )}
                      </p>
                    ) : narrative.anamnese_aktuelle ? (
                      <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                        {narrative.anamnese_aktuelle}
                      </p>
                    ) : null}
                    {details?.assessment_text ? (
                      <p className="mt-2 whitespace-pre-wrap text-xs leading-relaxed text-muted-foreground">
                        {details.assessment_text}
                      </p>
                    ) : null}
                    {narrative.red_flags ? (
                      <p className="mt-2 rounded-md border border-rose-200 bg-rose-50 px-2 py-1 text-xs text-rose-800">
                        <span className="font-semibold">Red flags:</span>{" "}
                        {narrative.red_flags}
                      </p>
                    ) : null}
                  </article>
                );
              })}
            </section>
          ) : null}
        </div>
      )}
    </Panel>
  );
}
