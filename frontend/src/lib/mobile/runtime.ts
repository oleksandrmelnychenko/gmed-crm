import { Capacitor } from "@capacitor/core";
import { SplashScreen } from "@capacitor/splash-screen";
import { StatusBar, Style } from "@capacitor/status-bar";

export function isNativeRuntime() {
  return Capacitor.isNativePlatform();
}

const HEX_COLOR_RE = /^#[0-9a-f]{6}$/i;

/**
 * Syncs browser/PWA `<meta name="theme-color">` and Capacitor native StatusBar
 * with the active theme surface and light/dark mode.
 */
export async function syncNativeChrome({
  backgroundColor,
  dark = false,
}: {
  backgroundColor?: string;
  dark?: boolean;
}) {
  const safeColor = backgroundColor && HEX_COLOR_RE.test(backgroundColor)
    ? backgroundColor
    : dark
      ? "#232631"
      : "#ffffff";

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
    StatusBar.setStyle({ style: dark ? Style.Dark : Style.Light }),
    platform === "android"
      ? StatusBar.setBackgroundColor({ color: safeColor })
      : Promise.resolve(),
  ]);
}

export async function initializeNativeRuntime() {
  if (!isNativeRuntime()) return;

  const platform = Capacitor.getPlatform();
  document.documentElement.dataset.nativePlatform = platform;

  const dark = document.documentElement.classList.contains("dark");
  const initialColor = dark ? "#232631" : "#f8fafc";

  await Promise.allSettled([
    StatusBar.setStyle({ style: dark ? Style.Dark : Style.Light }),
    StatusBar.setOverlaysWebView({ overlay: false }),
    platform === "android"
      ? StatusBar.setBackgroundColor({ color: initialColor })
      : Promise.resolve(),
  ]);

  await SplashScreen.hide();
}
