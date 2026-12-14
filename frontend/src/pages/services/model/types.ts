import type {
  DensityLevel,
  FilterPredicate,
  SortStack,
} from "@/components/data-table/types";
import type { CreateConciergeServiceInitial } from "@/pages/concierge/create-service-dialog";
import type {
  CreateServiceFormState,
  PatientOption,
  ProviderOption,
  StaffConciergeService,
  StaffOption,
} from "@/pages/concierge/service-form";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";

export type EditServiceFormState = CreateServiceFormState & {
  status: string;
  billingStatus: string;
};

export type ConciergeServiceUpdatePayload = Partial<{
  provider_id: string | null;
  provider_service_id: string | null;
  taxonomy_node_id: string | null;
  assigned_concierge_id: string | null;
  service_kind: string;
  title: string;
  status: string;
  billing_status: string;
  booking_reference: string | null;
  vendor_name: string | null;
  vendor_contact: string | null;
  starts_at: string | null;
  ends_at: string | null;
  cost_estimate: number | null;
  actual_cost: number | null;
  quantity: number;
  unit_price: number | null;
  currency: string;
  service_notes: string | null;
  patient_visible_note: string | null;
  billing_notes: string | null;
  details: Record<string, string | number>;
}>;

export type StaffServicesPageState = {
  items: StaffConciergeService[];
  loading: boolean;
  refreshing: boolean;
  error: string;
  version: number;
  search: string;
  mineOnly: boolean;
  taxonomyNodeId: string;
  filterPredicates: FilterPredicate[];
  sortStack: SortStack;
  density: DensityLevel;
  hiddenColumns: string[];
  frozenColumns: string[];
  selectedServiceId: string | null;
  patients: PatientOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  conciergeStaff: StaffOption[];
  lookupError: string;
  lookupsLoading: boolean;
  createOpen: boolean;
  createInitial: CreateConciergeServiceInitial | null;
};

export type StaffServicesPageAction =
  | { type: "patch"; value: Partial<StaffServicesPageState> }
  | { type: "update"; updater: (state: StaffServicesPageState) => StaffServicesPageState }
  | { type: "bump-version" }
  | { type: "lookups-start" }
  | {
      type: "lookups-success";
      patients: PatientOption[];
      providers: ProviderOption[];
      taxonomyNodes: ProviderTaxonomyNode[];
      conciergeStaff: StaffOption[];
    }
  | { type: "lookups-error"; message: string }
  | { type: "services-load-start" }
  | { type: "services-load-success"; items: StaffConciergeService[] }
  | { type: "services-load-error"; message: string }
  | { type: "create-success"; created: StaffConciergeService }
  | { type: "update-success"; updated: StaffConciergeService };
