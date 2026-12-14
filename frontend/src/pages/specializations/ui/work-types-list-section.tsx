import { LoaderCircle, Pencil, Trash2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { SpecializationWorkType } from "../data/specialization-work-types-api";
import {
  formatPriceRange,
  workTypeDescription,
  workTypeName,
  type Translate,
} from "../model/specializations-catalog";
import { secondaryName } from "../specialization-names";
import { WorkTypeUpdatedAt, activeBadge } from "./specializations-primitives";

export function WorkTypesListSection({
  workTypes,
  workTypesLoading,
  workTypesError,
  canManage,
  busyAction,
  lang,
  tx,
  onEdit,
  onChangeStatus,
  onRequestDelete,
}: {
  workTypes: SpecializationWorkType[];
  workTypesLoading: boolean;
  workTypesError: string;
  canManage: boolean;
  busyAction: string;
  lang: Lang;
  tx: Translate;
  onEdit: (item: SpecializationWorkType) => void;
  onChangeStatus: (item: SpecializationWorkType, isActive: boolean) => Promise<void>;
  onRequestDelete: (item: SpecializationWorkType) => void;
}) {
  if (workTypesLoading) {
    return (
      <div className="flex min-h-52 items-center justify-center text-muted-foreground">
        <LoaderCircle className="size-5 animate-spin" />
      </div>
    );
  }

  if (workTypes.length === 0 && !workTypesError) {
    return (
      <div className="flex min-h-52 items-center justify-center px-6 text-center text-sm text-muted-foreground">
        {tx(
          "Виды работ ещё не добавлены.",
          "Noch keine Leistungsarten angelegt.",
        )}
      </div>
    );
  }

  return (
    <>
      <ul className="space-y-2.5 p-3 md:hidden">
        {workTypes.map((item) => {
          const titleText = workTypeName(item, lang);
          const altName = secondaryName(
            titleText,
            lang === "ru" ? item.name_de : item.name_ru,
          );
          const descText = workTypeDescription(item, lang);
          const titleContent = (
            <>
              <span className="block text-sm font-semibold text-foreground break-words">
                {titleText}
              </span>
              {altName ? (
                <span className="mt-0.5 block text-xs text-muted-foreground break-words">
                  {altName}
                </span>
              ) : null}
              {descText ? (
                <span className="mt-1 line-clamp-2 block text-xs leading-4 text-muted-foreground">
                  {descText}
                </span>
              ) : null}
              <span className="mt-1 block font-mono text-[11px] text-muted-foreground break-all">
                {item.code} ·{" "}
                {tx("порядок отображения", "Anzeigereihenfolge")}{" "}
                {item.sort_order} · {item.duration_hours}{" "}
                {tx("ч.", "Std.")}
              </span>
            </>
          );
          return (
            <li key={item.id}>
              <article className="rounded-xl border border-border/70 bg-card p-3 shadow-xs transition-colors">
                <div className="min-w-0">
                  {canManage ? (
                    <button
                      type="button"
                      onClick={() => onEdit(item)}
                      className="block w-full min-w-0 cursor-pointer rounded-md text-left transition-colors active:bg-muted/35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      {titleContent}
                    </button>
                  ) : (
                    titleContent
                  )}
                </div>

                <dl className="mt-3 grid grid-cols-2 gap-x-3 gap-y-2.5 border-t border-border/60 pt-2.5">
                  <div className="min-w-0">
                    <dt className="text-[11px] font-medium text-muted-foreground">
                      {tx("Диапазон, EUR", "Preisspanne, EUR")}
                    </dt>
                    <dd className="mt-0.5 space-y-0.5">
                      <p className="font-mono text-xs font-medium tabular-nums text-foreground">
                        {formatPriceRange(item)}
                      </p>
                      <WorkTypeUpdatedAt value={item.updated_at} lang={lang} />
                    </dd>
                  </div>
                  <div className="min-w-0">
                    <dt className="text-[11px] font-medium text-muted-foreground">
                      {tx("Описания", "Beschreibungen")}
                    </dt>
                    <dd className="mt-0.5 font-mono text-xs font-medium tabular-nums text-foreground">
                      {item.descriptions.length}
                    </dd>
                  </div>
                  <div className="col-span-2 min-w-0">
                    <dt className="text-[11px] font-medium text-muted-foreground">
                      {tx("Статус", "Status")}
                    </dt>
                    <dd className="mt-1">
                      {canManage ? (
                        <NativeComboboxSelect
                          aria-label={tx(
                            `Статус вида работы «${titleText}»`,
                            `Status der Leistungsart „${titleText}“`,
                          )}
                          value={item.is_active ? "active" : "inactive"}
                          disabled={busyAction.startsWith("work-type-")}
                          onChange={(event) => {
                            void onChangeStatus(
                              item,
                              event.target.value === "active",
                            );
                          }}
                          className={cn(
                            "h-10 w-full min-w-0 rounded-lg px-2.5 text-base font-semibold pointer-coarse:h-11 pointer-coarse:text-base",
                            item.is_active
                              ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                              : "border-border bg-muted text-muted-foreground",
                          )}
                        >
                          <option value="active">{tx("Активно", "Aktiv")}</option>
                          <option value="inactive">{tx("Неактивно", "Inaktiv")}</option>
                        </NativeComboboxSelect>
                      ) : (
                        <span>{activeBadge(item.is_active, tx)}</span>
                      )}
                    </dd>
                  </div>
                </dl>

                {canManage ? (
                  <div className="mt-3 flex flex-wrap items-center justify-end gap-2 border-t border-border/60 pt-2.5">
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="min-h-10 gap-1.5 pointer-coarse:min-h-11"
                      aria-label={tx("Редактировать вид работы", "Leistungsart bearbeiten")}
                      onClick={() => onEdit(item)}
                    >
                      <Pencil className="size-3.5" />
                      {tx("Редактировать", "Bearbeiten")}
                    </Button>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="min-h-10 gap-1.5 border-destructive/30 text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:min-h-11"
                      aria-label={tx("Удалить вид работы", "Leistungsart löschen")}
                      disabled={busyAction === `work-type-delete-${item.id}`}
                      onClick={() => onRequestDelete(item)}
                    >
                      {busyAction === `work-type-delete-${item.id}` ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : (
                        <Trash2 className="size-3.5" />
                      )}
                      {tx("Удалить", "Löschen")}
                    </Button>
                  </div>
                ) : null}
              </article>
            </li>
          );
        })}
      </ul>

      <div className="hidden overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] md:block">
        <div className="grid min-w-[720px] grid-cols-[minmax(220px,1.5fr)_190px_110px_108px_92px] gap-3 border-b border-border/60 bg-muted/25 px-5 py-2 text-[11px] font-semibold text-muted-foreground">
          <span>{tx("Вид работы", "Leistungsart")}</span>
          <span>{tx("Диапазон, EUR", "Preisspanne, EUR")}</span>
          <span className="text-right">{tx("Описания", "Beschreibungen")}</span>
          <span>{tx("Статус", "Status")}</span>
          <span className="text-right">
            <span className="sr-only">{tx("Действия", "Aktionen")}</span>
          </span>
        </div>

        <div className="min-w-[720px] divide-y divide-border/60">
          {workTypes.map((item) => (
            <div
              key={item.id}
              role={canManage ? "button" : undefined}
              tabIndex={canManage ? 0 : undefined}
              aria-label={
                canManage
                  ? tx("Редактировать вид работы", "Leistungsart bearbeiten")
                  : undefined
              }
              onClick={() => {
                if (canManage) onEdit(item);
              }}
              onKeyDown={(event) => {
                if (
                  !canManage ||
                  event.target !== event.currentTarget ||
                  (event.key !== "Enter" && event.key !== " ")
                ) {
                  return;
                }
                event.preventDefault();
                onEdit(item);
              }}
              className={cn(
                "grid grid-cols-[minmax(220px,1.5fr)_190px_110px_108px_92px] items-center gap-3 px-5 py-3 transition-colors hover:bg-muted/25",
                canManage &&
                  "cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--brand)] focus-visible:ring-inset",
              )}
            >
              <div className="min-w-0">
                <p className="truncate text-sm font-semibold text-foreground">
                  {workTypeName(item, lang)}
                </p>
                {secondaryName(
                  workTypeName(item, lang),
                  lang === "ru" ? item.name_de : item.name_ru,
                ) ? (
                  <p className="mt-0.5 truncate text-xs text-muted-foreground">
                    {secondaryName(
                      workTypeName(item, lang),
                      lang === "ru" ? item.name_de : item.name_ru,
                    )}
                  </p>
                ) : null}
                {workTypeDescription(item, lang) ? (
                  <p
                    className="mt-1 line-clamp-2 text-xs leading-4 text-muted-foreground"
                    title={workTypeDescription(item, lang)}
                  >
                    {workTypeDescription(item, lang)}
                  </p>
                ) : null}
                <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
                  {item.code} ·{" "}
                  {tx("порядок отображения", "Anzeigereihenfolge")}{" "}
                  {item.sort_order} · {item.duration_hours}{" "}
                  {tx("ч.", "Std.")}
                </p>
              </div>
              <div className="space-y-1">
                <p className="font-mono text-sm tabular-nums text-foreground">
                  {formatPriceRange(item)}
                </p>
                <WorkTypeUpdatedAt value={item.updated_at} lang={lang} />
              </div>
              <span className="text-right font-mono text-sm tabular-nums text-muted-foreground">
                {item.descriptions.length}
              </span>
              {canManage ? (
                <NativeComboboxSelect
                  aria-label={tx(
                    `Статус вида работы «${workTypeName(item, lang)}»`,
                    `Status der Leistungsart „${workTypeName(item, lang)}“`,
                  )}
                  value={item.is_active ? "active" : "inactive"}
                  disabled={busyAction.startsWith("work-type-")}
                  onClick={(event) => event.stopPropagation()}
                  onChange={(event) => {
                    event.stopPropagation();
                    void onChangeStatus(
                      item,
                      event.target.value === "active",
                    );
                  }}
                  className={cn(
                    "h-10 w-full min-w-0 rounded-full px-2 text-base font-semibold pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-[11px]",
                    item.is_active
                      ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                      : "border-border bg-muted text-muted-foreground",
                  )}
                >
                  <option value="active">{tx("Активно", "Aktiv")}</option>
                  <option value="inactive">{tx("Неактивно", "Inaktiv")}</option>
                </NativeComboboxSelect>
              ) : (
                <span>{activeBadge(item.is_active, tx)}</span>
              )}
              <div className="flex justify-end gap-1">
                {canManage ? (
                  <>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      className="size-10 min-h-10 min-w-10 pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                      title={tx("Редактировать", "Bearbeiten")}
                      aria-label={tx("Редактировать вид работы", "Leistungsart bearbeiten")}
                      onClick={(event) => {
                        event.stopPropagation();
                        onEdit(item);
                      }}
                    >
                      <Pencil />
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      className="size-10 min-h-10 min-w-10 text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
                      title={tx("Удалить", "Löschen")}
                      aria-label={tx("Удалить вид работы", "Leistungsart löschen")}
                      disabled={busyAction === `work-type-delete-${item.id}`}
                      onClick={(event) => {
                        event.stopPropagation();
                        onRequestDelete(item);
                      }}
                    >
                      {busyAction === `work-type-delete-${item.id}` ? (
                        <LoaderCircle className="animate-spin" />
                      ) : (
                        <Trash2 />
                      )}
                    </Button>
                  </>
                ) : (
                  <span className="text-xs text-muted-foreground">-</span>
                )}
              </div>
            </div>
          ))}
        </div>
      </div>
    </>
  );
}
