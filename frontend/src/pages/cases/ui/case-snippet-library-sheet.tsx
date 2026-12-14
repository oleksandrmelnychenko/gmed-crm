import { startTransition, useEffect, useMemo, useState, type FormEvent } from "react";
import { LoaderCircle, NotebookPen, NotebookTabs } from "lucide-react";

import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  checkboxClass,
  selectClass as selectClassName,
  textareaClass as textareaClassName,
} from "@/components/ui-shell";
import { appDateKey } from "@/lib/app-time-zone";
import { useLang, useLanguageBound } from "@/lib/i18n";
import { CASE_SNIPPET_CATEGORY_VALUES } from "@/lib/i18n/catalogs/cases-clinical";
import { cn } from "@/lib/utils";
import {
  CASE_TEXT_SNIPPET_PLACEHOLDERS,
  renderCaseTextSnippet,
} from "../../cases.snippets";

import { fetchCaseTextSnippets, saveCaseTextSnippet } from "../data/case-api";
import { runWithErrorHandling } from "../model/async-runner";
import {
  bannerText,
  caseText,
  isKnownSnippetCategory,
  snippetCategoryLabel,
  toOptionalText,
} from "../model/case-page-helpers";
import type { CaseTextSnippet } from "../model/types";
import { Banner, Field, Panel } from "./case-page-primitives";

type CaseTextSnippetFormState = {
  id: string;
  label: string;
  category: string;
  body: string;
  is_active: boolean;
};

type CaseSnippetLibrarySheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
};

const DEFAULT_CASE_TEXT_SNIPPET_FORM: CaseTextSnippetFormState = {
  id: "",
  label: "",
  category: "general",
  body: "",
  is_active: true,
};

const SNIPPET_LANGUAGE_HELPERS = {
  snippetCategoryLabel,
};

