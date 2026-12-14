import { createContext, useContext } from "react";

export type ComboboxText = { search: string; empty: string; remove: string };

export const ComboboxTextContext = createContext<ComboboxText | null>(null);

export function useComboboxText(): ComboboxText | null {
  return useContext(ComboboxTextContext);
}

const TEXT: Record<"de" | "ru" | "uk" | "en", ComboboxText> = {
  de: { search: "Suchen...", empty: "Keine Ergebnisse", remove: "Entfernen" },
  ru: { search: "Поиск...", empty: "Нет результатов", remove: "Удалить" },
  uk: { search: "Пошук...", empty: "Немає результатів", remove: "Видалити" },
  en: { search: "Search...", empty: "No results", remove: "Remove" },
};

export function comboboxTextFor(lang: "de" | "ru" | "uk" | "en"): ComboboxText {
  return TEXT[lang];
}
