import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";

import type { Lang } from "@/lib/i18n";
import { fetchAgencyServices } from "@/pages/contracts/data/contracts-api";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { usePositionTaxProfiles } from "@/pages/orders/data/use-position-tax-profiles";
import {
  costEstimateWorkTypeHint,
  costEstimateWorkTypeStatus,
} from "@/pages/orders/model/cost-estimate-work-types";
import type { ServiceLine } from "@/pages/orders/model/order-service-line";
import {
  fetchAllDoctors,
  type AllDoctorOption,
} from "@/pages/patients/data/patient-clinical";
import { fetchProviders, fetchSpecializations } from "@/pages/providers/data/provider-api";
import type {
  ProviderSummary,
  SpecializationItem,
} from "@/pages/providers/model/types";
import {
  fetchSpecializationWorkTypes,
  type SpecializationWorkType,
} from "@/pages/specializations/data/specialization-work-types-api";

import {
  fetchLeadGuardianCandidates,
  fetchLeadReferrerPatients,
  type LeadGuardianCandidate,
  type LeadReferrerPatientOption,
} from "../../data/leads-api";
import {
  isEstimatedOutlaysLine,
  specializationValue,
} from "../../model/lead-wizard-commercial-helpers";
import { errorText, referrerPatientOptionLabel } from "../../model/lead-wizard-helpers";
import {
  COST_ESTIMATE_WORK_TYPES_STEP,
  type Draft,
  type StepId,
  type TrustedContactDraft,
  type Tx,
} from "../../model/lead-wizard-types";
import { intakeAsksDiscoverySource } from "../../model/lead-wizard.model";

export interface UseWizardLookupsParams {
  open: boolean;
  step: StepId;
  leadId: string | null;
  isRepeatIntake: boolean;
  draft: Draft | null;
  lines: ServiceLine[];
  trustedContactEditor: TrustedContactDraft | null;
  lang: Lang;
  tx: Tx;
  setDraft: Dispatch<SetStateAction<Draft | null>>;
  setError: Dispatch<SetStateAction<string>>;
  clearServerValidation: () => void;
}