export function CaseSnippetLibrarySheet({
  open,
  onOpenChange,
}: CaseSnippetLibrarySheetProps) {
  const { t } = useLang();
  const { snippetCategoryLabel: formatSnippetCategoryLabel } = useLanguageBound(
    SNIPPET_LANGUAGE_HELPERS,
  );
  const [snippets, setSnippets] = useState<CaseTextSnippet[]>([]);
  const [snippetsBusy, setSnippetsBusy] = useState(true);
  const [snippetsError, setSnippetsError] = useState("");
  const [snippetVersion, setSnippetVersion] = useState(0);
  const [snippetForm, setSnippetForm] = useState<CaseTextSnippetFormState>(
    DEFAULT_CASE_TEXT_SNIPPET_FORM,
  );
  const [snippetSaveBusy, setSnippetSaveBusy] = useState(false);
  const [snippetSaveError, setSnippetSaveError] = useState("");

  const snippetPreviewContext = useMemo(
    () => ({
      patientName: "",
      patientPid: "",
      caseId: "",
      caseUuid: "",
      hauptanfragegrund: "",
      zuweiser: "",
      today: appDateKey(),
    }),
    [],
  );

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;

    void fetchCaseTextSnippets({ signal })
      .then((items) => {
        if (signal.aborted) return;
        startTransition(() => {
          setSnippets(items);
          setSnippetsError("");
          setSnippetsBusy(false);
        });
      })
      .catch((error: unknown) => {
        if (signal.aborted) return;
        setSnippetsError(
          bannerText(error, caseText("cases_failed_to_load_text_snippets")),
        );
        setSnippetsBusy(false);
      });

    return () => {
      controller.abort();
    };
  }, [snippetVersion]);

  function openNewSnippet() {
    setSnippetSaveError("");
    setSnippetForm(DEFAULT_CASE_TEXT_SNIPPET_FORM);
  }

  function openEditSnippet(snippet: CaseTextSnippet) {
    setSnippetSaveError("");
    setSnippetForm({
      id: snippet.id,
      label: snippet.label,
      category: snippet.category,
      body: snippet.body,
      is_active: snippet.is_active,
    });
  }

  async function handleSaveSnippet(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSnippetSaveBusy(true);
    setSnippetSaveError("");

    await runWithErrorHandling(
      async () => {
        await saveCaseTextSnippet(snippetForm.id, {
          label: snippetForm.label,
          category: toOptionalText(snippetForm.category) ?? "general",
          body: snippetForm.body,
          is_active: snippetForm.is_active,
        });
        setSnippetForm(DEFAULT_CASE_TEXT_SNIPPET_FORM);
        setSnippetsBusy(true);
        setSnippetsError("");
        setSnippetVersion((current) => current + 1);
      },
      (error) => {
        setSnippetSaveError(
          bannerText(error, caseText("cases_failed_to_save_text_snippet")),
        );
      },
      () => {
        setSnippetSaveBusy(false);
      },
    );
  }

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full overflow-y-auto border-l border-border p-0 sm:max-w-[960px]"
      >
        <AdminSheetScaffold
          icon={NotebookTabs}
          title={t.cases_snippets_title}
          description={t.cases_snippets_description}
          className="h-full"
        >
          {snippetsError ? <Banner tone="error">{snippetsError}</Banner> : null}
          <div className="grid gap-6 lg:grid-cols-[1.15fr,0.85fr]">
            <Panel
              icon={NotebookTabs}
              title={t.cases_snippets_title}
              action={
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="rounded-lg"
                  onClick={openNewSnippet}
                >
                  {t.cases_snippets_new}
                </Button>
              }
            >
              {snippetsBusy ? (
                <div className="flex items-center gap-2 text-sm text-muted-foreground">
                  <LoaderCircle className="size-4 animate-spin" />
                  {t.common_loading}
                </div>
              ) : snippets.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  {t.cases_snippets_empty}
                </p>
              ) : (
                <div className="max-h-[26rem] space-y-3 overflow-y-auto pr-1">
                  {snippets.map((snippet) => (
                    <button
                      key={snippet.id}
                      type="button"
                      className={cn(
                        "w-full rounded-xl border p-4 text-left transition [content-visibility:auto] [contain-intrinsic-size:auto_96px]",
                        snippetForm.id === snippet.id
                          ? "border-sky-300 bg-sky-50"
                          : "border-border bg-card hover:border-border",
                      )}
                      onClick={() => openEditSnippet(snippet)}
                    >
                      <div className="flex items-start justify-between gap-3">
                        <div>
                          <p className="text-sm font-semibold text-foreground">
                            {snippet.label}
                          </p>
                          <p className="text-xs text-muted-foreground">
                            {formatSnippetCategoryLabel(snippet.category)}
                          </p>
                        </div>
                        <Badge
                          variant="secondary"
                          className={
                            snippet.is_active
                              ? "bg-emerald-100 text-emerald-700"
                              : "bg-muted text-muted-foreground"
                          }
                        >
                          {snippet.is_active ? t.common_active : t.common_inactive}
                        </Badge>
                      </div>
                      <p className="mt-2 whitespace-pre-wrap break-words text-xs text-muted-foreground">
                        {snippet.body}
                      </p>
                    </button>
                  ))}
                </div>
              )}
            </Panel>
            <Panel
              icon={NotebookPen}
              title={snippetForm.id ? t.common_edit : t.cases_snippets_new}
            >
              <form
                onSubmit={(event) => void handleSaveSnippet(event)}
                className="space-y-4"
              >
                {snippetSaveError ? (
                  <Banner tone="error">{snippetSaveError}</Banner>
                ) : null}
                <Field label={t.cases_snippets_label} required>
                  <Input
                    value={snippetForm.label}
                    onChange={(event) =>
                      setSnippetForm((current) => ({
                        ...current,
                        label: event.target.value,
                      }))
                    }
                    className="h-10 rounded-xl bg-field"
                  />
                </Field>
                <Field label={t.cases_snippets_category}>
                  <NativeComboboxSelect
                    value={snippetForm.category || "general"}
                    onChange={(event) =>
                      setSnippetForm((current) => ({
                        ...current,
                        category: event.target.value,
                      }))
                    }
                    className={selectClassName}
                  >
                    {CASE_SNIPPET_CATEGORY_VALUES.map((category) => (
                      <option key={category} value={category}>
                        {formatSnippetCategoryLabel(category)}
                      </option>
                    ))}
                    {snippetForm.category &&
                    !isKnownSnippetCategory(snippetForm.category) ? (
                      <option value={snippetForm.category}>
                        {formatSnippetCategoryLabel(snippetForm.category)}
                      </option>
                    ) : null}
                  </NativeComboboxSelect>
                </Field>
                <Field label={t.cases_snippets_body} required>
                  <textarea
                    value={snippetForm.body}
                    onChange={(event) =>
                      setSnippetForm((current) => ({
                        ...current,
                        body: event.target.value,
                      }))
                    }
                    className={textareaClassName}
                    rows={8}
                  />
                </Field>
                <label className="flex items-center gap-3 rounded-lg border border-border/60 bg-muted/25 px-3 py-2 text-sm text-foreground">
                  <input
                    type="checkbox"
                    className={checkboxClass}
                    checked={snippetForm.is_active}
                    onChange={(event) =>
                      setSnippetForm((current) => ({
                        ...current,
                        is_active: event.target.checked,
                      }))
                    }
                  />
                  {t.cases_snippets_active}
                </label>
                <div className="rounded-xl border border-dashed border-border bg-card p-3">
                  <p className="text-xs font-semibold text-muted-foreground">
                    {t.cases_snippets_preview}
                  </p>
                  <p className="mt-2 whitespace-pre-wrap text-sm text-foreground">
                    {renderCaseTextSnippet(
                      snippetForm.body,
                      snippetPreviewContext,
                    ) || t.cases_snippets_empty}
                  </p>
                </div>
                <code className="block rounded-xl bg-card px-3 py-2 text-[11px] text-muted-foreground">
                  {CASE_TEXT_SNIPPET_PLACEHOLDERS.join(" · ")}
                </code>
                <div className="flex justify-end gap-2">
                  <Button
                    type="button"
                    variant="outline"
                    className="rounded-lg"
                    onClick={() => onOpenChange(false)}
                  >
                    {t.common_cancel}
                  </Button>
                  <Button
                    type="submit"
                    className="h-9 rounded-lg px-3.5"
                    disabled={snippetSaveBusy}
                  >
                    {snippetSaveBusy ? (
                      <LoaderCircle className="size-4 animate-spin" />
                    ) : null}
                    {t.cases_snippets_save}
                  </Button>
                </div>
              </form>
            </Panel>
          </div>
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}

export default CaseSnippetLibrarySheet;
