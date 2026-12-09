import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter, RouterProvider, createMemoryRouter } from "react-router-dom";
import { describe, expect, it, vi } from "vitest";

import {
  createInAppNavigationBlockerRegistry,
} from "./navigation-blocker";
import {
  InAppNavigationBlockerProvider,
  isAuthBypassPath,
  shouldBlockInAppNavigation,
  useInAppNavigationBlocker,
  useUnsavedGuard,
} from "./use-unsaved-guard";

describe("in-app navigation blocker rules", () => {
  it("blocks route and query changes when dirty, and ignores clean or same-URL navigations", () => {
    expect(
      shouldBlockInAppNavigation({
        currentLocation: { pathname: "/orders/1", search: "" },
        nextLocation: { pathname: "/patients", search: "" },
        hasUnsavedChanges: true,
      }),
    ).toBe(true);

    expect(
      shouldBlockInAppNavigation({
        currentLocation: { pathname: "/patients", search: "?patient=1" },
        nextLocation: { pathname: "/patients", search: "" },
        hasUnsavedChanges: true,
      }),
    ).toBe(true);

    // Same pathname + search (e.g. hash-only or no-op click) must not block.
    expect(
      shouldBlockInAppNavigation({
        currentLocation: { pathname: "/orders/1", search: "?tab=basket" },
        nextLocation: { pathname: "/orders/1", search: "?tab=basket" },
        hasUnsavedChanges: true,
      }),
    ).toBe(false);

    // Clean state never blocks.
    expect(
      shouldBlockInAppNavigation({
        currentLocation: { pathname: "/orders/1", search: "" },
        nextLocation: { pathname: "/patients", search: "" },
        hasUnsavedChanges: false,
      }),
    ).toBe(false);
  });

  it("never traps logout, 401 session expiry, or forced password/2FA redirects", () => {
    for (const authPath of [
      "/login",
      "/account/password-required",
      "/account/two-factor-required",
    ]) {
      expect(isAuthBypassPath(authPath)).toBe(true);
      expect(
        shouldBlockInAppNavigation({
          currentLocation: { pathname: "/invoices", search: "?invoice=123" },
          nextLocation: { pathname: authPath, search: "" },
          hasUnsavedChanges: true,
        }),
      ).toBe(false);
    }

    expect(isAuthBypassPath("/account")).toBe(false);
    expect(isAuthBypassPath("/patients")).toBe(false);
  });
});

describe("InAppNavigationBlockerRegistry", () => {
  it("aggregates multiple dirty guards and runs cleanup only for dirty entries before proceeding", () => {
    const registry = createInAppNavigationBlockerRegistry();
    const listener = vi.fn();
    const unsubscribe = registry.subscribe(listener);

    let dialogDirty = false;
    let formDirty = true;
    const onDialogProceed = vi.fn();
    const onFormProceed = vi.fn();

    const unregisterDialog = registry.register({
      isDirty: () => dialogDirty,
      onBeforeProceed: onDialogProceed,
    });
    const unregisterForm = registry.register({
      isDirty: () => formDirty,
      onBeforeProceed: onFormProceed,
    });

    expect(registry.hasDirty()).toBe(true);
    expect(listener).toHaveBeenCalled();

    registry.runBeforeProceed();
    expect(onDialogProceed).not.toHaveBeenCalled();
    expect(onFormProceed).toHaveBeenCalledTimes(1);

    // Only clean once every active guard is clean or unmounted.
    formDirty = false;
    dialogDirty = true;
    expect(registry.hasDirty()).toBe(true);

    unregisterDialog();
    expect(registry.hasDirty()).toBe(false);

    unregisterForm();
    unsubscribe();
  });
});

