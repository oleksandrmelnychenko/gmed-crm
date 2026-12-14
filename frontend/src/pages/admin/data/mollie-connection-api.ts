import { apiFetch } from "@/lib/api";

export type MollieConnection = {
  provider: "mollie";
  connected: boolean;
  mode: "test" | "live" | null;
  updated_at: string | null;
  console_url: string | null;
  methods?: string[];
};

export const fetchMollieConnection = () =>
  apiFetch<MollieConnection>("/payments/mollie/connection", { forceFresh: true });

export const saveMollieConnection = (apiKey: string) =>
  apiFetch<MollieConnection>("/payments/mollie/connection", {
    method: "POST",
    body: JSON.stringify({ api_key: apiKey.trim() }),
    timeoutMs: 30_000,
  });

export const checkMollieConnection = () =>
  apiFetch<MollieConnection>("/payments/mollie/connection/test", {
    method: "POST",
    timeoutMs: 30_000,
  });

export const disconnectMollieConnection = () =>
  apiFetch<MollieConnection>("/payments/mollie/connection/disconnect", { method: "POST" });