export function useWizardLookups({
  open,
  step,
  leadId,
  isRepeatIntake,
  draft,
  lines,
  trustedContactEditor,
  lang,
  tx,
  setDraft,
  setError,
  clearServerValidation,
}: UseWizardLookupsParams) {
  const [referrerSearch, setReferrerSearch] = useState("");
  const deferredReferrerSearch = useDeferredValue(referrerSearch);
  const [referrerPatients, setReferrerPatients] = useState<
    LeadReferrerPatientOption[]
  >([]);
  const [referrerPatientsLoading, setReferrerPatientsLoading] = useState(false);
  const [referrerPatientsError, setReferrerPatientsError] = useState("");

  const [guardianSearch, setGuardianSearch] = useState("");
  const deferredGuardianSearch = useDeferredValue(guardianSearch);
  const [guardianPatients, setGuardianPatients] = useState<
    LeadGuardianCandidate[]
  >([]);
  const [selectedGuardianCandidate, setSelectedGuardianCandidate] =
    useState("");
  const [guardianPatientsLoading, setGuardianPatientsLoading] = useState(false);
  const [guardianPatientsError, setGuardianPatientsError] = useState("");

  const [specialties, setSpecialties] = useState<SpecializationItem[]>([]);
  const [workTypesBySpecialization, setWorkTypesBySpecialization] = useState<
    Record<string, SpecializationWorkType[]>
  >({});
  const [workTypesLoading, setWorkTypesLoading] = useState(false);
  const [workTypesError, setWorkTypesError] = useState("");
  const [agencyServices, setAgencyServices] = useState<AgencyServiceItem[]>([]);
  const [clinicalProviders, setClinicalProviders] = useState<ProviderSummary[]>(
    [],
  );
  const [allDoctors, setAllDoctors] = useState<AllDoctorOption[]>([]);
  const [medicalLookupsLoading, setMedicalLookupsLoading] = useState(false);
  const [commercialLookupsLoading, setCommercialLookupsLoading] =
    useState(false);

  const lookupSessionVersionRef = useRef(0);
  const commercialLookupUiVersionRef = useRef(0);
  const medicalLookupsRequestRef = useRef<
    Promise<[ProviderSummary[], AllDoctorOption[]]> | null
  >(null);
  const specialtiesRequestRef = useRef<Promise<SpecializationItem[]> | null>(
    null,
  );
  const agencyServicesRequestRef = useRef<Promise<AgencyServiceItem[]> | null>(
    null,
  );
  const medicalLookupsLoadedRef = useRef(false);
  const specialtiesLoadedRef = useRef(false);
  const agencyServicesLoadedRef = useRef(false);

  const trustedContactEditorId = trustedContactEditor?.id ?? null;

  useEffect(() => {
    if (
      !open ||
      !intakeAsksDiscoverySource(isRepeatIntake) ||
      draft?.discoverySource !== "customer_referral"
    ) {
      setReferrerPatients([]);
      setReferrerPatientsLoading(false);
      setReferrerPatientsError("");
      return;
    }

    let active = true;
    setReferrerPatientsLoading(true);
    setReferrerPatientsError("");
    void fetchLeadReferrerPatients(deferredReferrerSearch)
      .then((patients) => {
        if (active) setReferrerPatients(patients);
      })
      .catch(() => {
        if (!active) return;
        setReferrerPatients([]);
        setReferrerPatientsError(
          tx(
            "Не удалось загрузить список клиентов",
            "Kundenliste konnte nicht geladen werden",
          ),
        );
      })
      .finally(() => {
        if (active) setReferrerPatientsLoading(false);
      });

    return () => {
      active = false;
    };
  }, [
    deferredReferrerSearch,
    draft?.discoverySource,
    isRepeatIntake,
    open,
    tx,
  ]);

  useEffect(() => {
    if (!open || !trustedContactEditorId) {
      setGuardianPatients([]);
      setGuardianPatientsLoading(false);
      setGuardianPatientsError("");
      return;
    }

    let active = true;
    setGuardianPatientsLoading(true);
    setGuardianPatientsError("");
    void fetchLeadGuardianCandidates(deferredGuardianSearch, leadId)
      .then((patients) => {
        if (active) setGuardianPatients(patients);
      })
      .catch(() => {
        if (!active) return;
        setGuardianPatients([]);
        setGuardianPatientsError(
          tx(
            "Не удалось загрузить список представителей",
            "Vertreterliste konnte nicht geladen werden",
          ),
        );
      })
      .finally(() => {
        if (active) setGuardianPatientsLoading(false);
      });

    return () => {
      active = false;
    };
  }, [deferredGuardianSearch, leadId, open, trustedContactEditorId, tx]);

  useEffect(() => {
    setSelectedGuardianCandidate("");
  }, [trustedContactEditorId]);

  const selectedSpecializationItems = useMemo(() => {
    const values = new Set(draft?.specialties ?? []);
    return specialties.filter((item) => values.has(specializationValue(item)));
  }, [draft?.specialties, specialties]);

  useEffect(() => {
    if (!open || selectedSpecializationItems.length === 0) {
      setWorkTypesBySpecialization({});
      setWorkTypesLoading(false);
      setWorkTypesError("");
      return;
    }
    if (step !== "order_docs") return;

    let active = true;
    setWorkTypesLoading(true);
    setWorkTypesError("");
    void Promise.all(
      selectedSpecializationItems.map(async (specialization) => {
        const items = await fetchSpecializationWorkTypes(specialization.id);
        return [
          specialization.id,
          items.filter((item) => item.is_active),
        ] as const;
      }),
    )
      .then((groups) => {
        if (active) {
          setWorkTypesBySpecialization(Object.fromEntries(groups));
        }
      })
      .catch((nextError) => {
        if (active) {
          setWorkTypesBySpecialization({});
          setWorkTypesError(errorText(nextError, tx));
        }
      })
      .finally(() => {
        if (active) {
          setWorkTypesLoading(false);
        }
      });

    return () => {
      active = false;
    };
  }, [open, selectedSpecializationItems, step, tx]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    const sessionVersion = lookupSessionVersionRef.current;
    const isCurrentSession = () =>
      !cancelled && lookupSessionVersionRef.current === sessionVersion;
    const loadSpecialties = () => {
      specialtiesRequestRef.current ??= fetchSpecializations(false, true).catch(
        () => [],
      );
      return specialtiesRequestRef.current;
    };

    if (step === "request") {
      if (medicalLookupsLoadedRef.current && specialtiesLoadedRef.current) {
        setMedicalLookupsLoading(false);
        return;
      }
      medicalLookupsRequestRef.current ??= Promise.all([
        fetchProviders("/providers?active_only=true&provider_type=medical").catch(
          () => [],
        ),
        fetchAllDoctors().catch(() => []),
      ]);
      setMedicalLookupsLoading(true);
      void Promise.all([medicalLookupsRequestRef.current, loadSpecialties()])
        .then(([[nextProviders, nextAllDoctors], nextSpecialties]) => {
          if (!isCurrentSession()) return;
          setClinicalProviders(
            nextProviders.filter((item) => item.provider_type === "medical"),
          );
          setAllDoctors(nextAllDoctors);
          setSpecialties(nextSpecialties);
          medicalLookupsLoadedRef.current = true;
          specialtiesLoadedRef.current = true;
        })
        .finally(() => {
          if (isCurrentSession()) setMedicalLookupsLoading(false);
        });
      return () => {
        cancelled = true;
        setMedicalLookupsLoading(false);
      };
    }

    if (step === "order_docs") {
      if (specialtiesLoadedRef.current && agencyServicesLoadedRef.current) {
        setCommercialLookupsLoading(false);
        return;
      }
      const uiRequestVersion = commercialLookupUiVersionRef.current + 1;
      commercialLookupUiVersionRef.current = uiRequestVersion;
      agencyServicesRequestRef.current ??= fetchAgencyServices(
        "/agency-services?active_only=true",
        { forceFresh: true },
      ).catch(() => []);
      setCommercialLookupsLoading(true);
      void Promise.all([loadSpecialties(), agencyServicesRequestRef.current])
        .then(([nextSpecialties, nextAgencyServices]) => {
          if (!isCurrentSession()) return;
          setSpecialties(nextSpecialties);
          setAgencyServices(nextAgencyServices.filter((item) => item.is_active));
          specialtiesLoadedRef.current = true;
          agencyServicesLoadedRef.current = true;
        })
        .finally(() => {
          if (
            isCurrentSession() &&
            commercialLookupUiVersionRef.current === uiRequestVersion
          ) {
            setCommercialLookupsLoading(false);
          }
        });
      return () => {
        cancelled = true;
        setCommercialLookupsLoading(false);
      };
    }

    return () => {
      cancelled = true;
    };
  }, [open, step]);

  const selectedWorkTypeIdSet = useMemo(
    () => new Set(draft?.selectedSpecializationWorkTypeIds ?? []),
    [draft?.selectedSpecializationWorkTypeIds],
  );
  const selectedCostEstimateWorkTypes = useMemo(() => {
    const uniqueWorkTypes = new Map<string, SpecializationWorkType>();
    for (const specialization of selectedSpecializationItems) {
      for (const item of workTypesBySpecialization[specialization.id] ?? []) {
        if (item.is_active && selectedWorkTypeIdSet.has(item.id)) {
          uniqueWorkTypes.set(item.id, item);
        }
      }
    }
    return [...uniqueWorkTypes.values()].toSorted(
      (left, right) =>
        left.sort_order - right.sort_order ||
        left.code.localeCompare(right.code),
    );
  }, [
    selectedSpecializationItems,
    selectedWorkTypeIdSet,
    workTypesBySpecialization,
  ]);
  const costEstimateStatus = costEstimateWorkTypeStatus({
    specializationCount: draft?.specialties.length ?? 0,
    availableWorkTypeCount: selectedSpecializationItems.reduce(
      (count, specialization) =>
        count + (workTypesBySpecialization[specialization.id]?.length ?? 0),
      0,
    ),
    selectedWorkTypeCount: selectedCostEstimateWorkTypes.length,
    loading:
      !workTypesError &&
      (workTypesLoading ||
        commercialLookupsLoading ||
        selectedSpecializationItems.some(
          (specialization) => !(specialization.id in workTypesBySpecialization),
        )),
    failed: Boolean(workTypesError),
  });
  const costEstimateHint = costEstimateWorkTypeHint(
    costEstimateStatus,
    tx,
    COST_ESTIMATE_WORK_TYPES_STEP,
  );
  const selectedSpecializationLabelById = useMemo(
    () =>
      new Map(
        selectedSpecializationItems.map((specialization) => [
          specialization.id,
          lang === "de"
            ? specialization.name_de ||
              specialization.name_en ||
              specialization.name_ru ||
              specialization.code
            : specialization.name_ru ||
              specialization.name_de ||
              specialization.name_en ||
              specialization.code,
        ]),
      ),
    [lang, selectedSpecializationItems],
  );
  const estimatedOutlaysLine = lines.find(isEstimatedOutlaysLine) ?? null;
  const positionTaxProfiles = usePositionTaxProfiles(lines.length > 0);
  const orderServiceLines = useMemo(
    () => lines.filter((line) => !isEstimatedOutlaysLine(line)),
    [lines],
  );
  const orderPositionCount =
    orderServiceLines.length + selectedCostEstimateWorkTypes.length;
  const agencyServiceById = useMemo(
    () => new Map(agencyServices.map((service) => [service.id, service])),
    [agencyServices],
  );

  useEffect(() => {
    if (!draft) return;
    const specialtyByValue = new Map(
      specialties.map((item) => [specializationValue(item), item]),
    );
    const chosen = draft.specialties.map((value) =>
      specialtyByValue.get(value),
    );
    if (chosen.some((item) => !item || !workTypesBySpecialization[item.id])) {
      return;
    }
    const allowed = new Set(
      chosen.flatMap((item) =>
        (item ? (workTypesBySpecialization[item.id] ?? []) : []).map(
          (workType) => workType.id,
        ),
      ),
    );
    if (draft.selectedSpecializationWorkTypeIds.every((id) => allowed.has(id))) {
      return;
    }
    setDraft((current) =>
      current
        ? {
            ...current,
            selectedSpecializationWorkTypeIds:
              current.selectedSpecializationWorkTypeIds.filter((id) =>
                allowed.has(id),
              ),
          }
        : current,
    );
  }, [draft, setDraft, specialties, workTypesBySpecialization]);

  const changeDiscoverySource = (value: string) => {
    setError("");
    clearServerValidation();
    setReferrerSearch("");
    setDraft((current) =>
      current
        ? {
            ...current,
            discoverySource: value,
            ...(value === "customer_referral"
              ? {}
              : { referrerPatientId: "", referrerPatientLabel: "" }),
            ...(value === "other" ? {} : { discoverySourceOther: "" }),
          }
        : current,
    );
  };

  const changeReferrerPatient = (patientId: string) => {
    const selected = referrerPatients.find((patient) => patient.id === patientId);
    setError("");
    clearServerValidation();
    setDraft((current) =>
      current
        ? {
            ...current,
            referrerPatientId: patientId,
            referrerPatientLabel: selected
              ? referrerPatientOptionLabel(selected)
              : "",
          }
        : current,
    );
  };

  const toggleSpecializationWorkType = (
    workTypeId: string,
    checked: boolean,
  ) => {
    setError("");
    clearServerValidation();
    setDraft((current) => {
      if (!current) return current;
      const selected = new Set(current.selectedSpecializationWorkTypeIds);
      if (checked) selected.add(workTypeId);
      else selected.delete(workTypeId);
      return {
        ...current,
        selectedSpecializationWorkTypeIds: [...selected],
      };
    });
  };

  const removeSpecializationSelection = (value: string) => {
    const specialtyByValue = new Map(
      specialties.map((item) => [specializationValue(item), item]),
    );
    const specialization = specialtyByValue.get(value);
    const removedWorkTypeIds = new Set(
      specialization
        ? (workTypesBySpecialization[specialization.id] ?? []).map(
            (item) => item.id,
          )
        : [],
    );
    setError("");
    clearServerValidation();
    setDraft((current) => {
      if (!current) return current;
      const remainingSpecialties = current.specialties.filter(
        (item) => item !== value,
      );
      const stillAvailableWorkTypeIds = new Set(
        remainingSpecialties.flatMap((specialtyValue) => {
          const remainingSpecialization = specialtyByValue.get(specialtyValue);
          return remainingSpecialization
            ? (
                workTypesBySpecialization[remainingSpecialization.id] ?? []
              ).map((item) => item.id)
            : [];
        }),
      );
      return {
        ...current,
        specialties: remainingSpecialties,
        selectedSpecializationWorkTypeIds:
          current.selectedSpecializationWorkTypeIds.filter(
            (id) =>
              !removedWorkTypeIds.has(id) || stillAvailableWorkTypeIds.has(id),
          ),
      };
    });
  };

  const resetLookupsForNewLead = useCallback(() => {
    setSpecialties([]);
    setWorkTypesBySpecialization({});
    setWorkTypesLoading(false);
    setWorkTypesError("");
    setAgencyServices([]);
    setClinicalProviders([]);
    setAllDoctors([]);
    setMedicalLookupsLoading(false);
    setCommercialLookupsLoading(false);
  }, []);

  const resetLookupsOnClose = useCallback(() => {
    lookupSessionVersionRef.current += 1;
    commercialLookupUiVersionRef.current += 1;
    medicalLookupsRequestRef.current = null;
    specialtiesRequestRef.current = null;
    agencyServicesRequestRef.current = null;
    medicalLookupsLoadedRef.current = false;
    specialtiesLoadedRef.current = false;
    agencyServicesLoadedRef.current = false;
    resetLookupsForNewLead();
  }, [resetLookupsForNewLead]);

  return {
    referrerSearch,
    setReferrerSearch,
    referrerPatients,
    referrerPatientsLoading,
    referrerPatientsError,
    guardianSearch,
    setGuardianSearch,
    guardianPatients,
    selectedGuardianCandidate,
    setSelectedGuardianCandidate,
    guardianPatientsLoading,
    guardianPatientsError,
    specialties,
    workTypesBySpecialization,
    workTypesLoading,
    workTypesError,
    agencyServices,
    clinicalProviders,
    allDoctors,
    medicalLookupsLoading,
    commercialLookupsLoading,
    selectedSpecializationItems,
    selectedWorkTypeIdSet,
    selectedCostEstimateWorkTypes,
    costEstimateStatus,
    costEstimateHint,
    selectedSpecializationLabelById,
    estimatedOutlaysLine,
    positionTaxProfiles,
    orderServiceLines,
    orderPositionCount,
    agencyServiceById,
    changeDiscoverySource,
    changeReferrerPatient,
    toggleSpecializationWorkType,
    removeSpecializationSelection,
    resetLookupsForNewLead,
    resetLookupsOnClose,
  };
}
