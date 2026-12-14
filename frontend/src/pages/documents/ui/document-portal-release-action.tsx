import { useEffect, useState } from "react";
import { CheckCircle2, EyeOff, LoaderCircle, Send } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { StatusChip } from "@/components/ui/status-chip";
import { toast } from "@/components/ui/toast";
import { apiFetch, clearApiCache } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { runWithErrorHandling } from "../model/async-runner";
import type { DocumentItem } from "../model/types";
import { releaseDocumentToPortal, revokeDocumentPortalRelease } from "../data/document-api";

type ReleaseState = Pick<
  DocumentItem,
  "patient_id" | "has_active_patient_portal_user" | "has_active_portal_release" | "status"
>;

export function DocumentPortalReleaseAction(props: {
  documentId: string;
  onReleased?: () => void;
  initialState?: ReleaseState | null;
  compact?: boolean;
}) {
  const { documentId, onReleased, initialState } = props;
  const compact = props.compact ?? false;
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [fetchedRecord, setFetchedRecord] = useState<{
    documentId: string;
    state: ReleaseState | null;
  } | null>(null);
  const [localOverride, setLocalOverride] = useState<{
    key: string;
    released: boolean;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmHide, setConfirmHide] = useState(false);

  const overrideKey = `${documentId}:${initialState === undefined ? "fetched" : String(initialState?.has_active_portal_release)}`;
  const releasedLocally =
    localOverride?.key === overrideKey ? localOverride.released : null;

  useEffect(() => {
    if (initialState !== undefined) {
      return;
    }
    const controller = new AbortController();
    const { signal } = controller;
    apiFetch<DocumentItem>(`/documents/${documentId}`, {
      forceFresh: true,
      signal,
    })
      .then((document) => {
        if (!signal.aborted) setFetchedRecord({ documentId, state: document });
      })
      .catch(() => {
        if (!signal.aborted) setFetchedRecord({ documentId, state: null });
      });
    return () => {
      controller.abort();
    };
  }, [documentId, initialState]);

  const fetchedState =
    fetchedRecord?.documentId === documentId ? fetchedRecord.state : null;
  const baseState = initialState !== undefined ? initialState : fetchedState;
  const state = baseState
    ? {
        ...baseState,
        has_active_portal_release:
          releasedLocally ?? baseState.has_active_portal_release,
      }
    : null;

  if (
    !state ||
    !state.patient_id ||
    state.status === "archived" ||
    state.status === "draft"
  ) {
    return null;
  }

  async function hide() {
    setBusy(true);
    await runWithErrorHandling(
      async () => {
        await revokeDocumentPortalRelease(documentId);
        clearApiCache("/documents");
        clearApiCache("/patients");
        setLocalOverride({ key: overrideKey, released: false });
        setConfirmHide(false);
        toast.success(
          tx(
            "Документ скрыт из кабинета клиента.",
            "Dokument aus dem Kundenportal entfernt.",
          ),
        );
        onReleased?.();
      },
      (error) => {
        toast.error(
          error instanceof Error && error.message
            ? error.message
            : tx(
                "Не удалось скрыть документ.",
                "Das Dokument konnte nicht entfernt werden.",
              ),
        );
      },
      () => {
        setBusy(false);
      },
    );
  }

  async function release() {
    setBusy(true);
    await runWithErrorHandling(
      async () => {
        await releaseDocumentToPortal(documentId);
        clearApiCache("/documents");
        clearApiCache("/patients");
        setLocalOverride({ key: overrideKey, released: true });
        toast.success(
          tx(
            "Документ передан в кабинет клиента.",
            "Dokument ins Kundenportal freigegeben.",
          ),
        );
        onReleased?.();
      },
      (error) => {
        toast.error(
          error instanceof Error && error.message
            ? error.message
            : tx(
                "Не удалось передать документ клиенту.",
                "Das Dokument konnte nicht freigegeben werden.",
              ),
        );
      },
      () => {
        setBusy(false);
      },
    );
  }

  if (state.has_active_portal_release) {
    const hideLabel = tx("Скрыть из кабинета", "Aus dem Kundenportal entfernen");
    const confirmDialog = confirmHide ? (
      <Dialog
        open
        onOpenChange={(open) => {
          if (!busy) setConfirmHide(open);
        }}
      >
        <DialogContent
          className="max-w-md"
          data-testid="document-hide-from-client-dialog"
        >
          <DialogHeader>
            <DialogTitle>
              {tx(
                "Скрыть документ из кабинета клиента?",
                "Dokument aus dem Kundenportal entfernen?",
              )}
            </DialogTitle>
          </DialogHeader>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={busy}
              onClick={() => setConfirmHide(false)}
            >
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="button"
              size="sm"
              disabled={busy}
              aria-busy={busy}
              data-testid="document-hide-from-client-confirm"
              onClick={() => void hide()}
            >
              {busy ? (
                <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
              ) : null}
              {hideLabel}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    ) : null;
    if (compact) {
      return (
        <>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            title={hideLabel}
            aria-label={hideLabel}
            disabled={busy}
            data-testid="document-hide-from-client-row"
            onClick={(event) => {
              event.stopPropagation();
              setConfirmHide(true);
            }}
          >
            <EyeOff aria-hidden="true" className="size-3.5" />
          </Button>
          {confirmDialog}
        </>
      );
    }
    return (
      <span className="inline-flex flex-wrap items-center gap-1.5">
        <StatusChip tone="success" data-testid="document-in-client-portal">
          <CheckCircle2 aria-hidden="true" />
          {tx("В кабинете клиента", "Im Kundenportal")}
        </StatusChip>
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="shrink-0 gap-1.5"
          disabled={busy}
          data-testid="document-hide-from-client"
          onClick={() => setConfirmHide(true)}
        >
          <EyeOff aria-hidden="true" className="size-3.5" />
          {hideLabel}
        </Button>
        {confirmDialog}
      </span>
    );
  }
  if (!state.has_active_patient_portal_user) {
    if (compact) return null;
    return (
      <StatusChip
        tone="neutral"
        title={tx(
          "У пациента нет активного доступа в кабинет.",
          "Der Patient hat keinen aktiven Portalzugang.",
        )}
      >
        {tx("Нет доступа в кабинет", "Kein Portalzugang")}
      </StatusChip>
    );
  }

  if (compact) {
    const label = tx("Передать клиенту", "An den Kunden übergeben");
    return (
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        title={label}
        aria-label={label}
        disabled={busy}
        aria-busy={busy}
        data-testid="document-release-to-client-row"
        onClick={(event) => {
          event.stopPropagation();
          void release();
        }}
      >
        {busy ? (
          <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
        ) : (
          <Send aria-hidden="true" className="size-3.5" />
        )}
      </Button>
    );
  }

  return (
    <Button
      type="button"
      size="sm"
      variant="outline"
      className="shrink-0 gap-1.5"
      disabled={busy}
      aria-busy={busy}
      data-testid="document-release-to-client"
      onClick={() => void release()}
    >
      {busy ? (
        <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" />
      ) : (
        <Send aria-hidden="true" className="size-3.5" />
      )}
      {tx("Передать клиенту", "An den Kunden übergeben")}
    </Button>
  );
}
