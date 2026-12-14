import { CalendarClock, ContactRound, LoaderCircle, Share2, Undo2 } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { uiText, type Lang } from "@/lib/i18n";
import { pluralWord } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";
import {
  ACTIVE_PORTAL_RELEASE_WORDS,
  formatRoleLabel,
  formatShareChannelLabel,
  useDocumentPageLanguageHelpers,
  type DocumentsPageText,
  type DocumentsPageTranslations,
} from "../../../model/document-page-helpers";
import type { DocumentItem, DocumentShare } from "../../../model/types";
import {
  Banner,
  DocumentShareStateBadge,
  SectionCard,
} from "../../shared/document-page-primitives";

export type DocumentSharingSectionsProps = {
  detail: DocumentItem;
  shares: DocumentShare[];
  shareError: string;
  activePortalShares: DocumentShare[];
  confirmedPortalShares: number;
  hasActivePatientPortalUser: boolean;
  selectedDocumentReleasable: boolean;
  selectedDocumentIsDraft: boolean;
  canReleaseSelectedDocumentToPortal: boolean;
  portalBlockedByMissingActiveUser: boolean;
  portalBusy: boolean;
  canManage: boolean;
  userId: string | undefined;
  onReleaseToPortal: () => void;
  onRevokePortalRelease: () => void;
  onOpenShareCreate: () => void;
  onConfirmShare: (shareId: string) => void;
  onRevokeShare: (shareId: string) => void;
  lang: Lang;
  t: DocumentsPageTranslations;
  text: DocumentsPageText;
};

