import { describe, expect, it, vi } from "vitest";

import {
  portalCredentialsAutoSendKey,
  runPortalCredentialsEmailSend,
} from "./lead-portal-access";

describe("PortalCredentialsDialog auto-send guards", () => {
  it("builds a dialog-scoped non-secret key that never embeds passwords", () => {
    const leadKey = portalCredentialsAutoSendKey("lead", "lead-1", "user-1");
    const patientKey = portalCredentialsAutoSendKey("patient", "pat-1", "user-1");

    expect(leadKey).toBe("lead:lead-1:user-1");
    expect(patientKey).toBe("patient:pat-1:user-1");
    expect(leadKey).not.toBe(patientKey);
  });

  it("resets the auto-send marker on failure so retry works cleanly", async () => {
    const inFlightRef = { current: false };
    const mountedRef = { current: true };
    const key = portalCredentialsAutoSendKey("lead", "lead-1", "user-1");
    const autoSentKeyRef: { current: string | null } = { current: key };
    const onStart = vi.fn();
    const onSuccess = vi.fn();
    const onError = vi.fn();
    const onFinish = vi.fn();

    const firstOk = await runPortalCredentialsEmailSend({
      inFlightRef,
      mountedRef,
      autoSentKeyRef,
      autoAttemptKey: key,
      send: async () => {
        throw new Error("SMTP timeout");
      },
      onStart,
      onSuccess,
      onError,
      onFinish,
    });

    expect(firstOk).toBe(false);
    expect(autoSentKeyRef.current).toBeNull();
    expect(inFlightRef.current).toBe(false);
    expect(onError).toHaveBeenCalledTimes(1);
    expect(onSuccess).not.toHaveBeenCalled();
    expect(onFinish).toHaveBeenCalledTimes(1);

    // Subsequent retry succeeds and preserves the auto-send marker.
    autoSentKeyRef.current = key;
    const secondOk = await runPortalCredentialsEmailSend({
      inFlightRef,
      mountedRef,
      autoSentKeyRef,
      autoAttemptKey: key,
      send: async () => ({ sent_at: "2026-12-09T18:00:00Z" }),
      onStart,
      onSuccess,
      onError,
      onFinish,
    });

    expect(secondOk).toBe(true);
    expect(autoSentKeyRef.current).toBe(key);
    expect(onSuccess).toHaveBeenCalledWith({ sent_at: "2026-12-09T18:00:00Z" });
    expect(onFinish).toHaveBeenCalledTimes(2);
  });

  it("blocks duplicate concurrent sends and skips state updates after unmount", async () => {
    let resolveSend!: (value: { ok: true }) => void;
    const sendPromise = new Promise<{ ok: true }>((resolve) => {
      resolveSend = resolve;
    });

    const inFlightRef = { current: false };
    const mountedRef = { current: true };
    const autoSentKeyRef: { current: string | null } = { current: "patient:p1:u1" };
    const send = vi.fn(() => sendPromise);
    const onStart = vi.fn();
    const onSuccess = vi.fn();
    const onError = vi.fn();
    const onFinish = vi.fn();

    const first = runPortalCredentialsEmailSend({
      inFlightRef,
      mountedRef,
      autoSentKeyRef,
      autoAttemptKey: "patient:p1:u1",
      send,
      onStart,
      onSuccess,
      onError,
      onFinish,
    });

    // Second invocation while first is still pending is ignored.
    const duplicate = await runPortalCredentialsEmailSend({
      inFlightRef,
      mountedRef,
      autoSentKeyRef,
      send,
      onStart,
      onSuccess,
      onError,
      onFinish,
    });
    expect(duplicate).toBe(false);
    expect(send).toHaveBeenCalledTimes(1);

    // Unmount before the in-flight send resolves: callbacks must not fire.
    mountedRef.current = false;
    resolveSend({ ok: true });
    await first;

    expect(inFlightRef.current).toBe(false);
    expect(onSuccess).not.toHaveBeenCalled();
    expect(onError).not.toHaveBeenCalled();
    expect(onFinish).not.toHaveBeenCalled();
  });
});
