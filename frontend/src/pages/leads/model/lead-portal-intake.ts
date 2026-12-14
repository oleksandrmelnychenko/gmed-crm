import { useCallback, useEffect, useRef, useState } from "react";

import { useRealtimeSubscription, type RealtimeEvent } from "@/lib/realtime";

import {
  fetchLeadPortalIntake,
  type LeadGuardianCandidate,
  type LeadGuardianLink,
  type LeadPortalIntake,
  type PatientFieldMarker,
  type Step1FillMode,
} from "../data/lead-portal-intake-api";
import { pluralDe, pluralRu } from "./plural";

export const PORTAL_FIELD_BY_DRAFT_KEY: Record<string, string> = {
  firstName: "first_name",
  middleName: "middle_name",
  lastName: "last_name",
  birthDate: "date_of_birth",
  legalSex: "legal_sex",
  citizenships: "citizenships",
  registrationCountry: "citizenships",
  addressSupplement: "address_supplement",
  street: "street_address",
  zip: "zip_code",
  city: "city",
  country: "country",
  phone: "phone",
  language: "primary_language",
  hasInsurance: "has_insurance",
  insuranceType: "insurance_type",
  insuranceProvider: "insurance_provider",
  insuranceNumber: "insurance_number",
  insuranceCoversGermany: "insurance_covers_germany",
};

export const PATIENT_FILLED_KEYS = ["birthDate", "legalSex", "phone", "street", "city", "zip"] as const;

export function relaxMasterErrors<K extends string>(
  errors: Partial<Record<K, string>>,
  mode: Step1FillMode,
  filled: (key: K) => boolean,
): Partial<Record<K, string>> {
  if (mode !== "patient") return errors;
  const relaxed: Partial<Record<K, string>> = {};
  for (const [key, message] of Object.entries(errors) as Array<[K, string | undefined]>) {
    if ((PATIENT_FILLED_KEYS as readonly string[]).includes(key) && !filled(key)) continue;
    relaxed[key] = message;
  }
  return relaxed;
}

export function patientDataPending(
  mode: Step1FillMode,
  draft: { birthDate: string; legalSex: string } | null,
): boolean {
  return mode === "patient" && Boolean(draft) && (!draft?.birthDate || !draft?.legalSex);
}

export function patientDataPendingFields(
  draft: { birthDate: string; legalSex: string } | null,
): Array<"birthDate" | "legalSex"> {
  if (!draft) return [];
  return [
    ...(!draft.birthDate ? ["birthDate" as const] : []),
    ...(!draft.legalSex ? ["legalSex" as const] : []),
  ];
}

export function withPatientDataPending<K extends string>(
  relaxed: Partial<Record<K, string>>,
  strict: Partial<Record<K, string>>,
  pending: boolean,
): Partial<Record<K, string>> {
  if (!pending) return relaxed;
  const next = { ...relaxed };
  for (const key of ["birthDate", "legalSex"] as const) {
    const message = strict[key as K];
    if (message && !next[key as K]) next[key as K] = message;
  }
  return next;
}

function comparable(value: unknown): string {
  if (Array.isArray(value)) return value.join(",");
  if (value && typeof value === "object") {
    return JSON.stringify(Object.entries(value).sort(([left], [right]) => left.localeCompare(right)));
  }
  return String(value ?? "").trim();
}

export function mergePatientUpdates<T extends Record<string, unknown>>(
  current: T,
  base: T,
  fresh: T,
  keys: readonly string[] = Object.keys(PORTAL_FIELD_BY_DRAFT_KEY),
): T | null {
  let next: T | null = null;
  for (const key of keys) {
    if (!(key in current) || !(key in fresh)) continue;
    if (comparable(current[key]) !== comparable(base[key])) continue;
    if (comparable(fresh[key]) === comparable(base[key])) continue;
    next = { ...(next ?? current), [key]: fresh[key] };
  }
  return next;
}

export function patientMarkerFor(
  intake: Pick<LeadPortalIntake, "patient_fields"> | null,
  draftKey: string,
): PatientFieldMarker | null {
  const column = PORTAL_FIELD_BY_DRAFT_KEY[draftKey];
  return (column && intake?.patient_fields[column]) || null;
}

type Tx = (ru: string, de: string) => string;

export function medicalDocumentsText(count: number, tx: Tx): string {
  return tx(
    `${count} ${pluralRu(count, { one: "медицинский документ", few: "медицинских документа", many: "медицинских документов" })}`,
    `${count} ${pluralDe(count, "medizinisches Dokument", "medizinische Dokumente")}`,
  );
}

