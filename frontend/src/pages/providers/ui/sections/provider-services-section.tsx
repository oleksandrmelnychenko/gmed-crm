import { useEffect, useMemo, useRef, useState } from "react";
import { BookOpen, ListTree, LoaderCircle, Pencil, Plus, Trash2 } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import {
  fetchSpecializationWorkTypes,
  type SpecializationWorkType,
} from "@/pages/specializations/data/specialization-work-types-api";

import { compactDate, useProviderListLabels } from "../../model/list-model";
import {
  providerWorkTypeName,
  providerWorkTypePrice,
  taxonomyNodeLabel,
} from "../../model/providers-page-helpers";
import { specializationLabelForItem } from "../../model/specialization-labels";
import type {
  ProviderDetail,
  ProviderTaxonomyNode,
  ServiceItem,
} from "../../model/types";

const EMPTY_WORK_TYPES: SpecializationWorkType[] = [];
const workTypeRowId = (workType: SpecializationWorkType) => workType.id;
const serviceRowId = (service: ServiceItem) => service.id;

function ProviderWorkTypesCatalog({ detail }: { detail: ProviderDetail }) {
  const { providerLoadErrorMessage } = useProviderListLabels();
  const { t, lang } = useLang();
  const errorCopyRef = useRef({
    failedLoad: t.common_failed_load,
    providerLoadErrorMessage,
  });
  useEffect(() => {
    errorCopyRef.current = {
      failedLoad: t.common_failed_load,
      providerLoadErrorMessage,
    };
  }, [providerLoadErrorMessage, t.common_failed_load]);

  const specializationIds = useMemo(
    () =>
      detail.specializations
        .filter((specialization) => specialization.is_active)
        .map((specialization) => specialization.id)
        .toSorted(),
    [detail.specializations],
  );
  const fetchKey = specializationIds.join(",");
  const [loadedState, setLoadedState] = useState<{
    key: string;
    items: SpecializationWorkType[];
    error: string;
  }>({ key: "", items: EMPTY_WORK_TYPES, error: "" });

  const loading = Boolean(fetchKey) && loadedState.key !== fetchKey;
  const error = fetchKey && loadedState.key === fetchKey ? loadedState.error : "";

  useEffect(() => {
    if (!fetchKey) {
      return;
    }
    let active = true;
    void Promise.all(
      specializationIds.map((specializationId) =>
        fetchSpecializationWorkTypes(specializationId),
      ),
    )
      .then((groups) => {
        if (!active) return;
        const uniqueWorkTypes = new Map<string, SpecializationWorkType>();
        for (const workType of groups.flat()) {
          if (workType.is_active) {
            uniqueWorkTypes.set(workType.id, workType);
          }
        }
        setLoadedState({
          key: fetchKey,
          items: [...uniqueWorkTypes.values()],
          error: "",
        });
      })
      .catch((nextError: unknown) => {
        if (!active) return;
        const { failedLoad, providerLoadErrorMessage: formatError } = errorCopyRef.current;
        setLoadedState({
          key: fetchKey,
          items: EMPTY_WORK_TYPES,
          error: formatError(nextError, failedLoad),
        });
      });

    return () => {
      active = false;
    };
  }, [fetchKey, specializationIds]);

  const workTypes = useMemo(() => {
    if (!fetchKey || loadedState.key !== fetchKey) return EMPTY_WORK_TYPES;
    return loadedState.items.toSorted(
      (left, right) =>
        left.sort_order - right.sort_order ||
        providerWorkTypeName(left, lang).localeCompare(
          providerWorkTypeName(right, lang),
        ),
    );
  }, [fetchKey, lang, loadedState.items, loadedState.key]);

  const specializationById = useMemo(() => {
    const map = new Map<string, ProviderDetail["specializations"][number]>();
    for (const specialization of detail.specializations) {
      if (specialization.is_active) {
        map.set(specialization.id, specialization);
      }
    }
    return map;
  }, [detail.specializations]);

  const workTypeColumns = useMemo<ColumnDef<SpecializationWorkType>[]>(
    () => [
      {
        id: "name",
        label: lang === "de" ? "Leistungsart" : "Вид работ",
        accessor: (workType) => providerWorkTypeName(workType, lang),
        sortable: true,
        searchable: true,
        required: true,
        width: 300,
        render: (workType) => (
          <span className="block truncate text-xs font-medium text-foreground">
            {providerWorkTypeName(workType, lang)}
          </span>
        ),
      },
      {
        id: "specializations",
        label: t.providers_fachbereich,
        accessor: (workType) =>
          workType.specialization_ids
            .flatMap((specializationId) => {
              const specialization = specializationById.get(specializationId);
              return specialization
                ? [specializationLabelForItem(specialization, lang)]
                : [];
            })
            .join(" "),
        width: 280,
        render: (workType) => (
          <span className="flex flex-wrap items-center gap-1">
            {workType.specialization_ids.map((specializationId) => {
              const specialization = specializationById.get(specializationId);
              return specialization ? (
                <Badge
                  key={specializationId}
                  variant="outline"
                  className="rounded-full font-mono text-[10px]"
                >
                  {specializationLabelForItem(specialization, lang)}
                </Badge>
              ) : null;
            })}
          </span>
        ),
      },
      {
        id: "duration",
        label: lang === "de" ? "Dauer" : "Длительность",
        accessor: (workType) => workType.duration_hours,
        sortable: true,
        width: 120,
        render: (workType) => (
          <span className="block text-right font-mono text-xs tabular-nums text-foreground">
            {workType.duration_hours} {lang === "de" ? "Std." : "ч."}
          </span>
        ),
      },
      {
        id: "price",
        label: t.uiText.providers_price ?? "providers_price",
        accessor: (workType) => workType.min_price_eur,
        sortable: true,
        width: 200,
        render: (workType) => (
          <span className="block text-right font-mono text-xs tabular-nums text-foreground">
            {providerWorkTypePrice(workType)}
          </span>
        ),
      },
    ],
    [lang, specializationById, t],
  );
  // The server sends no price range to a role that reads no medical prices.
  const pricesShown = workTypes.some((workType) => workType.min_price_eur != null);
  const shownWorkTypeColumns = useMemo(
    () =>
      pricesShown
        ? workTypeColumns
        : workTypeColumns.filter((column) => column.id !== "price"),
    [pricesShown, workTypeColumns],
  );

  return (
    <div>
      {loading ? (
        <div className="flex min-h-20 items-center justify-center text-muted-foreground">
          <LoaderCircle className="size-4 animate-spin" />
        </div>
      ) : error ? (
        <div className="px-3 py-3 text-xs text-destructive">{error}</div>
      ) : workTypes.length === 0 ? (
        <p className="px-3 py-5 text-center text-sm text-muted-foreground">
          {lang === "de"
            ? "Für die Spezialisierungen sind keine Leistungsarten hinterlegt."
            : "Для специализаций виды работ не добавлены."}
        </p>
      ) : (
        <DataTableSurface
          rows={workTypes}
          columns={shownWorkTypeColumns}
          rowId={workTypeRowId}
          dictionary={t as unknown as Record<string, string>}
          toolbarStart={
            <>
              <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                <SectionHeading icon={ListTree}>
                  {lang === "de" ? "Leistungsarten" : "Виды работ"}
                </SectionHeading>
              </span>
              <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
            </>
          }
        />
      )}
    </div>
  );
}

