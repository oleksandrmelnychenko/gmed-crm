import React from "react";
import { createRoot } from "react-dom/client";
import "../../../src/index.css";
import { DocumentReviewStatus } from "../../../src/pages/documents/ui/document-review-status";
import { ensureLangLoaded, getLang } from "../../../src/lib/i18n";

// The app loads the UI language before it mounts (main.tsx); so does this entry.
await ensureLangLoaded(getLang());

createRoot(document.getElementById("root")!).render(<main className="p-4"><h1>Предварительный расчёт медицинских расходов</h1><DocumentReviewStatus documentId="review-fixture" /></main>);
