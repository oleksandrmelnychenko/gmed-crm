import type { Lang } from "@/lib/i18n";
import { formatMoneyRange, moneyInputText } from "@/lib/money";
import type { SpecializationItem } from "@/pages/providers/model/types";
import type {
  SpecializationWorkType,
  WorkTypeDescription,
} from "../data/specialization-work-types-api";

export type Translate = (ru: string, de: string) => string;

export type SpecializationSheetState = {
  item?: SpecializationItem;
};

export type WorkTypeSheetState = {
  item?: SpecializationWorkType;
};

export type PendingCatalogDelete =
  | { kind: "specialization"; item: SpecializationItem }
  | { kind: "workType"; item: SpecializationWorkType };

export type SpecializationDraft = {
  nameDe: string;
  nameRu: string;
  nameEn: string;
  nameEs: string;
  sortOrder: string;
  isActive: boolean;
  anamnesisTemplate: string;
};

export type DescriptionDraft = {
  key: string;
  id?: string;
  languageCode: string;
  body: string;
  sortOrder: number;
  isActive: boolean;
};

export type WorkTypeDraft = {
  code: string;
  specializationIds: string[];
  nameDe: string;
  nameRu: string;
  nameEn: string;
  nameEs: string;
  minPriceEur: string;
  maxPriceEur: string;
  durationHours: string;
  sortOrder: string;
  isActive: boolean;
  descriptions: DescriptionDraft[];
};

export const DEFAULT_ANAMNESIS_TEMPLATE = [
  "Aktuelle Beschwerden im Fachgebiet (ja/nein + if ja: Note)",
  "Voruntersuchungen im Fachgebiet (ja/nein + if ja: Note)",
  "Vorbehandlungen im Fachgebiet (ja/nein + if ja: Note)",
  "Operationen im Fachgebiet (ja/nein + if ja: Note)",
  "Medikamente im Fachgebiet (ja/nein + if ja: Note)",
  "Familiäre Belastung im Fachgebiet (ja/nein + if ja: Note)",
].join("\n");

let descriptionKeySequence = 0;

function nextDescriptionKey() {
  descriptionKeySequence += 1;
  return `description-${descriptionKeySequence}`;
}

export function specializationName(item: SpecializationItem, lang: Lang) {
  if (lang === "de") {
    return (
      item.name_de?.trim() ||
      item.name_en?.trim() ||
      item.name_ru?.trim() ||
      item.name_es?.trim() ||
      item.code
    );
  }
  return (
    item.name_ru?.trim() ||
    item.name_de?.trim() ||
    item.name_en?.trim() ||
    item.name_es?.trim() ||
    item.code
  );
}

export function workTypeName(item: SpecializationWorkType, lang: Lang) {
  return lang === "de"
    ? item.name_de.trim() ||
        item.name_en.trim() ||
        item.name_ru.trim() ||
        item.name_es.trim() ||
        item.code
    : item.name_ru.trim() ||
        item.name_de.trim() ||
        item.name_en.trim() ||
        item.name_es.trim() ||
        item.code;
}

export function workTypeDescription(item: SpecializationWorkType, lang: Lang) {
  const exactLanguage = item.descriptions.find(
    (description) =>
      description.is_active &&
      description.language_code.toLowerCase().split("-")[0] === lang,
  );
  return (
    exactLanguage?.body.trim() ||
    item.descriptions.find((description) => description.is_active)?.body.trim() ||
    item.descriptions[0]?.body.trim() ||
    ""
  );
}

export function compareCatalogItems<T extends { sort_order: number; code: string }>(
  left: T,
  right: T,
) {
  return left.sort_order - right.sort_order || left.code.localeCompare(right.code);
}

export function formatPriceRange(item: SpecializationWorkType) {
  return formatMoneyRange(item.min_price_eur, item.max_price_eur);
}

export function genericError(error: unknown, tx: Translate) {
  return error instanceof Error
    ? error.message
    : tx("Не удалось выполнить действие.", "Aktion konnte nicht ausgeführt werden.");
}

export function specializationDraft(item?: SpecializationItem): SpecializationDraft {
  return {
    nameDe: item?.name_de ?? "",
    nameRu: item?.name_ru ?? "",
    nameEn: item?.name_en ?? "",
    nameEs: item?.name_es ?? "",
    sortOrder: String(item?.sort_order ?? 1000),
    isActive: item?.is_active ?? true,
    anamnesisTemplate: item ? item.anamnesis_template ?? "" : DEFAULT_ANAMNESIS_TEMPLATE,
  };
}

export function descriptionDraft(
  description?: WorkTypeDescription,
  index = 0,
): DescriptionDraft {
  return {
    key: nextDescriptionKey(),
    id: description?.id,
    languageCode: description?.language_code || (index % 2 === 0 ? "de" : "ru"),
    body: description?.body ?? "",
    sortOrder: description?.sort_order ?? (index + 1) * 10,
    isActive: description?.is_active ?? true,
  };
}

export function workTypeDraft(
  item?: SpecializationWorkType,
  fallbackSpecializationId = "",
): WorkTypeDraft {
  return {
    code: item?.code ?? "",
    specializationIds:
      item?.specialization_ids?.length
        ? item.specialization_ids
        : item?.specialization_id
          ? [item.specialization_id]
          : fallbackSpecializationId
            ? [fallbackSpecializationId]
            : [],
    nameDe: item?.name_de ?? "",
    nameRu: item?.name_ru ?? "",
    nameEn: item?.name_en ?? "",
    nameEs: item?.name_es ?? "",
    minPriceEur: item ? moneyInputText(item.min_price_eur) : "",
    maxPriceEur: item ? moneyInputText(item.max_price_eur) : "",
    durationHours: String(item?.duration_hours ?? 1),
    sortOrder: String(item?.sort_order ?? 1000),
    isActive: item?.is_active ?? true,
    descriptions:
      item?.descriptions
        .toSorted((left, right) => left.sort_order - right.sort_order)
        .map(descriptionDraft) ?? [],
  };
}
