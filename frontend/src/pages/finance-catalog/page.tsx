import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { IssuerTaxRegistrationBanner } from "@/components/issuer-tax-registration-banner";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { Banner, PageHeader } from "@/components/ui-shell";
import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { moneyInputText } from "@/lib/money";
import { hasCapability } from "@/lib/permissions";
import { valueToInput } from "@/pages/contracts/model/contracts-model";
import type {
  AgencyServiceItem,
  AgencyServicePriceVersion,
} from "@/pages/contracts/model/types";
import { priceVersionDisplayName } from "@/pages/orders/model/order-service-presentation";

import { fetchFinanceCatalogData } from "./data/finance-catalog-api";
import {
  BLANK_PRICE_VERSION_FORM,
  activeTaxProfileId,
  catalogDate,
  todayInputDate,
  withPriceBaseline,
} from "./model/finance-catalog-model";
import type {
  CatalogTaxProfile,
  PriceVersionForm,
  ServicePackage,
  ServicePackagePriceVersion,
  TaxProfile,
} from "./model/types";
import { AgencyServicesTableSection } from "./ui/sections/agency-services-table-section";
import { ServicePackagesTableSection } from "./ui/sections/service-packages-table-section";
import { TaxProfilesTableSection } from "./ui/sections/tax-profiles-table-section";
import { VatMappingTableSection } from "./ui/sections/vat-mapping-table-section";

const LazyPriceVersionDialog = lazy(
  () => import("./ui/sheets/price-version-dialog"),
);
const LazyTaxProfileSheet = lazy(
  () => import("./ui/sheets/tax-profile-sheet"),
);
const LazyAgencyServiceSheet = lazy(
  () => import("./ui/sheets/agency-service-sheet"),
);
const LazyServicePackageSheet = lazy(
  () => import("./ui/sheets/service-package-sheet"),
);

type TaxProfileModal = null | { mode: "create" } | { mode: "edit"; id: string };
type AgencyServiceModal =
  | null
  | { mode: "create" }
  | { mode: "edit"; id: string };
type ServicePackageModal =
  | null
  | { mode: "create" }
  | { mode: "edit"; id: string };

