import type { LabImportMatch } from "../../../data/lab-import-match";
import { useMemo, useState, type ReactNode } from "react";
import { ChevronRight, Plus, RotateCcw } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { cn } from "@/lib/utils";
import type {
  ClinicalDocumentImportCandidate,
  ClinicalDocumentImportTarget,
} from "@/pages/patients/data/clinical-document-import";
import { groupCandidatesByPage } from "../../../data/clinical-import-constructor";
import {
  targetCardTone,
  targetIcons,
  targetLabels,
  targetOrder,
  targetTone,
  type Bilingual,
  type BuilderTab,
  type ConstructorDraftState,
  type ExistingClinicalImportItems,
} from "./constants-and-helpers";

const EMPTY_TARGET_CANDIDATES: ClinicalDocumentImportCandidate[] = [];

function LabMatchSummary({ candidates, matches, tx, onSelectNew }: {
  candidates: ClinicalDocumentImportCandidate[];
  matches: ReadonlyMap<string, LabImportMatch>;
  tx: Bilingual;
  onSelectNew: () => void;
}) {
  const count = { new: 0, known: 0, different: 0 };
  let selected = 0;
  for (const candidate of candidates) {
    const status = matches.get(candidate.id)?.status;
    if (!status) continue;
    count[status] += 1;
    if (status === "new" && candidate.selected) selected += 1;
  }
  const parts = [
    `${tx("Новых", "Neu")}: ${count.new}`,
    count.known > 0 ? `${tx("Уже в карте", "Bereits in der Akte")}: ${count.known}` : null,
    count.different > 0 ? `${tx("Другое значение", "Anderer Wert")}: ${count.different}` : null,
  ].filter(Boolean);
  return (
    <div data-testid="lab-match-summary" className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/70 bg-muted/20 px-3 py-2.5">
      <span className="text-sm font-medium text-foreground">{parts.join(" · ")}</span>
      {count.new > 0 ? (
        <Button type="button" size="sm" className="h-8" disabled={selected === count.new} onClick={onSelectNew}>
          {tx("Выбрать новые", "Neue auswählen")} ({count.new})
        </Button>
      ) : null}
    </div>
  );
}

