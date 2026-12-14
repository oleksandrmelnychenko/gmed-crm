import { useSyncExternalStore } from "react";

import { useAuth } from "@/lib/auth";
import { useLang, type Lang } from "@/lib/i18n";
import { isLeadPortalUser } from "@/lib/staff-route-access";

import { offeredLeadCabinetLang, resolveLeadCabinetLang, type LeadCabinetLang } from "./lead-cabinet-lang-helpers";

const STORAGE_PREFIX = "gmed_lead_cabinet_lang:";
const LEGACY_STORAGE_KEY = "gmed_lead_cabinet_lang";

type Entry = { userId: string; lang: LeadCabinetLang };

const listeners = new Set<() => void>();
let entry: Entry | null = null;

export function readStoredLeadCabinetLang(userId: string | null | undefined): LeadCabinetLang | null {
  if (!userId) return null;
  try {
    return offeredLeadCabinetLang(window.localStorage.getItem(STORAGE_PREFIX + userId));
  } catch {
    return null;
  }
}

export function storeLeadCabinetLang(userId: string | null | undefined, lang: LeadCabinetLang): void {
  if (!userId) return;
  try {
    window.localStorage.setItem(STORAGE_PREFIX + userId, lang);
    window.localStorage.removeItem(LEGACY_STORAGE_KEY);
  } catch {
    void 0;
  }
}

export function publishLeadCabinetLang(userId: string, lang: LeadCabinetLang): void {
  if (entry?.userId === userId && entry.lang === lang) return;
  entry = { userId, lang };
  listeners.forEach((listener) => listener());
}

function currentEntry(): Entry | null {
  return entry;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useLeadCabinetLangState(
  user: { id?: string | null; preferred_language?: string | null } | null | undefined,
  portalLang: Lang,
): { lang: LeadCabinetLang; settled: boolean } {
  const current = useSyncExternalStore(subscribe, currentEntry, currentEntry);
  if (user?.id && current?.userId === user.id) return { lang: current.lang, settled: true };
  const chosen = readStoredLeadCabinetLang(user?.id) ?? offeredLeadCabinetLang(user?.preferred_language);
  return { lang: resolveLeadCabinetLang(chosen, null, portalLang), settled: chosen !== null };
}

export function useInterfaceLang(): LeadCabinetLang {
  const { user } = useAuth();
  const { lang } = useLang();
  const cabinetLang = useLeadCabinetLang(user, lang);
  return isLeadPortalUser(user) ? cabinetLang : lang;
}

export function useLeadCabinetLang(
  user: { id?: string | null; preferred_language?: string | null } | null | undefined,
  portalLang: Lang,
): LeadCabinetLang {
  return useLeadCabinetLangState(user, portalLang).lang;
}
