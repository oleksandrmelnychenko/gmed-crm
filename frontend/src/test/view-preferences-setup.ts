import { afterEach } from "vitest";

// Stored table views and list filters (`gmed:prefs:…`) must not carry from one
// test into the next: every test starts with the table's defaults.
afterEach(() => {
  if (typeof window === "undefined" || !window.localStorage) return;
  for (let index = window.localStorage.length - 1; index >= 0; index -= 1) {
    const key = window.localStorage.key(index);
    if (key?.startsWith("gmed:prefs:")) window.localStorage.removeItem(key);
  }
});
