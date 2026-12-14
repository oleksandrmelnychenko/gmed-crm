import type { SetStateAction } from "react";

import type { StatusChipTone } from "@/components/ui/status-chip";
import { formatAdminDateTime } from "@/pages/admin-pages.helpers";

export interface HealthData {
  database: {
    size: string;
    active_connections: number;
    tables: { table: string; size: string }[];
  };
  users: {
    total: number;
    active: number;
    locked: number;
  };
  sessions: {
    active: number;
    pending_mfa: number;
  };
  data: {
    patients: number;
    leads: number;
    orders: number;
    audit_entries: number;
  };
  medication_ai: {
    provider: {
      kind: "none" | "openai";
      status: "not_configured" | "disabled" | "blocked" | "ready";
      external_calls_enabled: boolean;
      reason_code: string;
      model: string | null;
    };
    operational_status:
      | "not_configured"
      | "disabled"
      | "blocked"
      | "healthy"
      | "attention"
      | "unavailable";
    queue: {
      available: boolean;
      total: number;
      requested: number;
      processing: number;
      ready: number;
      failed: number;
      stale_processing: number;
      ready_last_24h: number;
      failed_last_24h: number;
      lease_recovered_last_24h: number;
      lease_exhausted_last_24h: number;
      oldest_requested_seconds: number | null;
      last_ready_at: string | null;
      last_failed_at: string | null;
      last_lease_recovery_at: string | null;
      last_lease_exhausted_at: string | null;
    };
  };
  clinical_imports: ClinicalImportHealth;
}

export interface ClinicalImportHealth {
  available: boolean;
  operational_status: "healthy" | "attention" | "unavailable";
  queued: number;
  processing: number;
  stale_processing: number;
  retried_processing: number;
  stale_applying: number;
  failed_last_24h: number;
  attempts_exhausted_last_24h: number;
  oldest_queued_seconds: number | null;
  max_attempts: number;
}

export type HealthDetailPanel = "database" | "access" | "data" | "ai";

export type AiHealthCopy = ReturnType<typeof aiHealthCopy>;

export type ClinicalImportHealthCopy = ReturnType<typeof clinicalImportHealthCopy>;

export type AdminHealthState = {
  data: HealthData | null;
  loading: boolean;
  error: string;
  refreshedAt: Date | null;
  detailPanel: HealthDetailPanel | null;
};

export type AdminHealthPatch =
  | Partial<AdminHealthState>
  | ((current: AdminHealthState) => Partial<AdminHealthState>);

export function healthStatusTone(status: string): StatusChipTone {
  if (status === "healthy" || status === "ready") return "success";
  if (status === "attention" || status === "blocked") return "warning";
  if (status === "unavailable") return "error";
  return "neutral";
}

const DEFAULT_CLINICAL_IMPORT_HEALTH: ClinicalImportHealth = {
  available: false,
  operational_status: "unavailable",
  queued: 0,
  processing: 0,
  stale_processing: 0,
  retried_processing: 0,
  stale_applying: 0,
  failed_last_24h: 0,
  attempts_exhausted_last_24h: 0,
  oldest_queued_seconds: null,
  max_attempts: 3,
};

export function normalizeClinicalImportHealth(
  value: Partial<ClinicalImportHealth> | null | undefined,
): ClinicalImportHealth {
  return { ...DEFAULT_CLINICAL_IMPORT_HEALTH, ...(value ?? {}) };
}

export function clinicalImportHealthCopy(lang: "ru" | "de") {
  return lang === "de"
    ? {
        section: "Klinischer Dokumentimport",
        healthy: "Stabil",
        attention: "Prüfung erforderlich",
        unavailable: "Nicht verfügbar",
        queue: "Warteschlange",
        queued: "Wartend",
        processing: "In Verarbeitung",
        oldestQueued: "Ältester Auftrag wartet seit",
        stale: "Verarbeitung hängt",
        retried: "Wiederholte Versuche",
        staleApplying: "Übernahme abgebrochen",
        staleApplyingHint: "Im Import öffnen und abschließen oder mit Begründung aufgeben",
        failed24h: "Fehlgeschlagen (24 h)",
        exhausted24h: "Versuche erschöpft (24 h)",
        exhaustedHint: (max: number) => `nach ${max} Versuchen`,
      }
    : {
        section: "Импорт клинических документов",
        healthy: "Стабильно",
        attention: "Требует проверки",
        unavailable: "Недоступно",
        queue: "Очередь",
        queued: "Ожидают",
        processing: "Обрабатываются",
        oldestQueued: "Самый старый запрос ждёт",
        stale: "Обработка зависла",
        retried: "Повторные попытки",
        staleApplying: "Применение прервано",
        staleApplyingHint: "Откройте импорт и завершите его или закройте с причиной",
        failed24h: "Ошибки (24 ч)",
        exhausted24h: "Попытки исчерпаны (24 ч)",
        exhaustedHint: (max: number) => `после ${max} попыток`,
      };
}

