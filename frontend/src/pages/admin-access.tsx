import {
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useState,
  type SetStateAction,
} from "react";
import {
  ShieldCheck,
  SlidersHorizontal,
  Check,
  Eye,
  EyeOff,
  KeyRound,
  LoaderCircle,
  Lock,
  NotebookPen,
  RefreshCcw,
  RotateCcw,
  Zap,
} from "lucide-react";

import { AdminGuideButton, GuideSection } from "@/components/admin-guide";
import {
  AdminSectionTitle,
  AdminSheetScaffold,
  SheetActionsFooter,
  AdminTableCard,
} from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { toast } from "@/components/ui/toast";
import {
  Sheet,
  SheetContent,
} from "@/components/ui/sheet";
import {
  formatEnumLabelFromKeys,
  formatUnknownValue,
  useLang,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";
import {
  Banner,
  EmptyCell,
  PageHeader,
  StatusBadge,
  TabLoader,
  tokens,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { cn } from "@/lib/utils";
import { useRealtimeSubscription } from "@/lib/realtime";
import {
  fetchAccessPolicies,
  resetAccessPolicies,
  updateAccessPolicy,
} from "@/pages/admin/data/admin-api";

interface Policy {
  role: string;
  field_name: string;
  access_level: string;
  condition_type: string | null;
  is_system_locked: boolean;
}

// `ceo` is implicit full and never a matrix row; `it_admin` is shown so the
// matrix stops pretending the technical administrator sees patient data —
// its cells are system locked `hidden` on the server.
const ROLE_KEYS = [
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
  "billing",
  "sales",
  "it_admin",
  "patient",
] as const;

const FIELD_KEYS = [
  "name",
  "birth_date",
  "phone",
  "email",
  "nationality",
  "languages",
  "insurance",
  "diagnosis",
  "medications",
  "allergies",
  "vitals",
  "internal_notes",
  "travel_data",
  "functional_labels",
] as const;

type AccessFieldKey = (typeof FIELD_KEYS)[number];

type AccessMatrixRow = {
  field: AccessFieldKey;
  label: string;
};

const ACCESS_CYCLE = ["full", "masked", "hidden", "conditional"] as const;

const ACCESS_FIELD_LABEL_KEYS = {
  name: "field_name",
  birth_date: "field_birth_date",
  phone: "field_phone",
  email: "field_email",
  nationality: "field_nationality",
  languages: "field_languages",
  insurance: "field_insurance",
  diagnosis: "field_diagnosis",
  medications: "field_medications",
  allergies: "field_allergies",
  vitals: "field_vitals",
  internal_notes: "field_internal_notes",
  travel_data: "field_travel_data",
  functional_labels: "access_field_functional_labels",
} as const satisfies Partial<Record<string, TranslationKey>>;

const ROLE_LABEL_KEYS = {
  ceo: "role_ceo",
  ceo_assistant: "role_ceo_assistant",
  patient_manager: "role_patient_manager",
  teamlead_interpreter: "role_teamlead_interpreter",
  interpreter: "role_interpreter",
  concierge: "role_concierge",
  billing: "role_billing",
  sales: "role_sales",
  it_admin: "role_it_admin",
  patient: "role_patient",
} as const satisfies Partial<Record<string, TranslationKey>>;

const LEVEL_CONFIG: Record<
  string,
  {
    icon: typeof Check;
    buttonClass: string;
  }
> = {
  full: {
    icon: Check,
    buttonClass: "border-emerald-200 bg-emerald-50 text-emerald-700",
  },
  masked: {
    icon: Eye,
    buttonClass: "border-amber-200 bg-amber-50 text-amber-700",
  },
  hidden: {
    icon: EyeOff,
    buttonClass: "border-rose-200 bg-rose-50 text-rose-700",
  },
  conditional: {
    icon: Zap,
    buttonClass: "border-violet-200 bg-violet-50 text-violet-700",
  },
  locked: {
    icon: Lock,
    buttonClass: "border-border/60 bg-muted/25 text-muted-foreground",
  },
};

const ADMIN_ACCESS_REALTIME_EVENTS = [
  "access_policy.updated",
  "access_policy.reset",
] as const;

/**
 * Roles that read and never write (owner rule: the CEO Assistant is
 * read-only everywhere). Their "full" is read access, not "visibility and
 * editing" as for the other roles.
 */
const READ_ONLY_ROLES: ReadonlySet<string> = new Set(["ceo_assistant"]);

type AccessCellTexts = Pick<
  Translations,
  | "access_full"
  | "access_read_only"
  | "access_masked"
  | "access_hidden"
  | "access_conditional"
  | "access_system_locked"
  | "common_unknown"
  | "common_unknown_value"
>;

/**
 * What a cell of the matrix says: the effective access of the role, and for a
 * system-locked cell also that a system rule fixes it ("Скрыто · Системное
 * правило"), so a locked cell no longer reads as hidden whatever it holds
 * (the CEO Assistant's medical fields are read access, QA 2026-10-11).
 */
export function accessCellText(
  t: AccessCellTexts,
  role: string,
  level: string,
  locked: boolean,
): string {
  const label = (() => {
    switch (level) {
      case "full":
        return READ_ONLY_ROLES.has(role) ? t.access_read_only : t.access_full;
      case "masked":
        return t.access_masked;
      case "hidden":
        return t.access_hidden;
      case "conditional":
        return t.access_conditional;
      default:
        return formatUnknownValue(level, t);
    }
  })();
  return locked ? `${label} · ${t.access_system_locked}` : label;
}

function nextAccessLevel(current: string): string {
  const idx = ACCESS_CYCLE.indexOf(current as (typeof ACCESS_CYCLE)[number]);
  return ACCESS_CYCLE[(idx + 1) % ACCESS_CYCLE.length];
}

export function shouldConfirmAccessPolicyChange(): boolean {
  if (typeof window === "undefined") return false;
  const coarsePointer =
    typeof window.matchMedia === "function" &&
    window.matchMedia("(pointer: coarse)").matches;
  return coarsePointer || window.innerWidth < 1024;
}

function accessTone(level: string, locked: boolean) {
  if (locked) return "neutral" as const;
  switch (level) {
    case "full":
      return "success" as const;
    case "masked":
      return "warning" as const;
    case "hidden":
      return "error" as const;
    case "conditional":
      return "brand" as const;
    default:
      return "neutral" as const;
  }
}

interface AdminAccessState {
  policies: Policy[];
  loading: boolean;
  error: string;
  saveBusyToken: string;
  resetBusy: boolean;
  selectedField: AccessFieldKey | null;
}

type AdminAccessAction =
  | Partial<AdminAccessState>
  | ((current: AdminAccessState) => Partial<AdminAccessState>);

const INITIAL_ADMIN_ACCESS_STATE: AdminAccessState = {
  policies: [],
  loading: true,
  error: "",
  saveBusyToken: "",
  resetBusy: false,
  selectedField: null,
};

function adminAccessReducer(
  current: AdminAccessState,
  action: AdminAccessAction,
): AdminAccessState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

function resolveAdminAccessStateAction<T>(action: SetStateAction<T>, current: T): T {
  return typeof action === "function"
    ? (action as (value: T) => T)(current)
    : action;
}

function useAdminAccessPageContent() {
  const { lang, t } = useLang();
  const tr = t as unknown as Record<string, string>;
  const [roleFilter, setRoleFilter] = useState<string>("all");
  const [pendingPolicyChange, setPendingPolicyChange] = useState<{
    role: string;
    field: string;
    currentLevel: string;
    nextLevel: string;
  } | null>(null);

  const [accessState, dispatchAccessState] = useReducer(
    adminAccessReducer,
    INITIAL_ADMIN_ACCESS_STATE,
  );
  const {
    error,
    loading,
    policies,
    resetBusy,
    saveBusyToken,
    selectedField,
  } = accessState;
  const setPolicies = (nextValue: SetStateAction<Policy[]>) =>
    dispatchAccessState((current) => ({
      policies: resolveAdminAccessStateAction(nextValue, current.policies),
    }));
  const setLoading = (nextValue: SetStateAction<boolean>) =>
    dispatchAccessState((current) => ({
      loading: resolveAdminAccessStateAction(nextValue, current.loading),
    }));
  const setError = (nextValue: SetStateAction<string>) =>
    dispatchAccessState((current) => ({
      error: resolveAdminAccessStateAction(nextValue, current.error),
    }));
  const setSaveBusyToken = (nextValue: SetStateAction<string>) =>
    dispatchAccessState((current) => ({
      saveBusyToken: resolveAdminAccessStateAction(nextValue, current.saveBusyToken),
    }));
  const setResetBusy = (nextValue: SetStateAction<boolean>) =>
    dispatchAccessState((current) => ({
      resetBusy: resolveAdminAccessStateAction(nextValue, current.resetBusy),
    }));
  const setSelectedField = (nextValue: SetStateAction<AccessFieldKey | null>) =>
    dispatchAccessState((current) => ({
      selectedField: resolveAdminAccessStateAction(nextValue, current.selectedField),
    }));

  const loadPolicies = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const data = await fetchAccessPolicies<Policy>();
      startTransition(() => setPolicies(data));
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : t.common_error);
      setPolicies([]);
    } finally {
      setLoading(false);
    }
  }, [t.common_error]);

  useEffect(() => {
    void loadPolicies();
  }, [loadPolicies]);

  useRealtimeSubscription(ADMIN_ACCESS_REALTIME_EVENTS, () => {
    clearApiCache("/access-policies");
    void loadPolicies();
  });

  const fieldLabel = useCallback(
    (value: string | null | undefined) =>
      formatEnumLabelFromKeys(value, ACCESS_FIELD_LABEL_KEYS, t),
    [t],
  );
  const roleLabel = useCallback(
    (value: string | null | undefined) =>
      formatEnumLabelFromKeys(value, ROLE_LABEL_KEYS, t),
    [t],
  );

  const accessRows = useMemo<AccessMatrixRow[]>(
    () => FIELD_KEYS.map((field) => ({ field, label: fieldLabel(field) })),
    [fieldLabel],
  );

  const selectedFieldPolicies = useMemo(() => {
    if (!selectedField) return [];
    return ROLE_KEYS.map((role) => {
      const policy = policies.find(
        (item) => item.role === role && item.field_name === selectedField,
      );
      return {
        role,
        policy,
      };
    });
  }, [policies, selectedField]);

  const selectedFieldAuditNote = useMemo(() => {
    if (!selectedField) {
      return "-";
    }
    const conditional = selectedFieldPolicies.filter(
      ({ policy }) =>
        policy?.access_level === "conditional" && !policy?.is_system_locked,
    ).length;
    const locked = selectedFieldPolicies.filter(
      ({ policy }) => policy?.is_system_locked,
    ).length;
    return `${t.access_conditional}: ${conditional} - ${t.access_system_locked}: ${locked}`;
  }, [selectedField, selectedFieldPolicies, t.access_conditional, t.access_system_locked]);

  const levelLabel = useCallback(
    (role: string, level: string, locked: boolean) => accessCellText(t, role, level, locked),
    [t],
  );

  const updatePolicy = useCallback(async (role: string, field: string) => {
    const existing = policies.find(
      (item) => item.role === role && item.field_name === field,
    );
    if (!existing || existing.is_system_locked) return;

    const newLevel = nextAccessLevel(existing.access_level);
    const condition = newLevel === "conditional" ? "freigegeben" : null;
    const token = `${role}:${field}`;

    setError("");
    setSaveBusyToken(token);
    setPolicies((current) =>
      current.map((policy) =>
        policy.role === role && policy.field_name === field
          ? { ...policy, access_level: newLevel, condition_type: condition }
          : policy,
      ),
    );

    try {
      await updateAccessPolicy({
        role,
        entity_type: "patient",
        field_name: field,
        access_level: newLevel,
        condition_type: condition,
      });
      // One click saves at once: say what was saved (QA 2026-11-12 S3-2).
      toast.success(
        `${t.admin_system_access_saved}: ${fieldLabel(field)} · ${roleLabel(role)} — ${accessCellText(t, role, newLevel, false)}`,
      );
    } catch (saveError) {
      setError(saveError instanceof Error ? saveError.message : t.common_error);
      await loadPolicies();
    } finally {
      setSaveBusyToken("");
    }
  }, [fieldLabel, loadPolicies, policies, roleLabel, t]);

  const requestUpdatePolicy = useCallback(
    (role: string, field: string) => {
      const existing = policies.find(
        (item) => item.role === role && item.field_name === field,
      );
      if (!existing || existing.is_system_locked) return;

      if (shouldConfirmAccessPolicyChange()) {
        setPendingPolicyChange({
          role,
          field,
          currentLevel: existing.access_level,
          nextLevel: nextAccessLevel(existing.access_level),
        });
        return;
      }

      void updatePolicy(role, field);
    },
    [policies, updatePolicy],
  );

  // The reset rewrites the whole matrix: it is asked first and confirmed by a
  // toast (QA 2026-11-12 E-2); the server writes the audit row.
  const [confirmReset, setConfirmReset] = useState(false);
  const resetPolicies = useCallback(async () => {
    setConfirmReset(false);
    setResetBusy(true);
    setError("");
    try {
      await resetAccessPolicies();
      toast.success(t.admin_system_access_reset_done);
      await loadPolicies();
    } catch (resetError) {
      setError(resetError instanceof Error ? resetError.message : t.common_error);
    } finally {
      setResetBusy(false);
    }
  }, [loadPolicies, t.admin_system_access_reset_done, t.common_error]);

  const visibleRoleKeys = useMemo(
    () => (roleFilter === "all" ? [...ROLE_KEYS] : ROLE_KEYS.filter((role) => role === roleFilter)),
    [roleFilter],
  );

  const mobileRoleDetailIds = useMemo(
    () => visibleRoleKeys.map((role) => `role:${role}`),
    [visibleRoleKeys],
  );

  const accessColumns = useMemo<ColumnDef<AccessMatrixRow>[]>(() => [
    {
      id: "field",
      label: t.access_field,
      accessor: (row) => row.label,
      required: true,
      pinned: "left",
      width: 220,
      searchable: true,
      render: (row) => (
        <button
          type="button"
          className="inline-flex min-h-10 min-w-0 items-center text-left pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
          onClick={(event) => {
            event.stopPropagation();
            setSelectedField(row.field);
          }}
        >
          <div className="truncate text-xs font-medium text-foreground">{row.label}</div>
        </button>
      ),
    },
    ...visibleRoleKeys.map<ColumnDef<AccessMatrixRow>>((role) => ({
      id: `role:${role}`,
      label: roleLabel(role),
      accessor: (row) => {
        const policy = policies.find(
          (item) => item.role === role && item.field_name === row.field,
        );
        return levelLabel(
          role,
          policy?.access_level ?? "hidden",
          policy?.is_system_locked ?? false,
        );
      },
      width: 116,
      render: (row) => {
        const policy = policies.find(
          (item) => item.role === role && item.field_name === row.field,
        );
        const level = policy?.access_level ?? "hidden";
        const locked = policy?.is_system_locked ?? false;
        // A locked cell keeps the colour of its access and shows a lock.
        const cfg = LEVEL_CONFIG[level] ?? LEVEL_CONFIG.hidden;
        const Icon = locked ? Lock : cfg.icon;
        const busy = saveBusyToken === `${role}:${row.field}`;
        const label = levelLabel(role, level, locked);

        return (
          <div className="flex justify-center [[data-slot=data-table-mobile-list]_&]:block">
            <button
              type="button"
              aria-label={`${roleLabel(role)}: ${label}`}
              title={
                locked
                  ? `${row.label} · ${roleLabel(role)}: ${label}`
                  : `${row.label} · ${roleLabel(role)}: ${label} - ${t.admin_system_click_to_change}`
              }
              disabled={locked || busy}
              onClick={(event) => {
                event.stopPropagation();
                requestUpdatePolicy(role, row.field);
              }}
              className={cn(
                "inline-flex size-10 min-h-10 min-w-10 items-center justify-center rounded-full border transition-colors pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7 [[data-slot=data-table-mobile-list]_&]:h-auto [[data-slot=data-table-mobile-list]_&]:w-full [[data-slot=data-table-mobile-list]_&]:justify-start [[data-slot=data-table-mobile-list]_&]:gap-1.5 [[data-slot=data-table-mobile-list]_&]:rounded-lg [[data-slot=data-table-mobile-list]_&]:px-2.5 [[data-slot=data-table-mobile-list]_&]:py-1.5 [[data-slot=data-table-mobile-list]_&]:text-left",
                cfg.buttonClass,
                locked
                  ? "cursor-not-allowed opacity-75"
                  : "hover:brightness-95 active:scale-95",
              )}
            >
              {busy ? (
                <LoaderCircle className="size-3.5 shrink-0 animate-spin lg:pointer-fine:size-3" />
              ) : (
                <Icon className="size-3.5 shrink-0 lg:pointer-fine:size-3" />
              )}
              <span className="hidden min-w-0 truncate text-[11px] font-medium [[data-slot=data-table-mobile-list]_&]:inline">
                {label}
              </span>
            </button>
          </div>
        );
      },
    })),
  ], [
    levelLabel,
    policies,
    requestUpdatePolicy,
    roleLabel,
    saveBusyToken,
    t,
    visibleRoleKeys,
  ]);

  // Policies save immediately. An in-flight request is busy, not a local draft.
  const handleDetailOpenChange = useCallback((open: boolean) => {
    if (!open && !saveBusyToken) setSelectedField(null);
  }, [saveBusyToken]);

  return (
    <>
      <div className="space-y-3">
        <PageHeader
          title={t.access_title}
          description={t.access_subtitle}
          actions={(
            <>
              <AdminGuideButton
                title={t.admin_system_access_levels_guide_title}
                description={t.admin_system_access_levels_guide_description}
              >
                <GuideSection icon={ShieldCheck} title={t.access_title}>
                  <ul className="space-y-2">
                    {(
                      [
                        ["full", t.access_full, t.admin_system_access_level_full_description],
                        ["masked", t.access_masked, t.admin_system_access_level_masked_description],
                        ["hidden", t.access_hidden, t.admin_system_access_level_hidden_description],
                        ["conditional", t.access_conditional, t.admin_system_access_level_conditional_description],
                        ["locked", t.access_system_locked, t.admin_system_access_level_locked_description],
                      ] as const
                    ).map(([key, label, description]) => {
                      const Icon = LEVEL_CONFIG[key].icon;
                      return (
                        <li key={key} className="flex items-start gap-3">
                          <span
                            className={cn(
                              "mt-0.5 inline-flex size-6 shrink-0 items-center justify-center rounded-md border",
                              LEVEL_CONFIG[key].buttonClass,
                            )}
                          >
                            <Icon className="size-3.5" />
                          </span>
                          <div className="min-w-0">
                            <p className="font-medium text-foreground">{label}</p>
                            <p className="text-[12px] text-muted-foreground">{description}</p>
                          </div>
                        </li>
                      );
                    })}
                  </ul>
                </GuideSection>

                <GuideSection icon={SlidersHorizontal} title={t.admin_system_access_how_change_title}>
                  <p>{t.admin_system_access_how_change_body}</p>
                  <p className="mt-1 rounded-md bg-muted/40 px-2.5 py-1.5 font-mono text-[12px] text-foreground">
                    {t.access_full} → {t.access_masked} → {t.access_hidden} → {t.access_conditional} → {t.access_full}
                  </p>
                  <p className="mt-1 text-[12px]">
                    {t.admin_system_access_locked_hint}
                  </p>
                </GuideSection>

                <GuideSection icon={RotateCcw} title={t.admin_system_access_reset_title}>
                  {t.admin_system_access_reset_body}
                </GuideSection>
              </AdminGuideButton>
              <Button
                type="button"
                variant="outline"
                className="min-h-10 rounded-lg gap-1.5 bg-card px-3.5 pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-9"
                disabled={loading}
                onClick={() => void loadPolicies()}
              >
                <RefreshCcw className="size-3.5" />
                {t.common_refresh}
              </Button>
              <Button
                type="button"
                variant="default"
                className="min-h-10 rounded-lg gap-1.5 px-3.5 pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-9"
                disabled={resetBusy}
                onClick={() => setConfirmReset(true)}
              >
                <RotateCcw className="size-3.5" />
                {t.access_reset}
              </Button>
            </>
          )}
        />

        {loading ? <TabLoader /> : null}
        {!loading && error ? <Banner tone="error">{error}</Banner> : null}

        {!loading && !error ? (
          <AdminTableCard>
            {accessRows.length === 0 ? (
              <div className="p-4">
                <EmptyCell>{t.access_field}</EmptyCell>
              </div>
            ) : (
              <>
                <DataTableSurface
                  rows={accessRows}
                  columns={accessColumns}
                  defaultDensity="compact"
                  rowsGrowWithContent
                  dictionary={tr}
                  defaultFrozenColumns={["field"]}
                  mobilePrimaryColumnId="field"
                  mobileDetailColumnIds={mobileRoleDetailIds}
                  toolbarStart={(
                    <ToolbarField
                      label={lang === "de" ? "Rolle" : "Роль"}
                      className="w-full min-w-0 sm:w-[220px]"
                    >
                      <NativeComboboxSelect
                        value={roleFilter}
                        aria-label={lang === "de" ? "Rolle" : "Роль"}
                        onChange={(event) => setRoleFilter(event.target.value ?? "all")}
                        className="h-10 w-full rounded-md bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-xs"
                      >
                        <option value="all">
                          {lang === "de" ? "Alle Rollen (9)" : "Все роли (9)"}
                        </option>
                        {ROLE_KEYS.map((role) => (
                          <option key={role} value={role}>
                            {roleLabel(role)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </ToolbarField>
                  )}
                  rowId={(row) => row.field}
                  activeRowId={selectedField}
                  onRowClick={(row) => setSelectedField(row.field)}
                  tableClassName="md:min-h-[560px]"
                />

                <div className="flex flex-wrap items-center gap-2 border-t border-border px-4 py-3">
                  {(
                    [
                      ["full", t.access_full],
                      ["masked", t.access_masked],
                      ["hidden", t.access_hidden],
                      ["conditional", t.access_conditional],
                      ["locked", t.access_system_locked],
                    ] as const
                  ).map(([key, label]) => (
                    <StatusBadge key={key} tone={accessTone(key, key === "locked")}>
                      {label}
                    </StatusBadge>
                  ))}
                </div>
              </>
            )}
          </AdminTableCard>
        ) : null}
      </div>

      <Sheet
        open={Boolean(selectedField)}
        onOpenChange={handleDetailOpenChange}
        dirty={false}
      >
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 data-[side=right]:sm:max-w-[min(92vw,38rem)] data-[side=right]:md:max-w-[min(85vw,44rem)] data-[side=right]:lg:max-w-[720px]"
        >
          <AdminSheetScaffold
            icon={KeyRound}
            title={selectedField ? fieldLabel(selectedField) : t.access_title}
            footer={(
              <SheetActionsFooter>
                <Button
                  type="button"
                  variant="outline"
                  className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-9"
                  onClick={() => handleDetailOpenChange(false)}
                  disabled={Boolean(saveBusyToken)}
                >
                  {t.common_cancel}
                </Button>
              </SheetActionsFooter>
            )}
          >
            {selectedField ? (
              <>
                <section className={cn("space-y-2.5 rounded-xl p-3.5", tokens.surface.softCard)}>
                  <AdminSectionTitle icon={KeyRound}>{t.admin_system_permissions}</AdminSectionTitle>

                  <div className="flex flex-wrap items-center gap-1.5">
                    {(
                      [
                        ["full", t.access_full],
                        ["masked", t.access_masked],
                        ["hidden", t.access_hidden],
                        ["conditional", t.access_conditional],
                        ["locked", t.access_system_locked],
                      ] as const
                    ).map(([key, label]) => {
                      const Icon = LEVEL_CONFIG[key].icon;
                      return (
                        <span
                          key={key}
                          className={cn(
                            "inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium",
                            LEVEL_CONFIG[key].buttonClass,
                          )}
                        >
                          <Icon className="size-3" />
                          {label}
                        </span>
                      );
                    })}
                  </div>

                  {selectedFieldPolicies.map(({ role, policy }) => {
                    const level = policy?.access_level ?? "hidden";
                    const locked = policy?.is_system_locked ?? false;
                    const busy = saveBusyToken === `${role}:${selectedField}`;
                    const config = LEVEL_CONFIG[level] ?? LEVEL_CONFIG.hidden;
                    const Icon = locked ? Lock : config.icon;
                    const nextLevel = locked ? null : nextAccessLevel(level);
                    return (
                      <div
                        key={role}
                        className="rounded-lg border border-border/50 bg-card/60 p-3"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2 sm:gap-3">
                          <p className="min-w-0 text-[13px] font-semibold text-foreground">
                            {roleLabel(role)}
                          </p>
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className={cn(
                              "h-auto min-h-10 max-w-full rounded-lg gap-1.5 px-3 py-1.5 text-left whitespace-normal pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8 lg:pointer-fine:py-0",
                              config.buttonClass,
                            )}
                            disabled={locked || busy}
                            title={
                              locked
                                ? levelLabel(role, level, true)
                                : `${t.admin_system_click_to_change} → ${levelLabel(role, nextLevel ?? level, false)}`
                            }
                            onClick={() => requestUpdatePolicy(role, selectedField)}
                          >
                            {busy ? (
                              <LoaderCircle className="size-3.5 shrink-0 animate-spin" />
                            ) : (
                              <Icon className="size-3.5 shrink-0" />
                            )}
                            <span>{levelLabel(role, level, locked)}</span>
                          </Button>
                        </div>
                      </div>
                    );
                  })}
                </section>

                <section className={cn("space-y-1.5 rounded-xl p-3.5", tokens.surface.softCard)}>
                  <AdminSectionTitle icon={NotebookPen}>{t.access_audit_note}</AdminSectionTitle>
                  <p className="text-xs text-muted-foreground">{selectedFieldAuditNote}</p>
                </section>
              </>
            ) : (
              <EmptyCell>{t.access_subtitle}</EmptyCell>
            )}
          </AdminSheetScaffold>
        </SheetContent>
      </Sheet>
      <DirtyDismissConfirmDialog
        open={pendingPolicyChange !== null}
        title={lang === "de" ? "Zugriffsrecht ändern?" : "Изменить право доступа?"}
        message={
          pendingPolicyChange
            ? `${roleLabel(pendingPolicyChange.role)} · ${fieldLabel(pendingPolicyChange.field)}: ${accessCellText(t, pendingPolicyChange.role, pendingPolicyChange.currentLevel, false)} → ${accessCellText(t, pendingPolicyChange.role, pendingPolicyChange.nextLevel, false)}`
            : ""
        }
        cancelLabel={t.common_cancel}
        confirmLabel={t.common_confirm}
        confirmDisabled={Boolean(saveBusyToken)}
        onCancel={() => setPendingPolicyChange(null)}
        onConfirm={() => {
          if (!pendingPolicyChange) return;
          const target = pendingPolicyChange;
          setPendingPolicyChange(null);
          void updatePolicy(target.role, target.field);
        }}
      />
      <DirtyDismissConfirmDialog
        open={confirmReset}
        destructive
        title={t.admin_system_access_reset_confirm_title}
        message={t.admin_system_access_reset_confirm_message}
        cancelLabel={t.common_cancel}
        confirmLabel={t.access_reset}
        confirmDisabled={resetBusy}
        onCancel={() => setConfirmReset(false)}
        onConfirm={() => void resetPolicies()}
      />
    </>
  );
}

export function AdminAccessPage(...args: Parameters<typeof useAdminAccessPageContent>) {
  return useAdminAccessPageContent(...args);
}
