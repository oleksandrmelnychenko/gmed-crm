import { useState } from "react";
import { CalendarClock, CalendarPlus, CalendarX2, LoaderCircle, Upload } from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { addDaysToDateKey, appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { StatusChip } from "@/components/ui/status-chip";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  DEFAULT_QUOTE_VALIDITY_DAYS,
  validityRenewalKind,
  validUntilText,
  validityStatusText,
  type DocumentValidity,
  type DocumentValidityFilter,
} from "../model/document-validity";
import { RenewOutdatedDocumentButton } from "./outdated-document-renewal";

export function DocumentValidityChip(props: {
  document: DocumentValidity;
  compact?: boolean;
  className?: string;
}) {
  const { document, className } = props;
  const compact = props.compact ?? false;
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const status = validityStatusText(document, tx);
  const until = validUntilText(document, tx);
  if (!status || !until) return null;
  const tone = document.validity_status === "expired"
    ? "error"
    : document.validity_status === "expiring" ? "warning" : "neutral";
  const Icon = document.validity_status === "expired" ? CalendarX2 : CalendarClock;
  const date = formatAppDate(document.valid_until ?? "");
  const label = document.validity_status === "valid"
    ? compact ? tx(`до ${date}`, `bis ${date}`) : until
    : compact ? status : `${status} · ${until}`;
  return (
    <StatusChip
      tone={tone}
      className={cn(compact && "text-[11px] leading-4", className)}
      title={`${status} · ${until}`}
      data-testid="document-validity-chip"
      data-validity={document.validity_status ?? undefined}
    >
      <Icon aria-hidden="true" />
      <span className="truncate">{label}</span>
    </StatusChip>
  );
}

function ExtendValidityButton({
  documentId,
  busyId,
  onExtend,
  iconOnly,
  title,
}: {
  documentId: string;
  busyId: string | null;
  onExtend: (documentId: string, validUntil: string) => Promise<boolean> | void;
  iconOnly: boolean;
  title?: string;
}) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [open, setOpen] = useState(false);
  const [date, setDate] = useState("");
  const today = appDateKey();
  const busy = busyId === documentId;
  const label = tx("Продлить срок до …", "Gültigkeit verlängern bis …");
  const valid = Boolean(date) && date >= today;
  return (
    <span className="contents" onClick={(event) => event.stopPropagation()} onKeyDown={(event) => event.stopPropagation()}>
      <Button
        type="button"
        variant={iconOnly ? "ghost" : "outline"}
        size={iconOnly ? "icon-sm" : "sm"}
        className={iconOnly ? "text-amber-700 dark:text-amber-400" : "shrink-0 gap-1.5"}
        title={label}
        aria-label={title ? `${label}: ${title}` : label}
        aria-busy={busy}
        disabled={busyId !== null}
        data-testid={`extend-document-validity-${documentId}`}
        onClick={(event) => {
          event.stopPropagation();
          setDate(addDaysToDateKey(today, DEFAULT_QUOTE_VALIDITY_DAYS));
          setOpen(true);
        }}
        onKeyDown={(event) => event.stopPropagation()}
      >
        {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <CalendarPlus aria-hidden="true" className="size-3.5" />}
        {iconOnly ? null : label}
      </Button>
      {open ? (
        <Dialog open onOpenChange={setOpen}>
          <AdminDialogScaffold
            icon={CalendarPlus}
            title={tx("Продлить срок", "Gültigkeit verlängern")}
            description={title}
            maxWidthClassName="sm:max-w-md"
            onSubmit={(event) => {
              event.preventDefault();
              if (!valid || busy) return;
              void Promise.resolve(onExtend(documentId, date)).then((done) => {
                if (done !== false) setOpen(false);
              });
            }}
            footer={(
              <div className="flex justify-end gap-2 px-4 py-3">
                <Button type="button" variant="outline" size="sm" onClick={() => setOpen(false)}>
                  {tx("Отмена", "Abbrechen")}
                </Button>
                <Button type="submit" size="sm" disabled={!valid || busyId !== null} data-testid="extend-document-validity-submit">
                  {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
                  {tx("Продлить", "Verlängern")}
                </Button>
              </div>
            )}
          >
            <label className="grid gap-1.5 text-sm">
              <span className="font-medium">{tx("Действует до", "Gültig bis")}</span>
              <Input
                type="date"
                value={date}
                min={today}
                required
                data-testid="extend-document-validity-date"
                onChange={(event) => setDate(event.target.value)}
              />
            </label>
          </AdminDialogScaffold>
        </Dialog>
      ) : null}
    </span>
  );
}

export function DocumentValidityAction(props: {
  document: DocumentValidity & { id: string; generated_template_id?: string | null; order_id?: string | null };
  busyId: string | null;
  onRenew?: (documentId: string) => void;
  onExtend?: (documentId: string, validUntil: string) => Promise<boolean> | void;
  onUploadNew?: () => void;
  iconOnly?: boolean;
  title?: string;
}) {
  const { document, busyId, onRenew, onExtend, onUploadNew, title } = props;
  const iconOnly = props.iconOnly ?? false;
  const { lang } = useLang();
  const kind = validityRenewalKind(document);
  if (!kind) return null;
  if (kind === "extend_quote") {
    if (!onExtend) return null;
    return (
      <ExtendValidityButton
        documentId={document.id}
        busyId={busyId}
        onExtend={onExtend}
        iconOnly={iconOnly}
        title={title}
      />
    );
  }
  if (kind === "new_version") {
    if (!onRenew) return null;
    return (
      <RenewOutdatedDocumentButton
        documentId={document.id}
        busyId={busyId}
        onRenew={onRenew}
        iconOnly={iconOnly}
        title={title}
      />
    );
  }
  if (!onUploadNew) return null;
  const label = lang === "de" ? "Neues hochladen" : "Загрузить новый";
  return (
    <Button
      type="button"
      variant={iconOnly ? "ghost" : "outline"}
      size={iconOnly ? "icon-sm" : "sm"}
      className={iconOnly ? "text-amber-700 dark:text-amber-400" : "shrink-0 gap-1.5"}
      title={label}
      aria-label={title ? `${label}: ${title}` : label}
      data-testid={`upload-new-document-${document.id}`}
      onClick={(event) => { event.stopPropagation(); onUploadNew(); }}
      onKeyDown={(event) => event.stopPropagation()}
    >
      <Upload aria-hidden="true" className="size-3.5" />
      {iconOnly ? null : label}
    </Button>
  );
}

export function validityFilterOptions(lang: string): Array<{ value: DocumentValidityFilter; label: string }> {
  const de = lang === "de";
  return [
    { value: "", label: de ? "Alle Gültigkeiten" : "Любой срок действия" },
    { value: "attention", label: de ? "Abgelaufen oder läuft ab" : "Просроченные и истекающие" },
    { value: "expired", label: de ? "Abgelaufen" : "Просроченные" },
    { value: "expiring", label: de ? "Läuft in 30 Tagen ab" : "Истекают в течение 30 дн." },
  ];
}
