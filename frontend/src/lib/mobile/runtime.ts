import { Capacitor } from "@capacitor/core";
import { SplashScreen } from "@capacitor/splash-screen";
import { StatusBar, Style } from "@capacitor/status-bar";

export function isNativeRuntime() {
  return Capacitor.isNativePlatform();
}

const HEX_COLOR_RE = /^#[0-9a-f]{6}$/i;

/**
 * Returns true when a `#RRGGBB` surface color has dark perceived luminance (< 0.5),
 * meaning status-bar icons/text should render light (`Style.Dark`).
 */
export function isDarkHexColor(hex: string): boolean {
  if (!HEX_COLOR_RE.test(hex)) return false;
  const r = Number.parseInt(hex.slice(1, 3), 16);
  const g = Number.parseInt(hex.slice(3, 5), 16);
  const b = Number.parseInt(hex.slice(5, 7), 16);
  return (0.299 * r + 0.587 * g + 0.114 * b) / 255 < 0.5;
}

let visualViewportInstalled = false;

/**
 * Tracks `window.visualViewport.height` in CSS custom property `--vvh` (default
 * `100dvh`) and `offsetTop` in `--vvt` (`0px`) whenever pinch-zoom is inactive
 * (`scale < 1.05`), so mobile dialogs and pickers remain above the iOS/Android
 * virtual keyboard without breaking under pinch-zoom.
 */
export function installVisualViewportCssVars() {
  if (visualViewportInstalled || typeof window === "undefined" || typeof document === "undefined") {
    return;
  }
  visualViewportInstalled = true;

  const root = document.documentElement;
  const vv = window.visualViewport;

  const sync = () => {
    if (!vv) {
      root.style.setProperty("--vvh", "100dvh");
      root.style.setProperty("--vvt", "0px");
      return;
    }
    if ((vv.scale ?? 1) >= 1.05) {
      return;
    }
    if (vv.height > 0 && window.innerHeight - vv.height > 4) {
      root.style.setProperty("--vvh", `${Math.round(vv.height)}px`);
      root.style.setProperty("--vvt", `${Math.max(0, Math.round(vv.offsetTop))}px`);
    } else {
      root.style.setProperty("--vvh", "100dvh");
      root.style.setProperty("--vvt", "0px");
    }
  };

  sync();
  vv?.addEventListener("resize", sync);
  vv?.addEventListener("scroll", sync);
  window.addEventListener("resize", sync);
  window.addEventListener("orientationchange", sync);
}

/**
 * Syncs browser/PWA `<meta name="theme-color">` and Capacitor native StatusBar
 * with the active theme surface and derived luminance contrast.
 */
export async function syncNativeChrome({
  backgroundColor,
  dark = false,
}: {
  backgroundColor?: string;
  dark?: boolean;
}) {
  const hasValidHex = Boolean(backgroundColor && HEX_COLOR_RE.test(backgroundColor));
  const safeColor = hasValidHex
    ? backgroundColor!
    : dark
      ? "#232631"
      : "#ffffff";
  const effectiveDark = hasValidHex ? isDarkHexColor(safeColor) : dark;

  if (typeof document !== "undefined") {
    let meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
    if (!meta) {
      meta = document.createElement("meta");
      meta.name = "theme-color";
      document.head.appendChild(meta);
    }
    meta.content = safeColor;
  }

  if (!isNativeRuntime()) return;

  const platform = Capacitor.getPlatform();
  await Promise.allSettled([
    StatusBar.setStyle({ style: effectiveDark ? Style.Dark : Style.Light }),
    platform === "android"
      ? StatusBar.setBackgroundColor({ color: safeColor })
      : Promise.resolve(),
  ]);
}

export async function initializeNativeRuntime() {
  installVisualViewportCssVars();

  if (!isNativeRuntime()) return;

  const platform = Capacitor.getPlatform();
  document.documentElement.dataset.nativePlatform = platform;

  const dark = document.documentElement.classList.contains("dark");
  const initialColor = dark ? "#232631" : "#f8fafc";

  await Promise.allSettled([
    StatusBar.setStyle({ style: isDarkHexColor(initialColor) ? Style.Dark : Style.Light }),
    StatusBar.setOverlaysWebView({ overlay: false }),
    platform === "android"
      ? StatusBar.setBackgroundColor({ color: initialColor })
      : Promise.resolve(),
  ]);

  await SplashScreen.hide();
}
