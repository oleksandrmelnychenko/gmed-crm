import { useEffect, useState } from "react";

import { buildApiUrl } from "@/lib/api";

const RETENTION_PHRASES = [
  "angegebenen Frist",
  "указанного срока",
  "зазначеного строку",
  "stated deadline",
] as const;

export function retentionNoticeHref(lang: string) {
  return `/legal?notice=form&lang=${encodeURIComponent(lang)}#form-privacy-section-9`;
}

export function splitRetentionPhrase(text: string): { before: string; phrase: string; after: string } | null {
  for (const phrase of RETENTION_PHRASES) {
    const index = text.indexOf(phrase);
    if (index >= 0) {
      return { before: text.slice(0, index), phrase, after: text.slice(index + phrase.length) };
    }
  }
  return null;
}

export function HealthConsentText({ text, lang }: { text: string; lang: string }) {
  const parts = splitRetentionPhrase(text);
  if (!parts) return <>{text}</>;
  return (
    <>
      {parts.before}
      <a
        href={retentionNoticeHref(lang)}
        target="_blank"
        rel="noreferrer"
        className="text-[var(--brand)] underline underline-offset-2"
        data-testid="health-consent-retention-link"
      >
        {parts.phrase}
      </a>
      {parts.after}
    </>
  );
}

export type AgencyContact = { email: string; phone: string };

export function useAgencyContact(): AgencyContact | null {
  const [contact, setContact] = useState<AgencyContact | null>(null);
  useEffect(() => {
    let cancelled = false;
    fetch(buildApiUrl("/public/legal"))
      .then((response) => (response.ok ? response.json() : null))
      .then((payload: Partial<Record<"agency_email" | "agency_phone", string>> | null) => {
        if (cancelled || !payload) return;
        const email = payload.agency_email?.trim() ?? "";
        const phone = payload.agency_phone?.trim() ?? "";
        if (email || phone) setContact({ email, phone });
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);
  return contact;
}

export function AgencyContactLine({ contact, label }: { contact: AgencyContact | null; label: string }) {
  if (!contact || (!contact.email && !contact.phone)) return null;
  return (
    <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs leading-5 text-muted-foreground" data-testid="health-consent-contact">
      <span>{label}</span>
      {contact.email ? (
        <a href={`mailto:${contact.email}`} className="inline-flex min-h-9 items-center py-0.5 text-[var(--brand)] underline underline-offset-2 [overflow-wrap:anywhere] sm:min-h-0 sm:py-0">
          {contact.email}
        </a>
      ) : null}
      {contact.email && contact.phone ? <span aria-hidden="true">·</span> : null}
      {contact.phone ? (
        <a href={`tel:${contact.phone.replace(/[^\d+]/g, "")}`} className="inline-flex min-h-9 items-center py-0.5 text-[var(--brand)] underline underline-offset-2 sm:min-h-0 sm:py-0">
          {contact.phone}
        </a>
      ) : null}
    </p>
  );
}
