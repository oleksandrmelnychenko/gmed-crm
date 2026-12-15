import { useEffect, useRef, useState } from "react";

import { Banner, checkboxClass } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select-field";
import { formatRoleLabel } from "@/lib/role-labels";
import { cn } from "@/lib/utils";
import { fetchCallablePeople, refusedUserIds, type CallablePerson } from "@/lib/video-call/api";
import { errorCode } from "@/lib/video-call/call-store";
import type { VideoCallStaffTexts, VideoCallTexts } from "@/lib/video-call/texts";
import { canPick, type PickedPerson } from "@/lib/video-call/view-model";

/** Typing pauses this long before `GET /video-calls/callable` runs. */
const SEARCH_DEBOUNCE_MS = 250;

export interface PeoplePickerSelection {
  userIds: string[];
  patientId: string | null;
  /** The ticked portal login, if any (a 423 names it as the refused one). */
  portalUserId: string | null;
  /** Whether that login shows the «Пациент» select (more than one shared patient). */
  portalHasPatientChoice: boolean;
}

/**
 * What a refused «Позвонить» / «Добавить» means for the picker. The server
 * answers with `body.code` (video routes) or `body.error` (the chat's own
 * checks, `patient_context_required`); 423 is the restricted record.
 */
export type CallRefusal =
  | { kind: "refused"; userIds: string[] }
  | { kind: "restricted" }
  | { kind: "patient_required" }
  | { kind: "message"; text: string }
  | { kind: "ended" }
  | { kind: "failed" };

export function callRefusal(error: unknown, texts: VideoCallTexts, staffTexts: VideoCallStaffTexts): CallRefusal {
  const status = typeof error === "object" && error !== null ? (error as { status?: unknown }).status : undefined;
  switch (errorCode(error)) {
    case "video_call_invitees_not_allowed":
      return { kind: "refused", userIds: refusedUserIds(error) };
    case "patient_context_required":
      return { kind: "patient_required" };
    case "video_call_one_patient_only":
      return { kind: "message", text: staffTexts.one_patient_only };
    case "video_call_too_many_people":
      return { kind: "message", text: staffTexts.too_many_people };
    case "video_call_full":
      return { kind: "message", text: texts.call_full };
    case "video_call_already_invited":
      return { kind: "message", text: staffTexts.already_invited };
    case "video_call_not_present":
      return { kind: "message", text: staffTexts.not_present };
    case "video_call_ended":
      return { kind: "ended" };
    default:
      return status === 423 ? { kind: "restricted" } : { kind: "failed" };
  }
}

/** A refusal that came back after its dialog was closed, said in a toast with the dialog's words (`null`: nothing to say). */
export function refusalToast(refusal: CallRefusal, texts: VideoCallTexts, staffTexts: VideoCallStaffTexts): string | null {
  switch (refusal.kind) {
    case "refused":
    case "restricted":
      return staffTexts.not_allowed;
    case "message":
      return refusal.text;
    case "ended":
      return null;
    default:
      return texts.connect_failed;
  }
}

/** `startCall` resolves without a word when it did nothing (busy, superseded): only a pre-join is a success. */
export function startCallSucceeded(snapshot: { phase: string }): boolean {
  return snapshot.phase === "prejoin";
}

export interface VideoCallPeoplePickerViewProps {
  mode: "many" | "one";
  texts: VideoCallStaffTexts;
  lang: "ru" | "de";
  people: CallablePerson[];
  selected: PickedPerson[];
  refused: string[];
  patientRequired: boolean;
  search: string;
  submitLabel: string;
  busy: boolean;
  onSearch(value: string): void;
  onToggle(person: CallablePerson): void;
  onPatient(userId: string, patientId: string): void;
  onSubmit(): void;
  /** A refusal said in words above the button (e.g. one patient only). */
  notice?: string | null;
  /** The list could not be read: the error text and «Повторить». */
  loadError?: string | null;
  retryLabel?: string;
  onRetry?(): void;
}