export function ServiceSection({
  detail,
  busy,
  taxonomyNodes,
  canManage,
  onNew,
  onEdit,
  onDelete,
}: {
  detail: ProviderDetail;
  busy: boolean;
  taxonomyNodes: ProviderTaxonomyNode[];
  canManage: boolean;
  onNew: () => void;
  onEdit: (service: ServiceItem) => void;
  onDelete: (serviceId: string, serviceName: string) => void;
}) {
  const { servicePriceLabel } = useProviderListLabels();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  const taxonomyLabelByNodeId = useMemo(() => {
    const nodesById = new Map(taxonomyNodes.map((node) => [node.id, node]));
    const labels = new Map<string, string>();
    const resolvePath = (node: ProviderTaxonomyNode) => {
      const path: ProviderTaxonomyNode[] = [];
      const seen = new Set<string>();
      let current: ProviderTaxonomyNode | undefined = node;
      while (current && !seen.has(current.id)) {
        seen.add(current.id);
        path.unshift(current);
        current = current.parent_id ? nodesById.get(current.parent_id) : undefined;
      }
      return path.map((item) => taxonomyNodeLabel(item, lang)).join(" / ") || taxonomyNodeLabel(node, lang);
    };
    for (const node of taxonomyNodes) {
      labels.set(node.id, resolvePath(node));
    }
    return labels;
  }, [lang, taxonomyNodes]);

  const serviceColumns = useMemo<ColumnDef<ServiceItem>[]>(
    () => [
      {
        id: "name",
        label: t.providers_services,
        accessor: (service) => service.service_name,
        sortable: true,
        searchable: true,
        required: true,
        width: 260,
        render: (service) => {
          const taxonomyLabel =
            (service.taxonomy_node?.id && taxonomyLabelByNodeId.get(service.taxonomy_node.id)) ||
            (service.taxonomy_node_id && taxonomyLabelByNodeId.get(service.taxonomy_node_id)) ||
            taxonomyNodeLabel(service.taxonomy_node, lang);
          return (
            <div className="min-w-0">
              <span className="block truncate text-xs font-medium text-foreground">
                {service.service_name}
              </span>
              {taxonomyLabel ? (
                <span className="block truncate text-[10px] text-muted-foreground">
                  {taxonomyLabel}
                </span>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "description",
        label: t.providers_service_desc,
        accessor: (service) => service.description ?? "",
        searchable: true,
        width: 300,
        render: (service) => (
          <span
            className="block truncate text-xs text-muted-foreground"
            title={service.description ?? undefined}
          >
            {service.description || t.common_not_set}
          </span>
        ),
      },
      {
        id: "valid_from",
        label: t.providers_service_valid_from,
        accessor: (service) => service.valid_from ?? "",
        sortable: true,
        filterType: "date",
        width: 140,
        render: (service) => (
          <span className="font-mono text-xs tabular-nums text-foreground">
            {compactDate(service.valid_from, t.common_not_set)}
          </span>
        ),
      },
      {
        id: "valid_to",
        label: t.providers_service_valid_to,
        accessor: (service) => service.valid_to ?? "",
        sortable: true,
        filterType: "date",
        width: 140,
        render: (service) => (
          <span className="font-mono text-xs tabular-nums text-foreground">
            {compactDate(service.valid_to, t.common_not_set)}
          </span>
        ),
      },
      {
        id: "price",
        label: t.uiText.providers_price ?? "providers_price",
        accessor: (service) => servicePriceLabel(service),
        sortable: true,
        width: 180,
        render: (service) => (
          <span className="block text-right font-mono text-xs font-medium tabular-nums text-foreground">
            {servicePriceLabel(service)}
          </span>
        ),
      },
    ],
    [lang, servicePriceLabel, t, taxonomyLabelByNodeId],
  );

  return (
    <section className="space-y-4">
      <DataTableSurface
        rows={detail.services}
        columns={serviceColumns}
        rowId={serviceRowId}
        dictionary={t as unknown as Record<string, string>}
        emptyState={
          <div className="px-4 py-6 text-center text-sm text-muted-foreground">
            {l("providers_no_services")}
          </div>
        }
        toolbarStart={
          <>
            <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={BookOpen}>{l("providers_service_catalog")}</SectionHeading>
            </span>
            {canManage ? (
              <>
                <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
                <Button
                  type="button"
                  size="sm"
                  className="h-8 shrink-0 rounded-lg gap-1.5"
                  onClick={onNew}
                >
                  <Plus className="size-3.5" />
                  {t.providers_service_new}
                </Button>
              </>
            ) : null}
          </>
        }
        rowActions={
          canManage
            ? (service) => (
                <div className="flex items-center gap-1">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    className="size-7 rounded-full text-muted-foreground hover:text-foreground"
                    onClick={() => onEdit(service)}
                    aria-label={l("patients_edit")}
                    title={l("patients_edit")}
                  >
                    <Pencil className="size-3.5" />
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    className="size-7 rounded-full text-rose-600 hover:bg-rose-50 hover:text-rose-700"
                    disabled={busy}
                    onClick={() => onDelete(service.id, service.service_name)}
                    aria-label={l("patients_delete")}
                    title={l("patients_delete")}
                  >
                    <Trash2 className="size-3.5" />
                  </Button>
                </div>
              )
            : undefined
        }
        rowActionsWidth={100}
      />

      {detail.provider_type === "medical" ? <ProviderWorkTypesCatalog detail={detail} /> : null}
    </section>
  );
}
