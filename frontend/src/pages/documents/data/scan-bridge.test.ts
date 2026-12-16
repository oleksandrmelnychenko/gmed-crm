import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  BRIDGE_URL,
  ScanBridgeError,
  fetchScanBridgeStatus,
  isSafari,
  scanBridgeErrorMessage,
  scanFileName,
  scanViaBridge,
} from "./scan-bridge";

const fetchMock = vi.fn<typeof fetch>();

function jsonResponse(status: number, body: unknown) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function expectNoCredentials(init: RequestInit | undefined) {
  expect(init?.credentials).toBe("omit");
  const headers = new Headers(init?.headers);
  expect(headers.has("Authorization")).toBe(false);
  expect(headers.has("Cookie")).toBe(false);
}

describe("scan bridge client", () => {
  beforeEach(() => {
    fetchMock.mockReset();
    vi.stubGlobal("fetch", fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("reads the status without credentials", async () => {
    fetchMock.mockResolvedValue(
      jsonResponse(200, {
        version: "0.3.0",
        scanner: { name: "EPSON DS-790WN", uuid: "4a3f", reachable: true },
        busy: false,
      }),
    );
    await expect(fetchScanBridgeStatus()).resolves.toEqual({
      version: "0.3.0",
      scanner: { name: "EPSON DS-790WN", uuid: "4a3f", reachable: true },
      busy: false,
    });
    const [url, init] = fetchMock.mock.calls[0];
    expect(url).toBe(`${BRIDGE_URL}/v1/status`);
    expect(BRIDGE_URL).toBe("http://127.0.0.1:47913");
    expectNoCredentials(init);
  });

  it("returns null when no bridge answers", async () => {
    fetchMock.mockRejectedValue(new TypeError("Failed to fetch"));
    await expect(fetchScanBridgeStatus()).resolves.toBeNull();

    fetchMock.mockResolvedValue(jsonResponse(403, { error: "forbidden_origin" }));
    await expect(fetchScanBridgeStatus()).resolves.toBeNull();

    fetchMock.mockResolvedValue(new Response("not json", { status: 200 }));
    await expect(fetchScanBridgeStatus()).resolves.toBeNull();
  });

  it("gives up on a hanging bridge after 1.5 seconds", async () => {
    vi.useFakeTimers();
    fetchMock.mockImplementation(
      (_url, init) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () =>
            reject(new DOMException("aborted", "AbortError")),
          );
        }),
    );
    const status = fetchScanBridgeStatus();
    await vi.advanceTimersByTimeAsync(1500);
    await expect(status).resolves.toBeNull();
  });

  it("keeps a status without a scanner", async () => {
    fetchMock.mockResolvedValue(
      jsonResponse(200, { version: "0.3.0", scanner: null, busy: true }),
    );
    await expect(fetchScanBridgeStatus()).resolves.toEqual({
      version: "0.3.0",
      scanner: null,
      busy: true,
    });
  });

  it("returns the scan as a PDF file named by the bridge", async () => {
    fetchMock.mockResolvedValue(
      new Response(new Blob(["%PDF-1.7 scan"], { type: "application/pdf" }), {
        status: 200,
        headers: {
          "Content-Type": "application/pdf",
          "Content-Disposition": 'attachment; filename="scan-20261202-091500.pdf"',
        },
      }),
    );
    const file = await scanViaBridge({ source: "flatbed" });
    expect(file).toBeInstanceOf(File);
    expect(file.name).toBe("scan-20261202-091500.pdf");
    expect(file.type).toBe("application/pdf");
    expect(await file.text()).toBe("%PDF-1.7 scan");

    const [url, init] = fetchMock.mock.calls[0];
    expect(url).toBe(`${BRIDGE_URL}/v1/scan`);
    expect(init?.method).toBe("POST");
    expect(JSON.parse(String(init?.body))).toEqual({ source: "flatbed" });
    expect(new Headers(init?.headers).get("Content-Type")).toBe("application/json");
    expectNoCredentials(init);
  });

  it("stops waiting for the scan when it is cancelled", async () => {
    fetchMock.mockImplementation(
      (_url, init) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () => reject(new DOMException("", "AbortError")));
        }),
    );
    const controller = new AbortController();
    const scan = scanViaBridge({}, controller.signal).catch((error: unknown) => error);
    controller.abort();
    await expect(scan).resolves.toBeInstanceOf(ScanBridgeError);
  });

  it("parses file names from Content-Disposition", () => {
    const now = new Date(2026, 11, 2, 9, 5, 7);
    expect(scanFileName('attachment; filename="scan-1.pdf"', now)).toBe("scan-1.pdf");
    expect(scanFileName("attachment; filename=scan-2.pdf", now)).toBe("scan-2.pdf");
    expect(scanFileName("attachment; filename*=UTF-8''Befund%20M%C3%A4rz.pdf", now)).toBe(
      "Befund März.pdf",
    );
    expect(scanFileName('attachment; filename="../../evil.pdf"', now)).toBe("evil.pdf");
    expect(scanFileName('attachment; filename="scan"', now)).toBe("scan.pdf");
    expect(scanFileName(null, now)).toBe("scan-20261202-090507.pdf");
    expect(scanFileName("attachment", now)).toBe("scan-20261202-090507.pdf");
  });

  it("maps bridge error codes to messages", async () => {
    const failWith = async (status: number, body: unknown) => {
      fetchMock.mockResolvedValueOnce(jsonResponse(status, body));
      return scanViaBridge().catch((error: unknown) => error);
    };

    const busy = await failWith(409, { error: "busy", message: "the scanner is busy" });
    expect(busy).toBeInstanceOf(ScanBridgeError);
    expect((busy as ScanBridgeError).code).toBe("busy");
    expect(scanBridgeErrorMessage(busy, "ru")).toBe("Сканер занят");
    expect(scanBridgeErrorMessage(busy, "de")).toBe("Scanner ist belegt");

    const empty = await failWith(422, { error: "adf_empty", message: "feeder empty" });
    expect(scanBridgeErrorMessage(empty, "ru")).toBe("В лотке нет листов");

    const noScanner = await failWith(503, { error: "no_scanner", message: "none" });
    expect(scanBridgeErrorMessage(noScanner, "ru")).toBe("Сканер не найден в сети");
    const unreachable = await failWith(502, { error: "scanner_unreachable", message: "x" });
    expect(scanBridgeErrorMessage(unreachable, "de")).toBe("Scanner im Netzwerk nicht gefunden");

    const other = await failWith(422, {
      error: "unsupported",
      message: "the scanner does not offer duplex scanning",
    });
    expect(scanBridgeErrorMessage(other, "ru")).toBe("the scanner does not offer duplex scanning");

    fetchMock.mockRejectedValueOnce(new TypeError("Failed to fetch"));
    const down = await scanViaBridge().catch((error: unknown) => error);
    expect((down as ScanBridgeError).code).toBe("unreachable");
    expect(scanBridgeErrorMessage(down, "ru")).toBe(
      "Сканер не подключен: запустите GMED Scan на этом компьютере",
    );
    expect(scanBridgeErrorMessage(down, "de")).toBe(
      "Scanner nicht verbunden: GMED Scan auf diesem Computer starten",
    );

    fetchMock.mockResolvedValueOnce(new Response("oops", { status: 500 }));
    const broken = await scanViaBridge().catch((error: unknown) => error);
    expect((broken as ScanBridgeError).code).toBe("scan_failed");
    expect(scanBridgeErrorMessage(broken, "de")).toBe("Scannen fehlgeschlagen");
  });

  it("tells a Safari user to open the console in another browser", () => {
    const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)";
    const safari = `${mac} AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15`;
    const chrome = `${mac} AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36`;
    const edge = `${chrome} Edg/142.0.0.0`;
    const firefox =
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:145.0) Gecko/20100101 Firefox/145.0";

    expect(isSafari(safari)).toBe(true);
    expect(isSafari(chrome)).toBe(false);
    expect(isSafari(edge)).toBe(false);
    expect(isSafari(firefox)).toBe(false);
    expect(isSafari("")).toBe(false);

    const down = new ScanBridgeError("unreachable", "");
    expect(scanBridgeErrorMessage(down, "ru", safari)).toBe(
      "Safari блокирует связь с GMED Scan: откройте консоль в Chrome, Edge или Firefox",
    );
    expect(scanBridgeErrorMessage(down, "de", safari)).toBe(
      "Safari blockiert die Verbindung zu GMED Scan: Konsole in Chrome, Edge oder Firefox öffnen",
    );
    expect(scanBridgeErrorMessage(down, "ru", chrome)).toBe(
      "Сканер не подключен: запустите GMED Scan на этом компьютере",
    );
    expect(scanBridgeErrorMessage(down, "ru", firefox)).toBe(
      "Сканер не подключен: запустите GMED Scan на этом компьютере",
    );
    expect(scanBridgeErrorMessage(new ScanBridgeError("busy", ""), "ru", safari)).toBe(
      "Сканер занят",
    );
  });
});
