import { useMemo, type CSSProperties } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  buildProviderTaxonomyTreeOptions,
  providerTaxonomyIsLeafSelection,
  providerTaxonomyNodeLabel,
  providerTaxonomyVisiblePathForNodeId,
  type ProviderTaxonomyScope,
  type ProviderTaxonomySelectionMode,
} from "@/pages/providers/model/provider-taxonomy-cascade";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";

type ProviderTaxonomyCascadeSelectProps = {
  id?: string;
  value: string;
  nodes: readonly ProviderTaxonomyNode[];
  providerType?: ProviderTaxonomyScope;
  mode?: ProviderTaxonomySelectionMode;
  disabled?: boolean;
  placeholder: string;
  allLabel?: string;
  containerClassName?: string;
  selectClassName?: string;
  levelPlaceholders?: Partial<Record<ProviderTaxonomyNode["level"], string>>;
  "aria-label"?: string;
  onChange: (value: string) => void;
};

const LEVEL_PLACEHOLDER_LABELS: Record<ProviderTaxonomyNode["level"], { de: string; ru: string }> = {
  category: { de: "Providertyp", ru: "Тип провайдера" },
  group: { de: "Kategorie", ru: "Категория" },
  subgroup: { de: "Unterkategorie", ru: "Подкатегория" },
  type: { de: "Typ", ru: "Тип" },
};

function defaultLevelPlaceholder(level: ProviderTaxonomyNode["level"], lang: "de" | "ru") {
  return LEVEL_PLACEHOLDER_LABELS[level][lang];
}

export function ProviderTaxonomyCascadeSelect(props: ProviderTaxonomyCascadeSelectProps) {
  const {
    id,
    value,
    nodes,
    providerType,
    disabled,
    placeholder,
    allLabel,
    containerClassName,
    selectClassName,
    levelPlaceholders,
    "aria-label": ariaLabel,
    onChange,
  } = props;
  const mode = props.mode ?? "any";
  const { lang } = useLang();

  const treeOptions = useMemo(
    () => buildProviderTaxonomyTreeOptions(nodes, providerType, lang),
    [lang, nodes, providerType],
  );
  const optionById = useMemo(
    () => new Map(treeOptions.map((option) => [option.node.id, option])),
    [treeOptions],
  );
  const selectedOption = value ? optionById.get(value) ?? null : null;
  const selectedTitle = useMemo(() => {
    if (!value) return allLabel ?? placeholder;
    if (selectedOption) return selectedOption.label;
    const path = providerTaxonomyVisiblePathForNodeId(nodes, value, providerType);
    const labels = path.map((node) => providerTaxonomyNodeLabel(node, lang)).filter(Boolean);
    return labels.at(-1) ?? placeholder;
  }, [allLabel, lang, nodes, placeholder, providerType, selectedOption, value]);

  if (treeOptions.length === 0) {
    return (
      <div className={cn("flex min-w-0 flex-wrap gap-2", containerClassName)}>
        <NativeComboboxSelect
          id={id}
          value=""
          onChange={() => undefined}
          disabled
          className={cn("col-span-full", selectClassName)}
          title={allLabel ?? placeholder}
          aria-label={ariaLabel ?? placeholder}
        >
          <option value="">{allLabel ?? placeholder}</option>
        </NativeComboboxSelect>
      </div>
    );
  }

  return (
    <div className={cn("flex min-w-0 flex-wrap gap-2", containerClassName)}>
      <NativeComboboxSelect
        id={id}
        value={selectedOption ? value : ""}
        onChange={(event) => onChange(event.target.value)}
        disabled={disabled || treeOptions.length === 0}
        className={cn("col-span-full", selectClassName)}
        title={selectedTitle}
        aria-label={ariaLabel ?? placeholder}
      >
        <option value="">{allLabel ?? placeholder}</option>
        {treeOptions.map(({ node, depth, label, searchText }) => {
          const disabledOption = mode === "leaf" && !providerTaxonomyIsLeafSelection(node);
          const levelPlaceholder =
            levelPlaceholders?.[node.level] ?? defaultLevelPlaceholder(node.level, lang);

          return (
            <option
              key={node.id}
              value={node.id}
              disabled={disabledOption}
              data-disabled-presentation={disabledOption ? "group" : undefined}
              data-search-text={searchText}
            >
              <span
                className="flex min-w-0 items-start pl-[var(--cascade-indent-mobile)] md:items-center md:pl-[var(--cascade-indent-desktop)]"
                style={
                  {
                    "--cascade-indent-mobile": `${Math.min(depth, 2) * 12}px`,
                    "--cascade-indent-desktop": `${depth * 18}px`,
                  } as CSSProperties
                }
                title={`${levelPlaceholder}: ${label}`}
              >
                {depth > 0 ? (
                  <span className="mr-2 flex h-5 w-4 shrink-0 items-center" aria-hidden="true">
                    <span className="h-full w-px bg-border/80" />
                    <span className="h-px w-3 bg-border/80" />
                  </span>
                ) : (
                  <span className="mt-0.5 mr-2 h-4 w-1 shrink-0 rounded-full bg-foreground/35 md:mt-0" aria-hidden="true" />
                )}
                <span
                  className={cn(
                    "min-w-0 whitespace-normal break-words md:truncate",
                    depth === 0 && "font-medium text-foreground",
                    depth === 1 && "text-foreground/90",
                    depth >= 2 && "text-muted-foreground",
                  )}
                >
                  {label}
                </span>
              </span>
            </option>
          );
        })}
      </NativeComboboxSelect>
    </div>
  );
}
