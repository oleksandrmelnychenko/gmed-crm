import { useEffect, useMemo, useState, type FormEvent } from "react";
import {
  ArrowDown,
  ArrowUp,
  BriefcaseBusiness,
  Hospital,
  LoaderCircle,
  Plus,
  TextAlignStart,
  Trash2,
  X,
} from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { Banner } from "@/components/record-workspace/recipes";
import { checkboxClass, textareaClass } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import type { Lang } from "@/lib/i18n";
import { parseMoneyInput } from "@/lib/money";
import { cn } from "@/lib/utils";
import type { SpecializationItem } from "@/pages/providers/model/types";
import {
  fetchProvidersBySpecializations,
  type SpecializationLinkedProvider,
  type SpecializationWorkType,
  type WorkTypeUpsertPayload,
} from "../data/specialization-work-types-api";
import {
  descriptionDraft,
  genericError,
  specializationName,
  workTypeDraft,
  type DescriptionDraft,
  type Translate,
} from "../model/specializations-catalog";
import {
  FormField,
  WorkTypeUpdatedAt,
  sheetInputClass,
  sheetSelectClass,
} from "./specializations-primitives";

export function WorkTypeSheet({
  item,
  specializationId,
  specializations,
  lang,
  busy,
  tx,
  onClose,
  onSave,
}: {
  item?: SpecializationWorkType;
  specializationId: string;
  specializations: SpecializationItem[];
  lang: Lang;
  busy: boolean;
  tx: Translate;
  onClose: () => void;
  onSave: (
    item: SpecializationWorkType | undefined,
    payload: WorkTypeUpsertPayload,
  ) => Promise<void>;
}) {
  const initialDraft = useMemo(
    () => workTypeDraft(item, specializationId),
    [item, specializationId],
  );
  const [draft, setDraft] = useState(initialDraft);
  const [error, setError] = useState("");
  const [linkedProviders, setLinkedProviders] = useState<
    SpecializationLinkedProvider[]
  >([]);
  const [linkedProvidersLoading, setLinkedProvidersLoading] = useState(false);
  const [linkedProvidersError, setLinkedProvidersError] = useState("");
  const dirty = JSON.stringify(draft) !== JSON.stringify(initialDraft);

  useEffect(() => {
    let active = true;
    queueMicrotask(() => {
      if (!active) return;
      setLinkedProvidersLoading(true);
      setLinkedProvidersError("");
    });
    void fetchProvidersBySpecializations(draft.specializationIds)
      .then((items) => {
        if (active) {
          setLinkedProviders(items);
        }
      })
      .catch(() => {
        if (active) {
          setLinkedProviders([]);
          setLinkedProvidersError(
            tx(
              "Не удалось загрузить связанных провайдеров.",
              "Zugeordnete Provider konnten nicht geladen werden.",
            ),
          );
        }
      })
      .finally(() => {
        if (active) {
          setLinkedProvidersLoading(false);
        }
      });

    return () => {
      active = false;
    };
  }, [draft.specializationIds, tx]);

  function addDescription() {
    setDraft((current) => ({
      ...current,
      descriptions: [
        ...current.descriptions,
        descriptionDraft(undefined, current.descriptions.length),
      ],
    }));
  }

  function updateDescription(
    key: string,
    patch: Partial<Omit<DescriptionDraft, "key">>,
  ) {
    setDraft((current) => ({
      ...current,
      descriptions: current.descriptions.map((description) =>
        description.key === key ? { ...description, ...patch } : description,
      ),
    }));
  }

  function removeDescription(key: string) {
    setDraft((current) => ({
      ...current,
      descriptions: current.descriptions.filter(
        (description) => description.key !== key,
      ),
    }));
  }

  function moveDescription(index: number, direction: -1 | 1) {
    setDraft((current) => {
      const targetIndex = index + direction;
      if (targetIndex < 0 || targetIndex >= current.descriptions.length) {
        return current;
      }
      const descriptions = [...current.descriptions];
      [descriptions[index], descriptions[targetIndex]] = [
        descriptions[targetIndex],
        descriptions[index],
      ];
      return {
        ...current,
        descriptions: descriptions.map((description, descriptionIndex) => ({
          ...description,
          sortOrder: (descriptionIndex + 1) * 10,
        })),
      };
    });
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || (item && !dirty)) return;
    setError("");
    const minPrice = parseMoneyInput(draft.minPriceEur);
    const maxPrice = parseMoneyInput(draft.maxPriceEur);

    if (
      !draft.nameDe.trim() ||
      !draft.nameRu.trim() ||
      !draft.nameEn.trim() ||
      !draft.nameEs.trim()
    ) {
      setError(
        tx(
          "Заполните названия DE, RU, EN и ES.",
          "Füllen Sie die Bezeichnungen DE, RU, EN und ES aus.",
        ),
      );
      return;
    }
    if (
      item &&
      (draft.specializationIds.length === 0 ||
        draft.specializationIds.some(
          (selectedId) =>
            !specializations.some(
              (specialization) => specialization.id === selectedId,
            ),
        ))
    ) {
      setError(
        tx(
          "Выберите специализацию.",
          "Wählen Sie eine Spezialisierung aus.",
        ),
      );
      return;
    }
    if (
      !Number.isFinite(minPrice) ||
      !Number.isFinite(maxPrice) ||
      minPrice < 0 ||
      maxPrice < minPrice
    ) {
      setError(
        tx(
          "Проверьте диапазон цен: максимум не может быть меньше минимума.",
          "Prüfen Sie die Preisspanne: Der Höchstpreis darf nicht unter dem Mindestpreis liegen.",
        ),
      );
      return;
    }
    if (draft.descriptions.some((description) => !description.body.trim())) {
      setError(
        tx(
          "Заполните или удалите пустые описания.",
          "Füllen oder entfernen Sie leere Beschreibungen.",
        ),
      );
      return;
    }

    const descriptions = draft.descriptions.map((description, index) => ({
      ...(description.id ? { id: description.id } : {}),
      language_code: description.languageCode,
      body: description.body.trim(),
      sort_order: description.sortOrder || (index + 1) * 10,
      is_active: description.isActive,
    }));

    try {
      await onSave(item, {
        ...(item ? { specialization_ids: draft.specializationIds } : {}),
        name_de: draft.nameDe.trim(),
        name_ru: draft.nameRu.trim(),
        name_en: draft.nameEn.trim(),
        name_es: draft.nameEs.trim(),
        min_price_eur: minPrice,
        max_price_eur: maxPrice,
        duration_hours: Number.parseInt(draft.durationHours, 10),
        sort_order: Number.parseInt(draft.sortOrder, 10) || 1000,
        is_active: draft.isActive,
        descriptions,
      });
    } catch (nextError) {
      setError(genericError(nextError, tx));
    }
  }

  const title = item
    ? tx("Редактировать вид работы", "Leistungsart bearbeiten")
    : tx("Новый вид работы", "Neue Leistungsart");
  const selectedSpecializationIds = new Set(draft.specializationIds);
  const specializationsById = new Map(
    specializations.map((specialization) => [specialization.id, specialization]),
  );

  return (
    <Sheet open requireChanges={Boolean(item)} dirty={dirty} onOpenChange={(open) => !open && onClose()}>
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[min(94vw,42rem)] data-[side=right]:md:max-w-[min(90vw,48rem)] data-[side=right]:lg:max-w-[min(68vw,56rem)]"
      >
        <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col">
          <AdminSheetScaffold
            icon={BriefcaseBusiness}
            title={title}
            footer={
              <SheetFormFooter
                cancelLabel={tx("Отмена", "Abbrechen")}
                submitLabel={tx("Сохранить", "Speichern")}
                submittingLabel={tx("Сохранение...", "Wird gespeichert...")}
                submitting={busy}
                onCancel={onClose}
              />
            }
          >
            <div className="space-y-5">
              {error ? (
                <Banner tone="error" withIcon>
                  {error}
                </Banner>
              ) : null}

              {item ? (
                <div className="space-y-4">
                  <WorkTypeUpdatedAt value={item.updated_at} lang={lang} />
                  <FormField
                    label={tx("Специализации", "Spezialisierungen")}
                    required
                  >
                    <NativeComboboxSelect
                      value=""
                      onChange={(event) => {
                        const selectedId = event.target.value;
                        if (!selectedId) return;
                        setDraft((current) =>
                          current.specializationIds.includes(selectedId)
                            ? current
                            : {
                                ...current,
                                specializationIds: [
                                  ...current.specializationIds,
                                  selectedId,
                                ],
                              },
                        );
                      }}
                      className={sheetSelectClass}
                    >
                      <option value="">
                        {tx("Добавить специализацию", "Spezialisierung hinzufügen")}
                      </option>
                      {specializations
                        .filter(
                          (specialization) =>
                            !selectedSpecializationIds.has(specialization.id),
                        )
                        .map((specialization) => (
                          <option key={specialization.id} value={specialization.id}>
                            {specializationName(specialization, lang)}
                            {!specialization.is_active
                              ? ` (${tx("неактивна", "inaktiv")})`
                              : ""}
                          </option>
                        ))}
                    </NativeComboboxSelect>
                    <div className="flex min-h-9 flex-wrap gap-1.5 pt-2">
                      {draft.specializationIds.map((selectedId) => {
                        const specialization = specializationsById.get(selectedId);
                        return (
                          <Badge
                            key={selectedId}
                            variant="secondary"
                            className="h-auto min-h-9 max-w-full gap-1.5 rounded-full py-1 pl-2.5 pr-1 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8 lg:pointer-fine:py-0"
                          >
                            <span className="truncate">
                              {specialization
                                ? specializationName(specialization, lang)
                                : selectedId}
                            </span>
                            <button
                              type="button"
                              disabled={draft.specializationIds.length === 1}
                              onClick={() =>
                                setDraft((current) => ({
                                  ...current,
                                  specializationIds:
                                    current.specializationIds.filter(
                                      (id) => id !== selectedId,
                                    ),
                                }))
                              }
                              className="inline-flex size-7 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-background hover:text-foreground disabled:cursor-not-allowed disabled:opacity-40 pointer-coarse:size-9 lg:pointer-fine:size-5"
                              title={tx(
                                "Убрать привязку",
                                "Zuordnung entfernen",
                              )}
                              aria-label={tx(
                                "Убрать специализацию",
                                "Spezialisierung entfernen",
                              )}
                            >
                              <X className="size-3.5 lg:pointer-fine:size-3" />
                            </button>
                          </Badge>
                        );
                      })}
                    </div>
                  </FormField>
                  <FormField label={tx("Технический код", "Technischer Code")}>
                    <Input
                      value={draft.code}
                      className={cn(sheetInputClass, "font-mono")}
                      readOnly
                      disabled
                    />
                  </FormField>
                </div>
              ) : null}

              <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                <FormField label={tx("Название DE", "Bezeichnung DE")} required>
                  <Input
                    value={draft.nameDe}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        nameDe: event.target.value,
                      }))
                    }
                    className={sheetInputClass}
                    required
                    autoFocus
                  />
                </FormField>
                <FormField label={tx("Название RU", "Bezeichnung RU")} required>
                  <Input
                    value={draft.nameRu}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        nameRu: event.target.value,
                      }))
                    }
                    className={sheetInputClass}
                    required
                  />
                </FormField>
                <FormField label={tx("Название EN", "Bezeichnung EN")} required>
                  <Input
                    value={draft.nameEn}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        nameEn: event.target.value,
                      }))
                    }
                    className={sheetInputClass}
                    required
                  />
                </FormField>
                <FormField label={tx("Название ES", "Bezeichnung ES")} required>
                  <Input
                    value={draft.nameEs}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        nameEs: event.target.value,
                      }))
                    }
                    className={sheetInputClass}
                    required
                  />
                </FormField>
                <FormField label={tx("Минимум, EUR", "Minimum, EUR")} required>
                  <MoneyInput
                    allowZero
                    value={draft.minPriceEur}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        minPriceEur: event.target.value,
                      }))
                    }
                    className={cn(sheetInputClass, "font-mono tabular-nums")}
                    required
                  />
                </FormField>
                <FormField label={tx("Максимум, EUR", "Maximum, EUR")} required>
                  <MoneyInput
                    allowZero
                    value={draft.maxPriceEur}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        maxPriceEur: event.target.value,
                      }))
                    }
                    className={cn(sheetInputClass, "font-mono tabular-nums")}
                    required
                  />
                </FormField>
                <FormField
                  label={tx("Длительность, часов", "Dauer, Stunden")}
                  required
                >
                  <NativeComboboxSelect
                    value={draft.durationHours}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        durationHours: event.target.value,
                      }))
                    }
                    className={sheetSelectClass}
                    required
                  >
                    {Array.from({ length: 100 }, (_, index) => index + 1).map(
                      (hours) => (
                        <option key={hours} value={hours}>
                          {hours}
                        </option>
                      ),
                    )}
                  </NativeComboboxSelect>
                </FormField>
                <FormField
                  label={tx("Порядок отображения", "Anzeigereihenfolge")}
                >
                  <Input
                    type="number"
                    min="0"
                    step="1"
                    value={draft.sortOrder}
                    onChange={(event) =>
                      setDraft((current) => ({
                        ...current,
                        sortOrder: event.target.value,
                      }))
                    }
                    className={sheetInputClass}
                  />
                </FormField>
              </div>

              <div className="flex items-center gap-2 text-sm text-foreground">
                <input
                  type="checkbox"
                  aria-label={tx("Активен", "Aktiv")}
                  checked={draft.isActive}
                  onChange={(event) =>
                    setDraft((current) => ({
                      ...current,
                      isActive: event.target.checked,
                    }))
                  }
                  className={checkboxClass}
                />
                {tx("Активен", "Aktiv")}
              </div>

              <section className="border-t border-border/70 pt-4">
                <div className="flex items-center justify-between gap-3">
                  <h3 className="text-sm font-semibold text-foreground">
                    <SectionHeading icon={TextAlignStart}>
                      {tx("Описания", "Beschreibungen")}
                    </SectionHeading>
                  </h3>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={addDescription}
                  >
                    <Plus className="size-3.5" />
                    {tx("Описание", "Beschreibung")}
                  </Button>
                </div>

                {draft.descriptions.length === 0 ? (
                  <div className="mt-3 border-t border-dashed border-border/70 py-8 text-center text-sm text-muted-foreground">
                    {tx("Описания не добавлены.", "Keine Beschreibungen angelegt.")}
                  </div>
                ) : (
                  <div className="mt-3 divide-y divide-border/70 border-y border-border/70">
                    {draft.descriptions.map((description, index) => (
                      <div
                        key={description.key}
                        className="grid gap-3 py-4 md:grid-cols-[150px_minmax(0,1fr)_auto]"
                      >
                        <div className="space-y-3">
                          <FormField label={tx("Язык", "Sprache")}>
                            <NativeComboboxSelect
                              value={description.languageCode}
                              onChange={(event) =>
                                updateDescription(description.key, {
                                  languageCode: event.target.value,
                                })
                              }
                              className={sheetSelectClass}
                              aria-label={tx("Язык описания", "Beschreibungssprache")}
                            >
                              <option value="de">Deutsch</option>
                              <option value="ru">Русский</option>
                              <option value="en">English</option>
                              <option value="es">Español</option>
                            </NativeComboboxSelect>
                          </FormField>
                          <div className="flex items-center gap-2 text-xs text-muted-foreground">
                            <input
                              type="checkbox"
                              aria-label={`${tx("Активно", "Aktiv")} · ${description.languageCode}`}
                              checked={description.isActive}
                              onChange={(event) =>
                                updateDescription(description.key, {
                                  isActive: event.target.checked,
                                })
                              }
                              className={checkboxClass}
                            />
                            {tx("Активно", "Aktiv")}
                          </div>
                        </div>

                        <FormField
                          label={`${tx("Текст", "Text")} ${index + 1}`}
                          required
                        >
                          <textarea
                            value={description.body}
                            onChange={(event) =>
                              updateDescription(description.key, {
                                body: event.target.value,
                              })
                            }
                            className={cn(textareaClass, "min-h-28 resize-y bg-card")}
                            required
                          />
                        </FormField>

                        <div className="flex items-start gap-1.5 pt-2 md:flex-col md:pt-5">
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            className="size-10 min-h-10 min-w-10 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                            title={tx("Переместить вверх", "Nach oben")}
                            aria-label={tx("Переместить описание вверх", "Beschreibung nach oben")}
                            disabled={index === 0}
                            onClick={() => moveDescription(index, -1)}
                          >
                            <ArrowUp />
                          </Button>
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            className="size-10 min-h-10 min-w-10 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                            title={tx("Переместить вниз", "Nach unten")}
                            aria-label={tx("Переместить описание вниз", "Beschreibung nach unten")}
                            disabled={index === draft.descriptions.length - 1}
                            onClick={() => moveDescription(index, 1)}
                          >
                            <ArrowDown />
                          </Button>
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            className="size-10 min-h-10 min-w-10 text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                            title={tx("Удалить", "Löschen")}
                            aria-label={tx("Удалить описание", "Beschreibung löschen")}
                            onClick={() => removeDescription(description.key)}
                          >
                            <Trash2 />
                          </Button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </section>
              <section className="border-t border-border/70 pt-4">
                <div className="flex items-center justify-between gap-3">
                  <h3 className="text-sm font-semibold text-foreground">
                    <SectionHeading icon={Hospital}>
                      {tx("Провайдеры", "Provider")}
                    </SectionHeading>
                  </h3>
                  <span className="font-mono text-xs tabular-nums text-muted-foreground">
                    {linkedProviders.length}
                  </span>
                </div>

                {linkedProvidersLoading ? (
                  <div className="mt-3 flex min-h-20 items-center justify-center text-muted-foreground">
                    <LoaderCircle className="size-4 animate-spin" />
                  </div>
                ) : linkedProvidersError ? (
                  <div className="mt-3">
                    <Banner tone="error" withIcon>
                      {linkedProvidersError}
                    </Banner>
                  </div>
                ) : linkedProviders.length === 0 ? (
                  <p className="mt-3 border-y border-dashed border-border/70 py-6 text-center text-sm text-muted-foreground">
                    {tx(
                      "К выбранным специализациям провайдеры не привязаны.",
                      "Den ausgewählten Spezialisierungen sind keine Provider zugeordnet.",
                    )}
                  </p>
                ) : (
                  <div className="mt-3 max-h-64 divide-y divide-border/60 overflow-y-auto overscroll-contain border-y border-border/70">
                    {linkedProviders.map((provider) => (
                      <div
                        key={provider.id}
                        className="flex min-w-0 items-start justify-between gap-4 px-1 py-2.5"
                      >
                        <div className="min-w-0">
                          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                            <p className="min-w-0 truncate text-sm font-semibold text-foreground">
                              {provider.name}
                            </p>
                            <Badge
                              variant="outline"
                              className="rounded-full border-sky-200 bg-sky-50 px-2 py-0.5 text-[11px] font-medium text-sky-700"
                            >
                              {provider.provider_type === "medical"
                                ? tx("Медицинский", "Medizinisch")
                                : tx("Немедицинский", "Nicht medizinisch")}
                            </Badge>
                          </div>
                          {provider.address_city || !provider.is_active ? (
                            <p className="mt-0.5 text-xs text-muted-foreground">
                              {provider.address_city ?? ""}
                              {!provider.is_active
                                ? `${provider.address_city ? " · " : ""}${tx("неактивен", "inaktiv")}`
                                : ""}
                            </p>
                          ) : null}
                        </div>
                        <div className="flex max-w-[50%] flex-wrap justify-end gap-1">
                          {provider.specialization_ids.map(
                            (providerSpecializationId) => {
                              const specialization = specializations.find(
                                (candidate) =>
                                  candidate.id === providerSpecializationId,
                              );
                              return (
                                <Badge
                                  key={providerSpecializationId}
                                  variant="outline"
                                  className="max-w-full rounded-full px-2 py-0.5 text-[11px]"
                                >
                                  <span className="truncate">
                                    {specialization
                                      ? specializationName(specialization, lang)
                                      : providerSpecializationId}
                                  </span>
                                </Badge>
                              );
                            },
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </section>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
