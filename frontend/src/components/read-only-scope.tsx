import { Eye } from "lucide-react";
import * as React from "react";

import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

const ReadOnlyContext = React.createContext(false);

export function useReadOnly(): boolean {
  return React.useContext(ReadOnlyContext);
}

export type ReadOnlyExemptProps = {
  "data-readonly"?: "exempt";
};

export function readOnlyDisables(
  readOnly: boolean,
  props: ReadOnlyExemptProps & { type?: string },
): boolean {
  if (!readOnly) return false;
  if (props["data-readonly"] === "exempt") return false;
  return props.type !== "search";
}

export function ReadOnlyBanner({ className }: { className?: string }) {
  const { t } = useLang();
  return (
    <div
      role="status"
      data-testid="read-only-banner"
      className={cn(
        "flex items-center gap-2 rounded-lg border border-border/70 bg-muted/40 px-3 py-2 text-sm text-muted-foreground",
        className,
      )}
    >
      <Eye aria-hidden className="size-4 shrink-0" />
      <span className="font-medium text-foreground">{t.read_only_scope_title}</span>
      <span className="hidden sm:inline">· {t.read_only_scope_hint}</span>
    </div>
  );
}

export function ReadOnlyScope({
  active = true,
  banner = true,
  bannerClassName,
  children,
}: {
  active?: boolean;
  banner?: boolean;
  bannerClassName?: string;
  children: React.ReactNode;
}) {
  const parentReadOnly = React.useContext(ReadOnlyContext);
  const showBanner = active && banner && !parentReadOnly;
  return (
    <ReadOnlyContext.Provider value={active}>
      {showBanner ? <ReadOnlyBanner className={bannerClassName} /> : null}
      {children}
    </ReadOnlyContext.Provider>
  );
}

export function WritableScope({ children }: { children: React.ReactNode }) {
  return <ReadOnlyContext.Provider value={false}>{children}</ReadOnlyContext.Provider>;
}
