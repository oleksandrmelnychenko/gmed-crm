import type { ProviderTaxonomyNode, ProviderType } from "./types";

export type ProviderTaxonomySelectionMode = "any" | "leaf";

export type ProviderTaxonomyScope = ProviderType | "" | null | undefined;

const TAXONOMY_LEVEL_RANK: Record<ProviderTaxonomyNode["level"], number> = {
  category: 0,
  group: 1,
  subgroup: 2,
  type: 3,
};

export function providerTaxonomyNodeLabel(
  node: Pick<ProviderTaxonomyNode, "code" | "name_de" | "name_en" | "name_ru">,
  lang: "de" | "ru",
) {
  if (lang === "ru") {
    return node.name_ru || node.name_de || node.name_en || node.code;
  }
  return node.name_de || node.name_en || node.name_ru || node.code;
}

export function providerTaxonomyMatchesScope(
  node: ProviderTaxonomyNode,
  providerType: ProviderTaxonomyScope,
) {
  if (providerType === "medical" || providerType === "non_medical") {
    return node.provider_kind === providerType;
  }
  return true;
}

export function providerTaxonomyKindRoot(
  nodes: readonly ProviderTaxonomyNode[],
  providerType: ProviderTaxonomyScope,
) {
  if (providerType !== "medical" && providerType !== "non_medical") return null;

  return (
    nodes.find(
      (node) =>
        node.is_active &&
        node.parent_id === null &&
        node.level === "category" &&
        node.provider_kind === providerType,
    ) ?? null
  );
}

export function providerTaxonomyPathForNodeId(
  nodes: readonly ProviderTaxonomyNode[],
  nodeId: string,
) {
  const nodesById = new Map(nodes.map((node) => [node.id, node]));
  const path: ProviderTaxonomyNode[] = [];
  const visited = new Set<string>();
  let current = nodesById.get(nodeId);

  while (current && !visited.has(current.id)) {
    visited.add(current.id);
    path.unshift(current);
    current = current.parent_id ? nodesById.get(current.parent_id) : undefined;
  }

  return path;
}

export function providerTaxonomyVisiblePathForNodeId(
  nodes: readonly ProviderTaxonomyNode[],
  nodeId: string,
  providerType: ProviderTaxonomyScope,
) {
  const path = providerTaxonomyPathForNodeId(nodes, nodeId);
  const root = providerTaxonomyKindRoot(nodes, providerType);
  if (root && path[0]?.id === root.id) {
    return path.slice(1);
  }
  return path;
}

function compareTaxonomySiblings(left: ProviderTaxonomyNode, right: ProviderTaxonomyNode) {
  return (
    TAXONOMY_LEVEL_RANK[left.level] - TAXONOMY_LEVEL_RANK[right.level] ||
    left.sort_order - right.sort_order ||
    left.code.localeCompare(right.code)
  );
}

export function providerTaxonomyChildren(
  nodes: readonly ProviderTaxonomyNode[],
  parentId: string | null,
  providerType: ProviderTaxonomyScope,
) {
  return nodes
    .filter(
      (node) =>
        node.is_active &&
        node.parent_id === parentId &&
        providerTaxonomyMatchesScope(node, providerType),
    )
    .toSorted(compareTaxonomySiblings);
}

export type ProviderTaxonomyTreeOption = {
  node: ProviderTaxonomyNode;
  depth: number;
  label: string;
  searchText: string;
};

export function buildProviderTaxonomyTreeOptions(
  nodes: readonly ProviderTaxonomyNode[],
  providerType: ProviderTaxonomyScope,
  lang: "de" | "ru",
): ProviderTaxonomyTreeOption[] {
  const root = providerTaxonomyKindRoot(nodes, providerType);
  const childrenByParentId = new Map<string | null, ProviderTaxonomyNode[]>();

  for (const node of nodes) {
    if (!node.is_active || !providerTaxonomyMatchesScope(node, providerType)) continue;
    const key = node.parent_id ?? null;
    const bucket = childrenByParentId.get(key);
    if (bucket) {
      bucket.push(node);
    } else {
      childrenByParentId.set(key, [node]);
    }
  }

  for (const siblings of childrenByParentId.values()) {
    siblings.sort(compareTaxonomySiblings);
  }

  const result: ProviderTaxonomyTreeOption[] = [];
  const visited = new Set<string>();
  const appendChildren = (parentId: string | null, depth: number, pathPrefix: string) => {
    const children = childrenByParentId.get(parentId);
    if (!children) return;
    for (const child of children) {
      if (visited.has(child.id)) continue;
      visited.add(child.id);
      const label = providerTaxonomyNodeLabel(child, lang);
      const pathText = pathPrefix ? `${pathPrefix} ${label}` : label;
      result.push({
        node: child,
        depth,
        label,
        searchText: `${child.code} ${pathText}`,
      });
      appendChildren(child.id, depth + 1, pathText);
    }
  };

  appendChildren(root?.id ?? null, 0, "");
  return result;
}

export function providerTaxonomyHasChildren(
  nodes: readonly ProviderTaxonomyNode[],
  nodeId: string,
) {
  return nodes.some((node) => node.is_active && node.parent_id === nodeId);
}

export function providerTaxonomyIsLeafSelection(
  node: ProviderTaxonomyNode | null | undefined,
) {
  return Boolean(node && node.level === "type" && node.is_active);
}

export function providerTaxonomyCanCommitSelection(
  node: ProviderTaxonomyNode | null | undefined,
  mode: ProviderTaxonomySelectionMode,
) {
  if (!node) return false;
  if (mode === "any") return node.is_active;
  return providerTaxonomyIsLeafSelection(node);
}
