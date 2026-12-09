import { afterEach, describe, expect, it, vi } from "vitest";

function setWindowOrigin(origin: string) {
  const events = new EventTarget();
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      location: {
        origin,
      },
      addEventListener: events.addEventListener.bind(events),
      removeEventListener: events.removeEventListener.bind(events),
      dispatchEvent: events.dispatchEvent.bind(events),
    },
  });
}

function setTokenStorage(accessToken: string | null = null, refreshToken: string | null = null) {
  const values = new Map<string, string>();
  if (accessToken) values.set("gmed_access_token", accessToken);
  if (refreshToken) values.set("gmed_refresh_token", refreshToken);

  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: {
      getItem: vi.fn((key: string) => values.get(key) ?? null),
      setItem: vi.fn((key: string, value: string) => {
        values.set(key, value);
      }),
      removeItem: vi.fn((key: string) => {
        values.delete(key);
      }),
    },
  });
}

function jwtWithExp(exp: number) {
  const payload = Buffer.from(JSON.stringify({ exp }), "utf8").toString("base64url");
  return `header.${payload}.signature`;
}

async function loadApiModule(apiOrigin = "") {
  vi.resetModules();
  vi.stubEnv("VITE_API_BASE_URL", apiOrigin);
  return import("./api");
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
  vi.resetModules();
  Reflect.deleteProperty(globalThis, "window");
  Reflect.deleteProperty(globalThis, "localStorage");
});

