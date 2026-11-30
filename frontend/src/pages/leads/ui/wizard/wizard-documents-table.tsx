import { useState, type ReactNode } from "react";
import {
  Calculator,
  Check,
  ChevronDown,
  CircleAlert,
  ClipboardList,
  Clock3,
  FileLock,
  FileText,
  Handshake,
  IdCard,
  Info,
  LoaderCircle,
  Receipt,
  ShieldCheck,
  Stethoscope,
  UserRoundPen,
  UserSearch,
  Wallet,
  type LucideIcon,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { HeadingMarker } from "@/components/ui/section-heading";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { cn } from "@/lib/utils";
import type { DocumentItem } from "@/pages/documents/model/types";

import type { Tx } from "../../model/lead-payer";
import { sortWizardDocumentsNewestFirst, wizardDocumentIsArchived } from "../lead-wizard-document-metadata";

export type DocumentPackRowState =
  | "signed"
  | "demo"
  | "current"
  | "outdated"
  | "missing"
  | "blocked"
  | "optional"
  | "inherited"
  | "waiting";

export type DocumentPackRow = {
  id: string;
  anchorId?: string;
  testId?: string;
  /** Optional extra `data-*` attributes applied to the row container (e.g. `data-available`, `data-requirement`). */
  dataAttrs?: Record<string, string | undefined>;
  title: string;
  /** The row's own icon; by default the one of its document type ({@link DOCUMENT_PACK_ROW_ICONS}). */
  icon?: LucideIcon;
  required: boolean;
  state: DocumentPackRowState;
  stateLabel: string;
  /** Short hint or blocking/outdated reason shown cleanly below the title. */
  note?: ReactNode;
  /** Latest active/archived documents belonging to this row. */
  documents: DocumentItem[];
  /** Primary/secondary action button(s) rendered on the right of the row. */
  action?: ReactNode;
  /** Extra content rendered inside the expanded row (e.g., WizardDocumentRows, errors, GwG actions). */
  details?: ReactNode;
  /** Expand by default when the row needs immediate attention (outdated, error, or extra inline controls). */
  defaultExpanded?: boolean;
};

/** One icon per document type of the set, by row id (owner 2026-11-30). */
const DOCUMENT_PACK_ROW_ICONS: Partial<Record<string, LucideIcon>> = {
  framework_contract: Handshake,
  single_order: ClipboardList,
  order_cost_estimate: Receipt,
  cost_estimate: Calculator,
  privacy_consents: ShieldCheck,
  confidentiality_release: Stethoscope,
  lead_self_disclosure: UserRoundPen,
  gwg_identification: IdCard,
  payer_documents: Wallet,
  enhanced_due_diligence: UserSearch,
  privacy_information: FileLock,
};

const STATE_TONE: Record<DocumentPackRowState, StatusChipTone> = {
  signed: "success",
  inherited: "success",
  current: "info",
  demo: "info",
  waiting: "info",
  outdated: "warning",
  missing: "warning",
  blocked: "warning",
  optional: "neutral",
};

function StateIcon({ state }: { state: DocumentPackRowState }) {
  if (state === "signed" || state === "inherited") return <Check aria-hidden="true" />;
  if (state === "outdated" || state === "blocked") return <CircleAlert aria-hidden="true" />;
  if (state === "waiting") return <Clock3 aria-hidden="true" />;
  if (state === "missing") return <FileText aria-hidden="true" />;
  return <Info aria-hidden="true" />;
}

/**
 * Unified Document Pack table for Step 4B (`order_docs` → `docs`).
 * Replaces 10+ scattered document walls with a single scannable checklist where:
 * - Each row clearly shows document name, requirement level, version/status, and action
 * - Existing versions & file actions expand smoothly in place (and rows needing action start open)
 * - "Проверить комплект" summarizes ready vs missing vs outdated without creating stray versions
 */
export function WizardDocumentsPackTable({
  rows,
  tx,
  headerAccessory,
}: {
  rows: readonly DocumentPackRow[];
  tx: Tx;
  headerAccessory?: ReactNode;
}) {
  const [summaryOpen, setSummaryOpen] = useState(false);

  const counts = rows.reduce(
    (acc, row) => {
      if (row.state === "signed" || row.state === "inherited" || row.state === "current" || row.state === "demo") {
        acc.ready += 1;
      } else if (row.state === "outdated") {
        acc.outdated += 1;
      } else if (row.required && (row.state === "missing" || row.state === "blocked")) {
        acc.missing += 1;
      } else if (row.state === "waiting") {
        acc.waiting += 1;
      }
      return acc;
    },
    { ready: 0, outdated: 0, missing: 0, waiting: 0 },
  );

  return (
    <section
      className="min-w-0 rounded-xl border border-border/60 bg-card p-3.5 space-y-3"
      data-testid="lead-wizard-documents-pack"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2 min-w-0">
          <span aria-hidden="true" className="size-2 shrink-0 rounded-full bg-orange-500" />
          <h3 className="text-sm font-semibold text-foreground">
            {tx("Комплект документов", "Dokumentenpaket")}
          </h3>
          <StatusChip tone={counts.missing === 0 && counts.outdated === 0 ? "success" : "neutral"}>
            {counts.ready}/{rows.filter((r) => r.required || r.documents.length > 0).length}
          </StatusChip>
          {counts.outdated > 0 ? (
            <StatusChip tone="warning">
              <CircleAlert aria-hidden="true" />
              {tx(`Устарело: ${counts.outdated}`, `Veraltet: ${counts.outdated}`)}
            </StatusChip>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {headerAccessory}
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-8 rounded-lg text-xs"
            data-testid="lead-wizard-pack-check"
            onClick={() => setSummaryOpen((open) => !open)}
          >
            <FileText aria-hidden="true" className="size-3.5" />
            {tx("Проверить комплект", "Paket prüfen")}
          </Button>
        </div>
      </div>

      {summaryOpen ? (
        <div
          role="status"
          data-testid="lead-wizard-pack-summary"
          className="flex flex-wrap items-center gap-2 rounded-lg border border-border/60 bg-muted/35 px-3 py-2 text-xs"
        >
          <StatusChip tone="success">{tx(`Актуально: ${counts.ready}`, `Aktuell: ${counts.ready}`)}</StatusChip>
          {counts.missing > 0 ? (
            <StatusChip tone="warning">{tx(`Нужно создать: ${counts.missing}`, `Zu erstellen: ${counts.missing}`)}</StatusChip>
          ) : null}
          {counts.outdated > 0 ? (
            <StatusChip tone="warning">{tx(`Нужно обновить: ${counts.outdated}`, `Zu aktualisieren: ${counts.outdated}`)}</StatusChip>
          ) : null}
          {counts.waiting > 0 ? (
            <StatusChip tone="info">{tx(`Ожидаем данные: ${counts.waiting}`, `Warten auf Angaben: ${counts.waiting}`)}</StatusChip>
          ) : null}
          {counts.missing === 0 && counts.outdated === 0 && counts.waiting === 0 ? (
            <span className="text-emerald-700 dark:text-emerald-300 font-medium">
              {tx("Все обязательные документы комплекта готовы.", "Alle Pflichtdokumente des Pakets sind bereit.")}
            </span>
          ) : null}
        </div>
      ) : null}

      <div className="divide-y divide-border/60 rounded-xl border border-border/60">
        {rows.map((row) => (
          <DocumentPackItem key={row.id} row={row} tx={tx} />
        ))}
      </div>
    </section>
  );
}

function latestPackDocument(documents: DocumentItem[]) {
  return sortWizardDocumentsNewestFirst(documents).find((d) => !wizardDocumentIsArchived(d))
    ?? sortWizardDocumentsNewestFirst(documents)[0]
    ?? null;
}

/** Whether a row is open, and the newest document it was decided for. */
export type DocumentPackRowExpansion = { expanded: boolean; latestId: string | null };

/**
 * A row opens by itself when it needs attention or holds documents; a click
 * decides until a new document arrives, which opens the row with its file and
 * actions (release QA 2026-11-30: a just-created document showed only the
 * «Создан» chip until a reload).
 */
export function documentPackRowExpansion(
  previous: DocumentPackRowExpansion | null,
  row: Pick<DocumentPackRow, "defaultExpanded" | "state" | "documents">,
): DocumentPackRowExpansion {
  const latestId = latestPackDocument(row.documents)?.id ?? null;
  if (!previous) {
    return { expanded: row.defaultExpanded ?? (row.state === "outdated" || row.documents.length > 0), latestId };
  }
  if (previous.latestId === latestId) return previous;
  return { expanded: latestId ? true : previous.expanded, latestId };
}

function DocumentPackItem({ row, tx }: { row: DocumentPackRow; tx: Tx }) {
  const latest = latestPackDocument(row.documents);
  const hasDetails = Boolean(row.details) || row.documents.length > 0;
  const [expansion, setExpansion] = useState(() => documentPackRowExpansion(null, row));
  const nextExpansion = documentPackRowExpansion(expansion, row);
  if (nextExpansion !== expansion) setExpansion(nextExpansion);
  const expanded = nextExpansion.expanded;
  const setExpanded = (update: (value: boolean) => boolean) =>
    setExpansion((current) => ({ ...current, expanded: update(current.expanded) }));
  const RowIcon = row.icon ?? DOCUMENT_PACK_ROW_ICONS[row.id] ?? FileText;

  return (
    <div
      id={row.anchorId}
      tabIndex={row.anchorId ? -1 : undefined}
      data-testid={row.testId}
      {...row.dataAttrs}
      className="px-3 py-2.5 focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <div className="flex flex-wrap items-start justify-between gap-x-3 gap-y-2">
        {/* The sub-lines (chips, note) start under the title text: the chevron
            (3.5) + icon (4) + two gaps (1.5) hang into the left padding. */}
        <div className="min-w-0 flex-1 space-y-1 pl-[2.625rem]">
          <div className="flex flex-wrap items-center gap-2">
            {hasDetails ? (
              <h4 className="m-0 -ml-[2.625rem] min-w-0">
                <button
                  type="button"
                  className="inline-flex min-w-0 items-center gap-1.5 text-left text-sm font-medium text-foreground hover:text-[var(--brand)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  aria-expanded={expanded}
                  onClick={() => setExpanded((value) => !value)}
                >
                  <ChevronDown
                    aria-hidden="true"
                    className={cn("size-3.5 shrink-0 text-muted-foreground transition-transform", expanded && "rotate-180")}
                  />
                  <RowIcon aria-hidden="true" className="size-4 shrink-0" />
                  <span className="min-w-0 break-words">{row.title}</span>
                  <HeadingMarker />
                </button>
              </h4>
            ) : (
              <h4 className="m-0 -ml-[2.625rem] inline-flex min-w-0 items-center gap-1.5 text-sm font-medium text-foreground">
                <span aria-hidden="true" className="size-3.5 shrink-0" />
                <RowIcon aria-hidden="true" className="size-4 shrink-0" />
                <span className="min-w-0 break-words">{row.title}</span>
                <HeadingMarker />
              </h4>
            )}
            <StatusChip tone={STATE_TONE[row.state]}>
              <StateIcon state={row.state} />
              {row.stateLabel}
            </StatusChip>
            {!row.required && row.state !== "optional" ? (
              <StatusChip tone="neutral">{tx("Необязательно", "Optional")}</StatusChip>
            ) : null}
            {latest && row.documents.length > 1 ? (
              <span className="font-mono text-[11px] text-muted-foreground">
                {tx(`Версий: ${row.documents.length}`, `Versionen: ${row.documents.length}`)}
              </span>
            ) : null}
          </div>
          {row.note ? (
            <div className="text-xs leading-5 text-muted-foreground">{row.note}</div>
          ) : null}
        </div>
        {row.action ? (
          <div className="flex shrink-0 flex-wrap items-center gap-1.5">{row.action}</div>
        ) : null}
      </div>

      {hasDetails && expanded ? (
        <div className="mt-2.5 space-y-2 border-t border-border/40 pt-2.5">
          {row.details}
        </div>
      ) : null}
    </div>
  );
}

/** Small action button helper for document pack rows with calm secondary styling by default. */
export function DocumentPackActionButton({
  busy,
  disabled,
  primary = false,
  title,
  ariaDescribedBy,
  label,
  onClick,
}: {
  busy: boolean;
  disabled: boolean;
  primary?: boolean;
  title?: string;
  ariaDescribedBy?: string;
  label: string;
  onClick: () => void;
}) {
  return (
    <Button
      type="button"
      variant={primary ? "default" : "outline"}
      size="sm"
      className="h-8 rounded-lg text-xs"
      disabled={disabled}
      title={title}
      aria-describedby={ariaDescribedBy}
      onClick={onClick}
    >
      {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <FileText aria-hidden="true" className="size-3.5" />}
      {label}
    </Button>
  );
}
