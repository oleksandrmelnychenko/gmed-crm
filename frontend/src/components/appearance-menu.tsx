import { Menu } from "@base-ui/react/menu";
import { Check, Palette, Settings2 } from "lucide-react";

import { toast } from "@/components/ui/toast";
// The lead cabinet's own language, EN and UA included (QA 2026-11-12, B S3-1).
import { useInterfaceLang } from "@/pages/patient-lead/lead-cabinet-language";
import { CONTRAST_LEVELS, type ContrastLevel } from "@/lib/appearance-theme";
import { useAppearanceTheme } from "@/lib/use-appearance-theme";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";

export const APPEARANCE_MENU_TEXT = {
  ru: { title: "Темы", settings: "Настройки оформления", error: "Не удалось сохранить тему." },
  de: { title: "Themes", settings: "Darstellung anpassen", error: "Das Theme konnte nicht gespeichert werden." },
  en: { title: "Themes", settings: "Appearance settings", error: "Could not save the theme." },
  uk: { title: "Теми", settings: "Налаштування оформлення", error: "Не вдалося зберегти тему." },
} as const;

/** Contrast levels are picked apart from the theme (owner 2026-11-03). */
export const CONTRAST_LEVEL_TEXT = {
  ru: { title: "Контраст", levels: { standard: "Стандартный", soft: "Мягкий", softer: "Очень мягкий" } },
  de: { title: "Kontrast", levels: { standard: "Standard", soft: "Weich", softer: "Sehr weich" } },
  en: { title: "Contrast", levels: { standard: "Standard", soft: "Soft", softer: "Softer" } },
  uk: { title: "Контраст", levels: { standard: "Стандартний", soft: "Мʼякий", softer: "Дуже мʼякий" } },
} as const;

const ITEM_CLASS = "flex min-h-11 sm:min-h-8 pointer-coarse:min-h-11 w-full cursor-pointer select-none items-center gap-2 rounded-md px-2.5 py-2 sm:px-2 sm:py-1.5 pointer-coarse:px-2.5 pointer-coarse:py-2 text-sm outline-none data-highlighted:bg-[var(--control-highlight,var(--accent))] data-highlighted:text-accent-foreground";

export function AppearanceMenu({
  onOpen,
  open,
  onOpenChange,
  portalTouch = false,
  triggerClassName,
}: {
  onOpen?: () => void;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  portalTouch?: boolean;
  triggerClassName?: string;
}) {
  const lang = useInterfaceLang();
  const { staffGo } = useStaffNavigate();
  const text = APPEARANCE_MENU_TEXT[lang as keyof typeof APPEARANCE_MENU_TEXT] ?? APPEARANCE_MENU_TEXT.en;
  const contrastText = CONTRAST_LEVEL_TEXT[lang as keyof typeof CONTRAST_LEVEL_TEXT] ?? CONTRAST_LEVEL_TEXT.en;
  const { theme, themes, contrast, save } = useAppearanceTheme();

  return (
    <Menu.Root
      open={open}
      onOpenChange={(nextOpen) => {
        if (nextOpen) onOpen?.();
        onOpenChange?.(nextOpen);
      }}
    >
      <Menu.Trigger
        aria-label={`${text.title}: ${theme.name}`}
        title={`${text.title}: ${theme.name}`}
        className={cn(
          portalTouch
            ? "inline-flex size-11 shrink-0 items-center justify-center gap-1.5 rounded-lg border-0 bg-transparent px-0 text-xs text-foreground hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring data-popup-open:bg-muted lg:h-8 lg:w-auto lg:px-2 pointer-coarse:size-11 lg:pointer-coarse:h-11 lg:pointer-coarse:w-auto lg:pointer-coarse:px-2.5"
            : "inline-flex size-10 shrink-0 items-center justify-center gap-1.5 rounded-lg border-0 bg-transparent px-0 text-xs text-foreground hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring data-popup-open:bg-muted lg:h-8 lg:w-auto lg:px-2 pointer-coarse:size-11 lg:pointer-coarse:h-11 lg:pointer-coarse:w-auto lg:pointer-coarse:px-2.5",
          triggerClassName,
        )}
      >
        <Palette aria-hidden="true" className="size-[18px] lg:size-[17px]" />
        <span className="hidden xl:inline">{text.title}</span>
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner align="end" sideOffset={6} collisionPadding={12} className="isolate z-40">
          <Menu.Popup
            aria-label={text.title}
            className="w-60 max-w-[calc(100vw-1.5rem-var(--safe-area-left)-var(--safe-area-right))] rounded-lg border border-border bg-[var(--control-popover,var(--popover))] p-1 text-popover-foreground shadow-lg outline-none"
          >
            <Menu.RadioGroup
              aria-label={text.title}
              value={theme.id}
              onValueChange={async (selectedId: string) => {
                try { await save(p => ({ ...p, selectedId })); }
                catch { toast.error(text.error); }
              }}
              className="max-h-[min(22rem,calc(var(--vvh,100dvh)-10rem-var(--safe-area-top)-var(--safe-area-bottom)))] overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch]"
            >
              {themes.map((item) => (
                <Menu.RadioItem key={item.id} value={item.id} label={item.name} closeOnClick className={ITEM_CLASS}>
                  <span aria-hidden="true" className="flex shrink-0 overflow-hidden rounded-sm border border-border">
                    {[item.colors.background, item.colors.primary, item.colors.headingMarker].map((color, index) => (
                      <span key={index} className="size-3" style={{ backgroundColor: color }} />
                    ))}
                  </span>
                  <span className="min-w-0 flex-1 truncate">{item.name}</span>
                  <Menu.RadioItemIndicator><Check aria-hidden="true" className="size-4" /></Menu.RadioItemIndicator>
                </Menu.RadioItem>
              ))}
            </Menu.RadioGroup>
            <Menu.Separator className="my-1 h-px bg-border" />
            <Menu.Group>
              <Menu.GroupLabel className="px-2 pb-0.5 pt-1 text-xs font-medium text-muted-foreground">{contrastText.title}</Menu.GroupLabel>
              <Menu.RadioGroup
                value={contrast}
                onValueChange={async (level: ContrastLevel) => {
                  try { await save(p => ({ ...p, contrast: level })); }
                  catch { toast.error(text.error); }
                }}
              >
                {CONTRAST_LEVELS.map((level) => (
                  <Menu.RadioItem key={level} value={level} label={contrastText.levels[level]} closeOnClick={false} className={ITEM_CLASS}>
                    <span className="min-w-0 flex-1 truncate">{contrastText.levels[level]}</span>
                    <Menu.RadioItemIndicator><Check aria-hidden="true" className="size-4" /></Menu.RadioItemIndicator>
                  </Menu.RadioItem>
                ))}
              </Menu.RadioGroup>
            </Menu.Group>
            <Menu.Separator className="my-1 h-px bg-border" />
            <Menu.Item className={ITEM_CLASS} onClick={() => staffGo("/account?section=appearance")}>
              <Settings2 aria-hidden="true" className="size-4 shrink-0" />
              {text.settings}
            </Menu.Item>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
