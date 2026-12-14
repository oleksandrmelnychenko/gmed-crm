import { apiFetch } from "@/lib/api";

type GetOptions = {
  signal?: AbortSignal;
};

export function get<T>(path: string, options: GetOptions = {}): Promise<T> {
  return apiFetch<T>(path, options);
}

export function post<T>(path: string, body?: unknown): Promise<T> {
  return apiFetch<T>(path, {
    method: "POST",
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
}
