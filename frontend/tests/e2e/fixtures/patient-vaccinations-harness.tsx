import { createRoot } from "react-dom/client";
import { PatientVaccinationsSection } from "../../../src/pages/patients/ui/sections/patient-vaccinations-section";
import { ensureLangLoaded, getLang } from "../../../src/lib/i18n";
import { Toaster } from "../../../src/components/ui/toast";
import "../../../src/index.css";
import type { AllDoctorOption } from "../../../src/pages/patients/data/patient-clinical";
import type { ProviderSummary } from "../../../src/pages/providers/model/types";

// A synthetic directory: one clinic with one doctor.
const providers = [
  { id: "prov-1", name: "Praxis am Park", parent_provider_id: null, provider_type: "medical" },
] as unknown as ProviderSummary[];
const allDoctors = [
  { id: "doc-1", name: "Muster", title: "Dr.", fachbereich: null, provider_id: "prov-1", provider_name: "Praxis am Park" },
] as unknown as AllDoctorOption[];

// The app loads the UI language before it mounts (main.tsx); so does this entry.
await ensureLangLoaded(getLang());

const params = new URLSearchParams(location.search);
const canManage = params.get("edit") !== "false";
const opened: string[] = [];
(window as unknown as { __openedDocuments: string[] }).__openedDocuments = opened;

createRoot(document.getElementById("root")!).render(
  <>
    <main className="p-4">
      <PatientVaccinationsSection
        patientId="patient-vaccination-test"
        canManage={canManage}
        lang={getLang()}
        onOpenDocument={(id) => opened.push(id)}
        providers={providers}
        allDoctors={allDoctors}
      />
    </main>
    <Toaster />
  </>,
);
