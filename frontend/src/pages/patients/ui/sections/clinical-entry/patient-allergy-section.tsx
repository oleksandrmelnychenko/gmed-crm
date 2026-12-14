import { lazy, Suspense, useState } from "react";
import { CircleSlash, FileCheck, Flower2, Pencil, Plus, ShieldAlert, Trash2 } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { appDateKeyOf, formatAppDate } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import { downloadDocumentFile } from "@/pages/documents/data/document-api";
import { uploadPatientDocument } from "@/pages/patients/data/patient-detail-mutations";
import { blankDocumentUploadForm, buildPatientDocumentUploadFormData } from "@/pages/patients/model/sheet-forms";
import {
  allergyCategoryLabel,
  buildAllergyWarningsFromChecklist,
  createEmptyAllergyChecklistDraft,
  isAllergyChecklistDraftValid,
  isNoKnownAllergies,
  NO_KNOWN_ALLERGIES,
  NO_KNOWN_ALLERGIES_TEXT,
  normalizeAllergyCategory,
  sortAllergiesCriticalFirst,
  splitAllergiesByPriority,
  withoutNoKnownAllergies,
  type AllergyCategory,
  type AllergyChecklistDraft,
  type AllergyChecklistEntry,
  type AllergyLang,
} from "@/pages/patients/model/allergy-categories";
import { allergySeverityLabel } from "@/pages/patients/model/allergy-severity";
import type { ClinicalWarning } from "@/pages/patients/data/patient-clinical";

import { runWithFinally } from "../../../model/async-task";
import {
  trimDraftStrings,
  type Bilingual,
} from "./clinical-entry-shared";

const LazyAllergyChecklistDialog = lazy(async () => {
  const mod = await import("./patient-allergy-dialogs");
  return { default: mod.AllergyChecklistDialog };
});

const LazyAllergyEditDialog = lazy(async () => {
  const mod = await import("./patient-allergy-dialogs");
  return { default: mod.AllergyEditDialog };
});

function editedAllergyCategory(warning: ClinicalWarning): ClinicalWarning["allergy_category"] {
  return isNoKnownAllergies(warning) ? NO_KNOWN_ALLERGIES : normalizeAllergyCategory(warning.allergy_category);
}

function AllergyEntryMeta({ warning, tx }: { warning: ClinicalWarning; tx: Bilingual }) {
  const updated = warning.updated_at ?? warning.created_at ?? null;
  if (!updated && !warning.proof_document_id) return null;
  const changed = Boolean(
    warning.created_at && warning.updated_at
      && appDateKeyOf(warning.created_at) !== appDateKeyOf(warning.updated_at),
  );
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-muted-foreground">
      {updated ? (
        <span data-testid="allergy-entry-date">
          {changed ? tx("Обновлено", "Aktualisiert") : tx("Внесено", "Erfasst")} {formatAppDate(updated)}
        </span>
      ) : null}
      {warning.proof_document_id ? (
        <button
          type="button"
          data-testid="allergy-proof-open"
          className="inline-flex min-w-0 max-w-full items-center gap-1 font-medium text-foreground underline-offset-2 hover:underline"
          onClick={() => {
            void downloadDocumentFile(
              warning.proof_document_id as string,
              warning.proof_document_name || "Nachweis",
            ).catch(() => toast.error(tx("Не удалось открыть документ", "Dokument konnte nicht geöffnet werden")));
          }}
        >
          <FileCheck aria-hidden="true" className="size-3 shrink-0" />
          <span className="truncate">
            {tx("Подтверждение", "Nachweis")}
            {warning.proof_document_name ? `: ${warning.proof_document_name}` : ""}
          </span>
        </button>
      ) : null}
    </div>
  );
}