export function medicalDocumentsFactLabel(tx: Tx): string {
  return tx("Мед. документы", "Med. Unterlagen");
}

export function guardianLinkRelation(
  link: Pick<LeadGuardianLink, "access_id" | "trusted_contact_id">,
  candidates: readonly Pick<LeadGuardianCandidate, "access_id" | "trusted_contact_id" | "relation">[],
): string | null {
  const candidate =
    candidates.find((item) => item.access_id && item.access_id === link.access_id)
    ?? candidates.find((item) => link.trusted_contact_id && item.trusted_contact_id === link.trusted_contact_id);
  return candidate?.relation?.trim() || null;
}

export function portalProgressText(
  progress: { filled: number; total: number; documents: number; submitted_at: string | null },
  tx: Tx,
  formatDateTime: (value: string) => string,
): string[] {
  const parts = [
    ...(progress.submitted_at
      ? []
      : [tx(`заполнено ${progress.filled} из ${progress.total} полей`, `${progress.filled} von ${progress.total} Feldern ausgefüllt`)]),
    medicalDocumentsText(progress.documents, tx),
  ];
  if (progress.submitted_at) {
    parts.push(
      tx(
        `данные отправлены ${formatDateTime(progress.submitted_at)}`,
        `Daten gesendet ${formatDateTime(progress.submitted_at)}`,
      ),
    );
  }
  return parts;
}

export function isPatientPortalEvent(event: Pick<RealtimeEvent, "type" | "payload">): boolean {
  return event.type === "lead.portal_updated" && typeof event.payload?.access_kind === "string"
    && event.payload.access_kind !== "staff";
}

export function useLeadPortalIntake(
  leadId: string | null | undefined,
  enabled: boolean,
  onPatientEvent?: (event: RealtimeEvent) => void,
) {
  const [state, setState] = useState<{
    leadId: string;
    intake: LeadPortalIntake | null;
    error: unknown;
  } | null>(null);
  const onPatientEventRef = useRef(onPatientEvent);
  useEffect(() => {
    onPatientEventRef.current = onPatientEvent;
  }, [onPatientEvent]);

  const requestRef = useRef(0);
  const reload = useCallback(async () => {
    const request = ++requestRef.current;
    if (!leadId) {
      setState(null);
      return null;
    }
    try {
      const next = await fetchLeadPortalIntake(leadId);
      if (request !== requestRef.current) return next;
      setState({ leadId, intake: next, error: null });
      return next;
    } catch (cause) {
      const caught = cause;
      if (request === requestRef.current) {
        setState((current) => ({
          leadId,
          intake: current?.leadId === leadId ? current.intake : null,
          error: caught,
        }));
      }
      return null;
    }
  }, [leadId]);

  const setIntake = useCallback(
    (updater: LeadPortalIntake | null | ((current: LeadPortalIntake | null) => LeadPortalIntake | null)) => {
      if (!leadId) {
        setState(null);
        return;
      }
      setState((current) => {
        const previous = current?.leadId === leadId ? current.intake : null;
        const next = typeof updater === "function" ? updater(previous) : updater;
        return {
          leadId,
          intake: next,
          error: current?.leadId === leadId ? current.error : null,
        };
      });
    },
    [leadId],
  );

  useEffect(() => {
    if (!enabled || !leadId) return;
    const request = ++requestRef.current;
    let active = true;
    void fetchLeadPortalIntake(leadId)
      .then((next) => {
        if (active && request === requestRef.current) {
          setState({ leadId, intake: next, error: null });
        }
      })
      .catch((cause: unknown) => {
        if (active && request === requestRef.current) {
          setState((current) => ({
            leadId,
            intake: current?.leadId === leadId ? current.intake : null,
            error: cause,
          }));
        }
      });
    return () => {
      active = false;
    };
  }, [enabled, leadId]);

  useRealtimeSubscription(["lead.portal_updated", "lead.updated"], (event) => {
    if (!enabled || !leadId || event.entity_id !== leadId) return;
    void reload();
    if (isPatientPortalEvent(event)) onPatientEventRef.current?.(event);
  });

  const activeState = enabled && leadId && state?.leadId === leadId ? state : null;
  const intake = activeState?.intake ?? null;
  const error = activeState?.error ?? null;

  return { intake, reload, setIntake, error };
}