export function clinicalImportAttention(
  health: ClinicalImportHealth,
  copy: ClinicalImportHealthCopy,
  age: (seconds: number | null) => string,
): string[] {
  const items: string[] = [];
  if (health.operational_status === "unavailable")
    items.push(`${copy.section}: ${copy.unavailable}`);
  if (health.stale_processing > 0)
    items.push(`${copy.section} · ${copy.stale}: ${health.stale_processing}`);
  if (health.stale_applying > 0)
    items.push(`${copy.section} · ${copy.staleApplying}: ${health.stale_applying}`);
  if (health.failed_last_24h > 0)
    items.push(`${copy.section} · ${copy.failed24h}: ${health.failed_last_24h}`);
  if ((health.oldest_queued_seconds ?? 0) > 300) {
    items.push(`${copy.section} · ${copy.oldestQueued}: ${age(health.oldest_queued_seconds)}`);
  }
  return items;
}

const DEFAULT_MEDICATION_AI_HEALTH: HealthData["medication_ai"] = {
  provider: {
    kind: "none",
    status: "not_configured",
    external_calls_enabled: false,
    reason_code: "not_configured",
    model: null,
  },
  operational_status: "not_configured",
  queue: {
    available: false,
    total: 0,
    requested: 0,
    processing: 0,
    ready: 0,
    failed: 0,
    stale_processing: 0,
    ready_last_24h: 0,
    failed_last_24h: 0,
    lease_recovered_last_24h: 0,
    lease_exhausted_last_24h: 0,
    oldest_requested_seconds: null,
    last_ready_at: null,
    last_failed_at: null,
    last_lease_recovery_at: null,
    last_lease_exhausted_at: null,
  },
};

type MedicationAiHealthPayload = Partial<
  Omit<HealthData["medication_ai"], "provider" | "queue">
> & {
  provider?: Partial<HealthData["medication_ai"]["provider"]>;
  queue?: Partial<HealthData["medication_ai"]["queue"]>;
};

export function normalizeMedicationAiHealth(
  value: MedicationAiHealthPayload | null | undefined,
): HealthData["medication_ai"] {
  if (!value) return DEFAULT_MEDICATION_AI_HEALTH;
  return {
    ...DEFAULT_MEDICATION_AI_HEALTH,
    ...value,
    provider: {
      ...DEFAULT_MEDICATION_AI_HEALTH.provider,
      ...value.provider,
    },
    queue: {
      ...DEFAULT_MEDICATION_AI_HEALTH.queue,
      ...value.queue,
    },
  };
}

export function normalizeHealthData(payload: HealthData): HealthData {
  return {
    ...payload,
    medication_ai: normalizeMedicationAiHealth(payload.medication_ai),
    clinical_imports: normalizeClinicalImportHealth(payload.clinical_imports),
  };
}

