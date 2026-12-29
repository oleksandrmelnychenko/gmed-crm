import { lazy, Suspense, useEffect, useMemo, useRef, useState, type DragEvent } from "react";
import { ArchiveRestore, Download, FileArchive, PackageOpen, FolderOpen, LoaderCircle, ScanLine, Trash2, Upload } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { toast } from "@/components/ui/toast";
import { ApiRequestError, downloadBlob } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";

import { setDicomRequestHeaders } from "./cornerstone-runtime";
import { filesFromDrop } from "./dicom-intake";
import type { DicomViewerSeries, DicomViewerText } from "./dicom-stack-viewer";
import { buildStudyArchive } from "./study-archive";
import { seriesOfStudy } from "./viewer-series";
import {
  compressImagingStudy,
  decompressImagingStudy,
  deleteImagingStudy,
  fetchImagingStudies,
  fetchImagingStudy,
  imagingInstanceUrl,
  imagingRequestHeaders,
  restoreImagingStudy,
  setImagingStudyPatientVisible,
  trashImagingStudy,
  uploadImagingFiles,
  type ImagingScope,
  type ImagingStudy,
  type ImagingUploadState,
} from "./imaging-api";

const LazyDicomStackViewer = lazy(async () => {
  const mod = await import("./dicom-stack-viewer");
  return { default: mod.DicomStackViewer };
});

export interface ImagingPanelText {
  title: string;
  empty: string;
  loadFailed: string;
  upload: string;
  uploadTitle: string;
  dropHere: string;
  pickFiles: string;
  pickFolder: string;
  reading: string;
  stored: string;
  duplicates: string;
  skipped: string;
  tooLarge: string;
  nothingFound: string;
  uploadFailed: string;
  storageFull: string;
  cancel: string;
  close: string;
  open: string;
  study: string;
  images: string;
  megabytes: string;
  uploadedByPatient: string;
  showToPatient: string;
  visibilityFailed: string;
  remove: string;
  removeTitle: string;
  removeConfirm: string;
  removing: string;
  removeFailed: string;
  trash: string;
  trashEmpty: string;
  toTrash: string;
  trashFailed: string;
  restore: string;
  restoreFailed: string;
  compress: string;
  compressing: string;
  compressFailed: string;
  compressedFrom: string;
  archived: string;
  decompress: string;
  decompressing: string;
  decompressFailed: string;
  birthDateTitle: string;
  birthDateOnDisc: string;
  birthDateContinue: string;
  seriesLabel: string;
  film: string;
  report: string;
  download: string;
  downloadFailed: string;
  viewer: DicomViewerText;
}

function megabytes(bytes: number, unit: string) {
  const value = bytes / (1024 * 1024);
  return `${(value >= 10 ? value.toFixed(0) : value.toFixed(1)).replace(".", ",")} ${unit}`;
}

function digitsOnly(value: string | null | undefined) {
  return (value ?? "").replace(/\D/g, "").slice(0, 8);
}

function errorText(error: unknown, text: ImagingPanelText, fallback: string) {
  if (error instanceof ApiRequestError) {
    if (error.code === "imaging_storage_full" || error.body?.error === "imaging_storage_full") {
      return text.storageFull;
    }
    if (error.message) return error.message;
  }
  return fallback;
}

type UploadPhase =
  | { step: "pick" }
  | { step: "running"; state: ImagingUploadState }
  | { step: "done"; state: ImagingUploadState }
  | { step: "failed"; message: string };