describe("ended session", () => {
  it("stops the portal's session-only reads after sign-out without a request, until the next sign-in", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("test-token");
    const fetchMock = vi.fn(async () => new Response("{}", { status: 200, headers: { "Content-Type": "application/json" } }));
    vi.stubGlobal("fetch", fetchMock);
    const { apiFetch, markApiSessionEnded } = await loadApiModule();
    markApiSessionEnded(true);
    await expect(apiFetch("/me/documents")).rejects.toMatchObject({ status: 401, code: "session_ended" });
    await expect(apiFetch("/notifications/unread-count")).rejects.toMatchObject({ code: "session_ended" });
    expect(fetchMock).not.toHaveBeenCalled();
    // Public and sign-in requests still go out.
    await apiFetch("/public/payer-link/abc");
    expect(fetchMock).toHaveBeenCalledTimes(1);
    markApiSessionEnded(false);
    await apiFetch("/me/documents");
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it("lifts the stop for a newly shown user, not for the one signing out", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("test-token");
    const fetchMock = vi.fn(async () => new Response("{}", { status: 200, headers: { "Content-Type": "application/json" } }));
    vi.stubGlobal("fetch", fetchMock);
    const { apiFetch, markApiSessionEnded, noteApiSessionUser } = await loadApiModule();
    noteApiSessionUser("user-a");
    markApiSessionEnded(true);
    noteApiSessionUser("user-a");
    await expect(apiFetch("/me/documents")).rejects.toMatchObject({ code: "session_ended" });
    noteApiSessionUser(null);
    noteApiSessionUser("user-a");
    await apiFetch("/me/documents");
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
});

describe("API validation errors", () => {
  it("scopes cached JSON, mutations and file downloads to the selected patient", async () => {
    setWindowOrigin("http://app.local:4173");
    const payload = Buffer.from(JSON.stringify({ sub: "guardian", exp: 4102444800 })).toString("base64url");
    setTokenStorage(`header.${payload}.signature`);
    const fetchMock = vi.fn(async (_url: unknown, init?: RequestInit) => new Response(
      JSON.stringify({ patient: new Headers(init?.headers).get("X-Patient-Id") }),
      { status: 200, headers: { "Content-Type": "application/json" } },
    ));
    vi.stubGlobal("fetch", fetchMock);
    const { apiFetch, apiFetchFile } = await loadApiModule();
    const { selectPortalPatient } = await import("./portal-patient-context");
    selectPortalPatient("guardian", "first");
    expect(await apiFetch("/me/documents", { cacheTtlMs: 15_000 })).toEqual({ patient: "first" });
    selectPortalPatient("guardian", "second");
    expect(await apiFetch("/me/documents", { cacheTtlMs: 15_000 })).toEqual({ patient: "second" });
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(await apiFetch("/me/privacy-requests", { method: "POST", body: "{}" })).toEqual({ patient: "second" });
    await apiFetchFile("/me/documents/document/download");
    expect(new Headers(fetchMock.mock.calls.at(-1)?.[1]?.headers).get("X-Patient-Id")).toBe("second");
    selectPortalPatient("another-account", "foreign");
    expect(await apiFetch("/me/documents")).toEqual({ patient: null });
    selectPortalPatient("", null);
  });

  it("preserves the field validation detail from an Axum plain-text 422", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("test-token");
    const detail = "Failed to deserialize the JSON body into the target type: assigned_to: invalid UUID";
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(detail, {
      status: 422, headers: { "Content-Type": "text/plain; charset=utf-8" },
    })));
    const { apiFetch } = await loadApiModule();
    await expect(apiFetch("/concierge-operational-items", { method: "POST", body: "{}" }))
      .rejects.toMatchObject({ message: detail, status: 422, code: "invalid_request" });
  });

  it("does not show the server's English text for a restricted patient", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("test-token");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(JSON.stringify({
      error: "Locked", message: "patient processing is restricted",
    }), { status: 423, headers: { "Content-Type": "application/json" } })));
    const { apiFetch } = await loadApiModule();
    const failure = await apiFetch("/patients/p/allergies", { method: "POST", body: "{}" })
      .catch((error: Error) => error);
    expect((failure as Error).message).not.toContain("patient processing is restricted");
    expect((failure as Error).message).toContain("18");
  });

  it("shows a refused erasure in the user's language with the retention date", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("test-token");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(JSON.stringify({
      error: "erasure_blocked_by_retention",
      message: "The patient's medical documentation must be kept until 11.10.2056",
      retention_until: "2056-10-11T10:00:00+00:00",
      retention_until_display: "11.10.2056",
    }), { status: 409, headers: { "Content-Type": "application/json" } })));
    const { apiFetch } = await loadApiModule();
    const failure = await apiFetch("/admin/compliance/privacy-requests/r/execute", {
      method: "POST",
      body: "{}",
    }).catch((error: unknown) => error as Error & { code?: string });
    expect(failure).toMatchObject({ status: 409, code: "erasure_blocked_by_retention" });
    expect(failure.message).toContain("11.10.2056");
    expect(failure.message).toContain("§ 630f");
    expect(failure.message).not.toContain("{retention_until_display}");
    expect(failure.message).not.toContain("The patient's medical documentation");
  });

  it("names the open orders and invoices that hold an erasure, in the user's language", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("test-token");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(JSON.stringify({
      error: "erasure_blocked_by_open_business",
      message: "The patient still has open orders (A-1) or open invoices (R-7; drafts: 1).",
      open_orders: ["A-20261012-0001"],
      open_invoices: ["R-2026-0007"],
      open_invoice_drafts: 1,
      open_orders_label: "A-20261012-0001",
      open_invoices_label: "R-2026-0007",
    }), { status: 409, headers: { "Content-Type": "application/json" } })));
    const { apiFetch } = await loadApiModule();
    const failure = await apiFetch("/admin/compliance/privacy-requests/r/execute", { method: "POST", body: "{}" })
      .catch((error: unknown) => error as Error & { code?: string });
    expect(failure).toMatchObject({ status: 409, code: "erasure_blocked_by_open_business" });
    expect(failure.message).toContain("A-20261012-0001");
    expect(failure.message).toContain("R-2026-0007");
    expect(failure.message).not.toContain("{open_");
    expect(failure.message).not.toContain("The patient still has");
  });

  it("explains in the user's language why a file with a sent translation is kept", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("test-token");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(JSON.stringify({
      error: "document_translation_delivery_protected",
      message: "A translation of this document was sent or signed; the document and its translations are kept",
    }), { status: 409, headers: { "Content-Type": "application/json" } })));
    const { apiFetch } = await loadApiModule();
    const failure = await apiFetch("/documents/d/delete", { method: "POST", body: "{}" })
      .catch((error: unknown) => error as Error & { code?: string });
    expect(failure).toMatchObject({ status: 409, code: "document_translation_delivery_protected" });
    expect(failure.message).not.toContain("A translation of this document");
    expect(failure.message.length).toBeGreaterThan(20);
  });

  it("shows a refused upload in the user's language with the size limit (QA T3-08)", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("test-token");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response(JSON.stringify({
      error: "upload_too_large",
      message: "File too large (max 25MB)",
      max_mb: 25,
    }), { status: 413, headers: { "Content-Type": "application/json" } })));
    const { apiFetch, localizedApiErrorText } = await loadApiModule();
    const failure = await apiFetch("/documents/upload", { method: "POST", body: "{}" })
      .catch((error: unknown) => error as Error & { code?: string });
    expect(failure).toMatchObject({ status: 413, code: "upload_too_large" });
    expect(failure.message).not.toContain("File too large");
    expect(failure.message).toContain("25");
    // The receipt upload (XMLHttpRequest) reads the same texts; an unknown or inherited code has none.
    expect(localizedApiErrorText({ error: "upload_blocked_type", message: "File type is not allowed for upload" }))
      .not.toContain("not allowed");
    expect(localizedApiErrorText({ error: "toString", message: "x" })).toBeUndefined();
    expect(localizedApiErrorText({ error: "some_unknown_code", message: "x" })).toBeUndefined();
  });

  it("does not display a gateway HTML page as a validation message", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("test-token");
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response("<html>private proxy detail</html>", {
      status: 422, statusText: "Unprocessable Entity", headers: { "Content-Type": "text/html" },
    })));
    const { apiFetch } = await loadApiModule();
    await expect(apiFetch("/concierge-operational-items", { method: "POST", body: "{}" }))
      .rejects.toMatchObject({ message: "422 Unprocessable Entity", status: 422 });
  });
});

