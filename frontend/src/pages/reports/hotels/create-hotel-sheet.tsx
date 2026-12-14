import { useEffect, useState } from "react";
import { CircleAlert, ContactRound, HousePlus, IdCard, LoaderCircle, MapPin, NotebookPen, Plus, RefreshCw } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { clearApiCache } from "@/lib/api";
import { hasFormChanges } from "@/lib/form-changes";
import type { Lang } from "@/lib/i18n";
import { createProvider, fetchProviderTaxonomy } from "@/pages/providers/data/provider-api";
import { blankProviderForm, toProviderPayload } from "@/pages/providers/model/list-model";
import type { ProviderFormState } from "@/pages/providers/model/types";
import { runWithFinally } from "../model/async-helpers";
import type { HotelDirectoryItem } from "./model";
import { createHotelCopy } from "./copy";

const BLANK_HOTEL_FORM = blankProviderForm("non_medical");

export function CreateHotelSheet({
  lang,
  onClose,
  onCreated,
}: {
  lang: Lang;
  onClose: () => void;
  onCreated: (hotel: HotelDirectoryItem) => void;
}) {
  const labels = createHotelCopy[lang];
  const [form, setForm] = useState<ProviderFormState>(() => blankProviderForm("non_medical"));
  const [taxonomy, setTaxonomy] = useState<string | null>(null);
  const [taxonomyError, setTaxonomyError] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [createdHotel, setCreatedHotel] = useState<HotelDirectoryItem | null>(null);

  useEffect(() => {
    let active = true;
    void fetchProviderTaxonomy("non_medical")
      .then((result) => {
        if (!active) return;
        const node = result.nodes.find(
          (candidate) => candidate.code === "nonmedical_hotels" && candidate.is_active && candidate.is_assignable,
        );
        if (node) {
          setTaxonomy(node.id);
          setTaxonomyError(false);
        } else {
          setTaxonomyError(true);
        }
      })
      .catch(() => {
        if (active) setTaxonomyError(true);
      });
    return () => {
      active = false;
    };
  }, [attempt]);

  const dirty = !createdHotel && (busy || hasFormChanges(form, BLANK_HOTEL_FORM));

  function field(key: keyof ProviderFormState, value: string) {
    setForm((current) => ({ ...current, [key]: value }));
    setError("");
  }

  async function save() {
    if (busy || createdHotel || !taxonomy || !form.name.trim()) return;
    setBusy(true);
    setError("");
    const contacts = ([["phone", form.phone], ["email", form.email]] as const)
      .filter(([, value]) => value.trim())
      .map(([kind, value]) => ({
        id: crypto.randomUUID(),
        contactKind: kind,
        contactType: "work" as const,
        label: "",
        department: "",
        value: value.trim(),
        isPrimary: true,
        notes: "",
      }));
    const payload = toProviderPayload({ ...form, taxonomyNodeId: taxonomy, contacts }, true);
    const trimmedName = form.name.trim();
    const trimmedCity = form.addressCity.trim() || null;
    const trimmedCountry = form.addressCountry.trim() || null;
    await runWithFinally(
      async () => {
        try {
          const created = await createProvider(payload);
          clearApiCache("/providers");
          clearApiCache("/stats/reports/hotels/directory");
          setCreatedHotel({
            id: created.id,
            name: trimmedName,
            city: trimmedCity,
            country: trimmedCountry,
          });
        } catch {
          setError(labels.error);
        }
      },
      () => setBusy(false),
    );
  }

  const sections = [
    {
      icon: IdCard,
      title: lang === "ru" ? "Данные гостиницы" : "Hoteldaten",
      fields: [
        ["name", labels.name, "text"],
        ["legalName", labels.legal, "text"],
      ],
    },
    {
      icon: MapPin,
      title: lang === "ru" ? "Адрес" : "Adresse",
      fields: [
        ["addressSupplement", labels.addressSupplement, "text"],
        ["addressStreet", labels.street, "text"],
        ["addressZip", labels.zip, "text"],
        ["addressCity", labels.city, "text"],
        ["addressCountry", labels.country, "text"],
      ],
    },
    {
      icon: ContactRound,
      title: lang === "ru" ? "Контакты" : "Kontaktdaten",
      fields: [
        ["phone", labels.phone, "tel"],
        ["email", labels.email, "email"],
        ["website", labels.website, "url"],
      ],
    },
  ] as const;

  return (
    <Dialog
      open={!createdHotel}
      dirty={dirty}
      onOpenChange={(open) => {
        if (!open && !busy && !createdHotel) onClose();
      }}
      onOpenChangeComplete={(open) => {
        if (!open && createdHotel) onCreated(createdHotel);
      }}
    >
      <DialogContent className="left-1/2 right-auto top-1/2 bottom-auto flex max-h-[calc(var(--vvh,100dvh)-16px)] w-[calc(100vw-16px)] -translate-x-1/2 -translate-y-1/2 flex-col gap-0 overflow-hidden rounded-xl border-border/70 bg-card p-0 pb-0 shadow-2xl sm:max-h-[calc(var(--vvh,100dvh)-2rem)] sm:w-[calc(100vw-2rem)] sm:max-w-3xl sm:pb-0">
        <DialogHeader className="shrink-0 gap-2 border-b border-border/70 bg-muted/20 px-4 py-3 pr-14">
          <DialogTitle className="flex items-center gap-2.5">
            <SectionHeading icon={HousePlus}>{labels.add}</SectionHeading>
          </DialogTitle>
          <DialogDescription className="text-xs">{labels.type}</DialogDescription>
        </DialogHeader>
        <form
          className="flex min-h-0 flex-1 flex-col"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <div className="min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] bg-muted/10 p-3">
            {sections.map((section) => (
              <section key={section.title} className="overflow-hidden rounded-xl border border-border/70 bg-card">
                <h3 className="flex items-center gap-2.5 border-b border-border/70 bg-muted/15 px-3 py-2 text-sm font-semibold">
                  <SectionHeading icon={section.icon}>{section.title}</SectionHeading>
                </h3>
                <div className="grid gap-3 p-3 sm:grid-cols-2">
                  {section.fields.map(([key, label, type]) => (
                    <label
                      key={key}
                      className={`block min-w-0 space-y-1.5 text-xs font-medium text-muted-foreground ${key === "website" ? "sm:col-span-2" : ""}`}
                    >
                      <span>
                        {label}
                        {key === "name" ? <span className="ml-1 text-destructive">*</span> : null}
                      </span>
                      <Input
                        aria-label={label}
                        className="text-base lg:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base"
                        value={form[key]}
                        onChange={(event) => field(key, event.target.value)}
                        type={type}
                        maxLength={key === "name" ? 255 : 500}
                        required={key === "name"}
                        disabled={busy}
                      />
                    </label>
                  ))}
                </div>
              </section>
            ))}
            <section className="overflow-hidden rounded-xl border border-border/70 bg-card">
              <h3 className="flex items-center gap-2.5 border-b border-border/70 bg-muted/15 px-3 py-2 text-sm font-semibold">
                <SectionHeading icon={NotebookPen}>{labels.notes}</SectionHeading>
              </h3>
              <div className="p-3">
                <textarea
                  aria-label={labels.notes}
                  className="min-h-24 w-full resize-y rounded-lg border border-input bg-field p-3 text-base lg:text-sm pointer-coarse:text-base outline-none focus:border-ring focus:ring-3 focus:ring-ring/35 disabled:opacity-50"
                  maxLength={4000}
                  value={form.notes}
                  disabled={busy}
                  onChange={(event) => field("notes", event.target.value)}
                />
              </div>
            </section>
          </div>
          <footer className="shrink-0 space-y-3 border-t border-border/70 bg-muted/20 px-4 pt-2.5 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
            {error || taxonomyError ? (
              <div
                role="alert"
                className="flex flex-wrap items-center gap-2 rounded-lg border border-destructive/20 bg-destructive/5 px-3 py-2 text-xs text-destructive"
              >
                <CircleAlert className="size-4 shrink-0" />
                <span className="min-w-0 flex-1">{error || labels.taxonomyError}</span>
                {taxonomyError ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="pointer-coarse:min-h-11"
                    onClick={() => {
                      setTaxonomyError(false);
                      setAttempt((value) => value + 1);
                    }}
                  >
                    <RefreshCw className="size-3.5" />
                    {labels.retry}
                  </Button>
                ) : null}
              </div>
            ) : null}
            <div className="flex flex-wrap justify-end gap-2">
              <DialogClose
                render={
                  <Button
                    type="button"
                    variant="outline"
                    className="pointer-coarse:min-h-11"
                    disabled={busy || Boolean(createdHotel)}
                  />
                }
              >
                {labels.cancel}
              </DialogClose>
              <Button
                type="submit"
                className="pointer-coarse:min-h-11"
                disabled={busy || Boolean(createdHotel) || !taxonomy || !form.name.trim()}
              >
                {busy ? <LoaderCircle className="size-4 animate-spin" /> : <Plus className="size-4" />}
                {busy ? labels.saving : labels.save}
              </Button>
            </div>
          </footer>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export default CreateHotelSheet;
