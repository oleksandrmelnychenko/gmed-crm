import { lazy, Suspense } from "react";

import { useLang } from "@/lib/i18n";

const AuthenticatedAppShell = lazy(() =>
  import("./app-shell/authenticated-app-shell").then((module) => ({
    default: module.AuthenticatedAppShell,
  })),
);

export function AppLayout() {
  const { t } = useLang();

  return (
    <Suspense
      fallback={
        <div className="flex h-dvh items-center justify-center overflow-hidden text-muted-foreground">
          {t.common_loading}
        </div>
      }
    >
      <AuthenticatedAppShell />
    </Suspense>
  );
}