describe("API URL builders", () => {
  it("keeps HTTP API paths relative when no dedicated API origin is configured", async () => {
    setWindowOrigin("http://app.local:4173");
    const { buildApiUrl, buildApiWebSocketUrl } = await loadApiModule();

    expect(buildApiUrl("/documents/123/download")).toBe(
      "/api/v1/documents/123/download",
    );
    expect(
      buildApiUrl("/stats/reports/export", {
        section: "provider_costs",
        include_archived: false,
      }),
    ).toBe(
      "/api/v1/stats/reports/export?section=provider_costs&include_archived=false",
    );
    expect(buildApiWebSocketUrl("/messages/ws", { last_seq: 42 })).toBe(
      "ws://app.local:4173/api/v1/messages/ws?last_seq=42",
    );
    expect(() => buildApiWebSocketUrl("/messages/ws", { token: "abc123" })).toThrow(
      "Bearer tokens must not be placed in WebSocket URLs",
    );
  });

  it("uses the explicit API origin for HTTP and derives WebSocket protocol from that origin", async () => {
    setWindowOrigin("http://app.local:4173");
    const { buildApiUrl, buildApiWebSocketUrl } = await loadApiModule(
      "https://api.example.com",
    );

    expect(buildApiUrl("/documents/123/download")).toBe(
      "https://api.example.com/api/v1/documents/123/download",
    );
    expect(buildApiWebSocketUrl("/messages/ws")).toBe(
      "wss://api.example.com/api/v1/messages/ws",
    );
  });

  it("authenticates WebSockets in the first frame without putting the token in the URL", async () => {
    setWindowOrigin("https://app.local");
    const sockets: Array<{
      url: string;
      sent: string[];
      open: (() => void) | null;
    }> = [];
    class FakeWebSocket {
      url: string;
      sent: string[] = [];
      open: (() => void) | null = null;
      constructor(url: string) {
        this.url = url;
        sockets.push(this);
      }
      addEventListener(type: string, listener: () => void) {
        if (type === "open") this.open = listener;
      }
      send(value: string) {
        this.sent.push(value);
      }
    }
    vi.stubGlobal("WebSocket", FakeWebSocket);
    const { openAuthenticatedApiWebSocket } = await loadApiModule();

    openAuthenticatedApiWebSocket("/events/ws", "secret-jwt", { last_seq: 7 });
    expect(sockets[0]?.url).toBe("wss://app.local/api/v1/events/ws?last_seq=7");
    expect(sockets[0]?.url).not.toContain("secret-jwt");
    sockets[0]?.open?.();
    expect(sockets[0]?.sent).toEqual([
      JSON.stringify({ type: "auth", token: "secret-jwt" }),
    ]);
  });
});

