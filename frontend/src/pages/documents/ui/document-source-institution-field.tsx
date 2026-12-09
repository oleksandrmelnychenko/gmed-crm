import { useState } from "react";
import { EyeOff, Globe, Lock } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import {
  Field,
  checkboxClass,
  inputClass,
  selectClass,
} from "@/components/ui-shell";
import { cn } from "@/lib/utils";
import {
  documentPortalStatusBadge,
  resolveDocumentPortalStatus,
  type PatientDocumentPortalMeta,
  type PortalReleaseStatusKind,
} from "@/pages/patients/model/patient-document-portal-status";

import type { ProviderOption } from "../model/types";

export type SourceInstitutionProviderOption = Pick<ProviderOption, "id" | "name"> & {
  address_city?: string | null;
};

export type SourceInstitutionValue = {
  sourceProviderId: string;
  sourceInstitution: string;
};

export type ResolvedSourceInstitutionMode = SourceInstitutionValue & {
  manual: boolean;
};

export type DocumentSourceInstitutionCopy = {
  fieldLabel: string;
  providerPlaceholder: string;
  searchPlaceholder: string;
  emptyProviders: string;
  loadingProviders: string;
  manualToggle: string;
  manualPlaceholder: string;
};

export function documentSourceInstitutionCopy(lang: string): DocumentSourceInstitutionCopy {
  if (lang === "de") {
    return {
      fieldLabel: "Quelle / Einrichtung",
      providerPlaceholder: "Anbieter aus der Datenbank wählen",
      searchPlaceholder: "Anbieter suchen…",
      emptyProviders: "Keine Anbieter gefunden",
      loadingProviders: "Anbieter werden geladen…",
      manualToggle: "Anbieter nicht in der Datenbank (manuell eingeben)",
      manualPlaceholder: "Klinik oder Einrichtung manuell eingeben",
    };
  }
  return {
    fieldLabel: "Откуда документ",
    providerPlaceholder: "Выберите провайдера из базы",
    searchPlaceholder: "Поиск провайдера…",
    emptyProviders: "Провайдеры не найдены",
    loadingProviders: "Загрузка провайдеров…",
    manualToggle: "Провайдера нет в базе (ввести вручную)",
    manualPlaceholder: "Введите название клиники или организации",
  };
}

export function formatSourceProviderOptionLabel(
  provider: SourceInstitutionProviderOption,
): string {
  const city = provider.address_city?.trim();
  return city ? `${provider.name} (${city})` : provider.name;
}

/**
 * Resolves whether the «Откуда документ» control should start in provider-picker
 * mode or manual-entry mode from saved document metadata and the loaded provider
 * catalog.
 */
export function resolveInitialSourceInstitutionMode(params: {
  sourceProviderId?: string | null;
  sourceInstitution?: string | null;
  providers: readonly SourceInstitutionProviderOption[];
}): ResolvedSourceInstitutionMode {
  const providerId = params.sourceProviderId?.trim() ?? "";
  const rawInstitution = params.sourceInstitution ?? "";
  const trimmedInstitution = rawInstitution.trim();

  if (providerId) {
    const matchedById = params.providers.find((provider) => provider.id === providerId);
    return {
      manual: false,
      sourceProviderId: providerId,
      sourceInstitution: trimmedInstitution || matchedById?.name || "",
    };
  }

  if (trimmedInstitution) {
    const normalized = trimmedInstitution.toLowerCase();
    const matchedByName = params.providers.find(
      (provider) => provider.name.trim().toLowerCase() === normalized,
    );
    if (matchedByName) {
      return {
        manual: false,
        sourceProviderId: matchedByName.id,
        sourceInstitution: matchedByName.name,
      };
    }
    return {
      manual: true,
      sourceProviderId: "",
      sourceInstitution: rawInstitution,
    };
  }

  return {
    manual: false,
    sourceProviderId: "",
    sourceInstitution: "",
  };
}

export type DocumentSourceInstitutionFieldProps = {
  id: string;
  label?: string;
  lang: string;
  providers: readonly SourceInstitutionProviderOption[];
  sourceProviderId: string;
  sourceInstitution: string;
  onChange: (next: SourceInstitutionValue) => void;
  disabled?: boolean;
  loadingProviders?: boolean;
  /** Resets any manual-toggle override when the dialog opens for another record. */
  resetKey?: string | number | boolean;
  className?: string;
  inputClassName?: string;
  selectClassName?: string;
};