export function aiHealthCopy(lang: "ru" | "de") {
  return lang === "de"
    ? {
        section: "KI-Betrieb",
        provider: "Anbieterstatus",
        reason: "Konfigurationshinweis",
        operational: "Betriebsstatus",
        queue: "Aktive Warteschlange",
        requested: "Wartend",
        processing: "In Verarbeitung",
        ready: "Gespeichert",
        failed: "Fehlgeschlagen",
        stale: "Abgelaufene Verarbeitungssperren",
        ready24h: "Bereit in 24 Std.",
        failed24h: "Fehler in 24 Std.",
        leaseRecovered24h: "Nach abgelaufener Sperre neu eingeplant (24 Std.)",
        leaseExhausted24h: "Nach allen Versuchen fehlgeschlagen (24 Std.)",
        oldest: "Ältester wartender Auftrag",
        lastReady: "Letztes Ergebnis",
        lastFailed: "Letzter Fehler",
        lastLeaseRecovery: "Zuletzt neu eingeplant",
        lastLeaseExhausted: "Zuletzt nach allen Versuchen fehlgeschlagen",
        model: "Freigegebenes Modell",
        externalCalls: "Externe Aufrufe",
        enabled: "Aktiv",
        disabled: "Aus",
        noModel: "Nicht festgelegt",
        noTimestamp: "Keine Ereignisse",
        attentionFailed: "KI-Aufträge mit Fehlern in den letzten 24 Stunden",
        attentionStale: "KI-Aufträge mit abgelaufener Verarbeitungssperre",
        attentionLeaseRecovered:
          "KI-Aufträge nach abgelaufener Verarbeitungssperre wieder eingeplant",
        attentionLeaseExhausted:
          "KI-Aufträge nach allen Verarbeitungsversuchen endgültig fehlgeschlagen",
        attentionDelayed: "KI-Aufträge warten länger als zwei Minuten",
        attentionBlocked: "Der konfigurierte KI-Anbieter ist blockiert",
        attentionUnavailable: "Der KI-Warteschlangenstatus konnte nicht gelesen werden",
        statuses: {
          not_configured: "Nicht konfiguriert",
          disabled: "Deaktiviert",
          blocked: "Blockiert",
          ready: "Bereit",
          healthy: "Stabil",
          attention: "Prüfung erforderlich",
          unavailable: "Nicht verfügbar",
        },
        reasons: {
          external_provider_not_configured: "Externer Anbieter nicht konfiguriert",
          external_provider_disabled: "Administrativ deaktiviert",
          data_transfer_not_approved: "Datenübertragung nicht freigegeben",
          api_key_missing: "Server-Schlüssel fehlt",
          model_missing: "Freigegebenes Modell fehlt",
          client_initialization_failed: "Sicherer HTTP-Client konnte nicht gestartet werden",
          ready: "Konfiguration vollständig",
        },
      }
    : {
        section: "AI-обработка",
        provider: "Состояние провайдера",
        reason: "Состояние конфигурации",
        operational: "Операционное состояние",
        queue: "Активная очередь",
        requested: "Ожидают",
        processing: "Обрабатываются",
        ready: "Сохранены",
        failed: "Завершились ошибкой",
        stale: "Просроченные блокировки обработки",
        ready24h: "Готовы за 24 часа",
        failed24h: "Ошибки за 24 часа",
        leaseRecovered24h: "Снова в очереди после истёкшей блокировки (24 ч)",
        leaseExhausted24h: "Ошибка после всех попыток (24 ч)",
        oldest: "Самая старая ожидающая задача",
        lastReady: "Последний результат",
        lastFailed: "Последняя ошибка",
        lastLeaseRecovery: "Последний повторный запуск",
        lastLeaseExhausted: "Последняя ошибка после всех попыток",
        model: "Разрешённая модель",
        externalCalls: "Внешние вызовы",
        enabled: "Включены",
        disabled: "Выключены",
        noModel: "Не задана",
        noTimestamp: "Событий ещё нет",
        attentionFailed: "AI-задачи с ошибками за последние 24 часа",
        attentionStale: "AI-задачи с просроченной блокировкой обработки",
        attentionLeaseRecovered:
          "AI-задачи снова поставлены в очередь после истёкшей блокировки обработки",
        attentionLeaseExhausted: "AI-задачи завершились ошибкой после всех попыток обработки",
        attentionDelayed: "AI-задачи ожидают обработки больше двух минут",
        attentionBlocked: "Настроенный AI-провайдер заблокирован",
        attentionUnavailable: "Не удалось прочитать состояние AI-очереди",
        statuses: {
          not_configured: "Не настроен",
          disabled: "Отключён",
          blocked: "Заблокирован",
          ready: "Готов",
          healthy: "Стабильно",
          attention: "Требует проверки",
          unavailable: "Недоступно",
        },
        reasons: {
          external_provider_not_configured: "Внешний провайдер не настроен",
          external_provider_disabled: "Отключён администратором",
          data_transfer_not_approved: "Передача данных не согласована",
          api_key_missing: "Нет серверного ключа",
          model_missing: "Не задана разрешённая модель",
          client_initialization_failed: "Не удалось запустить безопасный HTTP-клиент",
          ready: "Конфигурация завершена",
        },
      };
}

export function aiStatusLabel(status: string, copy: AiHealthCopy) {
  return copy.statuses[status as keyof typeof copy.statuses] ?? copy.statuses.unavailable;
}

