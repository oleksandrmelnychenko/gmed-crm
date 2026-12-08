import { ArrowDown, ArrowUp, Eye, Info, Plus, Trash2, FileStack, Paperclip, Mails } from "lucide-react";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Banner, StatusBadge } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { addDaysToDateKey, appDateKey } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { OnboardingSignatureManifest } from "./onboarding-signature-manifest";
import {
  CONSENT_CHOICE_REASONS, blockingWarning, packageMinimumLevel, packageWarnings, requiredAttachmentTemplates,
  signatureErrorText, type PackageCandidate, type PackageCandidates, type PackageWarning, type SignatureLevel,
} from "../data/document-signature-api";

export type PackageSelection = {
  paperSignedDocumentIds?: string[];
  documentIds: string[];
  attachments: Record<string, string>;
  level: SignatureLevel;
  expiresOn: string;
  message: string;
  language: string;
};

export const emptyPackageSelection = (documentId: string, language = "de"): PackageSelection => ({
  documentIds: [documentId], attachments: {}, level: "QES", expiresOn: "", message: "", language,
});

const languageNames: Record<string, [string, string]> = {
  de: ["Немецкий", "Deutsch"], en: ["Английский", "Englisch"], fr: ["Французский", "Französisch"], it: ["Итальянский", "Italienisch"],
};

function attachmentLabel(template: string, tx: (ru: string, de: string) => string) {
  return template === "privacy_information"
    ? tx("Информация о защите данных (ст. 13/14 DSGVO)", "Datenschutzinformation (Art. 13/14 DSGVO)")
    : tx("Предварительный расчёт медицинских расходов", "Vorläufige medizinische Kostenkalkulation");
}

function warningText(warning: PackageWarning, tx: (ru: string, de: string) => string) {
  switch (warning.kind) {
    case "no_frames": return tx("Нет поля для подписи — Skribble разместит подпись сам.", "Kein Unterschriftsfeld – Skribble platziert die Signatur selbst.");
    case "pending_elsewhere": return tx("Уже отправлен на подпись в другом запросе.", "Bereits in einer anderen Anfrage zur Unterschrift versendet.");
    case "ineligible":
      // The consent form without the patient's own choice of its options (2026-10-12).
      if (warning.reason && CONSENT_CHOICE_REASONS.has(warning.reason)) return signatureErrorText(warning.reason, tx);
      return tx("Недоступен для подписи (архив, старая версия или уже подписан).", "Nicht signierbar (archiviert, frühere Version oder bereits unterschrieben).");
    case "electronic_form_excluded": return tx("Электронная форма исключена законом — только бумажная подпись.", "Elektronische Form gesetzlich ausgeschlossen – nur Papierunterschrift.");
    case "too_large": return tx("Пакет больше 18 МБ — уберите документы или отправьте их отдельно.", "Das Paket ist größer als 18 MB – entfernen Sie Dokumente oder versenden Sie sie einzeln.");
    case "too_many": return tx("Не больше 10 документов в одном пакете.", "Höchstens 10 Dokumente pro Paket.");
    case "policy_conflict": return tx("Документы плательщика и внутренние документы GMED нельзя объединять с другими документами.", "Unterlagen des Zahlers und interne GMED-Dokumente lassen sich nicht mit anderen Dokumenten kombinieren.");
  }
}