export function DocumentSourceInstitutionField({
  id,
  label,
  lang,
  providers,
  sourceProviderId,
  sourceInstitution,
  onChange,
  disabled = false,
  loadingProviders = false,
  resetKey,
  className,
  inputClassName = inputClass,
  selectClassName = selectClass,
}: DocumentSourceInstitutionFieldProps) {
  const copy = documentSourceInstitutionCopy(lang);
  const [manualOverride, setManualOverride] = useState<{
    key: string | number | boolean | undefined;
    manual: boolean;
  } | null>(null);

  const resolved = resolveInitialSourceInstitutionMode({
    sourceProviderId,
    sourceInstitution,
    providers,
  });
  const activeManualOverride =
    manualOverride && manualOverride.key === resetKey
      ? manualOverride.manual
      : null;
  const isManual = activeManualOverride ?? resolved.manual;
  const effectiveProviderId = isManual
    ? ""
    : sourceProviderId.trim() || resolved.sourceProviderId;
  const hasSelectedProviderInCatalog = Boolean(
    effectiveProviderId &&
      providers.some((provider) => provider.id === effectiveProviderId),
  );

  function handleProviderChange(nextProviderId: string) {
    if (!nextProviderId) {
      onChange({ sourceProviderId: "", sourceInstitution: "" });
      return;
    }
    const matched = providers.find((provider) => provider.id === nextProviderId);
    onChange({
      sourceProviderId: nextProviderId,
      sourceInstitution: matched?.name ?? sourceInstitution,
    });
  }

  function handleManualToggle(checked: boolean) {
    setManualOverride({ key: resetKey, manual: checked });
    if (checked) {
      onChange({
        sourceProviderId: "",
        sourceInstitution: sourceInstitution || resolved.sourceInstitution,
      });
      return;
    }
    const trimmed = sourceInstitution.trim().toLowerCase();
    const matched = trimmed
      ? providers.find((provider) => provider.name.trim().toLowerCase() === trimmed)
      : undefined;
    if (matched) {
      onChange({
        sourceProviderId: matched.id,
        sourceInstitution: matched.name,
      });
    } else {
      onChange({ sourceProviderId: "", sourceInstitution: "" });
    }
  }

  return (
    <Field
      label={label ?? copy.fieldLabel}
      htmlFor={id}
      className={className}
    >
      <div className="space-y-2" data-document-source-institution-field={isManual ? "manual" : "provider"}>
        {isManual ? (
          <Input
            id={id}
            value={sourceInstitution}
            disabled={disabled}
            onChange={(event) =>
              onChange({
                sourceProviderId: "",
                sourceInstitution: event.target.value,
              })
            }
            placeholder={copy.manualPlaceholder}
            className={inputClassName}
          />
        ) : (
          <NativeComboboxSelect
            id={id}
            className={selectClassName}
            value={effectiveProviderId}
            disabled={disabled}
            searchPlaceholder={copy.searchPlaceholder}
            emptyLabel={loadingProviders ? copy.loadingProviders : copy.emptyProviders}
            onChange={(event) => handleProviderChange(event.target.value)}
          >
            <option value="">
              {loadingProviders ? copy.loadingProviders : copy.providerPlaceholder}
            </option>
            {effectiveProviderId && !hasSelectedProviderInCatalog ? (
              <option value={effectiveProviderId}>
                {sourceInstitution.trim() || effectiveProviderId}
              </option>
            ) : null}
            {providers.map((provider) => (
              <option key={provider.id} value={provider.id}>
                {formatSourceProviderOptionLabel(provider)}
              </option>
            ))}
          </NativeComboboxSelect>
        )}
        <label className="flex cursor-pointer items-center gap-2 text-xs text-muted-foreground select-none">
          <input
            type="checkbox"
            className={checkboxClass}
            checked={isManual}
            disabled={disabled}
            data-testid={`${id}-manual-toggle`}
            onChange={(event) => handleManualToggle(event.target.checked)}
          />
          <span>{copy.manualToggle}</span>
        </label>
      </div>
    </Field>
  );
}

export type DocumentPortalVisibilityPresentation = {
  kind: PortalReleaseStatusKind;
  tone: "success" | "warning" | "muted";
  label: string;
  tooltip: string;
};

/**
 * Full portal visibility presentation for every document row/card/header,
 * building directly on `resolveDocumentPortalStatus` and `documentPortalStatusBadge`
 * while adding a clear internal-only («Только GMED» / «Nur intern») badge.
 */
export function documentPortalVisibilityPresentation(
  doc: PatientDocumentPortalMeta,
  lang: string,
): DocumentPortalVisibilityPresentation {
  const badge = documentPortalStatusBadge(doc, lang);
  if (badge) {
    return badge;
  }
  const kind = resolveDocumentPortalStatus(doc);
  return {
    kind,
    tone: "muted",
    label: lang === "de" ? "Nur intern" : "Только GMED",
    tooltip:
      lang === "de"
        ? "Das Dokument ist nur intern für GMED sichtbar und erscheint nicht im Patientenportal."
        : "Документ доступен только сотрудникам GMED и не отображается в портале пациента.",
  };
}

export function DocumentPortalVisibilityBadge({
  document,
  lang,
  compact = false,
  className,
}: {
  document: PatientDocumentPortalMeta;
  lang: string;
  compact?: boolean;
  className?: string;
}) {
  const presentation = documentPortalVisibilityPresentation(document, lang);
  const Icon =
    presentation.kind === "released"
      ? Globe
      : presentation.kind === "internal_only"
        ? Lock
        : EyeOff;
  const toneClass =
    presentation.tone === "success"
      ? "border-emerald-200 bg-emerald-50 text-emerald-700 dark:border-emerald-900/80 dark:bg-emerald-950/40 dark:text-emerald-300"
      : presentation.tone === "warning"
        ? "border-amber-200 bg-amber-50 text-amber-800 dark:border-amber-900/80 dark:bg-amber-950/40 dark:text-amber-300"
        : "border-border/80 bg-muted/60 text-muted-foreground";

  if (compact) {
    return (
      <span
        data-portal-visibility-badge={presentation.kind}
        title={`${presentation.label} — ${presentation.tooltip}`}
        aria-label={presentation.label}
        className={cn(
          "inline-flex size-6 shrink-0 items-center justify-center rounded-md border",
          toneClass,
          className,
        )}
      >
        <Icon aria-hidden="true" className="size-3.5" />
        <span className="sr-only">{presentation.label}</span>
      </span>
    );
  }

  return (
    <span
      data-portal-visibility-badge={presentation.kind}
      title={presentation.tooltip}
      className={cn(
        "inline-flex max-w-full items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium leading-4",
        toneClass,
        className,
      )}
    >
      <Icon aria-hidden="true" className="size-3 shrink-0" />
      <span className="truncate">{presentation.label}</span>
    </span>
  );
}