export function aiReasonLabel(reason: string, copy: AiHealthCopy) {
  return copy.reasons[reason as keyof typeof copy.reasons] ?? copy.statuses.unavailable;
}

export function aiLeaseAttention(
  recoveredLast24h: number,
  exhaustedLast24h: number,
  copy: AiHealthCopy,
) {
  const attention: string[] = [];
  if (recoveredLast24h > 0) {
    attention.push(`${copy.attentionLeaseRecovered}: ${recoveredLast24h}`);
  }
  if (exhaustedLast24h > 0) {
    attention.push(`${copy.attentionLeaseExhausted}: ${exhaustedLast24h}`);
  }
  return attention;
}

export function aiQueueAge(seconds: number | null, lang: "ru" | "de") {
  if (seconds == null) return "—";
  if (seconds < 60) return lang === "de" ? "< 1 Min." : "< 1 мин.";
  if (seconds < 3_600) return `${Math.floor(seconds / 60)} ${lang === "de" ? "Min." : "мин."}`;
  return `${Math.floor(seconds / 3_600)} ${lang === "de" ? "Std." : "ч."}`;
}

export function aiEventTimestamp(value: string | null, lang: "ru" | "de", copy: AiHealthCopy) {
  if (!value) return copy.noTimestamp;
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? copy.noTimestamp : formatAdminDateTime(parsed, lang);
}

export function buildOperationalAttention({
  data,
  aiCopy,
  importCopy,
  lang,
  lockedLabel,
  mfaPendingLabel,
}: {
  data: HealthData | null;
  aiCopy: AiHealthCopy;
  importCopy: ClinicalImportHealthCopy;
  lang: "ru" | "de";
  lockedLabel: string;
  mfaPendingLabel: string;
}): string[] {
  if (!data) return [];
  const attention: string[] = [];
  if (data.users.locked > 0) {
    attention.push(`${lockedLabel}: ${data.users.locked}`);
  }
  if (data.sessions.pending_mfa > 0) {
    attention.push(`${mfaPendingLabel}: ${data.sessions.pending_mfa}`);
  }
  if (data.medication_ai.operational_status === "blocked") {
    attention.push(aiCopy.attentionBlocked);
  }
  if (data.medication_ai.operational_status === "unavailable") {
    attention.push(aiCopy.attentionUnavailable);
  }
  if (data.medication_ai.queue.stale_processing > 0) {
    attention.push(`${aiCopy.attentionStale}: ${data.medication_ai.queue.stale_processing}`);
  }
  if (data.medication_ai.queue.failed_last_24h > 0) {
    attention.push(`${aiCopy.attentionFailed}: ${data.medication_ai.queue.failed_last_24h}`);
  }
  attention.push(
    ...aiLeaseAttention(
      data.medication_ai.queue.lease_recovered_last_24h,
      data.medication_ai.queue.lease_exhausted_last_24h,
      aiCopy,
    ),
  );
  if ((data.medication_ai.queue.oldest_requested_seconds ?? 0) > 120) {
    attention.push(
      `${aiCopy.attentionDelayed}: ${aiQueueAge(data.medication_ai.queue.oldest_requested_seconds, lang)}`,
    );
  }
  attention.push(
    ...clinicalImportAttention(data.clinical_imports, importCopy, (seconds) =>
      aiQueueAge(seconds, lang),
    ),
  );
  return attention;
}

export function adminHealthReducer(
  current: AdminHealthState,
  patch: AdminHealthPatch,
): AdminHealthState {
  return {
    ...current,
    ...(typeof patch === "function" ? patch(current) : patch),
  };
}

function resolveAdminHealthStateAction<T>(action: SetStateAction<T>, current: T): T {
  return typeof action === "function" ? (action as (value: T) => T)(current) : action;
}

export function createAdminHealthFieldPatch<K extends keyof AdminHealthState>(
  field: K,
  nextValue: SetStateAction<AdminHealthState[K]>,
): AdminHealthPatch {
  return (current) =>
    ({
      [field]: resolveAdminHealthStateAction(nextValue, current[field]),
    }) as Partial<AdminHealthState>;
}

export function createInitialAdminHealthState(): AdminHealthState {
  return {
    data: null,
    loading: true,
    error: "",
    refreshedAt: null,
    detailPanel: null,
  };
}