/** The people picker of «Новый звонок» and «Добавить участника»; all state in props. */
export function VideoCallPeoplePickerView({
  mode,
  texts,
  lang,
  people,
  selected,
  refused,
  patientRequired,
  search,
  submitLabel,
  busy,
  onSearch,
  onToggle,
  onPatient,
  onSubmit,
  notice = null,
  loadError = null,
  retryLabel,
  onRetry,
}: VideoCallPeoplePickerViewProps) {
  const pickedById = new Map(selected.map((person) => [person.userId, person]));
  const refusedIds = new Set(refused);
  return (
    // Not a <form>: Enter in the search box must never ring anybody.
    <div className="grid min-w-0 gap-3">
      <label className="grid gap-1.5">
        <span className="text-[13px] font-medium text-foreground">{texts.search}</span>
        <Input type="search" value={search} maxLength={100} autoComplete="off" onChange={(event) => onSearch(event.target.value)} />
      </label>

      {loadError ? (
        <Banner tone="error">
          <div className="flex flex-wrap items-center gap-2">
            <span>{loadError}</span>
            {onRetry && retryLabel ? (
              <Button type="button" size="sm" variant="outline" onClick={onRetry}>
                {retryLabel}
              </Button>
            ) : null}
          </div>
        </Banner>
      ) : null}

      <ul className="grid max-h-[min(22rem,50dvh)] min-w-0 gap-1 overflow-y-auto">
        {people.map((person) => {
          const picked = pickedById.get(person.id);
          const allowed = canPick(selected, person, mode);
          const patients = person.shared_patients ?? [];
          const isRefused = refusedIds.has(person.id);
          return (
            <li key={person.id} className="grid gap-1.5 rounded-lg border border-border px-3 py-2">
              <label className={cn("flex min-w-0 items-center gap-3", allowed ? "cursor-pointer" : "cursor-not-allowed opacity-60")}>
                <input
                  type="checkbox"
                  className={checkboxClass}
                  checked={Boolean(picked)}
                  disabled={!allowed && !picked}
                  onChange={() => onToggle(person)}
                />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium text-foreground">{person.name}</span>
                  <span className="block truncate text-xs text-muted-foreground">{formatRoleLabel(person.role, lang)}</span>
                </span>
                {isRefused ? <span className="shrink-0 text-xs font-medium text-destructive">{texts.not_allowed}</span> : null}
              </label>
              {picked && patients.length > 1 ? (
                <div className="grid gap-1.5 pl-7">
                  <span className="text-xs font-medium text-foreground">{texts.patient}</span>
                  <SelectField
                    aria-label={texts.patient}
                    aria-invalid={patientRequired && !picked.patientId ? true : undefined}
                    value={picked.patientId ?? ""}
                    className={cn(patientRequired && !picked.patientId && "border-destructive ring-3 ring-destructive/20")}
                    options={patients.map((patient) => ({
                      value: patient.id,
                      label: patient.patient_id ? `${patient.name} (${patient.patient_id})` : patient.name,
                    }))}
                    onValueChange={(value) => onPatient(person.id, value)}
                  />
                </div>
              ) : null}
            </li>
          );
        })}
      </ul>

      {notice ? <Banner tone="error">{notice}</Banner> : null}

      <div className="flex justify-end">
        <Button type="button" disabled={selected.length === 0 || busy} onClick={onSubmit}>
          {submitLabel}
        </Button>
      </div>
    </div>
  );
}

export interface VideoCallPeoplePickerProps {
  mode: "many" | "one";
  texts: VideoCallStaffTexts;
  lang: "ru" | "de";
  excludeUserIds: string[];
  refused: string[];
  patientRequired: boolean;
  submitLabel: string;
  busy: boolean;
  onSubmit(selection: PeoplePickerSelection): void;
  notice?: string | null;
  /** «Произошла ошибка» and «Повторить» for a list that could not be read. */
  loadErrorText: string;
  retryLabel: string;
}

/**
 * The stateful picker: holds the search and the ticked people, and reads
 * `GET /video-calls/callable` 250 ms after typing stops. Ticked people stay
 * listed whatever the search, so a refusal can name them.
 */
export function VideoCallPeoplePicker({
  mode,
  texts,
  lang,
  excludeUserIds,
  refused,
  patientRequired,
  submitLabel,
  busy,
  onSubmit,
  notice = null,
  loadErrorText,
  retryLabel,
}: VideoCallPeoplePickerProps) {
  const [search, setSearch] = useState("");
  const [found, setFound] = useState<CallablePerson[]>([]);
  const [loadFailed, setLoadFailed] = useState(false);
  const [reload, setReload] = useState(0);
  const [selected, setSelected] = useState<PickedPerson[]>([]);
  const [pickedPeople, setPickedPeople] = useState<CallablePerson[]>([]);
  const requestSeq = useRef(0);

  useEffect(() => {
    const seq = ++requestSeq.current;
    const timer = window.setTimeout(() => {
      fetchCallablePeople(search.trim())
        .then((people) => {
          if (requestSeq.current !== seq) return;
          setFound(people);
          setLoadFailed(false);
        })
        .catch(() => {
          if (requestSeq.current !== seq) return;
          setLoadFailed(true);
        });
    }, SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [search, reload]);

  const excluded = new Set(excludeUserIds);
  const shownIds = new Set<string>();
  const people: CallablePerson[] = [];
  for (const person of [...pickedPeople, ...found]) {
    if (excluded.has(person.id) || shownIds.has(person.id)) continue;
    shownIds.add(person.id);
    people.push(person);
  }

  const toggle = (person: CallablePerson) => {
    if (selected.some((p) => p.userId === person.id)) {
      setSelected(selected.filter((p) => p.userId !== person.id));
      setPickedPeople(pickedPeople.filter((p) => p.id !== person.id));
      return;
    }
    if (!canPick(selected, person, mode)) return;
    setSelected([...selected, { userId: person.id, isPortal: !person.is_staff, patientId: null }]);
    setPickedPeople([...pickedPeople, person]);
  };

  const submit = () => {
    const portal = selected.find((person) => person.isPortal) ?? null;
    const portalPerson = portal ? pickedPeople.find((person) => person.id === portal.userId) : undefined;
    onSubmit({
      userIds: selected.map((person) => person.userId),
      patientId: portal?.patientId ?? null,
      portalUserId: portal?.userId ?? null,
      portalHasPatientChoice: (portalPerson?.shared_patients?.length ?? 0) > 1,
    });
  };

  return (
    <VideoCallPeoplePickerView
      mode={mode}
      texts={texts}
      lang={lang}
      people={people}
      selected={selected}
      refused={refused}
      patientRequired={patientRequired}
      search={search}
      submitLabel={submitLabel}
      busy={busy}
      onSearch={setSearch}
      onToggle={toggle}
      onPatient={(userId, patientId) =>
        setSelected(selected.map((person) => (person.userId === userId ? { ...person, patientId } : person)))
      }
      onSubmit={submit}
      notice={notice}
      loadError={loadFailed ? loadErrorText : null}
      retryLabel={retryLabel}
      onRetry={() => setReload(reload + 1)}
    />
  );
}