export function DocumentSharingSections({
  detail,
  shares,
  shareError,
  activePortalShares,
  confirmedPortalShares,
  hasActivePatientPortalUser,
  selectedDocumentReleasable,
  selectedDocumentIsDraft,
  canReleaseSelectedDocumentToPortal,
  portalBlockedByMissingActiveUser,
  portalBusy,
  canManage,
  userId,
  onReleaseToPortal,
  onRevokePortalRelease,
  onOpenShareCreate,
  onConfirmShare,
  onRevokeShare,
  lang,
  t,
  text,
}: DocumentSharingSectionsProps) {
  const { formatDateTime } = useDocumentPageLanguageHelpers();

  return (
    <>
      <SectionCard
        icon={ContactRound}
        title={t.documents_patient_portal}
        accessory={
          <div className="flex flex-wrap items-center justify-end gap-2">
            <span
              className={cn(
                "inline-flex items-center rounded-full bg-card px-2.5 py-1 text-[11px] font-medium shadow-sm",
                hasActivePatientPortalUser
                  ? "text-emerald-700"
                  : detail.patient_id
                    ? "text-amber-700"
                    : "text-muted-foreground",
              )}
            >
              {hasActivePatientPortalUser
                ? t.documents_active_patient_portal_user
                : detail.patient_id
                  ? t.documents_no_active_patient_portal_user
                  : t.documents_not_portal_eligible}
            </span>
            <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
              <span className="font-semibold tabular-nums text-foreground">
                {activePortalShares.length}
              </span>
              {pluralWord(lang, activePortalShares.length, ACTIVE_PORTAL_RELEASE_WORDS)}
            </span>
            <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
              <span className="font-semibold tabular-nums text-emerald-700">
                {confirmedPortalShares}
              </span>
              {t.documents_confirmed_recipients}
            </span>
            {canManage ? (
              <>
                <Button
                  type="button"
                  size="sm"
                  className="h-8 rounded-lg"
                  disabled={portalBusy || !canReleaseSelectedDocumentToPortal}
                  onClick={onReleaseToPortal}
                >
                  {portalBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
                  {activePortalShares.length > 0
                    ? t.documents_refresh_portal_release
                    : t.documents_release_to_portal}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="h-8 rounded-lg border-transparent bg-card shadow-sm hover:border-transparent"
                  disabled={portalBusy || activePortalShares.length === 0}
                  onClick={onRevokePortalRelease}
                >
                  {portalBusy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
                  {t.documents_revoke_portal_release}
                </Button>
              </>
            ) : null}
          </div>
        }
      >
        {!detail.patient_id ||
        portalBlockedByMissingActiveUser ||
        !selectedDocumentReleasable ||
        selectedDocumentIsDraft ||
        !canManage ? (
          <div className="rounded-lg bg-amber-50/70 px-4 py-3 text-sm text-amber-900/80">
            {!selectedDocumentReleasable ? (
              <p className="font-medium text-amber-700">
                {uiText("documents_release_unavailable_archived", lang)}
              </p>
            ) : selectedDocumentIsDraft ? (
              <p
                className="font-medium text-amber-700"
                data-testid="document-release-unavailable-draft"
              >
                {t.documents_release_unavailable_draft}
              </p>
            ) : null}
            {!detail.patient_id ? (
              <p className="font-medium text-amber-700">
                {t.documents_link_patient_before_portal}
              </p>
            ) : null}
            {portalBlockedByMissingActiveUser ? (
              <p className="font-medium text-amber-700">
                {t.documents_link_active_patient_portal_user}
              </p>
            ) : null}
            {!canManage ? (
              <p className="font-medium text-muted-foreground">
                {t.documents_only_ceo_pm_portal}
              </p>
            ) : null}
          </div>
        ) : null}

        <div className="space-y-1">
          {activePortalShares.length === 0 ? (
            <div className="flex items-center gap-3 rounded-lg px-3 py-4 text-sm text-muted-foreground">
              <span className="size-2.5 shrink-0 rounded-full bg-muted-foreground/35" />
              <span>{t.documents_no_active_portal_releases}</span>
            </div>
          ) : (
            activePortalShares.map((share, index) => (
              <div
                key={share.id}
                className="group grid gap-3 rounded-lg px-3 py-2.5 transition hover:bg-emerald-50/45 sm:grid-cols-[minmax(0,1fr)_auto]"
              >
                <div className="flex min-w-0 gap-3">
                  <div className="relative flex w-5 shrink-0 justify-center">
                    {index < activePortalShares.length - 1 ? (
                      <span
                        aria-hidden="true"
                        className="absolute bottom-[-14px] top-5 w-px bg-emerald-100 transition group-hover:bg-emerald-200"
                      />
                    ) : null}
                    <span
                      className={cn(
                        "relative mt-1 size-2.5 rounded-full ring-4 ring-white",
                        share.confirmed ? "bg-emerald-500" : "bg-sky-500",
                      )}
                    />
                  </div>
                  <div className="min-w-0">
                    <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
                      <p className="min-w-0 break-words text-sm font-semibold text-foreground">
                        {share.target_user_name || t.documents_patient_portal_user}
                      </p>
                      <span className="text-[11px] tabular-nums text-muted-foreground">
                        {formatDateTime(share.shared_at)}
                      </span>
                    </div>
                    <p className="mt-1 text-xs leading-5 text-muted-foreground">
                      {t.documents_portal_released_at.replace(
                        "{datetime}",
                        formatDateTime(share.shared_at),
                      )}
                    </p>
                    {share.confirmed ? (
                      <span className="mt-1.5 inline-flex text-xs font-medium text-emerald-700">
                        {t.documents_portal_confirmed_by_patient}
                      </span>
                    ) : null}
                  </div>
                </div>
                <div className="flex items-start pl-8 sm:justify-end sm:pl-0">
                  <DocumentShareStateBadge share={share} t={t} text={text} />
                </div>
              </div>
            ))
          )}
        </div>
      </SectionCard>

      <SectionCard
        icon={Share2}
        title={t.documents_share}
        accessory={
          <div className="flex flex-wrap items-center justify-end gap-2">
            <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
              <span className="font-semibold tabular-nums text-foreground">
                {shares.length}
              </span>
              {t.documents_total}
            </span>
            <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
              <span className="font-semibold tabular-nums text-emerald-700">
                {shares.filter((share) => !share.revoked_at).length}
              </span>
              {t.common_active}
            </span>
            <span className="inline-flex items-center gap-1.5 rounded-full bg-card px-2.5 py-1 text-[11px] text-muted-foreground shadow-sm">
              <span className="font-semibold tabular-nums text-amber-700">
                {
                  shares.filter(
                    (share) =>
                      !share.revoked_at &&
                      !share.confirmed &&
                      share.requires_confirmation,
                  ).length
                }
              </span>
              {t.documents_waiting_confirmation}
            </span>
            {canManage && detail?.has_stored_file && detail.status !== "archived" ? (
              <Button
                type="button"
                size="sm"
                className="h-8 rounded-lg"
                onClick={onOpenShareCreate}
              >
                <Share2 className="size-3.5" />
                {t.documents_create_share}
              </Button>
            ) : null}
          </div>
        }
      >
        {shareError ? <Banner tone="error">{shareError}</Banner> : null}

        {shares.length === 0 ? (
          <div className="flex items-center gap-3 rounded-lg px-3 py-4 text-sm text-muted-foreground">
            <span className="size-2.5 shrink-0 rounded-full bg-muted-foreground/35" />
            <span>{t.documents_no_shares_yet}</span>
          </div>
        ) : (
          <div className="overflow-hidden rounded-lg">
            <div className="hidden grid-cols-[minmax(170px,0.7fr)_minmax(150px,150px)_minmax(360px,1.4fr)] gap-4 px-3 py-2 text-[11px] font-medium text-muted-foreground lg:grid">
              <span>{t.documents_section_recipient}</span>
              <span className="border-l border-border/50 px-3">
                {t.users_status}
              </span>
              <span className="border-l border-border/50 px-3">
                {t.documents_access}
              </span>
            </div>
            {shares.map((share) => {
              const isProviderShare = Boolean(share.provider_name);
              const targetName =
                share.provider_name ||
                share.target_user_name ||
                t.documents_unknown_target;
              const targetKind = isProviderShare
                ? t.documents_provider_target
                : share.target_user_role
                  ? formatRoleLabel(share.target_user_role, lang)
                  : t.common_not_set;
              const canCurrentUserConfirm =
                !share.confirmed &&
                !share.revoked_at &&
                share.shared_with_user_id === userId;
              return (
                <div
                  key={share.id}
                  className={cn(
                    "group grid gap-3 border-t border-border/50 px-3 py-3 transition first:border-t-0 hover:bg-muted lg:grid-cols-[minmax(170px,0.7fr)_minmax(150px,150px)_minmax(360px,1.4fr)] lg:items-center lg:gap-4",
                    share.revoked_at && "opacity-70",
                  )}
                >
                  <div className="flex min-w-0 items-center">
                    <div className="min-w-0">
                      <p className="min-w-0 truncate text-[15px] font-semibold leading-5 text-foreground">
                        {targetName}
                      </p>
                      <p className="mt-1 flex min-w-0 items-center gap-1.5 truncate text-xs tabular-nums text-muted-foreground">
                        <CalendarClock className="size-3.5 shrink-0" />
                        <span className="truncate">
                          {formatDateTime(share.shared_at)}
                        </span>
                      </p>
                    </div>
                  </div>
                  <div className="flex min-w-0 flex-wrap items-center gap-1.5 lg:border-l lg:border-border/50 lg:px-3">
                    <Badge
                      variant="outline"
                      className={cn(
                        "rounded-full border-0 px-2 py-0.5 text-[10px] font-medium",
                        isProviderShare
                          ? "bg-sky-50 text-sky-700"
                          : "bg-[var(--brand)]/10 text-[var(--brand)]",
                      )}
                    >
                      {targetKind}
                    </Badge>
                    <DocumentShareStateBadge share={share} t={t} text={text} />
                  </div>
                  <div className="min-w-0 lg:border-l lg:border-border/50 lg:px-3">
                    <div className="flex min-w-0 flex-col gap-2 lg:flex-row lg:items-start lg:justify-between">
                      <div className="min-w-0">
                        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                          <span className="min-w-0 truncate text-xs font-medium text-foreground/80">
                            {t.documents_shared_by.replace(
                              "{name}",
                              share.shared_by_name || t.common_unknown,
                            )}
                          </span>
                          {share.channel ? (
                            <>
                              <span className="size-1 rounded-full bg-border" />
                              <Badge
                                variant="outline"
                                className="rounded-full border-0 bg-sky-50 px-2 py-0.5 text-[10px] font-medium text-sky-700"
                              >
                                {formatShareChannelLabel(share.channel, lang)}
                              </Badge>
                            </>
                          ) : null}
                        </div>
                        {share.message ? (
                          <p className="mt-1.5 line-clamp-2 text-[13px] leading-5 text-muted-foreground">
                            {share.message}
                          </p>
                        ) : null}
                      </div>
                      <div className="flex shrink-0 flex-wrap items-center gap-2 lg:ml-auto lg:justify-end">
                        {canCurrentUserConfirm ? (
                          <Button
                            type="button"
                            size="sm"
                            className="h-8 rounded-lg"
                            onClick={() => onConfirmShare(share.id)}
                          >
                            {t.common_confirm}
                          </Button>
                        ) : null}
                        {canManage && !share.revoked_at ? (
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="h-7 gap-1.5 rounded-md border-transparent px-2.5 text-[11.5px] text-rose-700 hover:bg-rose-50 hover:text-rose-800"
                            onClick={() => onRevokeShare(share.id)}
                          >
                            <Undo2 className="size-3.5" />
                            {t.documents_revoke}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </SectionCard>
    </>
  );
}
