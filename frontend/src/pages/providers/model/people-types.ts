import type {
  PersonContact,
  InsuranceProviderItem,
  LinkedPatient,
  ProviderPersonGender,
  ProviderType,
  SpecializationItem,
} from "./types";

export type ProviderPeoplePersonType = "doctor" | "staff";

export type ProviderPeopleCounts = {
  patient_count?: number;
  appointment_count?: number;
  leistung_count?: number;
  concierge_count?: number;
  service_count?: number;
  order_count?: number;
  interaction_count?: number;
  [key: string]: number | undefined;
};

export type ProviderPeopleRow = {
  person_type: ProviderPeoplePersonType;
  person_id: string;
  shared_identity_id: string | null;
  provider_id: string;
  provider_name: string;
  provider_type: ProviderType;
  name: string;
  first_name: string | null;
  last_name: string | null;
  display_name: string | null;
  title: string | null;
  role_code: string | null;
  role_label: string | null;
  role_label_key?: string | null;
  role_name_de?: string | null;
  role_name_ru?: string | null;
  subrole?: string | null;
  website?: string | null;
  address_supplement?: string | null;
  schwerpunkt?: string | null;
  gender: ProviderPersonGender;
  opening_hours: string | null;
  fachbereich: string | null;
  specializations: SpecializationItem[];
  insurance_providers: InsuranceProviderItem[];
  languages: string[];
  phone: string | null;
  email: string | null;
  contacts: PersonContact[];
  linked_patients: LinkedPatient[];
  department: string | null;
  status: "active" | "inactive" | "external" | "unknown";
  license_number: string | null;
  licensing_country: string | null;
  licensing_valid_until: string | null;
  notes: string | null;
  counts: ProviderPeopleCounts;
  last_interaction_at: string | null;
};

export type ProviderPeopleResponse = ProviderPeopleRow[];

export type ProviderPeopleFilters = {
  search: string;
  personType: "" | ProviderPeoplePersonType;
  providerId: string;
  providerType: "" | ProviderType;
  taxonomyNodeId: string;
  gender: "" | ProviderPersonGender;
  fachbereich: string;
  specialization: string;
  role: string;
  patientId: string;
  insuranceProvider: string;
  activeOnly: boolean;
};

export const DEFAULT_PROVIDER_PEOPLE_FILTERS: ProviderPeopleFilters = {
  search: "",
  personType: "",
  providerId: "",
  providerType: "",
  taxonomyNodeId: "",
  gender: "",
  fachbereich: "",
  specialization: "",
  role: "",
  patientId: "",
  insuranceProvider: "",
  activeOnly: true,
};

export type ProviderPeoplePatientOption = {
  id: string;
  patient_id: string;
  first_name: string;
  last_name: string;
};