describe("API request deduplication and cache", () => {
  it("refreshes an expired token before opening either WebSocket transport", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage(jwtWithExp(Math.floor(Date.now() / 1000) - 1), "refresh-token");
    const freshToken = jwtWithExp(Math.floor(Date.now() / 1000) + 900);
    const fetchMock = vi.fn().mockResolvedValue(new Response(JSON.stringify({
      access_token: freshToken, refresh_token: "next-refresh-token",
    }), { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);
    const { getWebSocketAccessToken } = await loadApiModule();
    expect(await Promise.all([getWebSocketAccessToken(), getWebSocketAccessToken()]))
      .toEqual([freshToken, freshToken]);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it("does not authenticate a WebSocket with an expired token when refresh fails", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage(jwtWithExp(Math.floor(Date.now() / 1000) - 1), "refresh-token");
    vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("offline")));
    const { getWebSocketAccessToken } = await loadApiModule();
    expect(await getWebSocketAccessToken()).toBeNull();
  });

  it("deduplicates concurrent GET requests for the same URL", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("token-a");
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ ok: true }), { status: 200 }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const { apiFetch } = await loadApiModule();
    const [left, right] = await Promise.all([
      apiFetch<{ ok: boolean }>("/patients"),
      apiFetch<{ ok: boolean }>("/patients"),
    ]);

    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(left).toEqual({ ok: true });
    expect(right).toEqual({ ok: true });
  });

  it("uses short-lived GET cache and clears it after a mutation", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("token-a");
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ version: 1 }), { status: 200 }),
      )
      .mockResolvedValueOnce(new Response(JSON.stringify({ ok: true }), { status: 200 }))
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ version: 2 }), { status: 200 }),
      );
    vi.stubGlobal("fetch", fetchMock);

    const { apiFetch } = await loadApiModule();
    const [first, cached, afterMutation] = await apiFetch<{
      version: number;
    }>("/meta", {
      cacheTtlMs: 30_000,
    }).then((firstResult) =>
      apiFetch<{ version: number }>("/meta", {
        cacheTtlMs: 30_000,
      }).then((cachedResult) =>
        apiFetch<{ ok: boolean }>("/meta/update", {
          method: "POST",
          body: JSON.stringify({ ok: true }),
        }).then(() =>
          apiFetch<{ version: number }>("/meta", {
            cacheTtlMs: 30_000,
          }).then(
            (afterMutationResult) =>
              [firstResult, cachedResult, afterMutationResult] as const,
          ),
        ),
      ),
    );

    expect(fetchMock).toHaveBeenCalledTimes(3);
    expect(first.version).toBe(1);
    expect(cached.version).toBe(1);
    expect(afterMutation.version).toBe(2);
  });

  it("does not let a pre-mutation GET repopulate cache after it resolves last", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("token-a");
    let resolveOldGet!: (response: Response) => void;
    let resolveNewGet!: (response: Response) => void;
    let getCount = 0;
    const fetchMock = vi.fn((_url: string, init?: RequestInit) => {
      if ((init?.method ?? "GET") === "POST") {
        return Promise.resolve(
          new Response(JSON.stringify({ ok: true }), { status: 200 }),
        );
      }

      getCount += 1;
      return new Promise<Response>((resolve) => {
        if (getCount === 1) resolveOldGet = resolve;
        else resolveNewGet = resolve;
      });
    });
    vi.stubGlobal("fetch", fetchMock);

    const { apiFetch } = await loadApiModule();
    const oldGet = apiFetch<{ version: number }>("/meta", {
      cacheTtlMs: 30_000,
    });
    await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));

    await apiFetch("/meta/update", {
      method: "POST",
      body: JSON.stringify({ ok: true }),
    });
    const newGet = apiFetch<{ version: number }>("/meta", {
      cacheTtlMs: 30_000,
    });
    await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(3));

    resolveNewGet(
      new Response(JSON.stringify({ version: 2 }), { status: 200 }),
    );
    await expect(newGet).resolves.toEqual({ version: 2 });
    resolveOldGet(
      new Response(JSON.stringify({ version: 1 }), { status: 200 }),
    );
    await expect(oldGet).resolves.toEqual({ version: 1 });

    await expect(
      apiFetch<{ version: number }>("/meta", { cacheTtlMs: 30_000 }),
    ).resolves.toEqual({ version: 2 });
    expect(fetchMock).toHaveBeenCalledTimes(3);
  });

  it("keeps a newer in-flight GET registered when the invalidated GET settles", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("token-a");
    let resolveOldGet!: (response: Response) => void;
    let resolveNewGet!: (response: Response) => void;
    let getCount = 0;
    const fetchMock = vi.fn((_url: string, init?: RequestInit) => {
      if ((init?.method ?? "GET") === "POST") {
        return Promise.resolve(
          new Response(JSON.stringify({ ok: true }), { status: 200 }),
        );
      }

      getCount += 1;
      return new Promise<Response>((resolve) => {
        if (getCount === 1) resolveOldGet = resolve;
        else resolveNewGet = resolve;
      });
    });
    vi.stubGlobal("fetch", fetchMock);

    const { apiFetch } = await loadApiModule();
    const oldGet = apiFetch<{ version: number }>("/meta");
    await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
    await apiFetch("/meta/update", { method: "POST" });
    const newGet = apiFetch<{ version: number }>("/meta");
    await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(3));

    resolveOldGet(
      new Response(JSON.stringify({ version: 1 }), { status: 200 }),
    );
    await oldGet;
    const joinedNewGet = apiFetch<{ version: number }>("/meta");
    expect(fetchMock).toHaveBeenCalledTimes(3);

    resolveNewGet(
      new Response(JSON.stringify({ version: 2 }), { status: 200 }),
    );
    await expect(Promise.all([newGet, joinedNewGet])).resolves.toEqual([
      { version: 2 },
      { version: 2 },
    ]);
    expect(fetchMock).toHaveBeenCalledTimes(3);
  });
});

