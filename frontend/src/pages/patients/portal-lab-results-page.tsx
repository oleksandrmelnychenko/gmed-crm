import { Fragment, memo, useCallback, useDeferredValue, useEffect, useMemo, useState } from "react";
import {
  Activity,
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  LineChart as LineChartIcon,
  RefreshCw,
  Search,
  Droplet,
  X,
} from "lucide-react";

import { ScreenTranslateButton, ScreenTranslationDisclaimer, useScreenTranslation } from "@/components/screen-translation";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner, CountBadge, EmptyCell, PageHeader, TabLoader, TabShell, tokens } from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { portalText, usePortalLang, type PortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";
import {
  analyteSeriesKey,
  buildLabAnalyteSeries,
  buildLabCategoryGroups,
  buildLabMatrix,
  formatLabDate,
  isAbnormalLabFlag,
  sortLabResultsFlat,
  type LabSortMode,
  type PortalLabAnalyteSeries,
  type PortalLabMatrix,
  type PortalLabMatrixRow,
  type PortalLabResult,
} from "./model/portal-lab-results-model";
import { PortalLabChart } from "./ui/portal-lab-chart";

type ClinicalLabsPayload = {
  lab_results?: PortalLabResult[];
};

const AUTO_COLLAPSE_THRESHOLD = 24;
const CATEGORY_BATCH_SIZE = 25;
const FLAT_BATCH_SIZE = 30;

export function portalLabResultsText(lang: PortalLang) {
  return portalText(lang, {
    ru: {
      title: "Анализы",
      refresh: "Обновить",
      loadError: "Не удалось загрузить результаты анализов",
      empty: "Результатов анализов пока нет.",
      noMatches: "По выбранным фильтрам ничего не найдено.",
      searchPlaceholder: "Поиск показателя, категории или лаборатории…",
      clearSearch: "Очистить поиск",
      sortLabel: "Сортировка",
      sortCategory: "По категории",
      sortDate: "По дате",
      sortAnalyte: "По показателю",
      allCategories: "Все категории",
      abnormalOnly: "Отклонения",
      expandAll: "Развернуть все",
      collapseAll: "Свернуть все",
      chartHeading: "Динамика и референсы",
      chartHide: "Скрыть график",
      chartShow: "Показать график",
      openChart: "Показать график",
      closeChart: "Скрыть график",
      colParameter: "Показатель",
      colResult: "Результат",
      colReference: "Референс",
      colDate: "Дата",
      colLab: "Лаборатория",
      showMore: (n: number, left: number) => `Показать ещё ${n} (осталось ${left})`,
      showAll: (total: number) => `Показать все (${total})`,
      abnormalBadge: (n: number) => `${n} откл.`,
      categoriesCount: (n: number) => `${n} кат.`,
      totalResults: (n: number) => `Всего: ${n}`,
    },
    de: {
      title: "Laborwerte",
      refresh: "Aktualisieren",
      loadError: "Die Laborwerte konnten nicht geladen werden",
      empty: "Noch keine Laborwerte hinterlegt.",
      noMatches: "Keine Treffer für die gewählten Filter.",
      searchPlaceholder: "Parameter, Kategorie oder Labor suchen…",
      clearSearch: "Suche leeren",
      sortLabel: "Sortierung",
      sortCategory: "Nach Kategorie",
      sortDate: "Nach Datum",
      sortAnalyte: "Nach Parameter",
      allCategories: "Alle Kategorien",
      abnormalOnly: "Auffällig",
      expandAll: "Alle aufklappen",
      collapseAll: "Alle zuklappen",
      chartHeading: "Verlauf & Referenzbereiche",
      chartHide: "Diagramm ausblenden",
      chartShow: "Diagramm anzeigen",
      openChart: "Diagramm anzeigen",
      closeChart: "Diagramm schließen",
      colParameter: "Parameter",
      colResult: "Ergebnis",
      colReference: "Referenz",
      colDate: "Datum",
      colLab: "Labor",
      showMore: (n: number, left: number) => `${n} weitere laden (noch ${left})`,
      showAll: (total: number) => `Alle anzeigen (${total})`,
      abnormalBadge: (n: number) => `${n} auff.`,
      categoriesCount: (n: number) => `${n} Kat.`,
      totalResults: (n: number) => `Gesamt: ${n}`,
    },
    en: {
      title: "Lab results",
      refresh: "Refresh",
      loadError: "Failed to load lab results",
      empty: "No lab results yet.",
      noMatches: "No lab results match the current filter.",
      searchPlaceholder: "Search parameter, category, or laboratory…",
      clearSearch: "Clear search",
      sortLabel: "Sort",
      sortCategory: "By category",
      sortDate: "By date",
      sortAnalyte: "By parameter",
      allCategories: "All categories",
      abnormalOnly: "Out of range",
      expandAll: "Expand all",
      collapseAll: "Collapse all",
      chartHeading: "Trends & reference ranges",
      chartHide: "Hide chart",
      chartShow: "Show chart",
      openChart: "Show chart",
      closeChart: "Hide chart",
      colParameter: "Parameter",
      colResult: "Result",
      colReference: "Reference",
      colDate: "Date",
      colLab: "Laboratory",
      showMore: (n: number, left: number) => `Load ${n} more (${left} left)`,
      showAll: (total: number) => `Show all (${total})`,
      abnormalBadge: (n: number) => `${n} abnormal`,
      categoriesCount: (n: number) => `${n} groups`,
      totalResults: (n: number) => `Total: ${n}`,
    },
    es: {
      title: "Análisis de laboratorio",
      refresh: "Actualizar",
      loadError: "No se pudieron cargar los análisis",
      empty: "Aún no hay resultados de laboratorio.",
      noMatches: "No hay resultados para los filtros seleccionados.",
      searchPlaceholder: "Buscar parámetro, categoría o laboratorio…",
      clearSearch: "Limpiar búsqueda",
      sortLabel: "Ordenar",
      sortCategory: "Por categoría",
      sortDate: "Por fecha",
      sortAnalyte: "Por parámetro",
      allCategories: "Todas las categorías",
      abnormalOnly: "Fuera de rango",
      expandAll: "Expandir todo",
      collapseAll: "Contraer todo",
      chartHeading: "Evolución y rangos de referencia",
      chartHide: "Ocultar gráfico",
      chartShow: "Mostrar gráfico",
      openChart: "Mostrar gráfico",
      closeChart: "Ocultar gráfico",
      colParameter: "Parámetro",
      colResult: "Resultado",
      colReference: "Referencia",
      colDate: "Fecha",
      colLab: "Laboratorio",
      showMore: (n: number, left: number) => `Cargar ${n} más (quedan ${left})`,
      showAll: (total: number) => `Ver todos (${total})`,
      abnormalBadge: (n: number) => `${n} alt.`,
      categoriesCount: (n: number) => `${n} cat.`,
      totalResults: (n: number) => `Total: ${n}`,
    },
  });
}

function labFlagClass(flag: string): string {
  if (flag === "normal") return "text-emerald-700 dark:text-emerald-400";
  if (isAbnormalLabFlag(flag)) return "text-rose-700 dark:text-rose-400";
  return "text-foreground";
}

function labFlagArrow(flag: string): string {
  if (flag === "high") return " ↑";
  if (flag === "low") return " ↓";
  return "";
}

const LAB_HEAD_CELL_CLASS = "px-2.5 py-1.5 text-[11px] font-medium text-muted-foreground";
const LAB_BODY_CELL_CLASS = "px-2.5 py-1.5 align-middle text-xs leading-snug text-foreground";

type PortalLabRowProps = {
  item: PortalLabResult;
  series: PortalLabAnalyteSeries | null;
  chartOpen: boolean;
  showCategoryTag: boolean;
  portalLang: PortalLang;
  analyteLabel: string;
  panelLabel: string | null;
  colReferenceLabel: string;
  openChartLabel: string;
  closeChartLabel: string;
  onToggleRowChart: (row: PortalLabResult) => void;
};

const PortalLabMobileRow = memo(function PortalLabMobileRow({
  item,
  series,
  chartOpen,
  showCategoryTag,
  portalLang,
  analyteLabel,
  panelLabel,
  colReferenceLabel,
  openChartLabel,
  closeChartLabel,
  onToggleRowChart,
}: PortalLabRowProps) {
  return (
    <div className="px-3 py-2 [content-visibility:auto] [contain-intrinsic-size:auto_64px]">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <p className="text-[13px] font-medium leading-snug text-foreground [overflow-wrap:anywhere]">
            {analyteLabel}
          </p>
          <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-muted-foreground">
            <span className="tabular-nums">{formatLabDate(item.measured_at)}</span>
            {showCategoryTag && panelLabel ? (
              <span className="rounded bg-muted px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
                {panelLabel}
              </span>
            ) : null}
            {item.reference_text ? (
              <span className="font-mono tabular-nums">
                {colReferenceLabel}: {item.reference_text}
              </span>
            ) : null}
            {item.laboratory_name ? (
              <span className="truncate">{item.laboratory_name}</span>
            ) : null}
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          <span
            className={cn(
              "font-mono text-[13px] font-semibold tabular-nums",
              labFlagClass(item.abnormal_flag),
            )}
          >
            {item.result_text}
            {item.unit ? ` ${item.unit}` : ""}
            {labFlagArrow(item.abnormal_flag)}
          </span>
          {series ? (
            <button
              type="button"
              onClick={() => onToggleRowChart(item)}
              aria-label={chartOpen ? closeChartLabel : openChartLabel}
              aria-expanded={chartOpen}
              className={cn(
                "inline-flex size-8 items-center justify-center rounded-md border transition-colors pointer-coarse:size-10",
                chartOpen
                  ? "border-primary/40 bg-primary/10 text-primary"
                  : "border-border/60 bg-background text-muted-foreground hover:text-foreground",
              )}
            >
              <LineChartIcon aria-hidden="true" className="size-3.5" />
            </button>
          ) : null}
        </div>
      </div>
      {chartOpen && series ? (
        <div className="mt-2">
          <PortalLabChart series={series} lang={portalLang} compact />
        </div>
      ) : null}
    </div>
  );
});

const PortalLabDesktopRow = memo(function PortalLabDesktopRow({
  item,
  series,
  chartOpen,
  showCategoryTag,
  portalLang,
  analyteLabel,
  panelLabel,
  openChartLabel,
  closeChartLabel,
  onToggleRowChart,
}: PortalLabRowProps) {
  return (
    <Fragment>
      <tr
        className={cn(
          "transition-colors even:bg-muted/15 hover:bg-muted/35",
          chartOpen && "bg-primary/[0.04] even:bg-primary/[0.04]",
        )}
      >
        <td className={cn(LAB_BODY_CELL_CLASS, "font-medium [overflow-wrap:anywhere]")}>
          <span>{analyteLabel}</span>
          {showCategoryTag && panelLabel ? (
            <span className="ml-1.5 inline-block rounded bg-muted px-1.5 py-0.5 text-[10px] font-normal text-muted-foreground">
              {panelLabel}
            </span>
          ) : null}
        </td>
        <td
          className={cn(
            LAB_BODY_CELL_CLASS,
            "font-mono font-semibold tabular-nums [overflow-wrap:anywhere]",
            labFlagClass(item.abnormal_flag),
          )}
        >
          {item.result_text}
          {item.unit ? ` ${item.unit}` : ""}
          {labFlagArrow(item.abnormal_flag)}
        </td>
        <td className={cn(LAB_BODY_CELL_CLASS, "font-mono tabular-nums text-muted-foreground [overflow-wrap:anywhere]")}>
          {item.reference_text?.trim() || "—"}
        </td>
        <td className={cn(LAB_BODY_CELL_CLASS, "whitespace-nowrap tabular-nums text-muted-foreground")}>
          {formatLabDate(item.measured_at)}
        </td>
        <td
          className={cn(LAB_BODY_CELL_CLASS, "truncate text-muted-foreground")}
          title={item.laboratory_name ?? undefined}
        >
          {item.laboratory_name?.trim() || "—"}
        </td>
        <td className="px-1.5 py-1 text-right align-middle">
          {series ? (
            <button
              type="button"
              onClick={() => onToggleRowChart(item)}
              title={chartOpen ? closeChartLabel : openChartLabel}
              aria-label={`${chartOpen ? closeChartLabel : openChartLabel}: ${item.analyte_name}`}
              aria-expanded={chartOpen}
              className={cn(
                "inline-flex size-6 items-center justify-center rounded-md transition-colors",
                chartOpen
                  ? "bg-primary/15 text-primary"
                  : "text-muted-foreground hover:bg-muted hover:text-foreground",
              )}
            >
              <LineChartIcon aria-hidden="true" className="size-3.5" />
            </button>
          ) : null}
        </td>
      </tr>
      {chartOpen && series ? (
        <tr className="bg-muted/15">
          <td colSpan={6} className="p-2.5">
            <PortalLabChart series={series} lang={portalLang} compact />
          </td>
        </tr>
      ) : null}
    </Fragment>
  );
});

export function PatientLabResultsPage() {
  const { portalLang } = usePortalLang();
  const copy = portalLabResultsText(portalLang);

  const [labs, setLabs] = useState<PortalLabResult[] | null>(null);
  const [error, setError] = useState("");
  const [refreshing, setRefreshing] = useState(false);
  const [version, setVersion] = useState(0);

  const [search, setSearch] = useState("");
  const [sortMode, setSortMode] = useState<LabSortMode>("category");
  const [selectedCategory, setSelectedCategory] = useState<string>("all");
  const [abnormalOnly, setAbnormalOnly] = useState(false);

  const [chartsVisible, setChartsVisible] = useState(true);
  const [selectedSeriesKey, setSelectedSeriesKey] = useState<string | null>(null);
  const [inlineChartRowId, setInlineChartRowId] = useState<string | null>(null);

  // Explicit user expand/collapse overrides per category key; null means use smart defaults.
  const [expandedOverrides, setExpandedOverrides] = useState<Record<string, boolean> | null>(null);
  const [categoryVisibleLimits, setCategoryVisibleLimits] = useState<Record<string, number>>({});
  const [flatVisibleLimit, setFlatVisibleLimit] = useState(FLAT_BATCH_SIZE);

  useEffect(() => {
    let cancelled = false;
    apiFetch<ClinicalLabsPayload>("/me/clinical", { cache: "no-store" })
      .then((payload) => {
        if (!cancelled) {
          setLabs(payload.lab_results ?? []);
          setError("");
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : copy.loadError);
        }
      })
      .finally(() => {
        if (!cancelled) setRefreshing(false);
      });
    return () => {
      cancelled = true;
    };
  }, [copy.loadError, version]);

  const allLabs = useMemo(() => labs ?? [], [labs]);

  const allGroups = useMemo(
    () => buildLabCategoryGroups(allLabs, portalLang),
    [allLabs, portalLang],
  );

  const abnormalTotal = useMemo(
    () => allLabs.filter((item) => isAbnormalLabFlag(item.abnormal_flag)).length,
    [allLabs],
  );

  const translation = useScreenTranslation(
    allLabs.flatMap((item) => [item.panel, item.analyte_name]),
    portalLang,
  );
  const { tr } = translation;

  const deferredSearch = useDeferredValue(search);
  const trimmedQuery = deferredSearch.trim().toLocaleLowerCase();

  const filteredLabs = useMemo(() => {
    const selectedGroup = selectedCategory === "all"
      ? null
      : allGroups.find((g) => g.key === selectedCategory) ?? null;
    const base = selectedGroup ? selectedGroup.rows : allLabs;

    return base.filter((item) => {
      if (abnormalOnly && !isAbnormalLabFlag(item.abnormal_flag)) return false;
      if (!trimmedQuery) return true;
      const haystack = [
        item.analyte_name,
        item.panel ?? "",
        item.laboratory_name ?? "",
        item.result_text,
      ]
        .join(" ")
        .toLocaleLowerCase();
      return haystack.includes(trimmedQuery);
    });
  }, [abnormalOnly, allGroups, allLabs, selectedCategory, trimmedQuery]);

  const filteredGroups = useMemo(
    () => buildLabCategoryGroups(filteredLabs, portalLang),
    [filteredLabs, portalLang],
  );

  const flatRows = useMemo(
    () => sortLabResultsFlat(filteredLabs, sortMode),
    [filteredLabs, sortMode],
  );

  // Build X/Y chart series from ALL rows for any analyte present in the current filter,
  // so clicking an analyte shows its full chronological history over time on X.
  const allSeries = useMemo(
    () => buildLabAnalyteSeries(allLabs, portalLang),
    [allLabs, portalLang],
  );
  const allSeriesByKey = useMemo(
    () => new Map(allSeries.map((s) => [s.key, s])),
    [allSeries],
  );
  const visibleSeries = useMemo(() => {
    const allowedKeys = new Set(
      filteredLabs.map((item) => analyteSeriesKey(item.analyte_name, item.unit)),
    );
    return allSeries.filter((s) => allowedKeys.has(s.key));
  }, [allSeries, filteredLabs]);

  const activeSeries: PortalLabAnalyteSeries | null = useMemo(() => {
    if (visibleSeries.length === 0) return null;
    if (selectedSeriesKey) {
      const found = visibleSeries.find((s) => s.key === selectedSeriesKey);
      if (found) return found;
    }
    // Prefer an analyte with multiple chronological measurements, then abnormal, then first canonical.
    return (
      visibleSeries.find((s) => s.points.length > 1 && isAbnormalLabFlag(s.latestPoint.abnormalFlag)) ??
      visibleSeries.find((s) => s.points.length > 1) ??
      visibleSeries.find((s) => isAbnormalLabFlag(s.latestPoint.abnormalFlag)) ??
      visibleSeries[0]
    );
  }, [selectedSeriesKey, visibleSeries]);

  const hasActiveFilter = Boolean(trimmedQuery || abnormalOnly || selectedCategory !== "all");
  const autoExpandAll = hasActiveFilter || filteredLabs.length <= AUTO_COLLAPSE_THRESHOLD;

  const isGroupExpanded = (groupKey: string, groupIndex: number): boolean => {
    if (expandedOverrides && groupKey in expandedOverrides) {
      return expandedOverrides[groupKey];
    }
    if (autoExpandAll) return true;
    return groupIndex === 0;
  };

  const allCurrentlyExpanded =
    filteredGroups.length > 0 &&
    filteredGroups.every((group, index) => isGroupExpanded(group.key, index));

  const toggleGroup = (groupKey: string, groupIndex: number) => {
    const currentlyOpen = isGroupExpanded(groupKey, groupIndex);
    setExpandedOverrides((prev) => ({
      ...(prev ?? {}),
      [groupKey]: !currentlyOpen,
    }));
  };

  const toggleAllGroups = () => {
    const nextState = !allCurrentlyExpanded;
    const nextMap: Record<string, boolean> = {};
    for (const group of filteredGroups) {
      nextMap[group.key] = nextState;
    }
    setExpandedOverrides(nextMap);
  };

  const handleToggleRowChart = useCallback(
    (row: PortalLabResult) => {
      const key = analyteSeriesKey(row.analyte_name, row.unit);
      if (!allSeriesByKey.has(key)) return;
      setSelectedSeriesKey(key);
      setInlineChartRowId((current) => (current === row.id && !chartsVisible ? null : row.id));
      // With the chart card open the row only picks what it shows; the chart under the row is for the collapsed card.
      if (chartsVisible) {
        document.querySelector("[data-testid=\"portal-lab-charts-section\"]")?.scrollIntoView({ behavior: "smooth", block: "nearest" });
      }
    },
    [allSeriesByKey, chartsVisible],
  );

  if (labs === null && !error) {
    return (
      <div className="min-h-[320px]">
        <TabLoader />
      </div>
    );
  }

  const renderCompactTable = (rowsToShow: PortalLabResult[], showCategoryTag: boolean) => (
    <div className="@container min-w-0">
      {/* Compact mobile cards below @2xl */}
      <div className="divide-y divide-border/40 @2xl:hidden" data-testid="portal-lab-results-mobile">
        {rowsToShow.map((item) => {
          const sKey = analyteSeriesKey(item.analyte_name, item.unit);
          const series = allSeriesByKey.get(sKey) ?? null;
          return (
            <PortalLabMobileRow
              key={item.id}
              item={item}
              series={series}
              chartOpen={inlineChartRowId === item.id && series !== null && !chartsVisible}
              showCategoryTag={showCategoryTag}
              portalLang={portalLang}
              analyteLabel={tr(item.analyte_name)}
              panelLabel={item.panel ? tr(item.panel) : null}
              colReferenceLabel={copy.colReference}
              openChartLabel={copy.openChart}
              closeChartLabel={copy.closeChart}
              onToggleRowChart={handleToggleRowChart}
            />
          );
        })}
      </div>

      {/* Compact desktop table @2xl+ */}
      <div className="hidden overflow-x-auto @2xl:block">
        <table className="w-full table-fixed border-collapse text-left text-xs">
          <colgroup>
            <col className="w-[34%]" />
            <col className="w-[18%]" />
            <col className="w-[16%]" />
            <col className="w-[11%]" />
            <col className="w-[17%]" />
            <col className="w-[4%]" />
          </colgroup>
          <thead className="border-b border-border/50 bg-muted/25">
            <tr>
              <th scope="col" className={LAB_HEAD_CELL_CLASS}>{copy.colParameter}</th>
              <th scope="col" className={LAB_HEAD_CELL_CLASS}>{copy.colResult}</th>
              <th scope="col" className={LAB_HEAD_CELL_CLASS}>{copy.colReference}</th>
              <th scope="col" className={LAB_HEAD_CELL_CLASS}>{copy.colDate}</th>
              <th scope="col" className={LAB_HEAD_CELL_CLASS}>{copy.colLab}</th>
              <th scope="col" className={cn(LAB_HEAD_CELL_CLASS, "text-right")} aria-label={copy.openChart} />
            </tr>
          </thead>
          <tbody className="divide-y divide-border/30">
            {rowsToShow.map((item) => {
              const sKey = analyteSeriesKey(item.analyte_name, item.unit);
              const series = allSeriesByKey.get(sKey) ?? null;
              return (
                <PortalLabDesktopRow
                  key={item.id}
                  item={item}
                  series={series}
                  chartOpen={inlineChartRowId === item.id && series !== null && !chartsVisible}
                  showCategoryTag={showCategoryTag}
                  portalLang={portalLang}
                  analyteLabel={tr(item.analyte_name)}
                  panelLabel={item.panel ? tr(item.panel) : null}
                  colReferenceLabel={copy.colReference}
                  openChartLabel={copy.openChart}
                  closeChartLabel={copy.closeChart}
                  onToggleRowChart={handleToggleRowChart}
                />
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );

  const chartButton = (row: PortalLabMatrixRow, large: boolean) => {
    const series = allSeriesByKey.get(row.key) ?? null;
    if (!series) return null;
    const chartOpen = inlineChartRowId === row.latest.id;
    return (
      <button
        type="button"
        onClick={() => handleToggleRowChart(row.latest)}
        title={chartOpen ? copy.closeChart : copy.openChart}
        aria-label={`${chartOpen ? copy.closeChart : copy.openChart}: ${row.analyteName}`}
        aria-expanded={chartOpen}
        className={cn(
          "inline-flex items-center justify-center rounded-md transition-colors",
          large ? "size-8 border pointer-coarse:size-10" : "size-6",
          chartOpen
            ? "border-primary/40 bg-primary/15 text-primary"
            : "border-border/60 text-muted-foreground hover:bg-muted hover:text-foreground",
        )}
      >
        <LineChartIcon aria-hidden="true" className="size-3.5" />
      </button>
    );
  };

  const matrixValue = (item: PortalLabResult | undefined) => item ? (
    <span
      title={item.laboratory_name?.trim() || undefined}
      className={cn("font-mono font-semibold tabular-nums", labFlagClass(item.abnormal_flag))}
    >
      {item.result_text}
      {labFlagArrow(item.abnormal_flag)}
    </span>
  ) : <span className="text-muted-foreground">—</span>;

  // One row per analyte, one column per day (newest first): a value reads against its earlier ones.
  const renderMatrix = (matrix: PortalLabMatrix, rowsToShow: PortalLabMatrixRow[]) => (
    <div className="@container min-w-0">
      <div className="divide-y divide-border/40 @2xl:hidden" data-testid="portal-lab-results-mobile">
        {rowsToShow.map((row) => {
          const series = allSeriesByKey.get(row.key) ?? null;
          const chartOpen = inlineChartRowId === row.latest.id && series !== null;
          return (
            <div key={row.key} className="px-3 py-2">
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0 flex-1">
                  <p className="text-[13px] font-medium leading-snug text-foreground [overflow-wrap:anywhere]">
                    {tr(row.analyteName)}
                    {row.unit ? <span className="ml-1.5 font-mono text-[11px] font-normal text-muted-foreground">{row.unit}</span> : null}
                  </p>
                  {row.referenceText ? (
                    <p className="mt-0.5 font-mono text-[11px] tabular-nums text-muted-foreground">
                      {copy.colReference}: {row.referenceText}
                    </p>
                  ) : null}
                </div>
                {chartButton(row, true)}
              </div>
              <dl className="mt-1.5 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 text-[13px]">
                {matrix.dates.filter((date) => row.cells.has(date)).map((date) => (
                  <Fragment key={date}>
                    <dt className="tabular-nums text-muted-foreground">{date}</dt>
                    <dd>{matrixValue(row.cells.get(date))}</dd>
                  </Fragment>
                ))}
              </dl>
              {chartOpen && series && !chartsVisible ? (
                <div className="mt-2">
                  <PortalLabChart series={series} lang={portalLang} compact />
                </div>
              ) : null}
            </div>
          );
        })}
      </div>

      <div className="hidden overflow-x-auto @2xl:block">
        <table className="w-full border-collapse text-left text-xs" data-testid="portal-lab-matrix">
          <thead className="border-b border-border/50 bg-muted/25">
            <tr>
              <th scope="col" className={cn(LAB_HEAD_CELL_CLASS, "sticky left-0 z-[1] min-w-56 bg-muted")}>{copy.colParameter}</th>
              <th scope="col" className={cn(LAB_HEAD_CELL_CLASS, "min-w-28")}>{copy.colReference}</th>
              {matrix.dates.map((date) => (
                <th key={date} scope="col" className={cn(LAB_HEAD_CELL_CLASS, "min-w-24 whitespace-nowrap text-right tabular-nums")}>{date}</th>
              ))}
              <th scope="col" className={cn(LAB_HEAD_CELL_CLASS, "w-10 text-right")} aria-label={copy.openChart} />
            </tr>
          </thead>
          <tbody className="divide-y divide-border/30">
            {rowsToShow.map((row) => {
              const series = allSeriesByKey.get(row.key) ?? null;
              const chartOpen = inlineChartRowId === row.latest.id && series !== null;
              return (
                <Fragment key={row.key}>
                  <tr className="group transition-colors hover:bg-muted/35">
                    <th scope="row" className={cn(LAB_BODY_CELL_CLASS, "sticky left-0 z-[1] bg-card text-left font-medium [overflow-wrap:anywhere] group-hover:bg-muted")}>
                      {tr(row.analyteName)}
                      {row.unit ? <span className="ml-1.5 font-mono text-[11px] font-normal text-muted-foreground">{row.unit}</span> : null}
                    </th>
                    <td className={cn(LAB_BODY_CELL_CLASS, "font-mono tabular-nums text-muted-foreground")}>{row.referenceText ?? "—"}</td>
                    {matrix.dates.map((date) => (
                      <td key={date} className={cn(LAB_BODY_CELL_CLASS, "whitespace-nowrap text-right")}>{matrixValue(row.cells.get(date))}</td>
                    ))}
                    <td className="px-1.5 py-1 text-right align-middle">{chartButton(row, false)}</td>
                  </tr>
                  {chartOpen && series && !chartsVisible ? (
                    <tr className="bg-muted/15">
                      <td colSpan={matrix.dates.length + 3} className="p-2.5">
                        <PortalLabChart series={series} lang={portalLang} compact />
                      </td>
                    </tr>
                  ) : null}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );

  return (
    <TabShell className="portal-lab-results mt-0 min-h-0 w-full max-w-none space-y-3">
      <PageHeader
        title={copy.title}
        actions={
          <>
            <ScreenTranslateButton translation={translation} lang={portalLang} />
            <Button
              type="button"
              variant="outline"
              className={cn(tokens.control.primaryButton, "min-h-11 sm:min-h-9 pointer-coarse:min-h-11")}
              disabled={refreshing}
              onClick={() => {
                clearApiCache("/me/clinical");
                setRefreshing(true);
                setError("");
                setVersion((current) => current + 1);
              }}
            >
              <RefreshCw className={cn("size-4", refreshing && "animate-spin")} />
              {copy.refresh}
            </Button>
          </>
        }
      />

      <ScreenTranslationDisclaimer translation={translation} lang={portalLang} />
      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}

      {allLabs.length === 0 ? (
        <div className="rounded-xl border border-border/70 bg-card p-3"><EmptyCell>{copy.empty}</EmptyCell></div>
      ) : (
        <>
          {/* Interactive X/Y Trend Chart Card (Y = level + green reference band, X = time) */}
          {visibleSeries.length > 0 ? (
            <section
              data-testid="portal-lab-charts-section"
              className="min-w-0 rounded-xl border border-border/70 bg-card"
            >
              <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-3 py-2.5 sm:px-4">
                <div className="flex items-center gap-2">
                  <h2 className="text-sm font-semibold text-foreground">
                    <SectionHeading icon={Activity}>{copy.chartHeading}</SectionHeading>
                  </h2>
                  <CountBadge>{visibleSeries.length}</CountBadge>
                </div>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="h-8 gap-1.5 text-xs text-muted-foreground hover:text-foreground pointer-coarse:min-h-10"
                  onClick={() => setChartsVisible((open) => !open)}
                >
                  {chartsVisible ? copy.chartHide : copy.chartShow}
                  <ChevronDown
                    aria-hidden="true"
                    className={cn("size-3.5 transition-transform", !chartsVisible && "-rotate-90")}
                  />
                </Button>
              </header>

              {chartsVisible && activeSeries ? (
                <div className="space-y-2.5 p-3 sm:p-3.5">
                  <PortalLabChart series={activeSeries} lang={portalLang} />
                </div>
              ) : null}
            </section>
          ) : null}

          {/* Controls: Search, Sort, Abnormal Filter, Expand/Collapse, Category Pills */}
          <section className="min-w-0 space-y-2.5 rounded-xl border border-border/70 bg-card p-3 sm:px-4">
            <div className="flex flex-wrap items-center gap-2">
              <div className="relative min-w-[200px] flex-1">
                <Search
                  aria-hidden="true"
                  className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground"
                />
                <Input
                  type="search"
                  value={search}
                  onChange={(event) => {
                    setSearch(event.target.value);
                    setFlatVisibleLimit(FLAT_BATCH_SIZE);
                  }}
                  placeholder={copy.searchPlaceholder}
                  aria-label={copy.searchPlaceholder}
                  className="h-9 pl-8 pr-8 text-base sm:text-xs pointer-coarse:min-h-11 pointer-coarse:text-base"
                />
                {search ? (
                  <button
                    type="button"
                    aria-label={copy.clearSearch}
                    onClick={() => setSearch("")}
                    className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-muted-foreground hover:text-foreground"
                  >
                    <X aria-hidden="true" className="size-3.5" />
                  </button>
                ) : null}
              </div>

              <NativeComboboxSelect
                aria-label={copy.sortLabel}
                value={sortMode}
                onChange={(event) => {
                  setSortMode(event.target.value as LabSortMode);
                  setFlatVisibleLimit(FLAT_BATCH_SIZE);
                }}
                className="h-9 w-full rounded-md border border-input bg-field px-2.5 text-base sm:w-44 sm:text-xs pointer-coarse:min-h-11 pointer-coarse:text-base"
              >
                <option value="category">{copy.sortCategory}</option>
                <option value="date">{copy.sortDate}</option>
                <option value="analyte">{copy.sortAnalyte}</option>
              </NativeComboboxSelect>

              {abnormalTotal > 0 ? (
                <Button
                  type="button"
                  size="sm"
                  variant={abnormalOnly ? "default" : "outline"}
                  className={cn(
                    "h-9 gap-1.5 text-xs pointer-coarse:min-h-11",
                    abnormalOnly && "bg-rose-600 text-white hover:bg-rose-700",
                  )}
                  onClick={() => setAbnormalOnly((current) => !current)}
                >
                  {copy.abnormalOnly}
                  <span className="font-mono tabular-nums">({abnormalTotal})</span>
                </Button>
              ) : null}

              {sortMode === "category" && filteredGroups.length > 1 ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="h-9 gap-1.5 text-xs pointer-coarse:min-h-11"
                  onClick={toggleAllGroups}
                >
                  {allCurrentlyExpanded ? (
                    <>
                      <ChevronsDownUp aria-hidden="true" className="size-3.5" />
                      {copy.collapseAll}
                    </>
                  ) : (
                    <>
                      <ChevronsUpDown aria-hidden="true" className="size-3.5" />
                      {copy.expandAll}
                    </>
                  )}
                </Button>
              ) : null}

              <div className="ml-auto flex items-center gap-1.5 text-xs text-muted-foreground">
                <CountBadge>{copy.totalResults(filteredLabs.length)}</CountBadge>
                {allGroups.length > 1 ? (
                  <CountBadge>{copy.categoriesCount(allGroups.length)}</CountBadge>
                ) : null}
              </div>
            </div>

            {allGroups.length > 1 ? (
              <div
                role="tablist"
                aria-label={copy.allCategories}
                className="flex flex-wrap gap-1.5"
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={selectedCategory === "all"}
                  onClick={() => {
                    setSelectedCategory("all");
                    setExpandedOverrides(null);
                    setFlatVisibleLimit(FLAT_BATCH_SIZE);
                  }}
                  className={cn(
                    "inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium transition-colors pointer-coarse:min-h-10",
                    selectedCategory === "all"
                      ? "border-primary bg-primary text-primary-foreground"
                      : "border-border/70 bg-background text-muted-foreground hover:text-foreground",
                  )}
                >
                  <span>{copy.allCategories}</span>
                  <span className="font-mono text-[11px] tabular-nums opacity-85">
                    {allLabs.length}
                  </span>
                </button>
                {allGroups.map((group) => {
                  const active = selectedCategory === group.key;
                  return (
                    <button
                      key={group.key}
                      type="button"
                      role="tab"
                      aria-selected={active}
                      onClick={() => {
                        setSelectedCategory(group.key);
                        setExpandedOverrides(null);
                        setFlatVisibleLimit(FLAT_BATCH_SIZE);
                      }}
                      className={cn(
                        "inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium transition-colors pointer-coarse:min-h-10",
                        active
                          ? "border-primary bg-primary text-primary-foreground"
                          : "border-border/70 bg-background text-muted-foreground hover:text-foreground",
                      )}
                    >
                      <span>{tr(group.label)}</span>
                      <span className="font-mono text-[11px] tabular-nums opacity-80">
                        {group.rows.length}
                      </span>
                      {group.abnormalCount > 0 && !active ? (
                        <span
                          aria-hidden="true"
                          className="size-1.5 rounded-full bg-rose-500"
                        />
                      ) : null}
                    </button>
                  );
                })}
              </div>
            ) : null}
          </section>

          {filteredLabs.length === 0 ? (
            <EmptyCell>{copy.noMatches}</EmptyCell>
          ) : sortMode === "category" ? (
            <div className="space-y-2" data-testid="portal-lab-category-list">
              {filteredGroups.map((group, groupIndex) => {
                const open = isGroupExpanded(group.key, groupIndex);
                const limit = categoryVisibleLimits[group.key] ?? CATEGORY_BATCH_SIZE;
                const matrix = buildLabMatrix(group.rows);
                const visibleRows = matrix.rows.slice(0, limit);
                const remaining = matrix.rows.length - visibleRows.length;

                return (
                  <section
                    key={group.key}
                    data-testid={`portal-lab-category-${group.key}`}
                    className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card"
                  >
                    <button
                      type="button"
                      aria-expanded={open}
                      onClick={() => toggleGroup(group.key, groupIndex)}
                      className={cn(
                        "flex w-full items-center gap-2 px-3 py-2.5 text-left transition-colors hover:bg-muted/35 sm:px-4 pointer-coarse:min-h-11",
                        open && "border-b border-border/50 bg-muted/15",
                      )}
                    >
                      {open ? (
                        <ChevronDown aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
                      ) : (
                        <ChevronRight aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
                      )}
                      <span className="min-w-0 truncate text-sm font-semibold text-foreground">
                        {tr(group.label)}
                      </span>
                      <Badge variant="outline" className="shrink-0 rounded-full font-mono text-[11px] tabular-nums">
                        {group.rows.length}
                      </Badge>
                      {group.abnormalCount > 0 ? (
                        <Badge
                          variant="outline"
                          className="shrink-0 rounded-full border-rose-200 bg-rose-50 font-mono text-[11px] tabular-nums text-rose-700 dark:border-rose-900/60 dark:bg-rose-950/40 dark:text-rose-300"
                        >
                          {copy.abnormalBadge(group.abnormalCount)}
                        </Badge>
                      ) : null}
                      <span className="ml-auto shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                        {formatLabDate(group.latestDateIso)}
                      </span>
                    </button>

                    {open ? (
                      <>
                        {renderMatrix(matrix, visibleRows)}
                        {remaining > 0 ? (
                          <div className="flex flex-wrap items-center justify-center gap-2 border-t border-border/40 bg-muted/15 px-3 py-2">
                            <Button
                              type="button"
                              size="sm"
                              variant="outline"
                              className="h-8 text-xs pointer-coarse:min-h-10"
                              onClick={() =>
                                setCategoryVisibleLimits((prev) => ({
                                  ...prev,
                                  [group.key]: limit + CATEGORY_BATCH_SIZE,
                                }))
                              }
                            >
                              {copy.showMore(Math.min(CATEGORY_BATCH_SIZE, remaining), remaining)}
                            </Button>
                            {remaining > CATEGORY_BATCH_SIZE ? (
                              <Button
                                type="button"
                                size="sm"
                                variant="ghost"
                                className="h-8 text-xs text-muted-foreground pointer-coarse:min-h-10"
                                onClick={() =>
                                  setCategoryVisibleLimits((prev) => ({
                                    ...prev,
                                    [group.key]: matrix.rows.length,
                                  }))
                                }
                              >
                                {copy.showAll(matrix.rows.length)}
                              </Button>
                            ) : null}
                          </div>
                        ) : null}
                      </>
                    ) : null}
                  </section>
                );
              })}
            </div>
          ) : (
            <section
              data-testid="portal-lab-flat-table"
              className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card"
            >
              <header className="flex items-center gap-2 border-b border-border/60 px-3 py-2.5 sm:px-4">
                <h2 className="text-sm font-semibold text-foreground">
                  <SectionHeading icon={Droplet}>{copy.title}</SectionHeading>
                </h2>
                <Badge variant="outline" className="rounded-full font-mono text-[11px] tabular-nums">
                  {flatRows.length}
                </Badge>
              </header>
              {renderCompactTable(flatRows.slice(0, flatVisibleLimit), true)}
              {flatRows.length > flatVisibleLimit ? (
                <div className="flex flex-wrap items-center justify-center gap-2 border-t border-border/40 bg-muted/15 px-3 py-2">
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="h-8 text-xs pointer-coarse:min-h-10"
                    onClick={() => setFlatVisibleLimit((current) => current + FLAT_BATCH_SIZE)}
                  >
                    {copy.showMore(
                      Math.min(FLAT_BATCH_SIZE, flatRows.length - flatVisibleLimit),
                      flatRows.length - flatVisibleLimit,
                    )}
                  </Button>
                  {flatRows.length - flatVisibleLimit > FLAT_BATCH_SIZE ? (
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      className="h-8 text-xs text-muted-foreground pointer-coarse:min-h-10"
                      onClick={() => setFlatVisibleLimit(flatRows.length)}
                    >
                      {copy.showAll(flatRows.length)}
                    </Button>
                  ) : null}
                </div>
              ) : null}
            </section>
          )}
        </>
      )}
    </TabShell>
  );
}
