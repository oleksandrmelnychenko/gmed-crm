import { Button } from "@/components/ui/button";
import type {
  MedicationIdentityPermissions,
  MedicationIdentitySubject,
  MedicationIntelligenceIdentityStatus,
} from "@/lib/api/medication-intelligence";
import { useLang, type Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

type Bilingual = (ru: string, de: string) => string;

type MedicationIdentityActionProps = {
  medication: Pick<MedicationIdentitySubject, "name" | "identity_status">;
  permissions: MedicationIdentityPermissions;
  busy?: boolean;
  compact?: boolean;
  onIdentify?: () => void;
  language?: Lang;
};

function identityStatusLabel(status: MedicationIntelligenceIdentityStatus, tx: Bilingual) {
  if (status === "verified") return tx("Идентифицирован", "Identifiziert");
  if (status === "candidate") return tx("Требует проверки", "Prüfung erforderlich");
  return tx("Не идентифицирован", "Nicht identifiziert");
}

function identityStatusDot(status: MedicationIntelligenceIdentityStatus) {
  if (status === "verified") return "bg-emerald-500";
  if (status === "candidate") return "bg-amber-500";
  return "bg-rose-500";
}

function permissionReasonLabel(value: string | null, tx: Bilingual) {
  if (value === "role_not_allowed") {
    return tx("Для этой роли действие недоступно.", "Diese Aktion ist für diese Rolle nicht verfügbar.");
  }
  if (value === "clinical_access_required") {
    return tx("Требуется доступ к медицинским данным.", "Zugriff auf medizinische Daten ist erforderlich.");
  }
  return tx(
    "Идентификация доступна только уполномоченным сотрудникам.",
    "Die Identifikation ist nur für autorisierte Mitarbeitende verfügbar.",
  );
}

export function MedicationIdentityAction(props: MedicationIdentityActionProps) {
  const { medication, permissions, onIdentify, language } = props;
  const busy = props.busy ?? false;
  const compact = props.compact ?? false;
  const { lang: activeLanguage } = useLang();
  const lang = language ?? activeLanguage;
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);
  const canOpen =
    medication.identity_status !== "verified"
    && permissions.can_search_candidates
    && Boolean(onIdentify);

  if (compact) {
    return (
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <span className="inline-flex items-center gap-1.5 text-[11px] font-medium text-foreground">
          <span className={cn("size-1.5 shrink-0 rounded-full", identityStatusDot(medication.identity_status))} />
          {identityStatusLabel(medication.identity_status, tx)}
        </span>
        {canOpen ? (
          <Button
            type="button"
            size="sm"
            className="min-h-9 rounded-lg px-2.5 text-[11px] sm:min-h-8"
            disabled={busy}
            onClick={onIdentify}
          >
            {busy ? tx("Загрузка…", "Laden…") : tx("Идентифицировать", "Identifizieren")}
          </Button>
        ) : null}
      </div>
    );
  }

  return (
    <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-lg border border-border/70 bg-card px-3 py-2.5">
      <div className="min-w-0">
        <p className="truncate text-xs font-semibold text-foreground">{medication.name || "—"}</p>
        <p className="mt-0.5 inline-flex items-center gap-1.5 text-[10px] text-muted-foreground">
          <span className={cn("size-1.5 rounded-full", identityStatusDot(medication.identity_status))} />
          {identityStatusLabel(medication.identity_status, tx)}
        </p>
      </div>
      {canOpen ? (
        <Button
          type="button"
          size="sm"
          className="min-h-11 rounded-lg px-3 text-xs sm:min-h-8"
          disabled={busy}
          onClick={onIdentify}
        >
          {busy ? tx("Загрузка…", "Laden…") : tx("Идентифицировать", "Identifizieren")}
        </Button>
      ) : medication.identity_status !== "verified" && !permissions.can_search_candidates ? (
        <span className="max-w-64 text-right text-[10px] leading-relaxed text-muted-foreground">
          {permissionReasonLabel(permissions.reason_code, tx)}
        </span>
      ) : null}
    </div>
  );
}
