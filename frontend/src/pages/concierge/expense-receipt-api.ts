import {
  ApiRequestError,
  apiFetch,
  buildApiUrl,
  downloadApiFile,
  getAccessToken,
  localizedApiErrorText,
  refreshAuthSession,
} from "@/lib/api";

import { payerCardId } from "./expense-receipt-model";
import type {
  ConciergeExpenseContext,
  ConciergeExpenseListResponse,
  ConciergeExpenseMutationResponse,
  ConciergeExpenseSubmitInput,
} from "./expense-receipt-model";

function expenseFormData(input: ConciergeExpenseSubmitInput) {
  const form = new FormData();
  form.set("request_id", input.requestId);
  if (input.orderId) form.set("order_id", input.orderId);
  if (input.orderLeistungId) form.set("order_leistung_id", input.orderLeistungId);
  form.set("vendor", input.vendor);
  form.set("expense_date", input.expenseDate);
  form.set("amount_net", input.amountNet);
  form.set("amount_vat", input.amountVat);
  form.set("amount_gross", input.amountGross);
  form.set("currency", input.currency);
  const cardId = payerCardId(input.paidBy);
  form.set("paid_by", cardId ? "agency" : input.paidBy);
  if (cardId) form.set("paid_account_id", cardId);
  // The patient has paid already: nobody is left to bill.
  if (input.billingSuggestion && input.paidBy !== "patient") form.set("billing_suggestion", input.billingSuggestion);
  form.set("service_delivered", String(input.serviceDelivered));
  form.set("document_missing", String(input.documentMissing));
  if (input.note) form.set("note", input.note);
  if (input.file) form.set("file", input.file, input.file.name);
  return form;
}

function parseUploadError(xhr: XMLHttpRequest) {
  const body = xhr.response && typeof xhr.response === "object"
    ? xhr.response as { message?: string; error?: string }
    : null;
  return new ApiRequestError(
    localizedApiErrorText(body) || body?.message || body?.error || `${xhr.status} ${xhr.statusText}`.trim(),
    {
      status: xhr.status,
      code: body?.error || "http_error",
      body,
    },
  );
}

function uploadExpenseAttempt(
  path: string,
  input: ConciergeExpenseSubmitInput,
  token: string | null,
  onProgress: (progress: number) => void,
) {
  return new Promise<ConciergeExpenseMutationResponse>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", buildApiUrl(path));
    xhr.timeout = 120_000;
    xhr.responseType = "json";
    if (token) xhr.setRequestHeader("Authorization", `Bearer ${token}`);
    xhr.upload.onprogress = (event) => {
      if (!event.lengthComputable || event.total <= 0) return;
      onProgress(Math.min(95, Math.round((event.loaded / event.total) * 95)));
    };
    xhr.onerror = () => reject(new ApiRequestError("Network error while uploading receipt"));
    xhr.ontimeout = () => reject(new ApiRequestError("Receipt upload timed out", { code: "timeout" }));
    xhr.onload = () => {
      if (xhr.status < 200 || xhr.status >= 300) {
        reject(parseUploadError(xhr));
        return;
      }
      if (!xhr.response || typeof xhr.response !== "object") {
        reject(new ApiRequestError("Receipt upload returned an invalid response", {
          status: xhr.status,
          code: "invalid_response",
        }));
        return;
      }
      const payload = xhr.response as ConciergeExpenseMutationResponse;
      onProgress(100);
      resolve(payload);
    };
    onProgress(1);
    xhr.send(expenseFormData(input));
  });
}

export function getConciergeExpenseContext(serviceId: string) {
  return apiFetch<ConciergeExpenseContext>(
    `/concierge-services/${serviceId}/expense-context`,
    { forceFresh: true },
  );
}

export function getConciergeExpenses(serviceId: string) {
  return apiFetch<ConciergeExpenseListResponse>(
    `/concierge-services/${serviceId}/expenses`,
    { forceFresh: true },
  );
}

export async function uploadConciergeExpense(
  serviceId: string,
  input: ConciergeExpenseSubmitInput,
  onProgress: (progress: number) => void,
) {
  let token = getAccessToken();
  try {
    return await uploadExpenseAttempt(`/concierge-services/${serviceId}/expenses`, input, token, onProgress);
  } catch (error) {
    if (!(error instanceof ApiRequestError) || error.status !== 401 || !token) throw error;
    token = await refreshAuthSession(20_000);
    if (!token) throw error;
    return uploadExpenseAttempt(`/concierge-services/${serviceId}/expenses`, input, token, onProgress);
  }
}

export function getTaskExpenseContext(taskId: string) {
  return apiFetch<ConciergeExpenseContext>(
    `/tasks/${taskId}/expense-context`,
    { forceFresh: true },
  );
}

export function getTaskExpenses(taskId: string) {
  return apiFetch<ConciergeExpenseListResponse>(
    `/tasks/${taskId}/expenses`,
    { forceFresh: true },
  );
}

export async function uploadTaskExpense(
  taskId: string,
  input: ConciergeExpenseSubmitInput,
  onProgress: (progress: number) => void,
  /** The own receipt this one corrects; sent without a file it keeps the file. */
  correctedId: string | null = null,
) {
  let token = getAccessToken();
  const path = `/tasks/${taskId}/expenses${correctedId ? `/${correctedId}/correct` : ""}`;
  try {
    return await uploadExpenseAttempt(path, input, token, onProgress);
  } catch (error) {
    if (!(error instanceof ApiRequestError) || error.status !== 401 || !token) throw error;
    token = await refreshAuthSession(20_000);
    if (!token) throw error;
    return uploadExpenseAttempt(path, input, token, onProgress);
  }
}

export function downloadTaskExpenseReceipt(
  taskId: string,
  expenseId: string,
  fallbackFilename: string,
) {
  return downloadApiFile(
    `/tasks/${taskId}/expenses/${expenseId}/receipt`,
    fallbackFilename,
  );
}

export function downloadConciergeExpenseReceipt(
  serviceId: string,
  expenseId: string,
  fallbackFilename: string,
) {
  return downloadApiFile(
    `/concierge-services/${serviceId}/expenses/${expenseId}/receipt`,
    fallbackFilename,
  );
}
