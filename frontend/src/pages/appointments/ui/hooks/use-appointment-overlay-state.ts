import { useCallback, useRef, useState } from "react";

import { hasAppointmentFormChanges } from "@/pages/appointments/model/form-factories";
import type { AppointmentFormState } from "@/pages/appointments/model/types";

type UseAppointmentOverlayStateOptions = {
  createBlankAppointmentForm: () => AppointmentFormState;
  preloadCreateSheet: () => void;
  preloadSearchSheet: () => void;
  preloadQueueSheet: () => void;
};

export function useAppointmentOverlayState({
  createBlankAppointmentForm,
  preloadCreateSheet,
  preloadSearchSheet,
  preloadQueueSheet,
}: UseAppointmentOverlayStateOptions) {
  const [filtersModalOpen, setFiltersModalOpen] = useState(false);
  const [searchModalOpen, setSearchModalOpen] = useState(false);
  const [queueModalOpen, setQueueModalOpen] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);
  const [createSeed, setCreateSeed] = useState<AppointmentFormState>(() =>
    createBlankAppointmentForm(),
  );
  const [createDraft, setCreateDraft] =
    useState<AppointmentFormState | null>(null);
  const createSeedRef = useRef(createSeed);
  const createDraftRef = useRef<AppointmentFormState | null>(null);

  const handleFiltersModalOpenChange = useCallback((open: boolean) => {
    setFiltersModalOpen(open);
  }, []);

  const openFiltersModal = useCallback(() => {
    setFiltersModalOpen(true);
  }, []);

  const handleSearchModalOpenChange = useCallback(
    (open: boolean) => {
      if (open) {
        preloadSearchSheet();
      }
      setSearchModalOpen(open);
    },
    [preloadSearchSheet],
  );

  const openSearchModal = useCallback(() => {
    preloadSearchSheet();
    setSearchModalOpen(true);
  }, [preloadSearchSheet]);

  const handleQueueModalOpenChange = useCallback(
    (open: boolean) => {
      if (open) {
        preloadQueueSheet();
      }
      setQueueModalOpen(open);
    },
    [preloadQueueSheet],
  );

  const openQueueModal = useCallback(() => {
    preloadQueueSheet();
    setQueueModalOpen(true);
  }, [preloadQueueSheet]);

  const handleCreateOpenChange = useCallback(
    (open: boolean) => {
      if (open) {
        preloadCreateSheet();
        const nextDraft = createDraftRef.current ?? createSeedRef.current;
        createDraftRef.current = nextDraft;
        setCreateDraft(nextDraft);
      }
      setCreateOpen(open);
    },
    [preloadCreateSheet],
  );

  const openCreateSeedSheet = useCallback(
    (next: AppointmentFormState) => {
      const hasPending = createDraftRef.current
        ? hasAppointmentFormChanges(createDraftRef.current, createSeedRef.current)
        : false;
      if (!hasPending) {
        createSeedRef.current = next;
        createDraftRef.current = next;
        setCreateSeed(next);
        setCreateDraft(next);
      }
      preloadCreateSheet();
      setCreateOpen(true);
    },
    [preloadCreateSheet],
  );

  const handleCreateDraftChange = useCallback((draft: AppointmentFormState) => {
    createDraftRef.current = draft;
    setCreateDraft(draft);
  }, []);

  const clearCreateDraft = useCallback(() => {
    const blank = createBlankAppointmentForm();
    createDraftRef.current = null;
    createSeedRef.current = blank;
    setCreateDraft(null);
    setCreateSeed(blank);
  }, [createBlankAppointmentForm]);

  return {
    filtersModalOpen,
    searchModalOpen,
    queueModalOpen,
    createOpen,
    createSeed,
    createDraft,
    handleFiltersModalOpenChange,
    openFiltersModal,
    handleSearchModalOpenChange,
    openSearchModal,
    handleQueueModalOpenChange,
    openQueueModal,
    handleCreateOpenChange,
    handleCreateDraftChange,
    clearCreateDraft,
    openCreateSeedSheet,
  };
}
