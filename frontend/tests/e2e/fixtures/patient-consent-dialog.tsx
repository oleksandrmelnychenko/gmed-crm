import { createRoot } from "react-dom/client";
import { MemoryRouter } from "react-router-dom";

import "../../../src/index.css";
import "../../../src/components/app-shell/staff-portal-theme.css";
import { PatientConsentChoicesCard } from "../../../src/pages/patients/ui/sections/patient-consent-choices";
import { ensureLangLoaded, getLang } from "../../../src/lib/i18n";

// The app loads the UI language before it mounts (main.tsx); so does this entry.
await ensureLangLoaded(getLang());

// `?dark` checks the dark tokens.
if (new URLSearchParams(window.location.search).has("dark")) document.documentElement.classList.add("dark");

// The patient card's «Согласия и доверенные лица» block; the spec mocks the API.
createRoot(document.getElementById("root")!).render(
  <MemoryRouter>
    <main className="staff-portal-theme min-h-dvh bg-background p-4 text-foreground">
      <PatientConsentChoicesCard patientId="patient-qa" />
    </main>
  </MemoryRouter>,
);