export function ImagingStudiesPanel({
  patientId,
  patientBirthDate,
  className,
  canManage = false,
  canUpload,
  text,
}: {
  /** Staff view of this patient; omit in the patient's own cabinet. */
  patientId?: string;
  patientBirthDate?: string | null;
  canManage?: boolean;
  className?: string;
  canUpload: boolean;
  text: ImagingPanelText;
}) {
  const scope = useMemo<ImagingScope>(
    () => (patientId ? { kind: "staff", patientId } : { kind: "portal" }),
    [patientId],
  );
  const [studies, setStudies] = useState<ImagingStudy[]>([]);
  const [trashed, setTrashed] = useState<ImagingStudy[]>([]);
  const [trashView, setTrashView] = useState(false);
  const [busyStudyId, setBusyStudyId] = useState<string | null>(null);
  const withTrash = Boolean(patientId) && canManage;
  const [loaded, setLoaded] = useState(false);
  const [loadFailed, setLoadFailed] = useState(false);
  const [reloadKey, setReloadKey] = useState(0);
  const [uploadPhase, setUploadPhase] = useState<UploadPhase | null>(null);
  const [dragOver, setDragOver] = useState(false);
  const [viewer, setViewer] = useState<{ id: string; title: string; series: DicomViewerSeries[] } | null>(null);
  const [download, setDownload] = useState<{ id: string; share: number } | null>(null);
  const downloadAbortRef = useRef<AbortController | null>(null);
  const [openingId, setOpeningId] = useState<string | null>(null);
  const [busyVisibilityId, setBusyVisibilityId] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<ImagingStudy | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [birthDateQuestion, setBirthDateQuestion] = useState<{
    date: string;
    answer: (accepted: boolean) => void;
  } | null>(null);
  const uploadAbortRef = useRef<AbortController | null>(null);
  const filesInputRef = useRef<HTMLInputElement | null>(null);
  const folderInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    Promise.all([
      fetchImagingStudies(scope, controller.signal),
      withTrash ? fetchImagingStudies(scope, controller.signal, true) : Promise.resolve([]),
    ])
      .then(([items, inTrash]) => {
        setStudies(items);
        setTrashed(inTrash);
        setLoadFailed(false);
        setLoaded(true);
      })
      .catch(() => {
        if (controller.signal.aborted) return;
        setLoadFailed(true);
        setLoaded(true);
      });
    return () => controller.abort();
  }, [scope, reloadKey, withTrash]);

  // Packing runs on the server: look again until it is done.
  const packing = studies.some((study) => study.compression_state === "running" || study.compression_state === "unpacking");
  useEffect(() => {
    if (!packing) return undefined;
    const timer = window.setTimeout(() => setReloadKey((value) => value + 1), 3000);
    return () => window.clearTimeout(timer);
  }, [packing, studies]);

  useEffect(() => () => {
    uploadAbortRef.current?.abort();
    downloadAbortRef.current?.abort();
  }, []);

  const studyTitle = (study: ImagingStudy) =>
    study.description?.trim() || study.modalities.join(" · ") || text.study;

  const startUpload = async (files: File[]) => {
    if (files.length === 0) return;
    const controller = new AbortController();
    uploadAbortRef.current = controller;
    setUploadPhase({ step: "running", state: { read: 0, skipped: 0, tooLarge: 0, stored: 0, duplicates: 0 } });
    const expectedBirthDate = digitsOnly(patientBirthDate);
    try {
      const state = await uploadImagingFiles(scope, files, {
        signal: controller.signal,
        onState: (next) => setUploadPhase({ step: "running", state: next }),
        confirmBirthDate: expectedBirthDate
          ? (dicomBirthDate) => {
              const found = digitsOnly(dicomBirthDate);
              if (found.length !== 8 || found === expectedBirthDate) return Promise.resolve(true);
              return new Promise<boolean>((resolve) => {
                setBirthDateQuestion({
                  date: `${found.slice(6, 8)}.${found.slice(4, 6)}.${found.slice(0, 4)}`,
                  answer: resolve,
                });
              });
            }
          : undefined,
      });
      setUploadPhase({ step: "done", state });
    } catch (error) {
      if (controller.signal.aborted || (error instanceof DOMException && error.name === "AbortError")) {
        setUploadPhase(null);
      } else {
        setUploadPhase({ step: "failed", message: errorText(error, text, text.uploadFailed) });
      }
    } finally {
      uploadAbortRef.current = null;
      setReloadKey((value) => value + 1);
    }
  };

  const closeUpload = () => {
    uploadAbortRef.current?.abort();
    setUploadPhase(null);
    setDragOver(false);
  };

  const onDrop = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragOver(false);
    void filesFromDrop(event.dataTransfer).then(startUpload);
  };

  const loadSeries = async (studyId: string) => {
    const detail = await fetchImagingStudy(scope, studyId);
    setDicomRequestHeaders(imagingRequestHeaders);
    return seriesOfStudy(detail, { series: text.seriesLabel, images: text.images, film: text.film, report: text.report }, imagingInstanceUrl);
  };

  const openStudy = async (study: ImagingStudy) => {
    setOpeningId(study.id);
    try {
      setViewer({ id: study.id, title: studyTitle(study), series: await loadSeries(study.id) });
    } catch (error) {
      toast.error(errorText(error, text, text.loadFailed));
    } finally {
      setOpeningId(null);
    }
  };

  const otherStudies = studies
    .filter((study) => study.id !== viewer?.id && study.instance_count > 0 && !study.archived)
    .map((study) => ({ id: study.id, label: `${formatAppDate(study.study_date ?? study.created_at)} · ${studyTitle(study)}` }));

  const downloadStudy = async (study: ImagingStudy) => {
    if (download) return;
    const controller = new AbortController();
    downloadAbortRef.current = controller;
    setDownload({ id: study.id, share: 0 });
    try {
      const { blob, filename } = await buildStudyArchive(scope, study.id, studyTitle(study), controller.signal, (share) => setDownload({ id: study.id, share }));
      downloadBlob(blob, filename);
    } catch (error) {
      if (!controller.signal.aborted) toast.error(errorText(error, text, text.downloadFailed));
    } finally {
      downloadAbortRef.current = null;
      setDownload(null);
    }
  };

  const toggleVisibility = async (study: ImagingStudy, visible: boolean) => {
    if (!patientId) return;
    setBusyVisibilityId(study.id);
    try {
      await setImagingStudyPatientVisible(patientId, study.id, visible);
      setStudies((items) =>
        items.map((item) => (item.id === study.id ? { ...item, patient_visible: visible } : item)),
      );
    } catch (error) {
      toast.error(errorText(error, text, text.visibilityFailed));
    } finally {
      setBusyVisibilityId(null);
    }
  };

  const moveToTrash = async (study: ImagingStudy, toTrash: boolean) => {
    if (!patientId || busyStudyId) return;
    setBusyStudyId(study.id);
    try {
      await (toTrash ? trashImagingStudy : restoreImagingStudy)(patientId, study.id);
      setReloadKey((value) => value + 1);
    } catch (error) {
      toast.error(errorText(error, text, toTrash ? text.trashFailed : text.restoreFailed));
    } finally {
      setBusyStudyId(null);
    }
  };

  const repack = async (study: ImagingStudy, pack: boolean) => {
    if (!patientId) return;
    try {
      await (pack ? compressImagingStudy : decompressImagingStudy)(patientId, study.id);
      setStudies((items) =>
        items.map((item) =>
          item.id === study.id ? { ...item, archived: true, compression_state: pack ? "running" : "unpacking" } : item,
        ),
      );
    } catch (error) {
      toast.error(errorText(error, text, pack ? text.compressFailed : text.decompressFailed));
    }
  };

  const confirmDelete = async () => {
    if (!patientId || !deleteTarget) return;
    setDeleting(true);
    try {
      await deleteImagingStudy(patientId, deleteTarget.id);
      setTrashed((items) => items.filter((item) => item.id !== deleteTarget.id));
      setDeleteTarget(null);
    } catch (error) {
      toast.error(errorText(error, text, text.removeFailed));
    } finally {
      setDeleting(false);
    }
  };

  const shown = trashView ? trashed : studies;
  const uploadState = uploadPhase && "state" in uploadPhase ? uploadPhase.state : null;
  // Read is not yet sent: the last batch is still on its way at the end of the files.
  const uploadPercent = Math.min(uploadPhase?.step === "done" ? 100 : 99, Math.round((uploadState?.read ?? 0) * 100));
  const nothingFound =
    uploadPhase?.step === "done" && uploadPhase.state.stored + uploadPhase.state.duplicates === 0;

  return (
    <section data-testid="imaging-studies" className={cn("overflow-hidden rounded-xl border border-border/70 bg-card", className)}>
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-3">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <h3 className="min-w-0 break-words text-sm font-semibold tracking-tight text-foreground">
            <SectionHeading icon={ScanLine}>{text.title}</SectionHeading>
          </h3>
          <Badge variant="outline" className="rounded-full bg-background text-[11px] tabular-nums">
            {studies.length}
          </Badge>
        </div>
        <div className="flex flex-wrap items-center gap-2">
        {withTrash ? (
          <Button
            type="button"
            size="sm"
            variant={trashView ? "default" : "outline"}
            aria-pressed={trashView}
            className="h-8 rounded-lg"
            data-testid="imaging-trash-toggle"
            onClick={() => setTrashView((value) => !value)}
          >
            <Trash2 aria-hidden="true" className="size-3.5" />
            {text.trash}
            <span className="tabular-nums">{trashed.length}</span>
          </Button>
        ) : null}
        {canUpload && !trashView ? (
          <Button
            type="button"
            size="sm"
            className="h-8 rounded-lg"
            data-testid="imaging-upload-open"
            onClick={() => setUploadPhase({ step: "pick" })}
          >
            <Upload aria-hidden="true" className="size-3.5" />
            {text.upload}
          </Button>
        ) : null}
        </div>
      </header>

      <div className="space-y-2 p-3">
        {loadFailed ? <p role="alert" className="text-xs text-destructive">{text.loadFailed}</p> : null}
        {loaded && !loadFailed && shown.length === 0 ? (
          <p className="px-1 py-4 text-center text-xs text-muted-foreground">{trashView ? text.trashEmpty : text.empty}</p>
        ) : null}
        {shown.map((study) => (
          <div
            key={study.id}
            data-testid="imaging-study"
            className="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border border-border/60 bg-background px-3 py-2"
          >
            <div className="min-w-0 flex-1 basis-72 space-y-1">
              <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                <span className="shrink-0 text-xs tabular-nums text-muted-foreground">
                  {formatAppDate(study.study_date ?? study.created_at)}
                </span>
                <span className="min-w-0 max-w-full break-words text-sm font-medium text-foreground">
                  {studyTitle(study)}
                </span>
                {study.modalities.map((modality) => (
                  <StatusChip key={modality} tone="neutral">{modality}</StatusChip>
                ))}
                {study.uploaded_by_patient ? (
                  <StatusChip tone="info">{text.uploadedByPatient}</StatusChip>
                ) : null}
                {study.archived ? <StatusChip tone="neutral">{text.archived}</StatusChip> : null}
              </div>
              <p className="min-w-0 break-words text-xs text-muted-foreground">
                {[
                  study.institution,
                  `${text.images}: ${study.instance_count}`,
                  study.stored_bytes != null && study.stored_bytes < study.total_bytes
                    ? `${megabytes(study.stored_bytes, text.megabytes)} (${text.compressedFrom} ${megabytes(study.total_bytes, text.megabytes)})`
                    : megabytes(study.total_bytes, text.megabytes),
                  study.uploaded_by_patient ? null : study.uploaded_by_name,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </p>
            </div>
            {trashView ? (
              <div className="flex shrink-0 flex-wrap items-center gap-2">
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="h-8 rounded-lg"
                  data-testid="imaging-restore"
                  disabled={busyStudyId !== null}
                  onClick={() => void moveToTrash(study, false)}
                >
                  <ArchiveRestore aria-hidden="true" className="size-3.5" />
                  {text.restore}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant="destructive"
                  className="h-8 rounded-lg"
                  data-testid="imaging-delete"
                  disabled={busyStudyId !== null}
                  onClick={() => setDeleteTarget(study)}
                >
                  {text.remove}
                </Button>
              </div>
            ) : (
            <div className="flex shrink-0 flex-wrap items-center gap-2">
              {patientId && !study.uploaded_by_patient ? (
                <label className="flex cursor-pointer items-center gap-1.5 text-xs text-foreground">
                  <input
                    type="checkbox"
                    data-testid="imaging-show-to-patient"
                    className="size-4 accent-primary"
                    checked={Boolean(study.patient_visible)}
                    disabled={!canManage || busyVisibilityId === study.id}
                    onChange={(event) => void toggleVisibility(study, event.target.checked)}
                  />
                  {text.showToPatient}
                </label>
              ) : null}
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="h-8 rounded-lg"
                data-testid="imaging-open"
                disabled={openingId !== null || study.instance_count === 0 || Boolean(study.archived)}
                onClick={() => void openStudy(study)}
              >
                {openingId === study.id ? (
                  <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
                ) : null}
                {text.open}
              </Button>
              <Button
                type="button"
                size="sm"
                variant="ghost"
                className="h-8 rounded-lg"
                aria-label={text.download}
                title={text.download}
                data-testid="imaging-download"
                disabled={download !== null || study.instance_count === 0 || Boolean(study.archived)}
                onClick={() => void downloadStudy(study)}
              >
                {download?.id === study.id ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : <Download aria-hidden="true" className="size-4" />}
                {download?.id === study.id ? <span className="font-mono text-xs tabular-nums">{Math.round(download.share * 100)} %</span> : null}
              </Button>
              {withTrash && study.instance_count > 0 && (study.compression_state ?? "running") === "running" ? (
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className="h-8 rounded-lg"
                  data-testid="imaging-compress"
                  disabled={study.compression_state === "running"}
                  onClick={() => void repack(study, true)}
                >
                  {study.compression_state === "running" ? (
                    <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
                  ) : (
                    <FileArchive aria-hidden="true" className="size-4" />
                  )}
                  {study.compression_state === "running" ? text.compressing : text.compress}
                </Button>
              ) : null}
              {withTrash && (study.compression_state === "done" || study.compression_state === "unpacking") ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="h-8 rounded-lg"
                  data-testid="imaging-decompress"
                  disabled={study.compression_state === "unpacking"}
                  onClick={() => void repack(study, false)}
                >
                  {study.compression_state === "unpacking" ? (
                    <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
                  ) : (
                    <PackageOpen aria-hidden="true" className="size-4" />
                  )}
                  {study.compression_state === "unpacking" ? text.decompressing : text.decompress}
                </Button>
              ) : null}
              {withTrash ? (
                <Button
                  type="button"
                  size="icon-sm"
                  variant="ghost"
                  aria-label={text.toTrash}
                  title={text.toTrash}
                  data-testid="imaging-trash"
                  disabled={busyStudyId !== null || study.compression_state === "running" || study.compression_state === "unpacking"}
                  onClick={() => void moveToTrash(study, true)}
                >
                  <Trash2 aria-hidden="true" className="size-4" />
                </Button>
              ) : null}
            </div>
            )}
          </div>
        ))}
      </div>

      {uploadPhase ? (
        <Dialog open dirty={uploadPhase.step === "running"} onOpenChange={(open) => (open ? undefined : closeUpload())}>
          <DialogContent className="sm:max-w-lg">
            <DialogHeader>
              <DialogTitle>{text.uploadTitle}</DialogTitle>
            </DialogHeader>
            {uploadPhase.step === "pick" ? (
              <div
                data-testid="imaging-drop-zone"
                onDragOver={(event) => {
                  event.preventDefault();
                  setDragOver(true);
                }}
                onDragLeave={() => setDragOver(false)}
                onDrop={onDrop}
                className={cn(
                  "flex flex-col items-center gap-3 rounded-lg border border-dashed border-border px-4 py-8 text-center",
                  dragOver && "border-primary bg-primary/5",
                )}
              >
                <p className="text-sm text-muted-foreground">{text.dropHere}</p>
                <div className="flex flex-wrap justify-center gap-2">
                  <Button type="button" size="sm" onClick={() => folderInputRef.current?.click()}>
                    <FolderOpen aria-hidden="true" className="size-3.5" />
                    {text.pickFolder}
                  </Button>
                  <Button type="button" size="sm" variant="outline" onClick={() => filesInputRef.current?.click()}>
                    {text.pickFiles}
                  </Button>
                </div>
                <input
                  ref={filesInputRef}
                  type="file"
                  multiple
                  hidden
                  data-testid="imaging-files-input"
                  onChange={(event) => void startUpload(Array.from(event.target.files ?? []))}
                />
                <input
                  ref={folderInputRef}
                  type="file"
                  multiple
                  hidden
                  {...{ webkitdirectory: "" }}
                  onChange={(event) => void startUpload(Array.from(event.target.files ?? []))}
                />
              </div>
            ) : null}
            {uploadPhase.step === "failed" ? (
              <p role="alert" className="text-sm text-destructive">{uploadPhase.message}</p>
            ) : null}
            {uploadState ? (
              <div className="space-y-3" data-testid="imaging-upload-progress" data-step={uploadPhase.step}>
                {uploadPhase.step === "running" ? (
                  <div className="space-y-1.5">
                    <p className="text-xs text-muted-foreground">{text.reading}</p>
                    <div
                      role="progressbar"
                      aria-valuemin={0}
                      aria-valuemax={100}
                      aria-valuenow={uploadPercent}
                      className="h-1.5 overflow-hidden rounded-full bg-muted"
                    >
                      <div
                        className="h-full rounded-full bg-primary transition-[width]"
                        style={{ width: `${uploadPercent}%` }}
                      />
                    </div>
                  </div>
                ) : null}
                {nothingFound ? (
                  <p role="alert" className="text-sm text-destructive">{text.nothingFound}</p>
                ) : null}
                <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
                  {(
                    [
                      [text.stored, uploadState.stored],
                      [text.duplicates, uploadState.duplicates],
                      [text.skipped, uploadState.skipped],
                      [text.tooLarge, uploadState.tooLarge],
                    ] as const
                  )
                    .filter(([, value], index) => index === 0 || value > 0)
                    .map(([label, value]) => (
                      <div key={label} className="contents">
                        <dt className="text-muted-foreground">{label}</dt>
                        <dd className="tabular-nums text-foreground">{value}</dd>
                      </div>
                    ))}
                </dl>
              </div>
            ) : null}
            <DialogFooter>
              <Button type="button" variant="outline" onClick={closeUpload}>
                {uploadPhase.step === "done" || uploadPhase.step === "failed" ? text.close : text.cancel}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}

      {viewer ? (
        <Dialog open dirty={false} onOpenChange={(open) => (open ? undefined : setViewer(null))}>
          <DialogContent className="flex h-[94dvh] w-[96vw] max-w-none flex-col gap-3 sm:max-w-none">
            <DialogHeader>
              <DialogTitle>{viewer.title}</DialogTitle>
            </DialogHeader>
            <Suspense
              fallback={
                <div className="flex flex-1 items-center justify-center">
                  <LoaderCircle aria-hidden="true" className="size-6 animate-spin text-muted-foreground" />
                </div>
              }
            >
              <LazyDicomStackViewer key={viewer.id} series={viewer.series} studies={otherStudies} loadStudy={loadSeries} text={text.viewer} className="min-h-0 flex-1" />
            </Suspense>
          </DialogContent>
        </Dialog>
      ) : null}

      {deleteTarget ? (
        <DirtyDismissConfirmDialog
          open
          title={text.removeTitle}
          message={`${formatAppDate(deleteTarget.study_date ?? deleteTarget.created_at)} · ${studyTitle(deleteTarget)}`}
          cancelLabel={text.cancel}
          confirmLabel={deleting ? text.removing : text.removeConfirm}
          confirmDisabled={deleting}
          destructive
          onCancel={() => {
            if (!deleting) setDeleteTarget(null);
          }}
          onConfirm={() => void confirmDelete()}
        />
      ) : null}

      {birthDateQuestion ? (
        <DirtyDismissConfirmDialog
          open
          title={text.birthDateTitle}
          message={`${text.birthDateOnDisc}: ${birthDateQuestion.date}`}
          cancelLabel={text.cancel}
          confirmLabel={text.birthDateContinue}
          onCancel={() => {
            birthDateQuestion.answer(false);
            setBirthDateQuestion(null);
          }}
          onConfirm={() => {
            birthDateQuestion.answer(true);
            setBirthDateQuestion(null);
          }}
        />
      ) : null}
    </section>
  );
}