describe("API auth session refresh", () => {
  it("reads the access-token expiry from the JWT payload", async () => {
    setWindowOrigin("http://app.local:4173");
    const exp = Math.floor(Date.now() / 1000) + 600;
    setTokenStorage(jwtWithExp(exp), "refresh-a");

    const { getAccessTokenExpiresAtMs } = await loadApiModule();

    expect(getAccessTokenExpiresAtMs()).toBe(exp * 1000);
  });

  it("deduplicates concurrent refresh calls, stores access token, and scrubs legacy refresh token on web", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("stale-access", "refresh-a");
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(
        JSON.stringify({ access_token: "access-b" }),
        { status: 200 },
      ),
    );
    vi.stubGlobal("fetch", fetchMock);

    const { refreshAuthSession } = await loadApiModule();
    const [left, right] = await Promise.all([
      refreshAuthSession(),
      refreshAuthSession(),
    ]);

    expect(fetchMock).toHaveBeenCalledTimes(1);
    const refreshInit = fetchMock.mock.calls[0]?.[1] as RequestInit | undefined;
    expect(refreshInit?.credentials).toBe("include");
    expect(new Headers(refreshInit?.headers).get("X-Auth-Transport")).toBe("cookie");
    expect(left).toBe("access-b");
    expect(right).toBe("access-b");
    expect(localStorage.setItem).toHaveBeenCalledWith("gmed_access_token", "access-b");
    expect(localStorage.setItem).not.toHaveBeenCalledWith("gmed_refresh_token", expect.anything());
    expect(localStorage.removeItem).toHaveBeenCalledWith("gmed_refresh_token");
  });

  it("refreshes web sessions via HttpOnly cookie when no refresh token is in localStorage", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("stale-access");
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ access_token: "access-cookie-rotated" }), { status: 200 }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const { refreshAuthSession } = await loadApiModule();
    await expect(refreshAuthSession()).resolves.toBe("access-cookie-rotated");

    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock.mock.calls[0]?.[0]).toBe("/api/v1/auth/refresh");
    const refreshInit = fetchMock.mock.calls[0]?.[1] as RequestInit | undefined;
    expect(refreshInit?.credentials).toBe("include");
    expect(refreshInit?.body).toBe("{}");
    expect(new Headers(refreshInit?.headers).get("X-Auth-Transport")).toBe("cookie");
    expect(localStorage.setItem).toHaveBeenCalledWith("gmed_access_token", "access-cookie-rotated");
    expect(localStorage.removeItem).toHaveBeenCalledWith("gmed_refresh_token");
  });

  it("does not restore tokens when logout clears storage during refresh", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("stale-access", "refresh-a");
    const fetchMock = vi.fn().mockImplementation(async () => {
      localStorage.removeItem("gmed_access_token");
      localStorage.removeItem("gmed_refresh_token");
      return new Response(
        JSON.stringify({ access_token: "access-b", refresh_token: "refresh-b" }),
        { status: 200 },
      );
    });
    vi.stubGlobal("fetch", fetchMock);

    const { refreshAuthSession } = await loadApiModule();

    await expect(refreshAuthSession()).resolves.toBeNull();
    expect(localStorage.setItem).not.toHaveBeenCalledWith(
      "gmed_access_token",
      "access-b",
    );
    expect(localStorage.setItem).not.toHaveBeenCalledWith(
      "gmed_refresh_token",
      "refresh-b",
    );
  });

  it("refreshes an expiring access token before sending a protected request", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage(jwtWithExp(Math.floor(Date.now() / 1000) + 10), "refresh-a");
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({ access_token: "access-b", refresh_token: "refresh-b" }),
          { status: 200 },
        ),
      )
      .mockResolvedValueOnce(new Response(JSON.stringify({ ok: true }), { status: 200 }));
    vi.stubGlobal("fetch", fetchMock);

    const { apiFetch } = await loadApiModule();
    await expect(
      apiFetch<{ ok: boolean }>("/framework-contracts/contract-1/status", {
        method: "POST",
        body: JSON.stringify({ status: "signed" }),
      }),
    ).resolves.toEqual({ ok: true });

    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(fetchMock.mock.calls[0]?.[0]).toBe("/api/v1/auth/refresh");
    const retriedInit = fetchMock.mock.calls[1]?.[1] as RequestInit | undefined;
    expect(new Headers(retriedInit?.headers).get("Authorization")).toBe(
      "Bearer access-b",
    );
  });
});

