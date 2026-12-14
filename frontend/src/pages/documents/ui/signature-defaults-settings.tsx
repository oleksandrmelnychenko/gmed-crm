import { useEffect, useRef, useState, type FormEvent } from "react";
import { LoaderCircle, Pencil, Plus, UsersRound } from "lucide-react";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { useLang } from "@/lib/i18n";
import { fetchSignatureDefaults, saveSignatureDefaults, validSigners, type Signer } from "../data/document-signature-api";
import { runWithErrorHandling } from "../model/async-runner";
import { SignatureSignerFields } from "./signature-signer-fields";

type DraftSignerRow = {
  key: string;
  signer: Signer;
};

let draftRowCounter = 0;

function toDraftRows(signers: Signer[]): DraftSignerRow[] {
  return signers.map((signer) => {
    draftRowCounter += 1;
    return { key: `default-signer-${draftRowCounter}`, signer };
  });
}

export function SignatureDefaultsSettings() {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [saved, setSaved] = useState<Signer[]>([]);
  const [draftRows, setDraftRows] = useState<DraftSignerRow[]>([]);
  const [loading, setLoading] = useState(true);
  const [editing, setEditing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const [notice, setNotice] = useState(false);
  const [revision, setRevision] = useState(0);
  const saving = useRef(false);

  const draft = draftRows.map((row) => row.signer);

  useEffect(() => {
    let cancelled = false;
    void fetchSignatureDefaults()
      .then((value) => {
        if (!cancelled) {
          setSaved(value.signers);
          setDraftRows(toDraftRows(value.signers));
          setError(false);
        }
      })
      .catch(() => {
        if (!cancelled) setError(true);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [revision]);

  async function save(event: FormEvent) {
    event.preventDefault();
    if (saving.current) return;
    saving.current = true;
    setBusy(true);
    setError(false);
    setNotice(false);
    await runWithErrorHandling(
      async () => {
        const next = await saveSignatureDefaults(draft);
        setSaved(next.signers);
        setDraftRows(toDraftRows(next.signers));
        setEditing(false);
        setNotice(true);
      },
      () => {
        setError(true);
      },
      () => {
        saving.current = false;
        setBusy(false);
      },
    );
  }

  const add = () =>
    setDraftRows((current) => [
      ...current,
      ...toDraftRows([{ first_name: "", last_name: "", email: "", role: "agency" }]),
    ]);
  const draftInvalid = draft.length > 0 && !validSigners(draft);
  const draftUnchanged = JSON.stringify(saved) === JSON.stringify(draft);
  const saveHint = draftInvalid
    ? tx(
        "Чтобы сохранить, укажите у каждого представителя имя, фамилию и действующий адрес e-mail; адреса не должны повторяться.",
        "Zum Speichern bitte für jede Vertretung Vorname, Nachname und eine gültige E-Mail-Adresse angeben; Adressen dürfen sich nicht wiederholen.",
      )
    : draftUnchanged
      ? tx("Изменений нет — сохранять нечего.", "Keine Änderungen – nichts zu speichern.")
      : "";
  return (
    <section className="min-w-0 overflow-hidden rounded-lg border border-border/70 bg-card">
      <div className="flex items-center justify-between gap-2 border-b border-border/60 bg-muted/20 px-3.5 py-2.5">
        <AdminSectionTitle icon={UsersRound}>
          {tx("Представители GMED", "GMED-Vertretungen")}
        </AdminSectionTitle>
      </div>
      <form onSubmit={(event) => void save(event)}>
        <div className="space-y-3 p-3.5">
          {loading ? (
            <p role="status" className="flex items-center gap-2 text-xs text-muted-foreground">
              <LoaderCircle className="size-4 animate-spin" />
              {tx("Загрузка…", "Wird geladen…")}
            </p>
          ) : editing ? (
            <>
              {draftRows.map((row, index) => (
                <SignatureSignerFields
                  key={row.key}
                  signer={row.signer}
                  index={index}
                  agencyOnly
                  disabled={busy}
                  onChange={(patch) =>
                    setDraftRows((current) =>
                      current.map((item) =>
                        item.key === row.key
                          ? { ...item, signer: { ...item.signer, ...patch } }
                          : item,
                      ),
                    )
                  }
                  onRemove={() =>
                    setDraftRows((current) =>
                      current.filter((item) => item.key !== row.key),
                    )
                  }
                />
              ))}
              {draftRows.length < 5 ? (
                <Button type="button" variant="outline" size="sm" disabled={busy} onClick={add}>
                  <Plus className="size-3.5" />
                  {tx("Добавить представителя", "Vertretung hinzufügen")}
                </Button>
              ) : null}
            </>
          ) : saved.length ? (
            <div className="grid gap-2">
              {saved.map((signer) => (
                <div
                  key={signer.email}
                  className="min-w-0 rounded-md border border-border/60 bg-muted/15 px-3 py-2"
                >
                  <p className="break-words text-sm font-medium">
                    {signer.first_name} {signer.last_name}
                  </p>
                  <p className="break-all text-xs leading-5 text-muted-foreground">
                    {signer.email}
                  </p>
                </div>
              ))}
            </div>
          ) : !error ? (
            <p className="rounded-md bg-muted/30 px-3 py-2 text-xs leading-5 text-muted-foreground">
              {tx(
                "Представители пока не настроены. Их можно указать здесь или вручную в запросе подписи.",
                "Noch keine Vertretungen hinterlegt. Sie können diese hier oder direkt in einer Signaturanfrage eintragen.",
              )}
            </p>
          ) : null}
          {notice ? (
            <p role="status" className="text-xs text-emerald-700">
              {tx(
                "Представители сохранены для новых запросов.",
                "Vertretungen für neue Anfragen gespeichert.",
              )}
            </p>
          ) : null}
          {error ? (
            <p role="alert" className="text-xs leading-5 text-destructive">
              {tx(
                "Не удалось загрузить или сохранить представителей. Проверьте данные и повторите.",
                "Vertretungen konnten nicht geladen oder gespeichert werden. Angaben prüfen und erneut versuchen.",
              )}
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center justify-end gap-2 border-t border-border/60 bg-muted/20 px-3.5 py-3">
          {editing ? (
            <>
              {saveHint ? (
                <p
                  role="status"
                  className="mr-auto min-w-0 basis-full text-xs leading-5 text-muted-foreground sm:basis-0 sm:grow"
                  data-testid="signature-defaults-save-hint"
                >
                  {saveHint}
                </p>
              ) : null}
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={busy}
                onClick={() => {
                  setDraftRows(toDraftRows(saved));
                  setEditing(false);
                  setError(false);
                }}
              >
                {tx("Отменить изменения", "Änderungen verwerfen")}
              </Button>
              <Button
                type="submit"
                size="sm"
                disabled={busy || draftInvalid || draftUnchanged}
              >
                {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {tx("Сохранить представителей", "Vertretungen speichern")}
              </Button>
            </>
          ) : error ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={loading}
              onClick={() => {
                setLoading(true);
                setRevision((value) => value + 1);
              }}
            >
              {tx("Повторить", "Erneut versuchen")}
            </Button>
          ) : (
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={loading}
              onClick={() => {
                setDraftRows(
                  toDraftRows(
                    saved.length
                      ? saved
                      : [{ first_name: "", last_name: "", email: "", role: "agency" }],
                  ),
                );
                setEditing(true);
                setNotice(false);
              }}
            >
              <Pencil className="size-3.5" />
              {tx("Настроить представителей", "Vertretungen einrichten")}
            </Button>
          )}
        </div>
      </form>
    </section>
  );
}
