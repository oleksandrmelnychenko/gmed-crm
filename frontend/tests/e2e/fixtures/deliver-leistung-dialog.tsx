import { createRoot } from "react-dom/client";
import { LocalizationProvider } from "@mui/x-date-pickers/LocalizationProvider";

import "../../../src/index.css";
import { AppAdapterDayjs } from "../../../src/lib/app-date-adapter";
import { DeliverLeistungDialog } from "../../../src/pages/orders/ui/deliver-leistung-dialog";
import { ensureLangLoaded, getLang } from "../../../src/lib/i18n";

// The app loads the UI language before it mounts (main.tsx); so does this entry.
await ensureLangLoaded(getLang());

// «Дата оказания» of a delivered service (QA 2026-11-30 E-1). Synthetic ids only.
localStorage.setItem("gmed_lang", "ru");
createRoot(document.getElementById("root")!).render(
  <LocalizationProvider dateAdapter={AppAdapterDayjs} adapterLocale="ru">
    <DeliverLeistungDialog
      orderId="c0000000-0000-0000-0000-000000000301"
      leistung={{
        id: "d0000000-0000-0000-0000-000000000301",
        name: "Сопровождение консьержа",
        correctDate: "2026-01-15",
      }}
      lang="ru"
      onClose={() => undefined}
      onDelivered={() => undefined}
    />
  </LocalizationProvider>,
);