describe("API error handling", () => {
  it("rejects stalled requests with a timeout error", async () => {
    vi.useFakeTimers();
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("token-a");
    vi.stubGlobal(
      "fetch",
      vi.fn((_url: string, init?: RequestInit) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () => {
            reject(new DOMException("Aborted", "AbortError"));
          });
        }),
      ),
    );

    const { apiFetch } = await loadApiModule();
    const request = apiFetch<{ ok: boolean }>("/slow", { timeoutMs: 25 });
    const assertion = expect(request).rejects.toMatchObject({
      name: "ApiRequestError",
      code: "timeout",
    });
    await vi.advanceTimersByTimeAsync(25);

    await assertion;
  });

  it("surfaces HTTP status and error code for server errors", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("token-a");
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(
        new Response(JSON.stringify({ error: "internal", message: "Failed" }), {
          status: 500,
          statusText: "Internal Server Error",
        }),
      ),
    );

    const { apiFetch } = await loadApiModule();

    await expect(apiFetch("/meta")).rejects.toMatchObject({
      name: "ApiRequestError",
      status: 500,
      code: "internal",
      message: "Failed",
    });
  });

  it("clears tokens and emits session-expired when refresh fails after a 401", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage("stale-access", "stale-refresh");
    const sessionExpired = vi.fn();
    window.addEventListener("gmed:auth-session-expired", sessionExpired);
    vi.stubGlobal(
      "fetch",
      vi
        .fn()
        .mockResolvedValueOnce(
          new Response(JSON.stringify({ error: "unauthorized" }), { status: 401 }),
        )
        .mockResolvedValueOnce(
          new Response(JSON.stringify({ error: "invalid_token" }), { status: 401 }),
        ),
    );

    const { apiFetch } = await loadApiModule();

    await expect(apiFetch("/me")).rejects.toMatchObject({
      status: 401,
      code: "unauthorized",
    });
    expect(localStorage.removeItem).toHaveBeenCalledWith("gmed_access_token");
    expect(localStorage.removeItem).toHaveBeenCalledWith("gmed_refresh_token");
    expect(sessionExpired).toHaveBeenCalledTimes(1);
  });

  it("expires a stale authenticated tab when shared tokens were already cleared", async () => {
    setWindowOrigin("http://app.local:4173");
    setTokenStorage();
    const sessionExpired = vi.fn();
    window.addEventListener("gmed:auth-session-expired", sessionExpired);
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue(
        new Response(JSON.stringify({ error: "invalid_token" }), { status: 401 }),
      ),
    );

    const { apiFetch } = await loadApiModule();

    await expect(apiFetch("/documents/document-1/review-status")).rejects.toMatchObject({
      status: 401,
      code: "invalid_token",
    });
    expect(sessionExpired).toHaveBeenCalledTimes(1);
  });

  it("deduplicates and caches GET requests even when callers supply an AbortSignal", async () => {
    setWindowOrigin("http://app.local:4173");
    let resolveFetch!: (value: Response) => void;
    const fetchMock = vi.fn().mockImplementation(
      () =>
        new Promise<Response>((resolve) => {
          resolveFetch = resolve;
        }),
    );
    vi.stubGlobal("fetch", fetchMock);

    const { apiFetch } = await loadApiModule();
    const firstController = new AbortController();
    const secondController = new AbortController();

    const first = apiFetch<{ ok: boolean }>("/health", {
      cacheTtlMs: 30_000,
      signal: firstController.signal,
    });
    const second = apiFetch<{ ok: boolean }>("/health", {
      cacheTtlMs: 30_000,
      signal: secondController.signal,
    });

    expect(fetchMock).toHaveBeenCalledTimes(1);

    firstController.abort();
    await expect(first).rejects.toMatchObject({ name: "AbortError" });

    resolveFetch(
      new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
    );
    await expect(second).resolves.toEqual({ ok: true });

    const thirdController = new AbortController();
    const third = await apiFetch<{ ok: boolean }>("/health", {
      cacheTtlMs: 30_000,
      signal: thirdController.signal,
    });
    expect(third).toEqual({ ok: true });
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });
});
