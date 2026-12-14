import {
  useMemo,
  useState,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";

import type { Lang } from "@/lib/i18n";
import {
  confirmDocumentShare,
  createBulkDocumentShares,
  createDocumentShare,
  fetchDocument,
  fetchDocumentShares,
  releaseDocumentToPortal,
  revokeDocumentPortalRelease,
  revokeDocumentShare,
} from "../data/document-api";
import { runWithErrorHandling } from "./async-runner";
import {
  canShareDocumentWithRole,
  detailToEditForm,
} from "./document-model";
import {
  DEFAULT_PROVIDER_SHARE_CHANNEL,
  INTERNAL_SHARE_CHANNEL_VALUES,
  formatCreateShareError,
  providerShareChannelValues,
  shareChannelOptions,
  shareProviderContextIds,
  singleContextId,
  type DocumentsPageTranslations,
} from "./document-page-helpers";
import type {
  DocumentItem,
  DocumentShare,
  EditFormState,
  ProviderOption,
  ShareFormState,
  StaffOption,
} from "./types";

export type UseDocumentsSharingParams = {
  detail: DocumentItem | null;
  documents: DocumentItem[];
  intakeQueue: DocumentItem[];
  selectedDocumentIds: string[];
  providers: ProviderOption[];
  staff: StaffOption[];
  canManage: boolean;
  shares: DocumentShare[];
  setShares: Dispatch<SetStateAction<DocumentShare[]>>;
  setShareCreateOpen: Dispatch<SetStateAction<boolean>>;
  setDetail: Dispatch<SetStateAction<DocumentItem | null>>;
  setEditForm: Dispatch<SetStateAction<EditFormState | null>>;
  setNotice: Dispatch<SetStateAction<string>>;
  refresh: () => void;
  lang: Lang;
  t: DocumentsPageTranslations;
};

export function useDocumentsSharing({
  detail,
  documents,
  intakeQueue,
  selectedDocumentIds,
  providers,
  staff,
  canManage,
  shares,
  setShares,
  setShareCreateOpen,
  setDetail,
  setEditForm,
  setNotice,
  refresh,
  lang,
  t,
}: UseDocumentsSharingParams) {
  const [shareForm, setShareForm] = useState<ShareFormState>({
    targetType: "user",
    userId: "",
    providerId: "",
    channel: "email",
    message: "",
    requiresConfirmation: true,
  });
  const [shareBusy, setShareBusy] = useState(false);
  const [shareError, setShareError] = useState("");
  const [portalBusy, setPortalBusy] = useState(false);

  const shareTargetDocuments = useMemo(() => {
    const targetIds =
      selectedDocumentIds.length > 1
        ? selectedDocumentIds
        : detail
          ? [detail.id]
          : [];
    if (targetIds.length === 0) return [];

    const documentById = new Map<string, DocumentItem>();
    for (const document of documents) documentById.set(document.id, document);
    for (const document of intakeQueue) documentById.set(document.id, document);
    if (detail) documentById.set(detail.id, detail);

    return targetIds
      .map((id) => documentById.get(id))
      .filter((document): document is DocumentItem => Boolean(document));
  }, [detail, documents, intakeQueue, selectedDocumentIds]);

  const shareProviderContextIdSet = useMemo(
    () => shareProviderContextIds(shareTargetDocuments),
    [shareTargetDocuments],
  );
  const shareContextOrderId = useMemo(
    () => singleContextId(shareTargetDocuments, "order_id"),
    [shareTargetDocuments],
  );
  const shareContextAppointmentId = useMemo(
    () => singleContextId(shareTargetDocuments, "appointment_id"),
    [shareTargetDocuments],
  );
  const shareContextOrderLabel = useMemo(() => {
    if (!shareContextOrderId) return "";
    return (
      shareTargetDocuments.find(
        (document) => document.order_id === shareContextOrderId,
      )?.order_number || shareContextOrderId
    );
  }, [shareContextOrderId, shareTargetDocuments]);
  const shareContextAppointmentLabel = useMemo(() => {
    if (!shareContextAppointmentId) return "";
    return (
      shareTargetDocuments.find(
        (document) => document.appointment_id === shareContextAppointmentId,
      )?.appointment_title || shareContextAppointmentId
    );
  }, [shareContextAppointmentId, shareTargetDocuments]);
  const shareTargetsRequireMedicalProvider = useMemo(
    () => shareTargetDocuments.some((document) => document.is_medical),
    [shareTargetDocuments],
  );
  const shareProviderOptions = useMemo(
    () =>
      providers.filter((provider) => {
        if (
          shareTargetsRequireMedicalProvider &&
          provider.provider_type !== "medical"
        ) {
          return false;
        }
        return shareProviderContextIdSet
          ? shareProviderContextIdSet.has(provider.id)
          : true;
      }),
    [providers, shareProviderContextIdSet, shareTargetsRequireMedicalProvider],
  );
  const shareUserOptions = useMemo(
    () =>
      staff.filter((member) =>
        shareTargetDocuments.every((document) =>
          canShareDocumentWithRole(member.role, document),
        ),
      ),
    [shareTargetDocuments, staff],
  );

  const effectiveShareForm = useMemo<ShareFormState>(() => {
    if (
      shareForm.targetType === "provider" &&
      shareForm.providerId &&
      !shareProviderOptions.some((provider) => provider.id === shareForm.providerId)
    ) {
      return {
        ...shareForm,
        providerId: "",
        channel: DEFAULT_PROVIDER_SHARE_CHANNEL,
      };
    }
    if (
      shareForm.targetType === "user" &&
      shareForm.userId &&
      !shareUserOptions.some((member) => member.id === shareForm.userId)
    ) {
      return {
        ...shareForm,
        userId: "",
      };
    }
    return shareForm;
  }, [shareForm, shareProviderOptions, shareUserOptions]);

  const selectedShareProvider = useMemo(
    () =>
      providers.find(
        (provider) => provider.id === effectiveShareForm.providerId,
      ) ?? null,
    [providers, effectiveShareForm.providerId],
  );
  const internalShareChannelOptions = useMemo(
    () => shareChannelOptions(INTERNAL_SHARE_CHANNEL_VALUES, lang),
    [lang],
  );
  const providerShareChannelOptions = useMemo(
    () =>
      shareChannelOptions(
        providerShareChannelValues(selectedShareProvider),
        lang,
      ),
    [lang, selectedShareProvider],
  );

  const activePortalShares = useMemo(
    () =>
      shares.filter(
        (share) => share.target_user_role === "patient" && !share.revoked_at,
      ),
    [shares],
  );
  const confirmedPortalShares = useMemo(
    () => activePortalShares.filter((share) => share.confirmed).length,
    [activePortalShares],
  );
  const hasActivePatientPortalUser = Boolean(
    detail?.has_active_patient_portal_user,
  );
  const selectedDocumentReleasable = Boolean(
    detail?.has_stored_file && detail.status !== "archived",
  );
  const selectedDocumentIsDraft = detail?.status === "draft";
  const canReleaseSelectedDocumentToPortal = Boolean(
    detail?.patient_id &&
      hasActivePatientPortalUser &&
      selectedDocumentReleasable &&
      !selectedDocumentIsDraft,
  );
  const portalBlockedByMissingActiveUser = Boolean(
    detail?.patient_id && !hasActivePatientPortalUser,
  );

  async function handleCreateShare(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const targetDocumentIds =
      selectedDocumentIds.length > 1
        ? selectedDocumentIds
        : detail
          ? [detail.id]
          : [];
    if (targetDocumentIds.length === 0) return;
    if (effectiveShareForm.targetType === "user" && !effectiveShareForm.userId) {
      setShareError(t.documents_choose_user_target);
      return;
    }
    if (
      effectiveShareForm.targetType === "provider" &&
      !effectiveShareForm.providerId
    ) {
      setShareError(t.documents_choose_provider_target);
      return;
    }
    if (
      effectiveShareForm.targetType === "provider" &&
      shareProviderContextIdSet &&
      !shareProviderContextIdSet.has(effectiveShareForm.providerId)
    ) {
      setShareError(
        shareProviderOptions.length === 0
          ? t.documents_share_provider_context_empty
          : `${t.documents_share_provider_not_in_context} ${t.documents_share_provider_linking_steps}`,
      );
      return;
    }
    if (
      effectiveShareForm.targetType === "provider" &&
      !effectiveShareForm.message.trim()
    ) {
      setShareError(t.documents_share_message_required);
      return;
    }
    if (
      effectiveShareForm.targetType === "provider" &&
      !providerShareChannelOptions.some(
        (option) => option.value === effectiveShareForm.channel,
      )
    ) {
      setShareError(
        `${t.documents_share_provider_channel_unavailable} ${t.documents_share_provider_channel_fix}`,
      );
      return;
    }
    setShareBusy(true);
    setShareError("");
    await runWithErrorHandling(
      async () => {
        const payload =
          effectiveShareForm.targetType === "user"
            ? {
                shared_with_user_id: effectiveShareForm.userId,
                channel: effectiveShareForm.channel || null,
                message: effectiveShareForm.message.trim() || null,
                requires_confirmation: effectiveShareForm.requiresConfirmation,
              }
            : {
                shared_with_provider_id: effectiveShareForm.providerId,
                channel: effectiveShareForm.channel || null,
                message: effectiveShareForm.message.trim() || null,
                requires_confirmation: effectiveShareForm.requiresConfirmation,
              };
        if (targetDocumentIds.length > 1) {
          await createBulkDocumentShares(targetDocumentIds, payload);
        } else {
          await createDocumentShare(targetDocumentIds[0], payload);
        }
        if (detail) {
          setShares(await fetchDocumentShares(detail.id));
        }
        setShareForm({
          targetType: "user",
          userId: "",
          providerId: "",
          channel: "email",
          message: "",
          requiresConfirmation: true,
        });
        setShareCreateOpen(false);
        setNotice(
          targetDocumentIds.length > 1
            ? t.documents_shared_count.replace(
                "{count}",
                String(targetDocumentIds.length),
              )
            : t.documents_share_created_notice,
        );
        refresh();
      },
      (nextError) => {
        setShareError(formatCreateShareError(nextError, t));
      },
      () => {
        setShareBusy(false);
      },
    );
  }

  async function handleRevokeShare(shareId: string) {
    if (!detail) return;
    await revokeDocumentShare(detail.id, shareId);
    setShares(await fetchDocumentShares(detail.id));
    setNotice(t.documents_share_revoked_notice);
    refresh();
  }

  async function handleConfirmShare(shareId: string) {
    if (!detail) return;
    await confirmDocumentShare(detail.id, shareId);
    if (canManage) {
      setShares(await fetchDocumentShares(detail.id));
    }
    setNotice(t.documents_share_confirmed_notice);
    refresh();
  }

  async function handleReleaseToPortal() {
    if (!detail) return;
    if (!detail.patient_id) {
      setShareError(t.documents_link_patient_before_portal);
      return;
    }
    if (!detail.has_active_patient_portal_user) {
      setShareError(t.documents_link_active_patient_portal_user);
      return;
    }
    setPortalBusy(true);
    setShareError("");
    await runWithErrorHandling(
      async () => {
        await releaseDocumentToPortal(detail.id);
        const [fresh, freshShares] = await Promise.all([
          fetchDocument(detail.id),
          fetchDocumentShares(detail.id),
        ]);
        setDetail(fresh);
        setEditForm(detailToEditForm(fresh));
        setShares(freshShares);
        setNotice(t.documents_portal_released_notice);
        refresh();
      },
      (nextError) => {
        setShareError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_release_portal,
        );
      },
      () => {
        setPortalBusy(false);
      },
    );
  }

  async function handleRevokePortalRelease() {
    if (!detail) return;
    setPortalBusy(true);
    setShareError("");
    await runWithErrorHandling(
      async () => {
        await revokeDocumentPortalRelease(detail.id);
        const [fresh, freshShares] = await Promise.all([
          fetchDocument(detail.id),
          fetchDocumentShares(detail.id),
        ]);
        setDetail(fresh);
        setEditForm(detailToEditForm(fresh));
        setShares(freshShares);
        setNotice(t.documents_portal_release_revoked_notice);
        refresh();
      },
      (nextError) => {
        setShareError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_revoke_portal,
        );
      },
      () => {
        setPortalBusy(false);
      },
    );
  }

  return {
    shareForm: effectiveShareForm,
    setShareForm,
    shareBusy,
    shareError,
    setShareError,
    portalBusy,
    shareProviderContextIdSet,
    shareContextOrderId,
    shareContextOrderLabel,
    shareContextAppointmentId,
    shareContextAppointmentLabel,
    shareProviderOptions,
    shareUserOptions,
    internalShareChannelOptions,
    providerShareChannelOptions,
    activePortalShares,
    confirmedPortalShares,
    hasActivePatientPortalUser,
    selectedDocumentReleasable,
    selectedDocumentIsDraft,
    canReleaseSelectedDocumentToPortal,
    portalBlockedByMissingActiveUser,
    handleCreateShare,
    handleRevokeShare,
    handleConfirmShare,
    handleReleaseToPortal,
    handleRevokePortalRelease,
  };
}
