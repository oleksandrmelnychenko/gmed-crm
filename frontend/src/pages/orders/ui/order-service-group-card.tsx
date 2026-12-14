import { useState, type ReactNode } from "react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Banner } from "@/components/ui-shell";
import {
  formatEnumLabelFromKeys,
  formatUnknownValue,
  useLang,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";
import type {
  OrderServiceGroup,
  OrderServiceGroupLinePreview,
  ServiceGroupParticipant,
} from "@/lib/api/clinical";

export type OrderServiceGroupPanelProps = {
  group: Pick<
    OrderServiceGroup,
    "group_title" | "status" | "quantity" | "unit_price" | "currency" | "vat_rate"
  > & {
    participants: ServiceGroupParticipant[];
    generated_line_count?: number;
  };
  preview?: OrderServiceGroupLinePreview | null;
  generating?: boolean;
  error?: string;
  onGenerate?: (overrideDuplicates?: boolean) => void;
};

const SERVICE_GROUP_STATUS_LABEL_KEYS = {
  draft: "orders_service_group_status_draft",
  generated: "orders_service_group_status_generated",
  in_progress: "operations_status_in_progress",
  open: "orders_service_group_status_open",
  partially_generated: "orders_service_group_status_partially_generated",
  ready: "orders_service_group_status_ready",
} satisfies Partial<Record<string, TranslationKey>>;

const SERVICE_GROUP_LINE_ACTION_LABEL_KEYS: Partial<Record<string, TranslationKey>> = {
  skip_duplicate: "orders_service_group_line_action_duplicate",
  generate: "orders_service_group_line_action_generate",
  update: "orders_service_group_line_action_update",
};

function formatCountMessage(template: string, count: number) {
  return template.replace(/\{count\}/g, String(count));
}

function serviceGroupStatusLabel(status: string, translations: Translations) {
  return formatEnumLabelFromKeys(status, SERVICE_GROUP_STATUS_LABEL_KEYS, translations);
}

function lineActionLabel(
  action: string,
  index: number,
  translations: Translations,
) {
  if (!action) {
    return `${translations.orders_service_group_line_action_line_prefix} ${index + 1}`;
  }
  return SERVICE_GROUP_LINE_ACTION_LABEL_KEYS[action]
    ? formatEnumLabelFromKeys(action, SERVICE_GROUP_LINE_ACTION_LABEL_KEYS, translations)
    : formatUnknownValue(action, translations);
}

export function OrderServiceGroupPanel({
  group,
  preview,
  generating = false,
  error,
  onGenerate,
}: OrderServiceGroupPanelProps) {
  const { t } = useLang();
  const [overrideDuplicates, setOverrideDuplicates] = useState(false);
  const previewCount = group.participants.length;
  const generatedLineCount = group.generated_line_count ?? 0;
  const duplicateCount = preview?.skip_duplicate_count ?? generatedLineCount;
  const generateCount = preview?.generate_count ?? Math.max(0, previewCount - generatedLineCount);
  const previewLines = preview?.lines ?? [];

  return (
    <article className="rounded-xl border border-border/70 bg-card p-3">
      <div className="flex flex-col gap-2 lg:flex-row lg:items-start lg:justify-between">
        <div className="min-w-0">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <h3 className="min-w-0 max-w-full break-words text-sm font-semibold text-foreground">
              {group.group_title || t.orders_service_group_split_title}
            </h3>
          </div>
          <p className="mt-0.5 text-xs text-muted-foreground">
            {formatCountMessage(t.orders_service_group_summary, previewCount)}
          </p>
        </div>

        <div className="flex flex-wrap gap-1.5 lg:justify-end">
          <Badge variant="outline" className="rounded-full bg-background text-[11px]">
            {serviceGroupStatusLabel(group.status, t)}
          </Badge>
          {duplicateCount > 0 ? (
            <Badge
              variant="outline"
              className="rounded-full border-amber-200 bg-amber-50 text-[11px] text-amber-700"
            >
              {duplicateCount} {t.orders_service_group_duplicate_safe}
            </Badge>
          ) : null}
        </div>
      </div>

      <div className="mt-2.5 grid grid-cols-[repeat(auto-fit,minmax(min(100%,180px),1fr))] gap-x-6 gap-y-1">
        <PanelSummaryLine
          label={t.orders_service_group_quantity}
          value={`${group.quantity} x ${group.unit_price} ${group.currency}`}
        />
        <PanelSummaryLine
          label={t.orders_service_group_vat}
          value={`${group.vat_rate}%`}
        />
        <PanelSummaryLine
          label={t.orders_service_group_participants}
          value={previewCount}
        />
        <PanelSummaryLine
          label={t.orders_service_group_generated}
          value={generatedLineCount}
        />
        {preview ? (
          <>
            <PanelSummaryLine
              label={t.orders_service_group_preview_generate_metric}
              value={preview.generate_count}
            />
            <PanelSummaryLine
              label={t.orders_service_group_preview_update_metric}
              value={preview.update_count}
            />
            <PanelSummaryLine
              label={t.orders_service_group_preview_skip_duplicates_metric}
              value={preview.skip_duplicate_count}
            />
          </>
        ) : null}
      </div>

      {onGenerate ? (
        <div className="mt-4 flex flex-col gap-3 border-t border-border pt-3 2xl:flex-row 2xl:items-center 2xl:justify-between">
          <label className="flex items-center gap-2 text-xs text-muted-foreground">
            <input
              type="checkbox"
              checked={overrideDuplicates}
              onChange={(event) => setOverrideDuplicates(event.target.checked)}
            />
            {t.orders_service_group_regenerate_existing}
          </label>
          <Button
            type="button"
            size="sm"
            className="h-auto min-h-7 w-full whitespace-normal rounded-lg text-center 2xl:w-auto"
            disabled={
              generating ||
              previewCount === 0 ||
              (!overrideDuplicates && generateCount === 0)
            }
            onClick={() => onGenerate(overrideDuplicates)}
          >
            {generating
              ? t.orders_service_group_generating
              : overrideDuplicates
                ? t.orders_service_group_regenerate_lines
                : t.orders_service_group_generate_new_lines}
          </Button>
        </div>
      ) : null}

      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}

      <div className="mt-4 space-y-2.5">
        {previewLines.length > 0
          ? previewLines.map((line, index) => (
              <ServiceGroupLineRow
                key={line.participant_id}
                doctorName={line.doctor_name}
                providerName={line.provider_name}
                actionLabel={lineActionLabel(line.action, index, t)}
                detail={line.description}
                amount={`${line.quantity} x ${line.unit_price} ${line.currency} - ${t.orders_service_group_vat} ${line.vat_rate}%`}
                noticeLabel={
                  line.existing_leistung_id
                    ? t.orders_service_group_existing_line
                    : t.orders_service_group_preview_new_line_hint
                }
                noticeValue={line.existing_leistung_id ?? undefined}
                noticeTone={line.existing_leistung_id ? "amber" : "muted"}
              />
            ))
          : group.participants.map((participant, index) => (
              <ServiceGroupLineRow
                key={
                  participant.id ??
                  `${participant.provider_id}:${participant.doctor_id}:${participant.role_label ?? ""}`
                }
                doctorName={participant.doctor_name ?? participant.doctor_id}
                providerName={participant.provider_name ?? participant.provider_id}
                actionLabel={lineActionLabel(
                  participant.generated_leistung_id ? "skip_duplicate" : "generate",
                  index,
                  t,
                )}
                detail={participant.role_label || t.orders_service_group_preview_participant_line_hint}
                amount={`${group.quantity} x ${group.unit_price} ${group.currency} - ${t.orders_service_group_vat} ${group.vat_rate}%`}
                noticeLabel={
                  participant.generated_leistung_id
                    ? t.orders_service_group_generated_line
                    : t.orders_service_group_preview_participant_line_hint
                }
                noticeValue={participant.generated_leistung_id ?? undefined}
                noticeTone={participant.generated_leistung_id ? "emerald" : "muted"}
              />
            ))}
      </div>
    </article>
  );
}

