import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useSearchParams } from "react-router-dom";
import {
  BriefcaseMedical,
  FlaskConical,
  FolderTree,
  FileHeart,
  LoaderCircle,
  Pencil,
  Plus,
  RefreshCw,
  Search,
  Trash2,
} from "lucide-react";

import { Banner } from "@/components/record-workspace/recipes";
import { PageHeader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { Input } from "@/components/ui/input";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { toast } from "@/components/ui/toast";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { cn } from "@/lib/utils";
import {
  createSpecialization,
  deleteSpecialization,
  fetchSpecializationsForAdmin,
  updateSpecialization,
} from "@/pages/providers/data/provider-api";
import { providerPermissions } from "@/pages/providers/model/list-model";
import type { SpecializationItem } from "@/pages/providers/model/types";
import {
  createSpecializationWorkType,
  deleteSpecializationWorkType,
  fetchSpecializationWorkTypes,
  setSpecializationWorkTypeActive,
  updateSpecializationWorkType,
  type SpecializationWorkType,
  type WorkTypeUpsertPayload,
} from "./data/specialization-work-types-api";
import {
  compareCatalogItems,
  genericError,
  specializationName,
  workTypeName,
  type PendingCatalogDelete,
  type SpecializationSheetState,
  type Translate,
  type WorkTypeSheetState,
} from "./model/specializations-catalog";
import { differingLanguageNames } from "./specialization-names";
import { DocumentCategoriesDirectory } from "./ui/document-categories-directory";
import { ExaminationTypesDirectory } from "./ui/examination-types-directory";
import { LabAnalytesDirectory } from "./ui/lab-analytes-directory";
import { SpecializationSheet } from "./ui/specialization-sheet";
import { activeBadge } from "./ui/specializations-primitives";
import { WorkTypeSheet } from "./ui/work-type-sheet";
import { WorkTypesListSection } from "./ui/work-types-list-section";

export function SpecializationsPage() {
  const { user } = useAuth();
  const { lang } = useLang();
  const [params, setParams] = useSearchParams();
  if (!providerPermissions(user).canManageRegistry) return <SpecializationsDirectory />;
  const canSeeLabs = hasCapability(user, "patients.medical.edit");
  const wanted = params.get("tab");
  const tab = wanted === "categories" || ((wanted === "labs" || wanted === "examinations") && canSeeLabs) ? wanted : "specializations";
  const tabs = (
    <Tabs
      value={tab}
      onValueChange={(value) =>
        setParams(value === "specializations" ? {} : { tab: value }, { replace: true })
      }
    >
      <TabsList className="w-max max-w-full flex-wrap justify-start gap-1 rounded-none bg-transparent p-0 group-data-horizontal/tabs:h-auto">
        <TabsTrigger value="specializations" className="h-9 min-w-0 px-3 text-xs sm:h-8">
          <BriefcaseMedical />
          {lang === "ru" ? "Специализации" : "Spezialisierungen"}
        </TabsTrigger>
        <TabsTrigger value="categories" className="h-9 min-w-0 px-3 text-xs sm:h-8">
          <FolderTree />
          {lang === "ru" ? "Категории документов" : "Dokumentkategorien"}
        </TabsTrigger>
        {canSeeLabs ? (
          <TabsTrigger value="labs" className="h-9 min-w-0 px-3 text-xs sm:h-8">
            <FlaskConical />
            {lang === "ru" ? "Категории анализов" : "Laborkategorien"}
          </TabsTrigger>
        ) : null}
        {canSeeLabs ? (
          <TabsTrigger value="examinations" className="h-9 min-w-0 px-3 text-xs sm:h-8">
            <FileHeart />
            {lang === "ru" ? "Типы обследований" : "Befundarten"}
          </TabsTrigger>
        ) : null}
      </TabsList>
    </Tabs>
  );
  if (tab === "labs") return <LabAnalytesDirectory tabs={tabs} />;
  if (tab === "examinations") return <ExaminationTypesDirectory tabs={tabs} />;
  return tab === "categories" ? (
    <DocumentCategoriesDirectory tabs={tabs} />
  ) : (
    <SpecializationsDirectory tabs={tabs} />
  );
}

function SpecializationsDirectory({ tabs }: { tabs?: ReactNode }) {
  const { user } = useAuth();
  const { lang } = useLang();
  const tx: Translate = (ru, de) => (lang === "ru" ? ru : de);
  const canManage = providerPermissions(user).canManageRegistry;
  const [specializations, setSpecializations] = useState<SpecializationItem[]>([]);
  const [specializationsLoading, setSpecializationsLoading] = useState(true);
  const [specializationsError, setSpecializationsError] = useState("");
  const [selectedSpecializationId, setSelectedSpecializationId] = useState("");
  const [search, setSearch] = useState("");
  const [workTypes, setWorkTypes] = useState<SpecializationWorkType[]>([]);
  const [workTypesLoading, setWorkTypesLoading] = useState(false);
  const [workTypesError, setWorkTypesError] = useState("");
  const [reloadWorkTypesToken, setReloadWorkTypesToken] = useState(0);
  const [busyAction, setBusyAction] = useState("");
  const [specializationSheet, setSpecializationSheet] =
    useState<SpecializationSheetState | null>(null);
  const [workTypeSheet, setWorkTypeSheet] = useState<WorkTypeSheetState | null>(null);
  const [pendingDelete, setPendingDelete] = useState<PendingCatalogDelete | null>(null);

  async function loadSpecializations(preferredId?: string) {
    setSpecializationsLoading(true);
    setSpecializationsError("");
    try {
      const items = (await fetchSpecializationsForAdmin()).toSorted(compareCatalogItems);
      setSpecializations(items);
      setSelectedSpecializationId((current) => {
        const nextPreferred = preferredId || current;
        return items.some((item) => item.id === nextPreferred)
          ? nextPreferred
          : items[0]?.id ?? "";
      });
    } catch (error) {
      setSpecializationsError(genericError(error, tx));
    } finally {
      setSpecializationsLoading(false);
    }
  }

  useEffect(() => {
    void loadSpecializations();
  }, []);

  useEffect(() => {
    if (!selectedSpecializationId) {
      setWorkTypes([]);
      setWorkTypesError("");
      return;
    }

    let active = true;
    setWorkTypesLoading(true);
    setWorkTypesError("");
    void fetchSpecializationWorkTypes(selectedSpecializationId, true)
      .then((items) => {
        if (active) {
          setWorkTypes(items.toSorted(compareCatalogItems));
        }
      })
      .catch((error) => {
        if (active) {
          setWorkTypes([]);
          setWorkTypesError(genericError(error, tx));
        }
      })
      .finally(() => {
        if (active) {
          setWorkTypesLoading(false);
        }
      });

    return () => {
      active = false;
    };
  }, [reloadWorkTypesToken, selectedSpecializationId, lang]);

  const filteredSpecializations = useMemo(() => {
    const normalizedSearch = search.trim().toLocaleLowerCase();
    const matching = normalizedSearch
      ? specializations.filter((item) =>
          [
            item.code,
            item.name_en,
            item.name_de ?? "",
            item.name_ru ?? "",
            item.name_es ?? "",
          ].some((value) => value.toLocaleLowerCase().includes(normalizedSearch)),
        )
      : specializations;
    return matching.toSorted(
      (left, right) =>
        specializationName(left, lang).localeCompare(specializationName(right, lang), lang) ||
        left.sort_order - right.sort_order,
    );
  }, [lang, search, specializations]);

  const selectedSpecialization =
    specializations.find((item) => item.id === selectedSpecializationId) ?? null;

  async function saveSpecialization(
    item: SpecializationItem | undefined,
    payload: Record<string, unknown>,
  ) {
    const action = item ? `specialization-update-${item.id}` : "specialization-create";
    setBusyAction(action);
    try {
      if (item) {
        await updateSpecialization(item.id, payload);
        await loadSpecializations(item.id);
      } else {
        const created = await createSpecialization(payload);
        await loadSpecializations(created.id);
      }
      setSpecializationSheet(null);
      toast.success(
        item
          ? tx("Специализация обновлена.", "Spezialisierung aktualisiert.")
          : tx("Специализация создана.", "Spezialisierung erstellt."),
      );
    } finally {
      setBusyAction("");
    }
  }

  async function confirmRemoveSpecialization(item: SpecializationItem) {
    setBusyAction(`specialization-delete-${item.id}`);
    try {
      await deleteSpecialization(item.id);
      await loadSpecializations();
      toast.success(tx("Специализация удалена.", "Spezialisierung gelöscht."));
    } catch (error) {
      toast.error(genericError(error, tx));
    } finally {
      setBusyAction("");
      setPendingDelete(null);
    }
  }

  async function saveWorkType(
    item: SpecializationWorkType | undefined,
    payload: WorkTypeUpsertPayload,
  ) {
    if (!selectedSpecializationId) {
      return;
    }
    const action = item ? `work-type-update-${item.id}` : "work-type-create";
    setBusyAction(action);
    try {
      if (item) {
        await updateSpecializationWorkType(
          selectedSpecializationId,
          item.id,
          payload,
        );
      } else {
        await createSpecializationWorkType(selectedSpecializationId, payload);
      }
      setWorkTypeSheet(null);
      const nextSpecializationIds =
        payload.specialization_ids ?? [selectedSpecializationId];
      const nextSelectedSpecializationId = nextSpecializationIds.includes(
        selectedSpecializationId,
      )
        ? selectedSpecializationId
        : nextSpecializationIds[0] ?? selectedSpecializationId;
      await loadSpecializations(nextSelectedSpecializationId);
      setReloadWorkTypesToken((current) => current + 1);
      toast.success(
        item
          ? tx("Вид работы обновлён.", "Leistungsart aktualisiert.")
          : tx("Вид работы создан.", "Leistungsart erstellt."),
      );
    } finally {
      setBusyAction("");
    }
  }

  async function changeWorkTypeStatus(
    item: SpecializationWorkType,
    isActive: boolean,
  ) {
    if (!selectedSpecializationId || item.is_active === isActive) {
      return;
    }

    const action = `work-type-status-${item.id}`;
    setBusyAction(action);
    try {
      await setSpecializationWorkTypeActive(
        selectedSpecializationId,
        item.id,
        isActive,
      );
      await loadSpecializations(selectedSpecializationId);
      setReloadWorkTypesToken((current) => current + 1);
      toast.success(
        isActive
          ? tx("Вид работы активирован.", "Leistungsart aktiviert.")
          : tx("Вид работы деактивирован.", "Leistungsart deaktiviert."),
      );
    } catch (error) {
      toast.error(genericError(error, tx));
    } finally {
      setBusyAction("");
    }
  }

  async function confirmRemoveWorkType(item: SpecializationWorkType) {
    if (!selectedSpecializationId) {
      setPendingDelete(null);
      return;
    }

    setBusyAction(`work-type-delete-${item.id}`);
    try {
      await deleteSpecializationWorkType(selectedSpecializationId, item.id);
      await loadSpecializations(selectedSpecializationId);
      setReloadWorkTypesToken((current) => current + 1);
      toast.success(tx("Вид работы удалён.", "Leistungsart gelöscht."));
    } catch (error) {
      toast.error(genericError(error, tx));
    } finally {
      setBusyAction("");
      setPendingDelete(null);
    }
  }

  return (
    <div className="space-y-4 lg:flex lg:h-full lg:min-h-0 lg:flex-col lg:gap-4 lg:space-y-0">
      <PageHeader
        title={tx("Специализации", "Spezialisierungen")}
        actions={
          <>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => void loadSpecializations(selectedSpecializationId)}
              disabled={specializationsLoading}
            >
              <RefreshCw
                className={cn("size-3.5", specializationsLoading && "animate-spin")}
              />
              {tx("Обновить", "Aktualisieren")}
            </Button>
            {canManage ? (
              <Button
                type="button"
                size="sm"
                onClick={() => setSpecializationSheet({})}
              >
                <Plus className="size-3.5" />
                {tx("Специализация", "Spezialisierung")}
              </Button>
            ) : null}
          </>
        }
      />

      {tabs}

      {specializationsError ? (
        <Banner tone="error" withIcon>
          {specializationsError}
        </Banner>
      ) : null}

      <div className="grid min-h-[620px] overflow-hidden rounded-lg border border-border/70 bg-card lg:min-h-0 lg:flex-1 lg:grid-cols-[380px_minmax(0,1fr)] xl:grid-cols-[420px_minmax(0,1fr)]">
        <aside className="flex min-h-0 flex-col overflow-hidden border-b border-border/70 lg:border-r lg:border-b-0">
          <div className="border-b border-border/70 p-3">
            <div className="relative">
              <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                className="h-10 rounded-lg bg-field pl-9 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
                placeholder={tx("Поиск специализации", "Spezialisierung suchen")}
                aria-label={tx("Поиск специализации", "Spezialisierung suchen")}
              />
            </div>
          </div>

          <div className="min-h-0 max-h-[280px] flex-1 overflow-y-auto overscroll-contain p-2 lg:max-h-none">
            {specializationsLoading ? (
              <div className="flex min-h-36 items-center justify-center text-muted-foreground">
                <LoaderCircle className="size-5 animate-spin" />
              </div>
            ) : filteredSpecializations.length === 0 ? (
              <div className="px-3 py-10 text-center text-sm text-muted-foreground">
                {tx("Специализации не найдены.", "Keine Spezialisierungen gefunden.")}
              </div>
            ) : (
              <div className="space-y-1">
                {filteredSpecializations.map((item) => {
                  const selected = item.id === selectedSpecializationId;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => setSelectedSpecializationId(item.id)}
                      className={cn(
                        "relative flex min-h-10 w-full min-w-0 items-center gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors pointer-coarse:min-h-11 lg:pointer-fine:min-h-0",
                        selected
                          ? "bg-muted/70 text-foreground before:absolute before:top-1.5 before:bottom-1.5 before:left-0 before:w-[3px] before:rounded-r-full before:bg-[var(--brand)]"
                          : "text-muted-foreground hover:bg-muted/45 hover:text-foreground",
                      )}
                    >
                      <BriefcaseMedical className="size-3.5 shrink-0" />
                      <span className="min-w-0 flex-1 truncate text-[13px] font-medium">
                        {specializationName(item, lang)}
                      </span>
                      <span
                        className="inline-flex shrink-0 items-center rounded-full border border-border/60 bg-background px-1.5 py-0.5 font-mono text-[9px] font-semibold tabular-nums text-foreground"
                        title={tx("Количество видов работ", "Anzahl der Leistungsarten")}
                      >
                        {item.work_type_count ?? 0}
                      </span>
                      {!item.is_active ? (
                        <span
                          className="size-2 shrink-0 rounded-full bg-slate-400"
                          title={tx("Неактивно", "Inaktiv")}
                        />
                      ) : null}
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        </aside>

        <main className="min-w-0 lg:flex lg:min-h-0 lg:flex-col lg:overflow-hidden">
          {!selectedSpecialization ? (
            <div className="flex min-h-[420px] items-center justify-center px-6 text-center text-sm text-muted-foreground">
              {tx(
                "Выберите специализацию.",
                "Wählen Sie eine Spezialisierung aus.",
              )}
            </div>
          ) : (
            <>
              <div className="flex flex-wrap items-start justify-between gap-3 border-b border-border/70 px-4 py-3.5 sm:px-5">
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="truncate text-base font-semibold text-foreground">
                      {specializationName(selectedSpecialization, lang)}
                    </h2>
                    {activeBadge(selectedSpecialization.is_active, tx)}
                  </div>
                  <p className="mt-1 text-xs text-muted-foreground">
                    {differingLanguageNames(selectedSpecialization).map((name) => `${name} · `)}
                    {tx("Порядок отображения", "Anzeigereihenfolge")}:{" "}
                    {selectedSpecialization.sort_order} ·{" "}
                    {tx("Шаблон анамнеза", "Anamnese-Vorlage")}:{" "}
                    {selectedSpecialization.anamnesis_template?.trim()
                      ? tx("задан", "hinterlegt")
                      : tx("нет", "keine")}
                  </p>
                </div>
                {canManage ? (
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      type="button"
                      variant="outline"
                      size="icon-sm"
                      className="size-10 min-h-10 min-w-10 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                      title={tx("Редактировать", "Bearbeiten")}
                      aria-label={tx("Редактировать специализацию", "Spezialisierung bearbeiten")}
                      onClick={() =>
                        setSpecializationSheet({ item: selectedSpecialization })
                      }
                    >
                      <Pencil />
                    </Button>
                    <Button
                      type="button"
                      variant="destructive"
                      size="icon-sm"
                      className="size-10 min-h-10 min-w-10 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                      title={tx("Удалить", "Löschen")}
                      aria-label={tx("Удалить специализацию", "Spezialisierung löschen")}
                      disabled={
                        busyAction ===
                        `specialization-delete-${selectedSpecialization.id}`
                      }
                      onClick={() =>
                        setPendingDelete({
                          kind: "specialization",
                          item: selectedSpecialization,
                        })
                      }
                    >
                      {busyAction ===
                      `specialization-delete-${selectedSpecialization.id}` ? (
                        <LoaderCircle className="animate-spin" />
                      ) : (
                        <Trash2 />
                      )}
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      className="min-h-10 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                      onClick={() => setWorkTypeSheet({})}
                    >
                      <Plus className="size-3.5" />
                      {tx("Вид работы", "Leistungsart")}
                    </Button>
                  </div>
                ) : null}
              </div>

              {workTypesError ? (
                <div className="p-4">
                  <Banner tone="error" withIcon>
                    {workTypesError}
                  </Banner>
                </div>
              ) : null}

              <div className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch]">
                <WorkTypesListSection
                  workTypes={workTypes}
                  workTypesLoading={workTypesLoading}
                  workTypesError={workTypesError}
                  canManage={canManage}
                  busyAction={busyAction}
                  lang={lang}
                  tx={tx}
                  onEdit={(item) => setWorkTypeSheet({ item })}
                  onChangeStatus={changeWorkTypeStatus}
                  onRequestDelete={(item) => setPendingDelete({ kind: "workType", item })}
                />
              </div>
            </>
          )}
        </main>
      </div>

      {specializationSheet ? (
        <SpecializationSheet
          key={specializationSheet.item?.id ?? "new-specialization"}
          item={specializationSheet.item}
          busy={busyAction.startsWith("specialization-")}
          tx={tx}
          onClose={() => setSpecializationSheet(null)}
          onSave={saveSpecialization}
        />
      ) : null}

      {workTypeSheet ? (
        <WorkTypeSheet
          key={workTypeSheet.item?.id ?? "new-work-type"}
          item={workTypeSheet.item}
          specializationId={selectedSpecializationId}
          specializations={specializations}
          lang={lang}
          busy={busyAction.startsWith("work-type-")}
          tx={tx}
          onClose={() => setWorkTypeSheet(null)}
          onSave={saveWorkType}
        />
      ) : null}

      <DirtyDismissConfirmDialog
        open={pendingDelete !== null}
        destructive
        title={tx("Удалить", "Löschen")}
        message={
          pendingDelete?.kind === "specialization"
            ? tx(
                `Удалить специализацию «${specializationName(pendingDelete.item, lang)}»?`,
                `Spezialisierung „${specializationName(pendingDelete.item, lang)}“ löschen?`,
              )
            : pendingDelete?.kind === "workType"
              ? tx(
                  `Удалить вид работы «${workTypeName(pendingDelete.item, lang)}»?`,
                  `Leistungsart „${workTypeName(pendingDelete.item, lang)}“ löschen?`,
                )
              : ""
        }
        cancelLabel={tx("Отмена", "Abbrechen")}
        confirmLabel={tx("Удалить", "Löschen")}
        confirmDisabled={busyAction.includes("-delete-")}
        onCancel={() => setPendingDelete(null)}
        onConfirm={() => {
          if (!pendingDelete) return;
          if (pendingDelete.kind === "specialization") {
            void confirmRemoveSpecialization(pendingDelete.item);
          } else {
            void confirmRemoveWorkType(pendingDelete.item);
          }
        }}
      />
    </div>
  );
}
