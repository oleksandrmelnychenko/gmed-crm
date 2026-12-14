import { memo, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Download, Eye, LoaderCircle, RefreshCw } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { StatusChip } from "@/components/ui/status-chip";
import { formatAppDate } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import {
  createDocumentPreviewObjectUrl,
  downloadDocumentFile,
  revokeDocumentPreviewObjectUrl,
  type DocumentPreviewObjectUrl,
} from "@/pages/documents/data/document-api";
import { DocumentPreviewSurface } from "@/pages/documents/ui/document-preview-surface";

import { runWithErrorHandling } from "../model/async-runner";
import { fetchLeadPayerLink, type StaffPayerQuestionnaire } from "../data/lead-payer-link-api";
import { fetchLeadPortalIntake, type LeadPortalIntake, type LeadRepresentative } from "../data/lead-portal-intake-api";
import type { RepresentativeUploadKind } from "../data/lead-risk-api";
import {
  identityDocumentCount,
  identityDocumentGroups,
  identityDocumentOriginLabel,
  type IdentityDocumentFile,
  type IdentityDocumentGroup,
} from "../model/lead-identity-documents";
import type { Tx } from "../model/lead-payer";
import { leadErrorMessage } from "../model/leads-model";
import { LeadIdentityDocumentData } from "./lead-identity-document-data";

type LoadState =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "ready"; intake: LeadPortalIntake | null; payer: StaffPayerQuestionnaire | null };

const FileRow = memo(function FileRow({
  file,
  tx,
  busy,
  onOpen,
  onDownload,
}: {
  file: IdentityDocumentFile;
  tx: Tx;
  busy: string | null;
  onOpen: (file: IdentityDocumentFile) => void;
  onDownload: (file: IdentityDocumentFile) => void;
}) {
  const opening = busy === `open-${file.id}`;
  const downloading = busy === `download-${file.id}`;
  return (
    <li
      className="flex flex-wrap items-center gap-x-3 gap-y-1.5 rounded-xl border border-border/70 bg-muted/20 px-3 py-2 text-sm [content-visibility:auto] [contain-intrinsic-size:auto_56px]"
      data-testid={`lead-identity-file-${file.id}`}
    >
      <div className="min-w-0 flex-1">
        <div className="font-medium text-foreground [overflow-wrap:anywhere]">{file.file_name || "—"}</div>
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
          {file.uploaded_at ? <span>{formatAppDate(file.uploaded_at)}</span> : null}
          <span>{identityDocumentOriginLabel(file.origin, tx)}</span>
          {file.reviewed ? <StatusChip tone="success">{tx("Проверен", "Geprüft")}</StatusChip> : null}
        </div>
      </div>
      <div className="flex shrink-0 items-center gap-1.5">
        <Button type="button" size="sm" variant="outline" disabled={Boolean(busy)} onClick={() => onOpen(file)} data-testid={`lead-identity-file-${file.id}-open`}>
          {opening ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Eye aria-hidden="true" className="size-3.5" />}
          {tx("Открыть", "Öffnen")}
        </Button>
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          title={tx("Скачать", "Herunterladen")}
          aria-label={`${tx("Скачать", "Herunterladen")} ${file.file_name}`}
          disabled={Boolean(busy)}
          onClick={() => onDownload(file)}
        >
          {downloading ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : <Download aria-hidden="true" className="size-3.5" />}
        </Button>
      </div>
    </li>
  );
});

