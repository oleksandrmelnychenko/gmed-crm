import { useEffect, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { ExternalLink, LoaderCircle, Search } from "lucide-react";

import { imagingPanelText } from "@/components/dicom-viewer/imaging-text";
import { ImagingStudiesPanel } from "@/components/dicom-viewer/imaging-studies-panel";
import { StaffLink } from "@/components/staff-link";
import { PageHeader } from "@/components/ui-shell";
import { Input } from "@/components/ui/input";
import { apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

interface ImagingPatient {
  id: string;
  patient_id: string;
  name: string;
  birth_date: string | null;
  study_count: number;
  last_study_date: string | null;
}

export function ImagingPage() {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [params, setParams] = useSearchParams();
  const [search, setSearch] = useState("");
  const [patients, setPatients] = useState<ImagingPatient[] | null>(null);
  const [failed, setFailed] = useState(false);
  // Kept apart from the list: a new search must not close what is open.
  const [chosen, setChosen] = useState<ImagingPatient | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    const query = search.trim();
    const timer = window.setTimeout(() => {
      apiFetch<{ items: ImagingPatient[] }>(`/imaging/patients${query ? `?search=${encodeURIComponent(query)}` : ""}`, {
        signal: controller.signal,
        forceFresh: true,
      })
        .then(({ items }) => {
          setPatients(items);
          setFailed(false);
        })
        .catch(() => {
          if (!controller.signal.aborted) setFailed(true);
        });
    }, query ? 250 : 0);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [search]);

  const wanted = params.get("patient");
  const active = patients?.find((patient) => patient.id === wanted)
    ?? (chosen && chosen.id === wanted ? chosen : null)
    ?? (wanted ? null : patients?.[0] ?? null);

  const open = (patient: ImagingPatient) => {
    setChosen(patient);
    setParams({ patient: patient.id }, { replace: true });
  };

  return (
    <div className="space-y-4">
      <PageHeader title={tx("Снимки", "Bilder")} />
      {failed ? <p role="alert" className="text-sm text-destructive">{tx("Не удалось загрузить пациентов", "Patienten konnten nicht geladen werden")}</p> : null}
      <div className="grid items-start gap-4 lg:grid-cols-[300px_minmax(0,1fr)]">
        <section className="overflow-hidden rounded-xl border border-border/70 bg-card">
          <div className="relative border-b border-border/60 p-2.5">
            <Search aria-hidden="true" className="pointer-events-none absolute top-1/2 left-5 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input
              type="search"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder={tx("Поиск пациента", "Patient suchen")}
              aria-label={tx("Поиск пациента", "Patient suchen")}
              className="h-9 rounded-lg bg-field pl-8"
            />
          </div>
          <ul className="max-h-64 divide-y divide-border/50 overflow-y-auto lg:max-h-[calc(100dvh-240px)]" data-testid="imaging-patients">
            {patients === null && !failed ? (
              <li className="flex justify-center py-8 text-muted-foreground"><LoaderCircle className="size-5 animate-spin" /></li>
            ) : null}
            {patients?.length === 0 ? (
              <li className="px-3 py-6 text-center text-sm text-muted-foreground">
                {search.trim() ? tx("Ничего не найдено", "Nichts gefunden") : tx("Снимков пока нет", "Noch keine Bilder")}
              </li>
            ) : null}
            {patients?.map((patient) => (
              <li key={patient.id}>
                <button
                  type="button"
                  aria-current={active?.id === patient.id ? "true" : undefined}
                  onClick={() => open(patient)}
                  className={cn("flex w-full items-center gap-3 px-3 py-2 text-left hover:bg-muted/50", active?.id === patient.id && "bg-primary/10")}
                >
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-medium text-foreground">{patient.name || patient.patient_id}</span>
                    <span className="block truncate text-xs text-muted-foreground">
                      {[patient.patient_id, patient.last_study_date ? formatAppDate(patient.last_study_date) : null].filter(Boolean).join(" · ")}
                    </span>
                  </span>
                  <span className="shrink-0 rounded-full border border-border/60 px-2 py-0.5 font-mono text-[11px] tabular-nums text-muted-foreground">
                    {patient.study_count}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>

        {active ? (
          <div className="min-w-0 space-y-2.5">
            <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
              <h2 className="text-base font-semibold text-foreground">{active.name || active.patient_id}</h2>
              <span className="text-xs text-muted-foreground">
                {[active.patient_id, active.birth_date ? formatAppDate(active.birth_date) : null].filter(Boolean).join(" · ")}
              </span>
              <StaffLink to={`/patients/${active.id}`} className="ml-auto inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline">
                {tx("Карта пациента", "Patientenakte")}
                <ExternalLink aria-hidden="true" className="size-3" />
              </StaffLink>
            </div>
            <ImagingStudiesPanel
              key={active.id}
              patientId={active.id}
              patientBirthDate={active.birth_date}
              canManage
              canUpload
              text={imagingPanelText(lang)}
            />
          </div>
        ) : null}
      </div>
    </div>
  );
}