describe("React Router v7 Data Router & MemoryRouter compatibility", () => {
  function GuardedSample({ dirty }: { dirty: boolean }) {
    useUnsavedGuard({ text: dirty ? "edited" : "saved" }, () => true, dirty);
    useInAppNavigationBlocker(dirty);
    return <div data-testid="guarded-sample">{dirty ? "dirty" : "clean"}</div>;
  }

  it("gracefully no-ops inside <MemoryRouter> and outside any router without throwing", () => {
    const insideMemoryRouter = renderToStaticMarkup(
      <MemoryRouter initialEntries={["/orders"]}>
        <InAppNavigationBlockerProvider>
          <GuardedSample dirty />
        </InAppNavigationBlockerProvider>
      </MemoryRouter>,
    );
    expect(insideMemoryRouter).toContain('data-testid="guarded-sample"');

    const outsideRouter = renderToStaticMarkup(<GuardedSample dirty />);
    expect(outsideRouter).toContain("dirty");
  });

  it("renders cleanly inside createMemoryRouter + <RouterProvider>", () => {
    const router = createMemoryRouter(
      [
        {
          path: "/orders",
          element: (
            <InAppNavigationBlockerProvider>
              <GuardedSample dirty />
            </InAppNavigationBlockerProvider>
          ),
        },
        {
          path: "/patients",
          element: <div>patients</div>,
        },
      ],
      { initialEntries: ["/orders"] },
    );

    const html = renderToStaticMarkup(<RouterProvider router={router} />);
    expect(html).toContain('data-testid="guarded-sample"');
    router.dispose();
  });

  it("intercepts dirty SPA navigations, supports reset/proceed, and bypasses /login on createMemoryRouter", async () => {
    const registry = createInAppNavigationBlockerRegistry();
    let dirty = true;
    const onBeforeProceed = vi.fn(() => {
      dirty = false;
    });
    const unregister = registry.register({
      isDirty: () => dirty,
      onBeforeProceed,
    });

    const router = createMemoryRouter(
      [
        { path: "/orders", element: <div>orders</div> },
        { path: "/patients", element: <div>patients</div> },
        { path: "/login", element: <div>login</div> },
      ],
      { initialEntries: ["/orders"] },
    );

    const key = "nav-blocker-test";
    const blockerFn = ({
      currentLocation,
      nextLocation,
    }: {
      currentLocation: { pathname: string; search: string };
      nextLocation: { pathname: string; search: string };
    }) =>
      shouldBlockInAppNavigation({
        currentLocation,
        nextLocation,
        hasUnsavedChanges: registry.hasDirty(),
      });

    // Attach blocker to the real React Router v7 Data Router instance.
    router.getBlocker(key, blockerFn);

    // 1. Navigating away while dirty is blocked.
    await router.navigate("/patients");
    expect(router.state.location.pathname).toBe("/orders");
    expect(router.state.blockers.get(key)?.state).toBe("blocked");

    // 2. Canceling keeps the user on /orders and unblocks state.
    router.getBlocker(key, blockerFn).reset?.();
    expect(router.state.location.pathname).toBe("/orders");
    expect(router.state.blockers.get(key)?.state).toBe("unblocked");

    // 3. Same-URL hash navigation does not trigger the blocker.
    await router.navigate("/orders#details");
    expect(router.state.location.pathname).toBe("/orders");
    expect(router.state.location.hash).toBe("#details");
    expect(router.state.blockers.get(key)?.state).toBe("unblocked");

    // 4. Forced auth redirect (/login) bypasses the blocker even while dirty.
    await router.navigate("/login");
    expect(router.state.location.pathname).toBe("/login");

    // 5. Return to /orders, re-dirty, block navigation to /patients, then confirm proceed.
    dirty = false;
    await router.navigate("/orders");
    expect(router.state.location.pathname).toBe("/orders");
    dirty = true;
    await router.navigate("/patients");
    expect(router.state.location.pathname).toBe("/orders");
    expect(router.state.blockers.get(key)?.state).toBe("blocked");

    registry.runBeforeProceed();
    expect(onBeforeProceed).toHaveBeenCalledTimes(1);
    router.getBlocker(key, blockerFn).proceed?.();
    await Promise.resolve();
    expect(router.state.location.pathname).toBe("/patients");

    router.deleteBlocker(key);
    unregister();
    router.dispose();
  });
});
