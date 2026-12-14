export type InterpreterProfile = Record<string, unknown>;

export type InterpreterRecord = {
  id: string;
  name: string;
  email: string;
  role: string;
  is_active: boolean;
  profile_source?: "user" | "standalone";
  profile: InterpreterProfile;
  profile_updated_at: string | null;
};

export type CreatedInterpreterUser = {
  id: string;
  name: string;
  email: string;
  role: string;
  is_active: boolean;
};

export type InterpreterOperations = {
  summary: Record<string, unknown>;
  patients: Record<string, unknown>[];
  upcoming_appointments: Record<string, unknown>[];
  active_tasks: Record<string, unknown>[];
  recent_reports: Record<string, unknown>[];
  billing_lines: Record<string, unknown>[];
};

export type UploadedProfileDocument = {
  id: string;
  original_filename: string;
  mime_type: string;
  file_size: number;
};

export type CredentialForm = {
  formKey: string;
  credentialType: string;
  title: string;
  issuer: string;
  issuedAt: string;
  expiresAt: string;
  documentUrl: string;
  documentId: string;
  documentName: string;
  notes: string;
};

export type InterpreterProfileForm = {
  gender: string;
  birthDate: string;
  citizenships: string[];
  status: string;
  contractType: string;
  contractStartDate: string;
  contractEndDate: string;
  employmentKind: string;
  phone: string;
  emailSecure: boolean;
  address: string;
  emergencyContact: string;
  workCountries: string;
  workLocations: string;
  languageProfile: string;
  certificates: string;
  credentials: CredentialForm[];
  medicalKnowledge: string;
  trainingHistory: string;
  confidentialityStatus: string;
  confidentialitySignedAt: string;
  confidentialityDocumentUrl: string;
  confidentialityDocumentId: string;
  confidentialityDocumentName: string;
  avvStatus: string;
  avvSignedAt: string;
  avvDocumentUrl: string;
  avvDocumentId: string;
  avvDocumentName: string;
  gdprTrainingAt: string;
  workPermitValidUntil: string;
  hourlyRate: string;
  salaryClass: string;
  bankDetails: string;
  taxNumber: string;
  ustIdnr: string;
  billingStatus: string;
  weeklyCapacityHours: string;
  accessLevel: string;
  autoBlockPolicy: string;
  internalNotes: string;
  equipment: string;
  retentionDeleteAt: string;
  erasureRequestStatus: string;
};

export type CreateInterpreterAccountForm = {
  name: string;
  email: string;
  password: string;
  role: "interpreter" | "teamlead_interpreter";
  status: string;
  contractType: string;
  employmentKind: string;
  createUserAccount: boolean;
};
