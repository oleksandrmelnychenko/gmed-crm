import { useRef, useState, type FormEvent } from "react";
import { CircleCheck, LoaderCircle, Search, ShieldAlert } from "lucide-react";

import { Banner } from "@/components/ui-shell";
import { StatusChip } from "@/components/ui/status-chip";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { formatAppDate } from "@/lib/app-time-zone";
import { formatUiText, useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { sanctionsApi, type ManualCheckKind, type ManualCheckResult } from "./api";
import { ListEntryDetails } from "./list-entry-details";
import { scorePercent } from "./model";

const KINDS: ManualCheckKind[] = ["bank", "organisation", "person"];

/** Any name against the EU list, without a lead or a patient; nothing is stored or blocked. */
export function ManualCheckTab() {
  const { t, lang } = useLang();
  const [kind, setKind] = useState<ManualCheckKind>("bank");
  const [name, setName] = useState("");
  const [firstName, setFirstName] = useState("");
  const [birthDate, setBirthDate] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [answer, setAnswer] = useState<{ asked: string; result: ManualCheckResult } | null>(null);
  const runRef = useRef(0);

  const forget = () => {
    runRef.current += 1;
    setAnswer(null);
    setError("");
    setBusy(false);
  };
  const labels: Record<ManualCheckKind, string> = {
    bank: t.sanctions_field_bank,
    organisation: t.sanctions_field_entity,
    person: t.sanctions_check_person,
  };
  const person = kind === "person";
  const ready = Boolean(name.trim() && (!person || firstName.trim()));

  const check = async (event: FormEvent) => {
    event.preventDefault();
    if (!ready || busy) return;
    forget();
    const run = runRef.current;
    setBusy(true);
    try {
      const result = await sanctionsApi.manualCheck({
        kind,
        name: name.trim(),
        first_name: person ? firstName.trim() : null,
        date_of_birth: person && birthDate ? birthDate : null,
      });
      if (runRef.current === run) setAnswer({ asked: person ? `${firstName.trim()} ${name.trim()}` : name.trim(), result });
    } catch (checkError) {
      if (runRef.current === run) setError(checkError instanceof Error && checkError.message ? checkError.message : t.sanctions_live_error);
    } finally {
      if (runRef.current === run) setBusy(false);
    }
  };

  const result = answer?.result;
  return (
    <div className="space-y-3" data-testid="sanctions-manual-check">
      <form className="space-y-3 rounded-xl border border-border/60 bg-card p-3.5 sm:p-4" onSubmit={(event) => void check(event)}>
        <div role="group" aria-label={t.sanctions_tab_check} className="flex w-fit max-w-full gap-0.5 overflow-x-auto rounded-lg bg-muted p-0.5">
          {KINDS.map((option) => (
            <button
              key={option}
              type="button"
              aria-pressed={kind === option}
              className={cn(
                "min-h-9 shrink-0 rounded-md px-3 text-sm text-muted-foreground transition-colors hover:text-foreground pointer-coarse:min-h-11",
                kind === option && "bg-card font-medium text-foreground shadow-sm",
              )}
              onClick={() => {
                setKind(option);
                forget();
              }}
            >
              {labels[option]}
            </button>
          ))}
        </div>
        <div className="flex flex-wrap items-end gap-2">
          {person ? (
            <label className="grid min-w-40 flex-1 gap-1 text-xs font-medium text-muted-foreground">
              {t.sanctions_check_first_name}
              <Input className="bg-field" value={firstName} maxLength={200} autoComplete="off" onChange={(event) => { setFirstName(event.target.value); forget(); }} />
            </label>
          ) : null}
          <label className="grid min-w-52 flex-[2] gap-1 text-xs font-medium text-muted-foreground">
            {person ? t.sanctions_check_last_name : t.sanctions_check_name}
            <Input className="bg-field" value={name} maxLength={200} autoComplete="off" onChange={(event) => { setName(event.target.value); forget(); }} />
          </label>
          {person ? (
            <label className="grid gap-1 text-xs font-medium text-muted-foreground">
              {t.sanctions_field_dob}
              <Input type="date" className="bg-field" value={birthDate} onChange={(event) => { setBirthDate(event.target.value); forget(); }} />
            </label>
          ) : null}
          <Button type="submit" disabled={!ready || busy}>
            {busy ? <LoaderCircle className="animate-spin" /> : <Search />}
            {t.sanctions_check_submit}
          </Button>
        </div>
      </form>

      {error ? <Banner tone="error">{error}</Banner> : null}
      {result?.status === "unavailable" ? <Banner tone="warning">{t.sanctions_live_unavailable}</Banner> : null}
      {result?.status === "too_general" ? <Banner tone="warning">{t.sanctions_check_too_general}</Banner> : null}
      {answer && result?.status === "clear" ? (
        <div role="status" className="flex flex-wrap items-center gap-2 rounded-xl border border-border/60 bg-card p-3.5">
          <StatusChip tone="success"><CircleCheck className="size-3.5" aria-hidden />{formatUiText(t.sanctions_live_clear, { date: result.list_version_date ? formatAppDate(result.list_version_date) : "—" })}</StatusChip>
          <span className="min-w-0 break-words text-sm font-medium">{answer.asked}</span>
        </div>
      ) : null}
      {answer && result?.status === "possible_match" ? (
        <>
          <div role="status" className="flex flex-wrap items-center gap-2 rounded-xl border border-border/60 bg-card p-3.5">
            <StatusChip tone="warning"><ShieldAlert className="size-3.5" aria-hidden />{formatUiText(t.sanctions_check_matches, { count: result.matches.length })}</StatusChip>
            <span className="min-w-0 break-words text-sm font-medium">{answer.asked}</span>
          </div>
          {result.matches.map((match) => (
            <article key={match.entry.logical_id} className="space-y-3 rounded-xl border border-border/60 bg-card p-3.5 sm:p-4" data-testid="sanctions-manual-match">
              <header className="flex flex-wrap items-center gap-2">
                <h3 className="min-w-0 break-words text-sm font-semibold">{match.matched_name}</h3>
                <span className="text-xs text-muted-foreground">{t.sanctions_field_score}: {scorePercent(match.score)}</span>
              </header>
              <ListEntryDetails entry={match.entry} dob={match.dob} listVersionDate={result.list_version_date} t={t} lang={lang} />
            </article>
          ))}
        </>
      ) : null}
    </div>
  );
}
