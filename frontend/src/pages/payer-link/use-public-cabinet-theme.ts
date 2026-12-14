import { useLayoutEffect } from "react";

import { BUILTIN_THEMES, DEFAULT_SELECTED_THEME_ID, DEFAULT_THEME, themeCssVariables } from "@/lib/appearance-theme";

/**
 * A page opened by link, without an account, wears the cabinets' standard look: the built-in
 * default theme with the portal's scope on `<body>`, so dialogs and menus get it too.
 */
export function usePublicCabinetTheme() {
  useLayoutEffect(() => {
    const theme = BUILTIN_THEMES.find((item) => item.id === DEFAULT_SELECTED_THEME_ID) ?? DEFAULT_THEME;
    const variables = theme.id === DEFAULT_THEME.id ? {} : themeCssVariables(theme);
    const classes = ["gmed-theme", "patient-portal-theme"];
    const { body } = document;
    body.classList.add(...classes);
    const previous = Object.keys(variables).map((key) => [key, body.style.getPropertyValue(key)] as const);
    for (const [key, value] of Object.entries(variables)) body.style.setProperty(key, value);
    return () => {
      body.classList.remove(...classes);
      for (const [key, value] of previous) {
        if (value) body.style.setProperty(key, value);
        else body.style.removeProperty(key);
      }
    };
  }, []);
}
