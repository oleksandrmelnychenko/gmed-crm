import type { Lang } from "@/lib/i18n";

/**
 * Local scan bridge of the GMED Scan agent (`gmed-scan serve`,
 * crates/scan-agent/src/bridge.rs): it scans on the network scanner and
 * hands the PDF to this page, which uploads it like a dropped file.
 *
 * Plain `fetch` on purpose, never `apiFetch`: the bridge is another origin
 * on this computer and must never receive a GMED token or cookie.
 */
export const BRIDGE_URL = "http://127.0.0.1:47913";

const STATUS_TIMEOUT_MS = 1500;

export type ScanBridgeScanner = {
  name: string;
  uuid: string | null;
  reachable: boolean;
};

export type ScanBridgeStatus = {
  version: string;
  scanner: ScanBridgeScanner | null;
  busy: boolean;
};

export type ScanBridgeOptions = {
  source?: "adf" | "flatbed";
  duplex?: boolean;
  color?: "color" | "grayscale" | "bw";
  resolution?: number;
};

/** `unreachable` when the bridge does not answer, else the bridge's code. */
export class ScanBridgeError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message || code);
    this.name = "ScanBridgeError";
    this.code = code;
  }
}

const bridgeRequest: RequestInit = {
  credentials: "omit",
  cache: "no-store",
  referrerPolicy: "no-referrer",
};

function isScanner(value: unknown): value is ScanBridgeScanner {
  if (!value || typeof value !== "object") return false;
  const scanner = value as Record<string, unknown>;
  return (
    typeof scanner.name === "string" &&
    (scanner.uuid === null || scanner.uuid === undefined || typeof scanner.uuid === "string") &&
    typeof scanner.reachable === "boolean"
  );
}

/** The bridge's status, or `null` when no bridge answers on this computer. */
export async function fetchScanBridgeStatus(): Promise<ScanBridgeStatus | null> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), STATUS_TIMEOUT_MS);
  try {
    const response = await fetch(`${BRIDGE_URL}/v1/status`, {
      ...bridgeRequest,
      method: "GET",
      signal: controller.signal,
    });
    if (!response.ok) return null;
    const body = (await response.json()) as Record<string, unknown>;
    if (!body || typeof body !== "object") return null;
    const scanner = isScanner(body.scanner)
      ? { ...body.scanner, uuid: body.scanner.uuid ?? null }
      : null;
    return {
      version: typeof body.version === "string" ? body.version : "",
      scanner,
      busy: body.busy === true,
    };
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

function fallbackScanName(now = new Date()) {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `scan-${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}.pdf`;
}

/** File name from a `Content-Disposition` header, without any path. */
export function scanFileName(header: string | null, now = new Date()): string {
  let name = "";
  if (header) {
    const encoded = /filename\*\s*=\s*(?:UTF-8|utf-8)''([^;]+)/.exec(header);
    const quoted = /filename\s*=\s*"([^"]*)"/.exec(header);
    const bare = /filename\s*=\s*([^;"\s]+)/.exec(header);
    if (encoded) {
      try {
        name = decodeURIComponent(encoded[1].trim());
      } catch {
        name = "";
      }
    }
    if (!name) name = quoted?.[1] ?? bare?.[1] ?? "";
  }
  name = name.split(/[\\/]/).pop()?.trim() ?? "";
  if (!name || name === "." || name === "..") return fallbackScanName(now);
  return /\.pdf$/i.test(name) ? name : `${name}.pdf`;
}

/**
 * Scan on the bridge's scanner and return the PDF as a file. No timeout:
 * a thick stack in the feeder takes minutes.
 */
export async function scanViaBridge(options: ScanBridgeOptions = {}): Promise<File> {
  let response: Response;
  try {
    response = await fetch(`${BRIDGE_URL}/v1/scan`, {
      ...bridgeRequest,
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(options),
    });
  } catch {
    throw new ScanBridgeError("unreachable", "");
  }
  if (!response.ok) {
    let code = "scan_failed";
    let message = "";
    try {
      const body = (await response.json()) as { error?: unknown; message?: unknown };
      if (typeof body.error === "string" && body.error) code = body.error;
      if (typeof body.message === "string") message = body.message;
    } catch {
      // No JSON body: keep the generic code.
    }
    throw new ScanBridgeError(code, message);
  }
  const blob = await response.blob();
  return new File([blob], scanFileName(response.headers.get("Content-Disposition")), {
    type: "application/pdf",
    lastModified: Date.now(),
  });
}

/**
 * Safari itself: Chrome, Edge and Opera also carry "Safari/" in the user
 * agent but name themselves next to it, Firefox does not carry it.
 */
export function isSafari(userAgent: string): boolean {
  return (
    /Safari\//.test(userAgent) &&
    !/(Chrome|Chromium|Edg|OPR|CriOS|FxiOS|EdgiOS)\//.test(userAgent)
  );
}

function currentUserAgent(): string {
  return typeof navigator === "undefined" ? "" : navigator.userAgent;
}

/** The message for the intake error banner. */
export function scanBridgeErrorMessage(
  error: unknown,
  lang: Lang,
  userAgent = currentUserAgent(),
): string {
  const ru = lang === "ru";
  const code = error instanceof ScanBridgeError ? error.code : "unreachable";
  switch (code) {
    case "unreachable":
      // Safari refuses an HTTPS page's request to http://127.0.0.1, so the
      // bridge never hears from it even while it runs (clinic Mac,
      // 2026-12-13: Chrome scanned, Safari did not).
      if (isSafari(userAgent)) {
        return ru
          ? "Safari блокирует связь с GMED Scan: откройте консоль в Chrome, Edge или Firefox"
          : "Safari blockiert die Verbindung zu GMED Scan: Konsole in Chrome, Edge oder Firefox öffnen";
      }
      return ru
        ? "Сканер не подключен: запустите GMED Scan на этом компьютере"
        : "Scanner nicht verbunden: GMED Scan auf diesem Computer starten";
    case "no_scanner":
    case "scanner_unreachable":
      return ru ? "Сканер не найден в сети" : "Scanner im Netzwerk nicht gefunden";
    case "adf_empty":
      return ru ? "В лотке нет листов" : "Keine Blätter im Einzug";
    case "busy":
      return ru ? "Сканер занят" : "Scanner ist belegt";
    default: {
      const message = error instanceof Error ? error.message : "";
      return message && message !== code
        ? message
        : ru
          ? "Сканирование не удалось"
          : "Scannen fehlgeschlagen";
    }
  }
}