export function PatientAllergySection(props: {
  items: ClinicalWarning[];
  canManage: boolean;
  lang: string;
  onSave: (next: ClinicalWarning[]) => Promise<unknown>;
  variant?: "compact" | "card";
  patientId?: string;
}) {
  const { items, canManage, lang, onSave, patientId } = props;
  const variant = props.variant ?? "compact";
  const uiLang: AllergyLang = lang === "de" ? "de" : "ru";
  const tx: Bilingual = (ru, de) => (uiLang === "de" ? de : ru);

  const [optimisticList, setOptimisticList] = useState<{
    baseItems: ClinicalWarning[];
    items: ClinicalWarning[];
  } | null>(null);
  const [addOpen, setAddOpen] = useState(false);
  const [checklist, setChecklist] = useState<AllergyChecklistDraft>(createEmptyAllergyChecklistDraft);
  const [editing, setEditing] = useState<{ index: number; draft: ClinicalWarning } | null>(null);
  const [busy, setBusy] = useState(false);
  const [proofBusy, setProofBusy] = useState(false);

  const list = optimisticList?.baseItems === items ? optimisticList.items : items;

  const indexed = list.map((item, index) => ({
    item,
    index,
    allergy_category: item.allergy_category ?? null,
  }));
  const { critical, other } = splitAllergiesByPriority(indexed);
  const noneEntry = indexed.find(({ item }) => isNoKnownAllergies(item)) ?? null;
  const allergyCount = list.length - (noneEntry ? 1 : 0);
  const checklistValid = isAllergyChecklistDraftValid(checklist, uiLang);
  const editingNone = editing ? isNoKnownAllergies(editing.draft) : false;

  async function uploadProof(file: File) {
    if (!patientId) return;
    setProofBusy(true);
    await runWithFinally(
      async () => {
        try {
          const created = await uploadPatientDocument(
            buildPatientDocumentUploadFormData(
              {
                ...blankDocumentUploadForm(),
                autoName: "Allergienachweis",
                art: "befund",
                category: "medical",
                isMedical: true,
                status: "active",
                visibility: "internal",
              },
              patientId,
              file,
            ),
          );
          setEditing((current) =>
            current
              ? {
                  ...current,
                  draft: { ...current.draft, proof_document_id: created.id, proof_document_name: file.name },
                }
              : current,
          );
        } catch (error) {
          toast.error(
            error instanceof Error ? error.message : tx("Не удалось загрузить файл", "Datei konnte nicht hochgeladen werden"),
          );
        }
      },
      () => {
        setProofBusy(false);
      },
    );
  }

  function updateChecklistCategory(
    category: AllergyCategory,
    patch: Partial<AllergyChecklistEntry>,
  ) {
    setChecklist((current) => ({
      ...current,
      [category]: { ...current[category], ...patch },
    }));
  }

  async function persist(next: ClinicalWarning[]) {
    const sorted = sortAllergiesCriticalFirst(next);
    setBusy(true);
    await runWithFinally(
      async () => {
        let saved: unknown;
        try {
          saved = await onSave(sorted);
        } catch (error) {
          toast.error(
            error instanceof Error
              ? error.message
              : tx("Не удалось сохранить", "Speichern fehlgeschlagen"),
          );
          return;
        }
        setOptimisticList({
          baseItems: items,
          items: Array.isArray(saved) ? sortAllergiesCriticalFirst(saved as ClinicalWarning[]) : sorted,
        });
        setAddOpen(false);
        setEditing(null);
      },
      () => {
        setBusy(false);
      },
    );
  }

  function submitChecklist() {
    if (!checklistValid) return;
    const additions = buildAllergyWarningsFromChecklist(checklist, uiLang);
    if (additions.length === 0) return;
    void persist([...withoutNoKnownAllergies(list), ...additions]);
  }

  function submitEdit() {
    if (!editing || editing.draft.label.trim() === "") return;
    const cleaned = trimDraftStrings({
      ...editing.draft,
      kind: "allergie" as const,
      allergy_category: editedAllergyCategory(editing.draft),
    });
    const next = [...list];
    next[editing.index] = cleaned;
    void persist(next);
  }

  const renderActions = (warning: ClinicalWarning, index: number) =>
    canManage ? (
      <div className="flex shrink-0 gap-1">
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          className="size-7 rounded-md p-0"
          aria-label={tx("Редактировать", "Bearbeiten")}
          title={tx("Редактировать", "Bearbeiten")}
          onClick={() =>
            setEditing({
              index,
              draft: {
                ...warning,
                allergy_category: editedAllergyCategory(warning),
              },
            })
          }
        >
          <Pencil className="size-3.5" />
        </Button>
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          className="size-7 rounded-md p-0 text-destructive"
          aria-label={tx("Удалить", "Löschen")}
          title={tx("Удалить", "Löschen")}
          disabled={busy}
          onClick={() => void persist(list.filter((_, itemIndex) => itemIndex !== index))}
        >
          <Trash2 className="size-3.5" />
        </Button>
      </div>
    ) : null;

  const renderRow = (warning: ClinicalWarning, rowPosition: number, isCritical: boolean) => {
    const categoryText = allergyCategoryLabel(warning.allergy_category, uiLang);
    const severityText = warning.severity ? allergySeverityLabel(warning.severity, uiLang) : null;
    const rowKey = warning.id
      ?? `${warning.allergy_category ?? ""}|${warning.label}|${warning.reaction ?? ""}|${warning.severity ?? ""}|${warning.note ?? ""}|${warning.created_at ?? ""}`;
    return (
      <div
        key={rowKey}
        data-testid={isCritical ? "allergy-row-critical" : "allergy-row-other"}
        className={cn(
          "grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2.5 rounded-lg border px-3 py-2",
          isCritical
            ? "border-destructive/35 bg-background/95 dark:bg-card"
            : "border-border/60 bg-background",
        )}
      >
        <div className="min-w-0 space-y-1">
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            {categoryText ? (
              <Badge
                variant="outline"
                className={cn(
                  "h-5 rounded-full px-2 text-[10px] font-semibold",
                  isCritical
                    ? "border-destructive/40 bg-destructive/10 text-destructive"
                    : "border-border bg-muted/60 text-muted-foreground",
                )}
              >
                {categoryText}
              </Badge>
            ) : null}
            <span
              className={cn(
                "min-w-0 max-w-full break-words text-sm",
                isCritical
                  ? "font-semibold text-destructive dark:text-red-300"
                  : "font-medium text-foreground",
              )}
            >
              {warning.label}
            </span>
            {severityText ? (
              <span
                className={cn(
                  "min-w-0 max-w-full break-words rounded-full px-1.5 py-0.5 text-[11px] font-medium",
                  isCritical
                    ? "bg-destructive/10 text-destructive"
                    : "bg-muted text-muted-foreground",
                )}
              >
                {severityText}
              </span>
            ) : null}
          </div>
          {warning.reaction ? (
            <p className="min-w-0 max-w-full break-words text-xs text-foreground/85">
              {warning.reaction}
            </p>
          ) : null}
          {warning.note ? (
            <p className="min-w-0 max-w-full break-words text-[11px] text-muted-foreground">
              {warning.note}
            </p>
          ) : null}
          <AllergyEntryMeta warning={warning} tx={tx} />
        </div>
        {renderActions(warning, rowPosition)}
      </div>
    );
  };

  const isCard = variant === "card";
  const headerIcon = critical.length > 0 ? ShieldAlert : Flower2;

  return (
    <section
      data-testid="patient-allergy-section"
      className={cn(
        "overflow-hidden border bg-card",
        isCard ? "rounded-xl" : "rounded-lg",
        critical.length > 0 ? "border-destructive/40" : "border-border/70",
      )}
    >
      <header
        className={cn(
          "flex flex-wrap items-center justify-between gap-2 border-b",
          isCard ? "px-4 py-3" : "px-3 py-2",
          critical.length > 0
            ? "border-destructive/25 bg-destructive/[0.04]"
            : "border-border/60",
        )}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <h3
            className={cn(
              "min-w-0 break-words font-semibold tracking-tight",
              isCard ? "text-sm" : "text-[13px]",
              critical.length > 0 ? "text-destructive" : "text-foreground",
            )}
          >
            <SectionHeading icon={headerIcon}>{tx("Аллергии", "Allergien")}</SectionHeading>
          </h3>
          <Badge
            variant="outline"
            className={cn(
              "rounded-full bg-background tabular-nums",
              isCard ? "text-[11px]" : "h-5 px-2 text-[10px] font-medium",
            )}
          >
            {allergyCount}
          </Badge>
          {critical.length > 0 ? (
            <Badge
              variant="outline"
              data-testid="allergy-critical-count-badge"
              className="rounded-full border-destructive/40 bg-destructive/10 px-2 text-[10px] font-semibold text-destructive"
            >
              {tx(
                `${critical.length} мед. значим.`,
                `${critical.length} med. relevant`,
              )}
            </Badge>
          ) : null}
        </div>
        {canManage ? (
          <div className="flex flex-wrap items-center gap-1.5">
            {allergyCount === 0 && !noneEntry ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                data-testid="allergy-none-add"
                className={cn("rounded-lg", isCard ? "h-8" : "px-3")}
                onClick={() =>
                  setEditing({
                    index: list.length,
                    draft: {
                      kind: "allergie",
                      allergy_category: NO_KNOWN_ALLERGIES,
                      label: NO_KNOWN_ALLERGIES_TEXT.de,
                      reaction: null,
                      severity: null,
                      note: null,
                    },
                  })
                }
              >
                <CircleSlash className="size-3.5" />
                {tx("Аллергий нет", "Keine Allergien")}
              </Button>
            ) : null}
            <Button
              type="button"
              size="sm"
              variant={isCard ? "outline" : "default"}
              className={cn("rounded-lg", isCard ? "h-8" : "px-3")}
              onClick={() => {
                setChecklist(createEmptyAllergyChecklistDraft());
                setAddOpen(true);
              }}
            >
              <Plus className="size-3.5" />
              {tx("Добавить", "Hinzufügen")}
            </Button>
          </div>
        ) : null}
      </header>

      <div className="space-y-3 p-3">
        {noneEntry ? (
          <div
            data-testid="allergy-row-none"
            className="grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2.5 rounded-lg border border-border/60 bg-background px-3 py-2"
          >
            <div className="min-w-0 space-y-1">
              <span className="flex min-w-0 items-center gap-1.5 text-sm font-medium text-foreground">
                <CircleSlash aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
                {NO_KNOWN_ALLERGIES_TEXT[uiLang]}
              </span>
              {noneEntry.item.note ? (
                <p className="min-w-0 max-w-full break-words text-[11px] text-muted-foreground">
                  {noneEntry.item.note}
                </p>
              ) : null}
              <AllergyEntryMeta warning={noneEntry.item} tx={tx} />
            </div>
            {renderActions(noneEntry.item, noneEntry.index)}
          </div>
        ) : null}
        {list.length === 0 ? (
          <p className={cn("px-1 text-center text-xs text-muted-foreground", isCard ? "py-4" : "py-2")}>
            {tx("Пока нет записей", "Noch keine Einträge")}
          </p>
        ) : (
          <>
            {critical.length > 0 ? (
              <div
                data-testid="allergy-group-critical"
                className="space-y-1.5 rounded-xl border-2 border-destructive/40 bg-destructive/[0.06] p-2.5 dark:border-destructive/50 dark:bg-destructive/15"
              >
                <div className="flex items-center gap-1.5 px-0.5 text-xs font-semibold text-destructive">
                  <ShieldAlert aria-hidden="true" className="size-3.5 shrink-0" />
                  <span>
                    {tx(
                      "Медицински значимые аллергии",
                      "Medizinisch relevante Allergien",
                    )}
                  </span>
                </div>
                <div className="space-y-1.5">
                  {critical.map(({ item, index }) => renderRow(item, index, true))}
                </div>
              </div>
            ) : null}

            {other.length > 0 ? (
              <div
                data-testid="allergy-group-other"
                className="space-y-1.5 rounded-xl border border-border/70 bg-muted/25 p-2.5"
              >
                <p className="px-0.5 text-xs font-medium text-muted-foreground">
                  {tx("Другие аллергии", "Sonstige Allergien")}
                </p>
                <div className="space-y-1.5">
                  {other.map(({ item, index }) => renderRow(item, index, false))}
                </div>
              </div>
            ) : null}
          </>
        )}
      </div>

      {addOpen ? (
        <Suspense fallback={null}>
          <LazyAllergyChecklistDialog
            open
            checklist={checklist}
            checklistValid={checklistValid}
            busy={busy}
            uiLang={uiLang}
            tx={tx}
            onClose={() => setAddOpen(false)}
            onUpdateCategory={updateChecklistCategory}
            onSubmit={submitChecklist}
          />
        </Suspense>
      ) : null}

      {editing ? (
        <Suspense fallback={null}>
          <LazyAllergyEditDialog
            editing={editing}
            editingNone={editingNone}
            busy={busy}
            proofBusy={proofBusy}
            patientId={patientId}
            uiLang={uiLang}
            tx={tx}
            onClose={() => setEditing(null)}
            onChangeDraft={(updater) =>
              setEditing((current) =>
                current ? { ...current, draft: updater(current.draft) } : current,
              )
            }
            onUploadProof={(file) => void uploadProof(file)}
            onSubmit={submitEdit}
          />
        </Suspense>
      ) : null}
    </section>
  );
}
