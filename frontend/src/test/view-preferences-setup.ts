import { afterEach } from "vitest";

afterEach(() => {
  if (typeof window === "undefined" || !window.localStorage) return;
  for (let index = window.localStorage.length - 1; index >= 0; index -= 1) {
    const key = window.localStorage.key(index);
    if (key?.startsWith("gmed:prefs:")) window.localStorage.removeItem(key);
  }
});