export function ImportCandidatesView({
  lang,
  tx,
  activeTab,
  reviewReady,
  candidateGrouping,
  removedCandidatesCount,
  visibleCandidates,
  existingItems,
  labMatches,
  onSelectNewLabResults,
  constructorDraft,
  onSetCandidateGrouping,
  onOpenConstructor,
  onRestoreRemovedCandidate,
  renderConstructorForm,
  renderCandidateCard,
}: {
  lang: string;
  tx: Bilingual;
  activeTab: BuilderTab;
  reviewReady: boolean;
  candidateGrouping: "type" | "page";
  removedCandidatesCount: number;
  visibleCandidates: ClinicalDocumentImportCandidate[];
  existingItems: ExistingClinicalImportItems;
  labMatches: ReadonlyMap<string, LabImportMatch>;
  onSelectNewLabResults: () => void;
  constructorDraft: ConstructorDraftState | null;
  onSetCandidateGrouping: (grouping: "type" | "page") => void;
  onOpenConstructor: (
    target: ClinicalDocumentImportTarget,
    anchor: "source" | ClinicalDocumentImportTarget,
    fromSelection: boolean,
  ) => void;
  onRestoreRemovedCandidate: () => void;
  renderConstructorForm: (anchor: "source" | ClinicalDocumentImportTarget) => ReactNode;
  renderCandidateCard: (candidate: ClinicalDocumentImportCandidate) => ReactNode;
}) {
  const [openExistingTargets, setOpenExistingTargets] = useState<
    Partial<Record<ClinicalDocumentImportTarget, boolean>>
  >({});

  const candidatesByTarget = useMemo(() => {
    const grouped = new Map<ClinicalDocumentImportTarget, ClinicalDocumentImportCandidate[]>();
    for (const candidate of visibleCandidates) {
      const bucket = grouped.get(candidate.target);
      if (bucket) {
        bucket.push(candidate);
      } else {
        grouped.set(candidate.target, [candidate]);
      }
    }
    return grouped;
  }, [visibleCandidates]);

  return (
    <>
      {activeTab === "all" ? (
        <div
          data-clinical-import-constructor-toolbar
          className="mb-5 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/70 bg-muted/20 p-2.5"
        >
          <div className="flex flex-wrap items-center gap-1.5">
            {reviewReady
              ? targetOrder.map((target) => {
                  const TargetIcon = targetIcons[target];
                  return (
                    <Button
                      key={target}
                      type="button"
                      size="sm"
                      variant="outline"
                      className="h-8 gap-1.5 rounded-full bg-card text-xs"
                      onClick={() => {
                        onSetCandidateGrouping("type");
                        onOpenConstructor(target, target, false);
                      }}
                    >
                      <Plus aria-hidden="true" className="size-3.5" />
                      <TargetIcon aria-hidden="true" className="size-3.5" />
                      {targetLabels[target][lang === "de" ? "de" : "ru"]}
                    </Button>
                  );
                })
              : null}
          </div>
          <div
            role="group"
            aria-label={tx("Группировка блоков", "Gruppierung der Blöcke")}
            className="inline-flex rounded-lg border border-border bg-card p-0.5"
          >
            {(["type", "page"] as const).map((grouping) => (
              <button
                key={grouping}
                type="button"
                aria-pressed={candidateGrouping === grouping}
                data-workspace-tab
                className="h-7 rounded-md px-2.5 text-xs font-medium transition-colors"
                onClick={() => onSetCandidateGrouping(grouping)}
              >
                {grouping === "type" ? tx("По типу", "Nach Typ") : tx("По страницам", "Nach Seiten")}
              </button>
            ))}
          </div>
        </div>
      ) : null}

      {activeTab !== "source" && removedCandidatesCount > 0 ? (
        <div
          data-clinical-import-removed-blocks
          className="mb-5 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/70 bg-muted/20 px-3 py-2 text-xs text-muted-foreground"
        >
          <span>
            {tx(
              `Удалено блоков: ${removedCandidatesCount}. В карту пациента они не попадут.`,
              `Entfernte Blöcke: ${removedCandidatesCount}. Sie werden nicht in die Akte übernommen.`,
            )}
          </span>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-7 gap-1.5 bg-card text-xs"
            onClick={onRestoreRemovedCandidate}
          >
            <RotateCcw aria-hidden="true" className="size-3.5" />
            {tx("Вернуть последний", "Letzten wiederherstellen")}
          </Button>
        </div>
      ) : null}

      {activeTab === "all" && candidateGrouping === "page"
        ? groupCandidatesByPage(visibleCandidates).map((group) => (
            <details key={group.page ?? "manual"} open className="group/page mb-6">
              <summary className="mb-3 flex cursor-pointer list-none items-center gap-2 text-sm font-semibold">
                <ChevronRight aria-hidden="true" className="size-4 transition-transform group-open/page:rotate-90" />
                {group.page
                  ? tx(`Страница ${group.page}`, `Seite ${group.page}`)
                  : tx("Без страницы (ручной ввод)", "Ohne Seite (manuell)")}
                <Badge variant="outline" className="rounded-full font-mono text-[10px]">
                  {group.items.length}
                </Badge>
              </summary>
              <div className="space-y-3">{group.items.map(renderCandidateCard)}</div>
            </details>
          ))
        : null}

      {activeTab !== "source" && !(activeTab === "all" && candidateGrouping === "page")
        ? (activeTab === "all" ? targetOrder : [activeTab]).map((target) => {
            const currentItems = existingItems[target];
            const proposedItems = candidatesByTarget.get(target) ?? EMPTY_TARGET_CANDIDATES;
            if (activeTab === "all" && proposedItems.length === 0 && constructorDraft?.anchor !== target) return null;
            return (
              <section key={target} className="mb-8 space-y-4">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <h4 className="text-sm font-semibold">
                      <SectionHeading icon={targetIcons[target]}>
                        {targetLabels[target][lang === "de" ? "de" : "ru"]}
                      </SectionHeading>
                    </h4>
                    <p className="text-[11px] text-muted-foreground">
                      {currentItems.length} {tx("уже у пациента", "bereits beim Patienten")}
                    </p>
                  </div>
                  <div className="flex items-center gap-2">
                    {reviewReady && constructorDraft?.anchor !== target ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        className="h-8 gap-1.5 text-xs"
                        onClick={() => onOpenConstructor(target, target, false)}
                      >
                        <Plus className="size-3.5" />
                        {tx("Добавить", "Hinzufügen")}
                      </Button>
                    ) : null}
                    <Badge variant="outline" className={targetTone[target]}>
                      +{proposedItems.length}
                    </Badge>
                  </div>
                </div>
                {target === "lab_result" && reviewReady && labMatches.size > 0 ? (
                  <LabMatchSummary candidates={proposedItems} matches={labMatches} tx={tx} onSelectNew={onSelectNewLabResults} />
                ) : null}
                {renderConstructorForm(target)}

                {currentItems.length > 0 ? (
                  <details
                    className="rounded-xl border border-border/60 bg-muted/15"
                    onToggle={(event) => {
                      const isOpen = event.currentTarget.open;
                      setOpenExistingTargets((current) =>
                        current[target] === isOpen ? current : { ...current, [target]: isOpen },
                      );
                    }}
                  >
                    <summary className="cursor-pointer px-3 py-2.5 text-xs font-medium text-muted-foreground">
                      {tx("Текущие данные пациента", "Aktuelle Patientendaten")} ({currentItems.length})
                    </summary>
                    {openExistingTargets[target] ? (
                      <div className="space-y-3 border-t border-border/50 p-3">
                        {currentItems.map((item) => (
                          <div
                            key={item.id}
                            className={cn("rounded-lg border px-4 py-3.5", targetCardTone[target])}
                          >
                            <p className="whitespace-pre-wrap break-words text-sm font-medium leading-relaxed text-foreground">
                              {item.primary}
                            </p>
                            <div className="mt-2 flex flex-wrap items-center gap-1.5">
                              <Badge variant="outline" className={cn("rounded-full text-[10px]", targetTone[target])}>
                                {targetLabels[target][lang === "de" ? "de" : "ru"]}
                              </Badge>
                              <Badge
                                variant="outline"
                                className="rounded-full border-border/60 bg-card/80 text-[10px] font-medium text-muted-foreground"
                              >
                                {tx("Уже в карте", "Bereits in der Akte")}
                              </Badge>
                            </div>
                            {item.secondary ? (
                              <p className="mt-2 whitespace-pre-wrap break-words text-xs leading-relaxed text-muted-foreground">
                                {item.secondary}
                              </p>
                            ) : null}
                          </div>
                        ))}
                      </div>
                    ) : null}
                  </details>
                ) : null}

                <div className="space-y-3">
                  {proposedItems.map(renderCandidateCard)}
                </div>
              </section>
            );
          })
        : null}
    </>
  );
}