function FinanceCatalogPageContent() {
  const { user } = useAuth();
  const { t } = useLang();
  const canManageTaxProfiles = hasCapability(user, "company_finance.edit");

  const [taxProfiles, setTaxProfiles] = useState<TaxProfile[]>([]);
  const [catalogRows, setCatalogRows] = useState<CatalogTaxProfile[]>([]);
  const [agencyServices, setAgencyServices] = useState<AgencyServiceItem[]>([]);
  const [servicePackages, setServicePackages] = useState<ServicePackage[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  const [taxProfileModal, setTaxProfileModal] = useState<TaxProfileModal>(null);
  const [agencyServiceModal, setAgencyServiceModal] =
    useState<AgencyServiceModal>(null);
  const [packageModal, setPackageModal] = useState<ServicePackageModal>(null);
  const [priceVersionTarget, setPriceVersionTarget] =
    useState<PriceVersionForm | null>(null);

  const loadSeqRef = useRef(0);
  const loadErrorTextRef = useRef(t.finance_catalog_error_load);
  useEffect(() => {
    loadErrorTextRef.current = t.finance_catalog_error_load;
  }, [t.finance_catalog_error_load]);

  const applyCatalogFetch = useCallback((requestId: number) => {
    return fetchFinanceCatalogData()
      .then((data) => {
        if (loadSeqRef.current !== requestId) return;
        setTaxProfiles(data.taxProfiles);
        setCatalogRows(data.catalogRows);
        setServicePackages(data.servicePackages);
        setAgencyServices(data.agencyServices);
        setError("");
      })
      .catch((err: unknown) => {
        if (loadSeqRef.current !== requestId) return;
        setError(
          err instanceof Error ? err.message : loadErrorTextRef.current,
        );
      })
      .finally(() => {
        if (loadSeqRef.current === requestId) {
          setLoading(false);
        }
      });
  }, []);

  const load = useCallback(async () => {
    const requestId = ++loadSeqRef.current;
    setLoading(true);
    setError("");
    await applyCatalogFetch(requestId);
  }, [applyCatalogFetch]);

  useEffect(() => {
    const requestId = ++loadSeqRef.current;
    void applyCatalogFetch(requestId);
    return () => {
      loadSeqRef.current += 1;
    };
  }, [applyCatalogFetch]);

  const selectedTaxProfile = useMemo(
    () =>
      taxProfileModal?.mode === "edit"
        ? taxProfiles.find((item) => item.id === taxProfileModal.id) ?? null
        : null,
    [taxProfileModal, taxProfiles],
  );

  const selectedAgencyService = useMemo(
    () =>
      agencyServiceModal?.mode === "edit"
        ? agencyServices.find((item) => item.id === agencyServiceModal.id) ??
          null
        : null,
    [agencyServiceModal, agencyServices],
  );

  const selectedServicePackage = useMemo(
    () =>
      packageModal?.mode === "edit"
        ? servicePackages.find((item) => item.id === packageModal.id) ?? null
        : null,
    [packageModal, servicePackages],
  );

  const openCreateTaxProfile = useCallback(() => {
    setPackageModal(null);
    setAgencyServiceModal(null);
    setTaxProfileModal({ mode: "create" });
  }, []);

  const openEditTaxProfile = useCallback((profile: TaxProfile) => {
    setPackageModal(null);
    setAgencyServiceModal(null);
    setTaxProfileModal({ mode: "edit", id: profile.id });
  }, []);

  const openCreatePackage = useCallback(() => {
    setTaxProfileModal(null);
    setAgencyServiceModal(null);
    setPackageModal({ mode: "create" });
  }, []);

  const openEditPackage = useCallback((pkg: ServicePackage) => {
    setTaxProfileModal(null);
    setAgencyServiceModal(null);
    setPackageModal({ mode: "edit", id: pkg.id });
  }, []);

  const openCreateAgencyService = useCallback(() => {
    setTaxProfileModal(null);
    setPackageModal(null);
    setAgencyServiceModal({ mode: "create" });
  }, []);

  const openEditAgencyService = useCallback((service: AgencyServiceItem) => {
    setTaxProfileModal(null);
    setPackageModal(null);
    setAgencyServiceModal({ mode: "edit", id: service.id });
  }, []);

  const openAgencyServicePriceVersion = useCallback(
    (service: AgencyServiceItem, version?: AgencyServicePriceVersion) => {
      setTaxProfileModal(null);
      setPackageModal(null);
      setPriceVersionTarget(
        withPriceBaseline({
          ...BLANK_PRICE_VERSION_FORM,
          open: true,
          kind: "agency-service",
          parentId: service.id,
          versionId: version?.id ?? "",
          title: agencyServiceNameLabel(
            service.service_key,
            service.service_name,
            t,
          ),
          name: version
            ? priceVersionDisplayName(version) ||
              `${service.service_name} · ${catalogDate(version.valid_from)}`
            : "",
          netPrice: moneyInputText(version?.unit_price ?? service.unit_price),
          currency: version?.currency ?? service.currency ?? "EUR",
          vatRate: valueToInput(version?.vat_rate ?? service.vat_rate) || "19",
          validFrom: version?.valid_from ?? todayInputDate(),
          validTo: version?.valid_to ?? "",
        }),
      );
    },
    [t],
  );

  const openServicePackagePriceVersion = useCallback(
    (servicePackage: ServicePackage, version?: ServicePackagePriceVersion) => {
      setTaxProfileModal(null);
      setAgencyServiceModal(null);
      setPriceVersionTarget(
        withPriceBaseline({
          ...BLANK_PRICE_VERSION_FORM,
          open: true,
          kind: "service-package",
          parentId: servicePackage.id,
          versionId: version?.id ?? "",
          title: servicePackage.name,
          name: version
            ? priceVersionDisplayName(version) ||
              `${servicePackage.name} · ${catalogDate(version.valid_from)}`
            : "",
          netPrice: moneyInputText(
            version?.base_price_net ?? servicePackage.base_price_net,
          ),
          currency: version?.currency ?? servicePackage.currency ?? "EUR",
          taxProfileId: version
            ? version.tax_profile_id ?? ""
            : activeTaxProfileId(taxProfiles, servicePackage.tax_profile_id),
          validFrom: version?.valid_from ?? todayInputDate(),
          validTo: version?.valid_to ?? "",
        }),
      );
    },
    [taxProfiles],
  );

  return (
    <div className="space-y-4">
      <PageHeader title={t.finance_catalog_title} />

      <IssuerTaxRegistrationBanner />

      {error ? (
        <Banner tone="error" withIcon>
          {error}
        </Banner>
      ) : null}

      <TaxProfilesTableSection
        loading={loading}
        taxProfiles={taxProfiles}
        canManageTaxProfiles={canManageTaxProfiles}
        onCreateTaxProfile={openCreateTaxProfile}
        onEditTaxProfile={openEditTaxProfile}
      />

      <AgencyServicesTableSection
        loading={loading}
        agencyServices={agencyServices}
        servicePackages={servicePackages}
        canManageTaxProfiles={canManageTaxProfiles}
        activeServiceId={
          agencyServiceModal?.mode === "edit" ? agencyServiceModal.id : null
        }
        onAgencyServicesChange={setAgencyServices}
        onError={setError}
        onCreateAgencyService={openCreateAgencyService}
        onEditAgencyService={openEditAgencyService}
        onOpenAgencyServicePriceVersion={openAgencyServicePriceVersion}
        onOpenServicePackagePriceVersion={openServicePackagePriceVersion}
      />

      <ServicePackagesTableSection
        loading={loading}
        servicePackages={servicePackages}
        canManageTaxProfiles={canManageTaxProfiles}
        onCreatePackage={openCreatePackage}
        onEditPackage={openEditPackage}
        onOpenServicePackagePriceVersion={openServicePackagePriceVersion}
      />

      <VatMappingTableSection loading={loading} catalogRows={catalogRows} />

      {priceVersionTarget && canManageTaxProfiles ? (
        <Suspense fallback={null}>
          <LazyPriceVersionDialog
            key={`${priceVersionTarget.kind}:${priceVersionTarget.parentId}:${priceVersionTarget.versionId}`}
            initialForm={priceVersionTarget}
            taxProfiles={taxProfiles}
            onClose={() => setPriceVersionTarget(null)}
            onSaved={async () => {
              setPriceVersionTarget(null);
              await load();
            }}
          />
        </Suspense>
      ) : null}

      {taxProfileModal &&
      canManageTaxProfiles &&
      (taxProfileModal.mode === "create" || selectedTaxProfile) ? (
        <Suspense fallback={null}>
          <LazyTaxProfileSheet
            key={
              taxProfileModal.mode === "create"
                ? "create"
                : `edit:${taxProfileModal.id}`
            }
            profile={selectedTaxProfile}
            onClose={() => setTaxProfileModal(null)}
            onSaved={async () => {
              setTaxProfileModal(null);
              await load();
            }}
          />
        </Suspense>
      ) : null}

      {agencyServiceModal &&
      canManageTaxProfiles &&
      (agencyServiceModal.mode === "create" || selectedAgencyService) ? (
        <Suspense fallback={null}>
          <LazyAgencyServiceSheet
            key={
              agencyServiceModal.mode === "create"
                ? "create"
                : `edit:${agencyServiceModal.id}`
            }
            service={selectedAgencyService}
            onClose={() => setAgencyServiceModal(null)}
            onSaved={async () => {
              setAgencyServiceModal(null);
              await load();
            }}
            onOpenPriceVersion={openAgencyServicePriceVersion}
          />
        </Suspense>
      ) : null}

      {packageModal &&
      canManageTaxProfiles &&
      (packageModal.mode === "create" || selectedServicePackage) ? (
        <Suspense fallback={null}>
          <LazyServicePackageSheet
            key={
              packageModal.mode === "create"
                ? "create"
                : `edit:${packageModal.id}`
            }
            servicePackage={selectedServicePackage}
            taxProfiles={taxProfiles}
            agencyServices={agencyServices}
            onClose={() => setPackageModal(null)}
            onSaved={async () => {
              setPackageModal(null);
              await load();
            }}
            onOpenPriceVersion={openServicePackagePriceVersion}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

export function FinanceCatalogPage() {
  const { user } = useAuth();
  return (
    <ReadOnlyScope active={!hasCapability(user, "company_finance.edit")}>
      <FinanceCatalogPageContent />
    </ReadOnlyScope>
  );
}
