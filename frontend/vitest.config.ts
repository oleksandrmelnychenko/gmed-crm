import path from "path";

import react from "@vitejs/plugin-react";
import { configDefaults, defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "./src"),
    },
  },
  test: {
    setupFiles: ["./src/test/i18n-setup.ts", "./src/test/view-preferences-setup.ts"],
    exclude: [...configDefaults.exclude, "tests/e2e/**", "tests/e2e-live/**"],
  },
});