const sizeLabel = (bytes: number | null) => bytes == null ? "" : bytes >= 1024 * 1024 ? `${(bytes / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;

/** Selected documents in order, the attachments the package needs and the
 * blocking problems, derived from one selection (also used by the panel). */
export function resolvePackage(candidates: PackageCandidates | null, selection: PackageSelection) {
  const byId = new Map((candidates?.documents ?? []).map(document => [document.id, document]));
  const selected = selection.documentIds.flatMap(id => byId.get(id) ? [byId.get(id)!] : []);
  const companions = requiredAttachmentTemplates(selected);
  const orderIds = new Set(selected.filter(document => document.companion === "cost_estimate").map(document => document.order_id));
  const attachmentOptions = Object.fromEntries(companions.map(template => [template, (candidates?.attachments ?? []).filter(attachment =>
    attachment.template === template && (template !== "cost_estimate" || orderIds.has(attachment.order_id)))]));
  // The medical cost calculation exists only for orders with medical work
  // types; a cost estimate whose order has none is sent without it.
  const required = companions.filter(template => template !== "cost_estimate" || attachmentOptions[template].length > 0);
  const withoutCostCalculation = companions.includes("cost_estimate") && !required.includes("cost_estimate");
  // Cost estimates of the single orders in the package that are not in it yet.
  const orderEstimates = selected
    .filter(document => document.template === "single_order" && document.order_id)
    .flatMap(order => {
      const estimates = (candidates?.documents ?? []).filter(document =>
        document.template === "order_cost_estimate" && document.order_id === order.order_id);
      if (estimates.some(estimate => selection.documentIds.includes(estimate.id))) return [];
      const eligible = estimates.find(estimate => !estimate.ineligible_reason && !estimate.paper_signed);
      return eligible ? [{ orderDocumentId: order.id, estimateId: eligible.id }] : [];
    });
  const attachmentIds = required.flatMap(template => {
    const options = attachmentOptions[template] ?? [];
    const chosen = selection.attachments[template] || (options.length === 1 ? options[0].id : "");
    return chosen ? [chosen] : [];
  });
  const warnings = candidates ? packageWarnings(selected, candidates.limits) : [];
  const minimumLevel = packageMinimumLevel(selected.map(document => document.minimum_level));
  const paperConfirmationMissing = selected.filter(document => document.paper_signed && !selection.paperSignedDocumentIds?.includes(document.id));
  const onboardingIncomplete = candidates?.onboarding_manifest?.items.some(item => item.state !== "signed"
    && (item.state !== "ready" || item.pending_elsewhere || !item.document_id || !selection.documentIds.includes(item.document_id))) ?? false;
  return {
    selected, required, attachmentOptions, attachmentIds, warnings, minimumLevel, withoutCostCalculation, orderEstimates,
    complete: selected.length === selection.documentIds.length && attachmentIds.length === required.length,
    blocked: warnings.some(blockingWarning) || onboardingIncomplete || paperConfirmationMissing.length > 0,
    onboardingIncomplete, paperConfirmationMissing,
  };
}

export function SignaturePackageComposer({ documentId, candidates, selection, onChange, previewedDocumentIds, onPreview, disabled }: {
  documentId: string;
  candidates: PackageCandidates;
  selection: PackageSelection;
  onChange: (selection: PackageSelection) => void;
  previewedDocumentIds: string[];
  onPreview?: (id: string, kind: "signing" | "review") => void;
  disabled?: boolean;
}) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;
  const resolved = resolvePackage(candidates, selection);
  const available = candidates.documents.filter(document => !selection.documentIds.includes(document.id));
  const update = (patch: Partial<PackageSelection>) => onChange({ ...selection, ...patch });
  const include = (id: string) => update({ documentIds: [...selection.documentIds, id],
    ...(candidates.documents.find(document => document.id === id)?.paper_signed
      ? { paperSignedDocumentIds: [...new Set([...(selection.paperSignedDocumentIds ?? []), id])] } : {}) });
  const move = (index: number, delta: number) => {
    const next = [...selection.documentIds];
    const [moved] = next.splice(index, 1);
    next.splice(index + delta, 0, moved);
    update({ documentIds: next });
  };
  const presetIds = candidates.preset_document_ids.filter(id => id !== documentId && candidates.documents.some(document => document.id === id && !document.paper_signed && !document.ineligible_reason));
  const presetApplied = presetIds.length > 0 && presetIds.every(id => selection.documentIds.includes(id));
  const { min: minDate, max: maxDate } = expiryDateBounds(candidates.limits.max_expiry_days);
  const documentWarnings = (id: string) => resolved.warnings.filter(warning => warning.document_id === id);

  return <div className="space-y-4">
    {candidates.onboarding_manifest ? <OnboardingSignatureManifest manifest={candidates.onboarding_manifest}
      documentId={documentId} selectedIds={selection.documentIds} paperIds={selection.paperSignedDocumentIds}
      availableIds={candidates.documents.filter(document => !document.ineligible_reason).map(document => document.id)}
      disabled={disabled} onSelect={(documentIds, paperSignedDocumentIds) => update({ documentIds, paperSignedDocumentIds })} /> : null}
    <section aria-label={tx("Документы на подпись", "Dokumente zur Unterschrift")} className="space-y-3 rounded-xl border border-border/70 bg-card p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <AdminSectionTitle icon={FileStack}>{tx("Документы на подпись", "Dokumente zur Unterschrift")}</AdminSectionTitle>
        <StatusBadge tone="neutral">{selection.documentIds.length} / {candidates.limits.max_documents}</StatusBadge>
      </div>
      {presetIds.length > 0 && !presetApplied ? <Button type="button" size="sm" variant="outline" disabled={disabled} onClick={() => update({ documentIds: [...selection.documentIds, ...presetIds.filter(id => !selection.documentIds.includes(id))] })}>
        <Plus className="size-4" />{tx("Добавить предложенный комплект", "Vorgeschlagenes Paket übernehmen")}
      </Button> : null}
      <ol className="space-y-2">
        {selection.documentIds.map((id, index) => {
          const document = candidates.documents.find(candidate => candidate.id === id);
          const previewed = previewedDocumentIds.includes(id);
          return <li key={id} className="rounded-lg border border-border/70 bg-card px-3 py-2.5" data-package-document={id}>
            <div className="flex min-w-0 items-start gap-2">
              <span className="mt-0.5 font-mono text-xs text-muted-foreground">{index + 1}.</span>
              <div className="min-w-0 flex-1 space-y-1">
                <p className="break-words text-sm font-medium text-foreground">{document?.title ?? tx("Документ недоступен", "Dokument nicht verfügbar")}{document ? ` · v${document.version}` : ""}</p>
                <p className="text-[11px] text-muted-foreground">{[index === 0 ? tx("основной документ", "Hauptdokument") : null, sizeLabel(document?.size ?? null), document?.minimum_level === "AES" ? tx("допустима AES", "AES zulässig") : "QES"].filter(Boolean).join(" · ")}</p>
                {documentWarnings(id).map(warning => <div key={warning.kind} className={warning.reason && CONSENT_CHOICE_REASONS.has(warning.reason) ? "flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/40 dark:text-amber-200" : `flex items-start gap-2 text-xs leading-5 ${blockingWarning(warning) ? "text-destructive" : "text-amber-700 dark:text-amber-300"}`}><Info aria-hidden="true" className="mt-0.5 size-4 shrink-0" /><span>{warningText(warning, tx)}</span></div>)}
                {!previewed ? <p className="text-[11px] text-muted-foreground">{tx("Ещё не просмотрен", "Noch nicht angesehen")}</p> : null}
                {document?.paper_signed ? <label className="flex items-start gap-2 text-xs leading-5 text-foreground">
                  <input type="checkbox" className="mt-1 size-4 accent-[var(--brand)]" checked={selection.paperSignedDocumentIds?.includes(id) ?? false} disabled={disabled}
                    onChange={event => update({ paperSignedDocumentIds: event.target.checked ? [...new Set([...(selection.paperSignedDocumentIds ?? []), id])] : (selection.paperSignedDocumentIds ?? []).filter(other => other !== id) })} />
                  {tx("Повторно подписать эту бумажную копию электронно. Исходный скан и его подпись сохранятся.", "Diese Papierkopie zusätzlich elektronisch unterschreiben. Der ursprüngliche Scan und seine Unterschrift bleiben erhalten.")}
                </label> : null}
              </div>
              <div className="flex shrink-0 items-center gap-1">
                {onPreview ? <Button type="button" variant="ghost" size="icon-sm" className="min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0" disabled={disabled} aria-label={`${tx("Просмотреть", "Ansehen")}: ${document?.title ?? id}`} onClick={() => onPreview(id, "signing")}><Eye className="size-3.5" /></Button> : null}
                {index > 1 ? <Button type="button" variant="ghost" size="icon-sm" className="min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0" disabled={disabled} aria-label={tx("Выше", "Nach oben")} onClick={() => move(index, -1)}><ArrowUp className="size-3.5" /></Button> : null}
                {index > 0 && index < selection.documentIds.length - 1 ? <Button type="button" variant="ghost" size="icon-sm" className="min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0" disabled={disabled} aria-label={tx("Ниже", "Nach unten")} onClick={() => move(index, 1)}><ArrowDown className="size-3.5" /></Button> : null}
                {index > 0 ? <Button type="button" variant="ghost" size="icon-sm" className="min-h-10 min-w-10 text-destructive pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0" disabled={disabled} aria-label={`${tx("Убрать из пакета", "Aus dem Paket entfernen")}: ${document?.title ?? id}`} onClick={() => update({ documentIds: selection.documentIds.filter(other => other !== id), paperSignedDocumentIds: selection.paperSignedDocumentIds?.filter(other => other !== id) })}><Trash2 className="size-3.5" /></Button> : null}
              </div>
            </div>
          </li>;
        })}
      </ol>
      {resolved.warnings.filter(warning => !warning.document_id).map(warning => <Banner key={warning.kind} tone="error">{warningText(warning, tx)}</Banner>)}
      {resolved.orderEstimates.map(({ orderDocumentId, estimateId }) => <div key={estimateId} data-package-missing-estimate={orderDocumentId} className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-amber-300/70 bg-amber-50 px-3 py-2 text-xs text-amber-900 dark:border-amber-400/40 dark:bg-amber-400/10 dark:text-amber-200">
        <span>{tx("Смета к заказу (Kostenvoranschlag) не входит в пакет — клиент получит её отдельным приглашением.", "Der Kostenvoranschlag zum Einzelauftrag ist nicht im Paket – der Kunde erhält ihn mit einer eigenen Einladung.")}</span>
        <Button type="button" size="sm" variant="outline" disabled={disabled || selection.documentIds.length >= candidates.limits.max_documents} onClick={() => {
          const next = [...selection.documentIds];
          next.splice(next.indexOf(orderDocumentId) + 1, 0, estimateId);
          update({ documentIds: next });
        }}><Plus className="size-4" />{tx("Добавить смету", "Kostenvoranschlag hinzufügen")}</Button>
      </div>)}
      {resolved.withoutCostCalculation ? <p data-package-without-cost-calculation className="text-xs leading-5 text-amber-700 dark:text-amber-300">{tx(
        "Для заказа этой сметы нет предварительного расчёта медицинских расходов — пакет уйдёт без него.",
        "Zum Auftrag dieses Kostenvoranschlags gibt es keine vorläufige medizinische Kostenkalkulation – das Paket wird ohne sie versendet.",
      )}</p> : null}
      {available.length > 0 && selection.documentIds.length < candidates.limits.max_documents ? <label className="grid content-start gap-1.5 font-mono text-xs font-medium text-foreground/75">{tx("Добавить документ этого пациента/лида", "Dokument dieser Person hinzufügen")}
        <NativeComboboxSelect className="h-9 bg-field text-sm font-sans font-normal text-foreground" value="" disabled={disabled} onChange={event => { const id = event.target.value; if (id) include(id); }}>
          <option value="">{tx("Выберите документ", "Dokument auswählen")}</option>
          {available.map(document => <option key={document.id} value={document.id} disabled={Boolean(document.ineligible_reason)}>{document.title} · v{document.version}{document.pending_elsewhere ? tx(" · уже на подписи", " · bereits versendet") : document.electronic_form_excluded ? tx(" · только на бумаге", " · nur Papierform") : document.ineligible_reason && CONSENT_CHOICE_REASONS.has(document.ineligible_reason) ? tx(" · нет выбора пациента — на бумаге", " · ohne Auswahl des Patienten – Papierform") : document.paper_signed ? tx(" · повторно подписать бумажную копию", " · Papierkopie erneut unterschreiben") : ""}</option>)}
        </NativeComboboxSelect>
      </label> : null}
    </section>

    {resolved.required.length > 0 ? <section aria-label={tx("Приложения для ознакомления", "Anlagen zur Kenntnisnahme")} className="space-y-3 rounded-xl border border-border/70 bg-card p-3">
      <AdminSectionTitle icon={Paperclip}>{tx("Приложения для ознакомления", "Anlagen zur Kenntnisnahme")}</AdminSectionTitle>
      {resolved.required.map(template => {
        const options = resolved.attachmentOptions[template] ?? [];
        const chosen = selection.attachments[template] || (options.length === 1 ? options[0].id : "");
        const label = attachmentLabel(template, tx);
        return <div key={template} className="space-y-1.5">
          <p className="font-mono text-xs font-medium text-foreground/75">{label}</p>
          {options.length ? <div className="flex flex-wrap items-center gap-2">
            <NativeComboboxSelect className="h-9 min-w-0 flex-1 bg-field text-sm" aria-label={label} value={chosen} disabled={disabled} onChange={event => update({ attachments: { ...selection.attachments, [template]: event.target.value } })}>
              <option value="">{tx("Выберите документ", "Dokument auswählen")}</option>
              {options.map(option => <option key={option.id} value={option.id}>{option.title} · v{option.version}</option>)}
            </NativeComboboxSelect>
            <Button type="button" variant="default" size="sm" className="bg-[var(--brand)] text-primary-foreground hover:brightness-95" disabled={!chosen || disabled || !onPreview} onClick={() => onPreview?.(chosen, "review")}><Eye className="size-4" />{tx("Проверить", "Prüfen")}</Button>
          </div> : <Banner tone="error">{tx(`Сначала создайте документ «${label}». Без него пакет не отправляется.`, `Erstellen Sie zuerst das Dokument „${label}“. Ohne dieses wird das Paket nicht versendet.`)}</Banner>}
        </div>;
      })}
    </section> : null}

    <section aria-label={tx("Параметры приглашения", "Einstellungen der Einladung")} className="grid items-start gap-3 rounded-xl border border-border/70 bg-card p-3 sm:grid-cols-2">
      <div className="sm:col-span-2"><AdminSectionTitle icon={Mails}>{tx("Параметры приглашения", "Einstellungen der Einladung")}</AdminSectionTitle></div>
      <label className="grid content-start gap-1.5 font-mono text-xs font-medium text-foreground/75">{tx("Уровень подписи", "Signaturstufe")}
        <NativeComboboxSelect className="h-9 bg-field text-sm font-sans font-normal text-foreground" value={selection.level} disabled={disabled} onChange={event => update({ level: event.target.value as SignatureLevel })}>
          <option value="QES">{tx("QES — квалифицированная (заменяет письменную форму)", "QES – qualifiziert (ersetzt die Schriftform)")}</option>
          <option value="AES" disabled={resolved.minimumLevel === "QES"}>{tx("AES — усиленная (только согласия и сметы)", "AES – fortgeschritten (nur Einwilligungen und Kostenvoranschläge)")}</option>
        </NativeComboboxSelect>
        {resolved.minimumLevel === "QES" ? <span className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-2 font-sans font-normal leading-5 text-amber-900"><Info aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" /><span>{tx("Для договоров и заказов нужна QES (§ 126a BGB).", "Verträge und Aufträge erfordern eine QES (§ 126a BGB).")}</span></span> : null}
      </label>
      <label className="grid content-start gap-1.5 font-mono text-xs font-medium text-foreground/75">{tx("Язык приглашения", "Sprache der Einladung")}
        <NativeComboboxSelect className="h-9 bg-field text-sm font-sans font-normal text-foreground" value={selection.language} disabled={disabled} onChange={event => update({ language: event.target.value })}>
          {candidates.languages.map(language => <option key={language} value={language}>{languageNames[language] ? tx(...languageNames[language]) : language}</option>)}
        </NativeComboboxSelect>
      </label>
      <label className="grid content-start gap-1.5 font-mono text-xs font-medium text-foreground/75">{tx("Подписать до (необязательно)", "Unterschreiben bis (optional)")}
        <input type="date" className="h-10 rounded-md border border-input bg-field px-2 text-base font-sans font-normal text-foreground lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base" min={minDate} max={maxDate} value={selection.expiresOn} disabled={disabled} onChange={event => update({ expiresOn: event.target.value })} />
      </label>
      <label className="grid content-start gap-1.5 font-mono text-xs font-medium text-foreground/75 sm:col-span-2">{tx("Сообщение подписантам (необязательно)", "Nachricht an die Unterzeichnenden (optional)")}
        <textarea className="min-h-16 rounded-md border border-input bg-field px-2 py-1.5 text-base font-sans font-normal text-foreground lg:text-sm pointer-coarse:text-base" maxLength={candidates.limits.max_message_chars} value={selection.message} disabled={disabled} onChange={event => update({ message: event.target.value })} />
        <span className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-2 font-sans font-normal leading-5 text-amber-900"><Info aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" /><span>{tx("Без медицинских данных и диагнозов: письмо уходит по обычной почте. Список документов добавляется автоматически.", "Ohne Gesundheitsdaten oder Diagnosen: Die Nachricht geht per normaler E-Mail. Die Liste der Dokumente wird automatisch ergänzt.")}</span></span>
      </label>
    </section>
  </div>;
}

/**
 * The days a package may expire on: from tomorrow up to the server's limit,
 * counted in Berlin calendar days (UTC was a day behind between midnight and
 * 01:00/02:00 Berlin time).
 */
export function expiryDateBounds(maxExpiryDays: number, now: Date | number = new Date()): { min: string; max: string } {
  const today = appDateKey(now);
  return { min: addDaysToDateKey(today, 1), max: addDaysToDateKey(today, Math.max(1, maxExpiryDays)) };
}

/** End of the chosen day in Berlin, as the server expects an instant. */
export function expiryInstant(expiresOn: string): string | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(expiresOn)) return null;
  return new Date(`${expiresOn}T21:59:00Z`).toISOString();
}

export type { PackageCandidate };
