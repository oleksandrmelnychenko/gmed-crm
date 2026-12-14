import type { FormEvent, SetStateAction } from "react";
import {
  BookOpen,
  CalendarRange,
  ClipboardList,
  NotebookText,
  Tags,
} from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { ServiceDescriptionEditor } from "@/components/service-description-editor";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  checkboxClass,
  inputClass as shellInputClassName,
  tokens,
} from "@/components/ui-shell";
import type { useLang } from "@/lib/i18n";
import { serviceDescriptionItems, serviceDescriptionText } from "@/lib/service-description";
import { cn } from "@/lib/utils";

import {
  textareaClassName,
  type ContractsPageText,
} from "../../model/contracts-page-helpers";
import type { AgencyServiceFormState } from "../../model/types";
import { Field } from "../shared/contracts-primitives";

export function AgencyServiceSheet({
  open,
  dirty,
  form,
  busy,
  error,
  lang,
  t,
  text,
  onFormChange,
  onOpenChange,
  onClose,
  onSubmit,
}: {
  open: boolean;
  dirty: boolean;
  form: AgencyServiceFormState;
  busy: boolean;
  error: string | null;
  lang: "de" | "ru";
  t: ReturnType<typeof useLang>["t"];
  text: ContractsPageText;
  onFormChange: (nextValue: SetStateAction<AgencyServiceFormState>) => void;
  onOpenChange: (open: boolean) => void;
  onClose: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  return (
    <Sheet
      dirty={form.id ? dirty : undefined}
      requireChanges={Boolean(form.id)}
      open={open}
      onOpenChange={onOpenChange}
    >
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <form className="flex h-full flex-col" onSubmit={onSubmit}>
          <AdminSheetScaffold
            icon={BookOpen}
            title={form.id ? text.editCatalogItem : text.newCatalogItem}
            description={text.catalogHelp}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                error={error}
                submitLabel={form.id ? text.saveCatalogItem : text.createCatalogItem}
                submitting={busy}
                onCancel={onClose}
              />
            }
          >
            <div className="space-y-4 rounded-xl">
              <section className="rounded-lg border border-border/70 bg-card p-5">
                <h2 className={tokens.text.sectionTitle}><SectionHeading icon={ClipboardList}>{text.basicData}</SectionHeading></h2>
                <div className="mt-5 grid gap-4 sm:grid-cols-2">
                  <Field label={text.serviceName} className="sm:col-span-2">
                    <Input
                      required
                      className={shellInputClassName}
                      value={form.serviceName}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, serviceName: event.target.value }))
                      }
                    />
                  </Field>
                  <Field label={lang === "de" ? "Name für die russische Oberfläche" : "Название в русском интерфейсе"} className="sm:col-span-2">
                    <Input
                      className={shellInputClassName}
                      maxLength={160}
                      value={form.nameRu ?? ""}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, nameRu: event.target.value }))
                      }
                    />
                  </Field>
                  <Field label={lang === "de" ? "Beschreibung für die russische Oberfläche" : "Описание в русском интерфейсе"} className="sm:col-span-2">
                    <textarea
                      className={textareaClassName}
                      maxLength={4000}
                      rows={2}
                      value={form.descriptionRu ?? ""}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, descriptionRu: event.target.value }))
                      }
                    />
                  </Field>
                  <Field label={text.unitLabel}>
                    <Input
                      className={shellInputClassName}
                      value={form.unitLabel}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, unitLabel: event.target.value }))
                      }
                    />
                  </Field>
                  <Field label={text.currency}>
                    <Input
                      className={shellInputClassName}
                      value={form.currency}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, currency: event.target.value }))
                      }
                    />
                  </Field>
                </div>
              </section>

              <section className="rounded-lg border border-border/70 bg-card p-5">
                <h2 className={tokens.text.sectionTitle}><SectionHeading icon={Tags}>{text.pricing}</SectionHeading></h2>
                <div className="mt-5 grid gap-4 sm:grid-cols-2">
                  <Field label={text.unitPrice}>
                    <MoneyInput
                      required
                      allowZero
                      className={shellInputClassName}
                      value={form.unitPrice}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, unitPrice: event.target.value }))
                      }
                    />
                  </Field>
                  <Field label={text.vatPercent}>
                    <Input
                      type="number"
                      step="0.01"
                      min="0"
                      max="100"
                      className={shellInputClassName}
                      value={form.vatRate}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, vatRate: event.target.value }))
                      }
                    />
                  </Field>
                </div>
              </section>

              <section className="rounded-lg border border-border/70 bg-card p-5">
                <h2 className={tokens.text.sectionTitle}><SectionHeading icon={CalendarRange}>{text.validityPeriod}</SectionHeading></h2>
                <div className="mt-5 grid gap-4 sm:grid-cols-2">
                  <Field label={t.providers_service_valid_from}>
                    <Input
                      required
                      type="date"
                      className={shellInputClassName}
                      value={form.validFrom}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, validFrom: event.target.value }))
                      }
                    />
                  </Field>
                  <Field label={t.providers_service_valid_to}>
                    <Input
                      type="date"
                      className={shellInputClassName}
                      value={form.validTo}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, validTo: event.target.value }))
                      }
                    />
                  </Field>
                </div>
              </section>

              <section className="rounded-lg border border-border/70 bg-card p-5">
                <h2 className={tokens.text.sectionTitle}><SectionHeading icon={NotebookText}>{text.descriptionStatus}</SectionHeading></h2>
                <div className="mt-5 space-y-4">
                  <ServiceDescriptionEditor
                    items={serviceDescriptionItems(form.descriptionItems, form.description)}
                    onChange={(descriptionItems) => onFormChange((current) => ({
                      ...current, descriptionItems, description: serviceDescriptionText(descriptionItems),
                    }))}
                    lang={lang}
                    disabled={busy}
                  />
                  <label
                    className={cn(
                      "flex items-center gap-3 rounded-lg px-3 py-2 text-sm text-foreground",
                      tokens.surface.mutedCard,
                    )}
                  >
                    <input
                      type="checkbox"
                      checked={form.isActive}
                      onChange={(event) =>
                        onFormChange((current) => ({ ...current, isActive: event.target.checked }))
                      }
                      className={checkboxClass}
                    />
                    {text.itemIsActive}
                  </label>
                  <label
                    className={cn(
                      "flex items-center gap-3 rounded-lg px-3 py-2 text-sm text-foreground",
                      tokens.surface.mutedCard,
                    )}
                  >
                    <input
                      type="checkbox"
                      checked={form.dueInFullOnTermination}
                      onChange={(event) =>
                        onFormChange((current) => ({
                          ...current,
                          dueInFullOnTermination: event.target.checked,
                        }))
                      }
                      className={checkboxClass}
                    />
                    {lang === "de"
                      ? "Bei Kündigung voll fällig (Pauschale)"
                      : "При расторжении оплачивается полностью (паушал)"}
                  </label>
                </div>
              </section>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
