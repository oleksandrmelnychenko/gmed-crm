import { createRoot } from "react-dom/client";
import { PatientVaccinationsSection } from "../../../src/pages/patients/ui/sections/patient-vaccinations-section";
import { ensureLangLoaded, getLang } from "../../../src/lib/i18n";
import { Toaster } from "../../../src/components/ui/toast";
import "../../../src/index.css";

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
      />
    </main>
    <Toaster />
  </>,
);