function PanelSummaryLine({
  label,
  value,
}: {
  label: string;
  value: ReactNode;
}) {
  return (
    <div className="flex items-center gap-3 rounded-lg py-2">
      <span className="min-w-0 text-sm text-muted-foreground">{label}</span>
      <span className="h-px min-w-4 flex-1 bg-border/70" />
      <span className="min-w-0 max-w-[50%] break-words text-right text-sm font-semibold leading-tight text-foreground">
        {value}
      </span>
    </div>
  );
}

function ServiceGroupLineRow({
  doctorName,
  providerName,
  actionLabel,
  detail,
  amount,
  noticeLabel,
  noticeValue,
  noticeTone,
}: {
  doctorName: string;
  providerName: string;
  actionLabel: string;
  detail: ReactNode;
  amount: ReactNode;
  noticeLabel: ReactNode;
  noticeValue?: ReactNode;
  noticeTone: "amber" | "emerald" | "muted";
}) {
  const noticeClassName =
    noticeTone === "amber"
      ? "border-amber-200 bg-amber-50 text-amber-800"
      : noticeTone === "emerald"
        ? "border-emerald-200 bg-emerald-50 text-emerald-800"
        : "border-border bg-background text-muted-foreground";

  return (
    <article className="rounded-xl border border-border bg-background/70 p-3">
      <div className="flex flex-col gap-2 2xl:flex-row 2xl:items-start 2xl:justify-between">
        <div className="min-w-0">
          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
            <h4 className="min-w-0 max-w-full break-words text-sm font-semibold text-foreground">
              {doctorName}
            </h4>
            <span className="size-1 rounded-full bg-muted-foreground/35" />
            <p className="min-w-0 max-w-full break-words text-xs text-muted-foreground">
              {providerName}
            </p>
          </div>
        </div>
        <Badge variant="outline" className="w-fit shrink-0 rounded-full bg-card">
          {actionLabel}
        </Badge>
      </div>

      <div className="mt-2.5 rounded-lg border border-border/70 bg-card px-3 py-2">
        <p className="break-words text-xs leading-snug text-muted-foreground">
          {detail}
        </p>
      </div>

      <div className="mt-2.5 flex flex-wrap gap-2">
        <span className="inline-flex max-w-full items-center gap-2 rounded-full border border-border bg-card px-3 py-1 text-xs font-semibold text-foreground">
          <span className="text-muted-foreground">{amount}</span>
        </span>
        <span
          className={`inline-flex max-w-full items-center gap-2 rounded-full border px-3 py-1 text-xs font-medium ${noticeClassName}`}
        >
          <span className="min-w-0 truncate">{noticeLabel}</span>
          {noticeValue ? (
            <code className="min-w-0 max-w-[11rem] truncate font-mono text-[11px]">
              {noticeValue}
            </code>
          ) : null}
        </span>
      </div>
    </article>
  );
}
