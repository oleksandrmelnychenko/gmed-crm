import { useEffect, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { ExternalLink, LoaderCircle, Search, User } from "lucide-react";

import { imagingPanelText } from "@/components/dicom-viewer/imaging-text";
import { ImagingStudiesPanel } from "@/components/dicom-viewer/imaging-studies-panel";
import { Banner } from "@/components/record-workspace/recipes";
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
    <div className="space-y-4 lg:flex lg:h-full lg:min-h-0 lg:flex-col lg:gap-4 lg:space-y-0">
      <PageHeader title={tx("Снимки", "Bilder")} />
      {failed ? <Banner tone="error" withIcon>{tx("Не удалось загрузить пациентов", "Patienten konnten nicht geladen werden")}</Banner> : null}
      <div className="grid min-h-[620px] overflow-hidden rounded-lg border border-border/70 bg-card lg:min-h-0 lg:flex-1 lg:grid-cols-[380px_minmax(0,1fr)] xl:grid-cols-[420px_minmax(0,1fr)]">
        <aside className="flex min-h-0 flex-col overflow-hidden border-b border-border/70 lg:border-r lg:border-b-0">
          <div className="border-b border-border/70 p-3">
            <div className="relative">
              <Search aria-hidden="true" className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
              <Input
                type="search"
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                placeholder={tx("Поиск пациента", "Patient suchen")}
                aria-label={tx("Поиск пациента", "Patient suchen")}
                className="h-10 rounded-lg bg-field pl-9 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-9 lg:pointer-fine:text-sm"
              />
            </div>
          </div>
          <div className="max-h-[280px] min-h-0 flex-1 overflow-y-auto overscroll-contain p-2 lg:max-h-none" data-testid="imaging-patients">
            {patients === null && !failed ? (
              <div className="flex min-h-36 items-center justify-center text-muted-foreground"><LoaderCircle className="size-5 animate-spin" /></div>
            ) : null}
            {patients?.length === 0 ? (
              <div className="px-3 py-10 text-center text-sm text-muted-foreground">
                {search.trim() ? tx("Ничего не найдено", "Nichts gefunden") : tx("Снимков пока нет", "Noch keine Bilder")}
              </div>
            ) : null}
            <div className="space-y-1">
              {patients?.map((patient) => {
                const selected = active?.id === patient.id;
                return (
                  <button
                    key={patient.id}
                    type="button"
                    aria-current={selected ? "true" : undefined}
                    onClick={() => open(patient)}
                    className={cn(
                      "relative flex min-h-10 w-full min-w-0 items-center gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors pointer-coarse:min-h-11 lg:pointer-fine:min-h-0",
                      selected
                        ? "bg-muted/70 text-foreground before:absolute before:top-1.5 before:bottom-1.5 before:left-0 before:w-[3px] before:rounded-r-full before:bg-[var(--brand)]"
                        : "text-muted-foreground hover:bg-muted/45 hover:text-foreground",
                    )}
                  >
                    <User aria-hidden="true" className="size-3.5 shrink-0" />
                    <span className="min-w-0 flex-1 truncate text-[13px] font-medium">{patient.name || patient.patient_id}</span>
                    <span className="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">{patient.patient_id}</span>
                    <span
                      className="inline-flex shrink-0 items-center rounded-full border border-border/60 bg-background px-1.5 py-0.5 font-mono text-[9px] font-semibold tabular-nums text-foreground"
                      title={tx("Количество исследований", "Anzahl der Untersuchungen")}
                    >
                      {patient.study_count}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        </aside>

        <main className="min-w-0 lg:flex lg:min-h-0 lg:flex-col lg:overflow-hidden">
          {active ? (
            <>
              <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border/70 px-4 py-3.5 sm:px-5">
                <div className="min-w-0">
                  <h2 className="truncate text-base font-semibold text-foreground">{active.name || active.patient_id}</h2>
                  <p className="mt-1 text-xs text-muted-foreground">
                    {[active.patient_id, active.birth_date ? formatAppDate(active.birth_date) : null].filter(Boolean).join(" · ")}
                  </p>
                </div>
                <StaffLink to={`/patients/${active.id}`} className="inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline">
                  {tx("Карта пациента", "Patientenakte")}
                  <ExternalLink aria-hidden="true" className="size-3" />
                </StaffLink>
              </div>
              <div className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain">
                <ImagingStudiesPanel
                  key={active.id}
                  patientId={active.id}
                  patientBirthDate={active.birth_date}
                  canManage
                  canUpload
                  text={imagingPanelText(lang)}
                  className="rounded-none border-0"
                />
              </div>
            </>
          ) : (
            <div className="flex min-h-[420px] items-center justify-center px-6 text-center text-sm text-muted-foreground">
              {tx("Выберите пациента.", "Wählen Sie einen Patienten aus.")}
            </div>
          )}
        </main>
      </div>
    </div>
  );
}
