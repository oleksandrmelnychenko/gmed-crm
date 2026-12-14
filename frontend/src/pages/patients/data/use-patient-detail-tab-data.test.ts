import { describe, expect, it, vi } from "vitest";

import {
  PATIENT_DETAIL_TAB_CACHE_TTL_MS,
  buildPatientDetailTabRequestKey,
  fetchPatientDocumentsTabBundle,
  patientDetailTabDataPresentation,
  type UsePatientDetailTabDataArgs,
} from "./use-patient-detail-tab-data";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeTabArgs(
  overrides: Partial<UsePatientDetailTabDataArgs> = {},
): UsePatientDetailTabDataArgs {
  return {
    activeTab: "documents",
    canViewAppointments: true,
    canViewCareHistory: true,
    canViewContracts: true,
    canViewDocuments: true,
    canViewInvoices: true,
    canViewOperationalSurface: true,
    deferredTimelineSearch: "",
    id: "pat-1",
    tabVersion: 1,
    timelineCategoryFilter: "all",
    timelineEntityFilter: "all",
    timelineLimit: 50,
    timelineOffset: 0,
    timelineRangeFilter: "all",
    timelineSourceFilter: "all",
    ...overrides,
  };
}

describe("use-patient-detail-tab-data optimizations", () => {
  it("dispatches documents, orders, appointments, and alerts in parallel before documents resolves", async () => {
    const docsGate = deferred<Array<{ id: string }>>();
    const ordersGate = deferred<Array<{ id: string }>>();
    const apptsGate = deferred<Array<{ id: string }>>();
    const alertsGate = deferred<{ missing_required_documents: number } | null>();
    const requestedPaths: string[] = [];

    const fetcher = vi.fn((path: string) => {
      requestedPaths.push(path);
      if (path.endsWith("/documents")) return docsGate.promise;
      if (path.endsWith("/orders")) return ordersGate.promise;
      if (path.endsWith("/appointments")) return apptsGate.promise;
      if (path.endsWith("/document-alerts")) return alertsGate.promise;
      return Promise.reject(new Error(`Unexpected path: ${path}`));
    }) as unknown as typeof import("@/lib/api").apiFetch;

    const bundlePromise = fetchPatientDocumentsTabBundle("pat-42", {
      canViewCareHistory: true,
      canViewAppointments: true,
      fetcher,
    });

    // All 4 endpoints must have been kicked off immediately in the same tick
    // without waiting for /documents to settle (no 2-RTT waterfall).
    expect(requestedPaths).toEqual([
      "/patients/pat-42/documents",
      "/patients/pat-42/orders",
      "/patients/pat-42/appointments",
      "/patients/pat-42/document-alerts",
    ]);

    docsGate.resolve([{ id: "doc-1" }]);
    ordersGate.resolve([{ id: "ord-1" }]);
    apptsGate.resolve([{ id: "apt-1" }]);
    alertsGate.resolve({ missing_required_documents: 2 });

    const bundle = await bundlePromise;
    expect(bundle.documents).toEqual([{ id: "doc-1" }]);
    expect(bundle.orders).toEqual([{ id: "ord-1" }]);
    expect(bundle.appointments).toEqual([{ id: "apt-1" }]);
    expect(bundle.documentAlerts).toEqual({ missing_required_documents: 2 });
  });

  it("skips care-history/appointment companion requests when permissions disallow them and tolerates optional failures", async () => {
    const fetcher = vi.fn((path: string) => {
      if (path.endsWith("/documents")) return Promise.resolve([{ id: "doc-1" }]);
      if (path.endsWith("/orders")) return Promise.reject(new Error("orders failed"));
      if (path.endsWith("/document-alerts")) return Promise.reject(new Error("alerts failed"));
      return Promise.resolve([]);
    }) as unknown as typeof import("@/lib/api").apiFetch;

    const restricted = await fetchPatientDocumentsTabBundle("pat-1", {
      canViewCareHistory: false,
      canViewAppointments: false,
      fetcher,
    });
    expect(fetcher).toHaveBeenCalledTimes(1);
    expect(restricted.orders).toEqual([]);
    expect(restricted.appointments).toEqual([]);
    expect(restricted.documentAlerts).toBeNull();

    fetcher.mockClear();
    const partial = await fetchPatientDocumentsTabBundle("pat-1", {
      canViewCareHistory: true,
      canViewAppointments: false,
      fetcher,
    });
    expect(fetcher).toHaveBeenCalledTimes(3);
    expect(partial.documents).toEqual([{ id: "doc-1" }]);
    expect(partial.orders).toEqual([]);
    expect(partial.appointments).toEqual([]);
    expect(partial.documentAlerts).toBeNull();
  });

  it("excludes timeline filters from request keys on non-timeline tabs to prevent unnecessary refetches", () => {
    const baseDocsKey = buildPatientDetailTabRequestKey(makeTabArgs({ activeTab: "documents" }));
    const changedTimelineDocsKey = buildPatientDetailTabRequestKey(
      makeTabArgs({
        activeTab: "documents",
        deferredTimelineSearch: "cardiology",
        timelineCategoryFilter: "medical",
        timelineEntityFilter: "order",
        timelineOffset: 50,
      }),
    );
    expect(changedTimelineDocsKey).toBe(baseDocsKey);

    const baseTimelineKey = buildPatientDetailTabRequestKey(makeTabArgs({ activeTab: "timeline" }));
    const filteredTimelineKey = buildPatientDetailTabRequestKey(
      makeTabArgs({
        activeTab: "timeline",
        deferredTimelineSearch: "cardiology",
      }),
    );
    expect(filteredTimelineKey).not.toBe(baseTimelineKey);
  });

  it("forwards cacheTtlMs, signal, and forceFresh when loading the documents tab bundle", async () => {
    const controller = new AbortController();
    const fetcher = vi.fn((path: string) => {
      if (path.endsWith("/document-alerts")) return Promise.resolve(null);
      return Promise.resolve([]);
    }) as unknown as typeof import("@/lib/api").apiFetch;

    await fetchPatientDocumentsTabBundle("pat-9", {
      canViewCareHistory: true,
      canViewAppointments: true,
      fetcher,
      signal: controller.signal,
      forceFresh: true,
    });

    expect(fetcher).toHaveBeenCalledTimes(4);
    for (const [, options] of vi.mocked(fetcher).mock.calls) {
      expect(options).toEqual({
        cacheTtlMs: PATIENT_DETAIL_TAB_CACHE_TTL_MS,
        forceFresh: true,
        signal: controller.signal,
      });
    }
  });

  it("avoids tab spinner flash on revisit and keeps non-timeline tabs mounted during background reloads", () => {
    const settledDocsKey = "pat-1:documents:1";

    // Revisit of already settled tab: instant render, no loader.
    expect(
      patientDetailTabDataPresentation({
        activeTab: "documents",
        requestedPatientId: "pat-1",
        loadedPatientId: "pat-1",
        requestKey: settledDocsKey,
        settledKeysByTab: { documents: settledDocsKey },
        errorByTab: {},
      }),
    ).toEqual({
      isSuccessSettled: true,
      isSettled: true,
      hasLoadedTabData: true,
      tabError: "",
      tabLoading: false,
    });

    // Background reload on same patient (tabVersion incremented): keep documents mounted.
    expect(
      patientDetailTabDataPresentation({
        activeTab: "documents",
        requestedPatientId: "pat-1",
        loadedPatientId: "pat-1",
        requestKey: "pat-1:documents:2",
        settledKeysByTab: { documents: settledDocsKey },
        errorByTab: {},
      }),
    ).toEqual({
      isSuccessSettled: false,
      isSettled: false,
      hasLoadedTabData: true,
      tabError: "",
      tabLoading: false,
    });

    // Navigating to another patient resets settled state and shows loader.
    expect(
      patientDetailTabDataPresentation({
        activeTab: "documents",
        requestedPatientId: "pat-2",
        loadedPatientId: "pat-1",
        requestKey: "pat-2:documents:1",
        settledKeysByTab: { documents: settledDocsKey },
        errorByTab: {},
      }),
    ).toEqual({
      isSuccessSettled: false,
      isSettled: false,
      hasLoadedTabData: false,
      tabError: "",
      tabLoading: true,
    });

    // Timeline filter changes still display loading state while fetching the new query.
    expect(
      patientDetailTabDataPresentation({
        activeTab: "timeline",
        requestedPatientId: "pat-1",
        loadedPatientId: "pat-1",
        requestKey: "pat-1:timeline:1:all:all:all:all:cardio:0:50",
        settledKeysByTab: { timeline: "pat-1:timeline:1:all:all:all:all::0:50" },
        errorByTab: {},
      }),
    ).toEqual({
      isSuccessSettled: false,
      isSettled: false,
      hasLoadedTabData: true,
      tabError: "",
      tabLoading: true,
    });

    // Errored tab settles with tabError and stops spinning.
    expect(
      patientDetailTabDataPresentation({
        activeTab: "orders",
        requestedPatientId: "pat-1",
        loadedPatientId: "pat-1",
        requestKey: "pat-1:orders:1",
        settledKeysByTab: {},
        errorByTab: {
          orders: { key: "pat-1:orders:1", message: "Network timeout" },
        },
      }),
    ).toEqual({
      isSuccessSettled: false,
      isSettled: true,
      hasLoadedTabData: false,
      tabError: "Network timeout",
      tabLoading: false,
    });
  });
});
