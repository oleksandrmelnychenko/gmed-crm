import { useEffect, useState } from "react";

import { apiFetch } from "@/lib/api";
import { isValidEmailAddress } from "@/lib/contact-validation";

export type EmailDomainStatus = "accepts_mail" | "no_mail" | "unknown";

type EmailCheckResponse = {
  format_valid: boolean;
  domain: EmailDomainStatus | null;
};

export const EMAIL_DOMAIN_CHECK_DEBOUNCE_MS = 400;

const settled = new Map<string, EmailDomainStatus>();
const inFlight = new Map<string, Promise<EmailDomainStatus>>();

export function emailDomainOf(email: string): string | null {
  const value = email.trim();
  const at = value.lastIndexOf("@");
  if (at < 0) return null;
  const domain = value.slice(at + 1).toLowerCase();
  return domain || null;
}

function asStatus(value: unknown): EmailDomainStatus {
  return value === "accepts_mail" || value === "no_mail" ? value : "unknown";
}

export async function checkEmailDomain(email: string): Promise<EmailDomainStatus> {
  if (!isValidEmailAddress(email)) return "unknown";
  const domain = emailDomainOf(email);
  if (!domain) return "unknown";
  const known = settled.get(domain);
  if (known) return known;
  const pending = inFlight.get(domain);
  if (pending) return pending;

  const request = apiFetch<EmailCheckResponse>(
    `/me/email-check?email=${encodeURIComponent(email.trim())}`,
    { forceFresh: true },
  )
    .then((response) => {
      const status = response?.format_valid ? asStatus(response.domain) : "unknown";
      if (status !== "unknown") settled.set(domain, status);
      return status;
    })
    .catch((): EmailDomainStatus => "unknown")
    .finally(() => {
      inFlight.delete(domain);
    });
  inFlight.set(domain, request);
  return request;
}

export function knownEmailDomainStatus(email: string): EmailDomainStatus | null {
  if (!isValidEmailAddress(email)) return null;
  const domain = emailDomainOf(email);
  return domain ? (settled.get(domain) ?? null) : null;
}

export function isKnownNoMailEmail(email: string): boolean {
  return knownEmailDomainStatus(email) === "no_mail";
}

export function resetEmailDomainCheckCache() {
  settled.clear();
  inFlight.clear();
}

export function useEmailDomainStatus(email: string, enabled = true): EmailDomainStatus | null {
  const value = email.trim();
  const active = enabled && isValidEmailAddress(value);
  const [answer, setAnswer] = useState<{ email: string; status: EmailDomainStatus } | null>(null);

  useEffect(() => {
    if (!active) return;
    const known = knownEmailDomainStatus(value);
    let cancelled = false;
    const timer = setTimeout(
      () => {
        void checkEmailDomain(value).then((status) => {
          if (!cancelled) setAnswer({ email: value, status });
        });
      },
      known ? 0 : EMAIL_DOMAIN_CHECK_DEBOUNCE_MS,
    );
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [active, value]);

  if (!active) return null;
  if (answer?.email === value) return answer.status;
  return knownEmailDomainStatus(value);
}