export function LeadIdentityDocumentsBlock({
  leadId,
  showDataForm,
  tx,
  lang,
  title,
}: {
  leadId: string;
  showDataForm: boolean;
  tx: Tx;
  lang: string;
  title: (count: number) => ReactNode;
}) {
  const [state, setState] = useState<LoadState>({ kind: "loading" });
  const [busy, setBusy] = useState<string | null>(null);
  const [actionError, setActionError] = useState("");
  const [preview, setPreview] = useState<(DocumentPreviewObjectUrl & { id: string; title: string }) | null>(null);
  const previewUrlRef = useRef<string | null>(null);
  const closePreview = useCallback(() => {
    if (previewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(previewUrlRef.current);
      previewUrlRef.current = null;
    }
    setPreview(null);
  }, []);
  useEffect(() => closePreview, [closePreview]);

  const load = useCallback(async () => {
    setState({ kind: "loading" });
    await runWithErrorHandling(
      async () => {
        const [intake, payerLink] = await Promise.all([
          fetchLeadPortalIntake(leadId),
          fetchLeadPayerLink(leadId).catch(() => null),
        ]);
        setState({ kind: "ready", intake, payer: payerLink?.questionnaire ?? null });
      },
      (error) => {
        setState({ kind: "error", message: leadErrorMessage(error, tx, tx("Не удалось загрузить документы", "Dokumente konnten nicht geladen werden")) });
      },
    );
  }, [leadId, tx]);

  useEffect(() => {
    let active = true;
    void Promise.all([
      fetchLeadPortalIntake(leadId),
      fetchLeadPayerLink(leadId).catch(() => null),
    ])
      .then(([intake, payerLink]) => {
        if (active) setState({ kind: "ready", intake, payer: payerLink?.questionnaire ?? null });
      })
      .catch((error: unknown) => {
        if (active) {
          setState({ kind: "error", message: leadErrorMessage(error, tx, tx("Не удалось загрузить документы", "Dokumente konnten nicht geladen werden")) });
        }
      });
    return () => {
      active = false;
    };
  }, [leadId, tx]);

  const groups = useMemo(
    () => (state.kind === "ready" ? identityDocumentGroups(state.intake, state.payer, tx) : []),
    [state, tx],
  );
  const count = identityDocumentCount(groups);

  const open = async (file: IdentityDocumentFile) => {
    setBusy(`open-${file.id}`);
    setActionError("");
    await runWithErrorHandling(
      async () => {
        const next = await createDocumentPreviewObjectUrl(file.id);
        closePreview();
        previewUrlRef.current = next.url;
        setPreview({ ...next, id: file.id, title: file.file_name || "—" });
      },
      (error) => {
        setActionError(leadErrorMessage(error, tx, tx("Не удалось открыть файл", "Datei konnte nicht geöffnet werden")));
      },
      () => {
        setBusy(null);
      },
    );
  };
  const download = async (file: IdentityDocumentFile) => {
    setBusy(`download-${file.id}`);
    setActionError("");
    await runWithErrorHandling(
      async () => {
        await downloadDocumentFile(file.id, file.file_name || "document");
      },
      (error) => {
        setActionError(leadErrorMessage(error, tx, tx("Не удалось скачать файл", "Datei konnte nicht heruntergeladen werden")));
      },
      () => {
        setBusy(null);
      },
    );
  };

  const rows = (files: readonly IdentityDocumentFile[]) => (
    <ul className="space-y-1.5">
      {files.map((file) => (
        <FileRow key={file.id} file={file} tx={tx} busy={busy} onOpen={(item) => void open(item)} onDownload={(item) => void download(item)} />
      ))}
    </ul>
  );
  const noFile = <p className="text-xs text-muted-foreground">{tx("Копия документа не загружена", "Keine Ausweiskopie hochgeladen")}</p>;
  const groupBlock = (group: IdentityDocumentGroup) => (
    <div key={group.key} className="space-y-1.5" data-testid={`lead-identity-group-${group.key}`}>
      <div className="flex flex-wrap items-baseline gap-x-2">
        <span className="text-xs font-semibold text-foreground">{group.title}</span>
        {group.subtitle ? <span className="text-xs text-muted-foreground">{group.subtitle}</span> : null}
      </div>
      {group.files.length > 0 ? rows(group.files) : noFile}
      {group.authority.length > 0 ? (
        <>
          <span className="block text-xs text-muted-foreground">{tx("Подтверждение полномочий", "Vertretungsnachweis")}</span>
          {rows(group.authority)}
        </>
      ) : null}
    </div>
  );
  const patientGroup = groups.find((group) => group.kind === "patient");
  const representativeFiles = (person: LeadRepresentative, kind: RepresentativeUploadKind) => {
    const group = groups.find((item) => item.key === `representative-${person.id}`);
    const files = kind === "authority" ? group?.authority : group?.files;
    return files && files.length > 0 ? rows(files) : null;
  };

  return (
    <>
      {title(count)}
      <div className="mt-4 space-y-4" data-testid="lead-identity-documents">
        {state.kind === "loading" ? (
          <p className="flex items-center gap-2 text-xs text-muted-foreground" role="status">
            <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
            {tx("Загрузка документов…", "Dokumente werden geladen…")}
          </p>
        ) : state.kind === "error" ? (
          <div className="flex flex-wrap items-center gap-2 text-xs text-destructive" role="alert">
            <span className="min-w-0 flex-1">{state.message}</span>
            <Button type="button" size="xs" variant="outline" onClick={() => void load()}>
              <RefreshCw aria-hidden="true" className="size-3.5" />
              {tx("Повторить", "Erneut versuchen")}
            </Button>
          </div>
        ) : showDataForm && state.intake && !state.intake.identification_hidden ? (
          <>
            <LeadIdentityDocumentData
              leadId={leadId}
              intake={state.intake}
              tx={tx}
              lang={lang}
              patientScans={patientGroup && patientGroup.files.length > 0 ? rows(patientGroup.files) : noFile}
              patientScanIds={patientGroup?.files.map((file) => file.id) ?? []}
              patientScanFiles={patientGroup?.files.map((file) => ({ id: file.id, name: file.file_name })) ?? []}
              representativeFiles={representativeFiles}
              onSaved={() => void load()}
              patientNoScanText={tx(
                "Скан не загружен: его загружает клиент в кабинете или менеджер пациентов",
                "Kein Scan: Er wird vom Kunden im Portal oder vom Patientenmanagement hochgeladen",
              )}
            />
            {groups.filter((group) => group.kind === "payer").map(groupBlock)}
          </>
        ) : (
          groups.map(groupBlock)
        )}
        {actionError ? (
          <p role="alert" className={cn("text-xs font-medium text-destructive")}>{actionError}</p>
        ) : null}
      </div>
      {preview ? (
        <Dialog open onOpenChange={(nextOpen) => !nextOpen && closePreview()}>
          <DialogContent
            className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-auto max-w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] flex-col overflow-hidden rounded-xl p-0 duration-0 data-closed:animate-none data-open:animate-none sm:h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:w-[min(94vw,1200px)] sm:max-w-[1200px]"
            data-testid="lead-identity-preview"
          >
            <DialogHeader className="shrink-0 border-b border-border/70 px-4 py-3 pr-14 sm:px-5">
              <DialogTitle className="truncate text-base">{preview.title}</DialogTitle>
              <DialogDescription className="sr-only">{tx("Просмотр документа", "Dokumentvorschau")}</DialogDescription>
            </DialogHeader>
            <div className="min-h-0 flex-1 overflow-auto overscroll-contain bg-muted p-3">
              <DocumentPreviewSurface preview={preview} title={preview.title} className="h-full min-h-[260px] w-full" />
            </div>
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
}
