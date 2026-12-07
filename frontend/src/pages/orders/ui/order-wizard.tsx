import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  ChevronDown,
  ClipboardPlus,
  CreditCard,
  FilePlus2,
  FileSignature,
  Files,
  FolderArchive,
  History,
  ListChecks,
  LoaderCircle,
  Plus,
  RefreshCw,
  Save,
  ShieldCheck,
  Timer,
  UserRoundPen,
} from "lucide-react";
import { SectionHeading } from "@/components/ui/section-heading";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Field, textareaClass } from "@/components/ui-shell";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Badge } from "@/components/ui/badge";
import { CountrySelect, countryNameForDisplay } from "@/components/ui/country-select";
import { apiFetch } from "@/lib/api";
import { formatMoneyAmount } from "@/lib/money";
import { useLang } from "@/lib/i18n";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { createContract, createQuote, fetchAgencyServices, fetchContracts } from "@/pages/contracts/data/contracts-api";
import type { AgencyServiceItem, ContractItem } from "@/pages/contracts/model/types";
import { downloadDocumentFile, fetchDocuments, generateDocument, markDocumentSigned } from "@/pages/documents/data/document-api";
import type { DocumentComplianceKind } from "@/pages/documents/data/document-api";
import type { DocumentItem } from "@/pages/documents/model/types";
import type { PatientDetail } from "@/pages/patients/model/list-model";
import { OrderPrepaymentFields } from "./order-prepayment-fields";
import { OrderWizardShell } from "./order-wizard-shell";
import { OrderWizardChecksTable, OrderWizardDocumentsTable, OrderWizardLinesTable, OrderWizardSection } from "./order-wizard-tables";
import { OrderIntakeWorkTypes, intakeSpecializationName, useIntakeWorkTypes } from "./order-intake-work-types";
import { SelectedWorkTypesSummary } from "./order-work-types-summary";
import { OrderExistingContractsTable, OrderPatientDocumentReview } from "./order-patient-document-review";
import { fetchPatientOrderRecheck } from "../data/order-api";
import type { PatientOrderRecheck } from "../model/types";
import { contractUsability, CONTRACT_USABILITY_LABELS } from "../model/order-document-review";
import { createOrderIntake, fetchIntakeFacts, fetchOrderIntake, saveOrderIntake } from "../data/order-intake-api";
import { changedFacts, emptyIntake, formatIntakeDate, intakeTotal, isContractUsable } from "../model/order-intake";
import type { IntakeAction, IntakeDraft, IntakeFacts, IntakeWorkspace } from "../model/order-intake";
import { costEstimateWorkTypeHint, costEstimateWorkTypeStatus } from "../model/cost-estimate-work-types";

const WORK_TYPES_STEP = 1;
const COST_ESTIMATE_WORK_TYPES_REQUIRED = "Select medical work types before creating the preliminary cost calculation";

const STEPS = [
  ["Актуальные данные", "Aktuelle Daten"], ["Новый заказ", "Neuer Auftrag"],
  ["Услуги и стоимость", "Leistungen und Preise"], ["Договор", "Vertrag"],
  ["Документы и подписи", "Dokumente und Unterschriften"], ["Проверка", "Prüfung"],
];
const FACT_LABELS: Record<keyof IntakeFacts, [string, string]> = {
  insurance_type: ["Тип страхования", "Versicherungsart"], insurance_provider: ["Страховая компания", "Versicherung"],
  insurance_number: ["Номер полиса", "Versicherungsnummer"], phone_primary: ["Телефон", "Telefon"], email: ["Email", "E-Mail"],
  address_supplement: ["Доп. строка адреса", "Adresszusatz"],
  address_street: ["Улица и дом", "Straße und Hausnummer"], address_city: ["Город", "Ort"], address_zip: ["Индекс", "Postleitzahl"],
  address_country: ["Страна проживания", "Wohnsitzland"], pep_contract_partner: ["Пациент / партнёр договора — PEP", "Patient / Vertragspartner ist PEP"],
  pep_beneficial_owner: ["Бенефициар — PEP", "Wirtschaftlich Berechtigter ist PEP"],
  pep_office: ["Публичная должность / функция", "Öffentliches Amt / Funktion"], pep_asset_origin: ["Происхождение средств", "Vermögensherkunft"],
  representative_name: ["Представитель (если есть)", "Vertreter (falls vorhanden)"], representative_phone: ["Телефон представителя", "Telefon des Vertreters"],
  representative_authority: ["Основание полномочий", "Vertretungsbefugnis"],
};
const DOC_KINDS = [
  ["framework_contract", "Рамочный договор", "Rahmenvertrag"], ["single_order", "Заказ", "Einzelauftrag"],
  ["order_cost_estimate", "Согласование стоимости", "Kostenvereinbarung"],
  // The VKS lists medical work types only; the agency's Kostenvoranschlag is order_cost_estimate.
  ["cost_estimate", "Предварительный расчёт медицинских расходов", "Vorläufige medizinische Kostenkalkulation"],
  ["privacy_consents", "Согласие на обработку данных", "Datenschutz-Einwilligung"],
  ["confidentiality_release", "Освобождение от врачебной тайны", "Schweigepflichtentbindung"],
  ["consent_data_release_child", "Согласие · ребёнок (оба родителя)", "Einverständniserklärung · Kind (zwei Sorgeberechtigte)"],
  ["consent_data_release_single", "Согласие · ребёнок (единоличная опека)", "Einverständniserklärung · Alleiniges Sorgerecht"],
  ["privacy_information", "Информация о защите данных", "Datenschutzinformation"],
  ["enhanced_due_diligence", "Проверка PEP", "PEP-Prüfung"],
] as const;

function isMinorPatient(birthDate: string | null | undefined): boolean {
  if (!birthDate) return false;
  const parts = birthDate.slice(0, 10).split("-").map(Number);
  if (parts.length !== 3 || parts.some(Number.isNaN)) return false;
  const [year, month, day] = parts;
  const now = new Date();
  let age = now.getFullYear() - year;
  const monthDiff = now.getMonth() + 1 - month;
  if (monthDiff < 0 || (monthDiff === 0 && now.getDate() < day)) age -= 1;
  return age < 18;
}
type CaseOption = { id: string; case_id: string; hauptanfragegrund?: string | null };

export function OrderWizard({ patient, orderId, onClose, onCreated, onSaved, clinicalContent }: {
  patient: PatientDetail; orderId?: string; onClose: () => void;
  onCreated: (orderId: string) => void; onSaved?: () => void; clinicalContent?: ReactNode;
}) {
  const { lang } = useLang();
  const { staffGo } = useStaffNavigate();
  const language = lang === "de" ? 1 : 0;
  const tx = (ru: string, de: string) => language ? de : ru;
  const [requestId] = useState(() => crypto.randomUUID());
  const [data, setData] = useState<IntakeDraft | null>(null);
  const [workspace, setWorkspace] = useState<IntakeWorkspace | null>(null);
  const workspaceRef = useRef<IntakeWorkspace | null>(null);
  const baseline = useRef<IntakeFacts | null>(null);
  const [savedKey, setSavedKey] = useState("");
  const [contracts, setContracts] = useState<ContractItem[]>([]);
  const [catalog, setCatalog] = useState<AgencyServiceItem[]>([]);
  const [cases, setCases] = useState<CaseOption[]>([]);
  const [readiness, setReadiness] = useState<PatientOrderRecheck | null>(null);
  const [documents, setDocuments] = useState<DocumentItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const [error, setError] = useState<string | null>(null);
  const [autoFailed, setAutoFailed] = useState(false);
  const [clinicalOpen, setClinicalOpen] = useState(false);
  const [editingFacts, setEditingFacts] = useState(false);
  const [retry, setRetry] = useState(0);
  const [documentKind, setDocumentKind] = useState<string>("single_order");
  const workCatalog = useIntakeWorkTypes(data?.specialization_ids ?? [], lang);

  const apply = useCallback((next: IntakeWorkspace) => {
    workspaceRef.current = next;
    baseline.current = next.baseline_facts;
    setWorkspace(next); setData(next.data); setSavedKey(JSON.stringify(next.data));
    setReadiness(current => {
      if (!current) return current;
      const updated = { ...current, requires_recheck: true };
      for (const key of ["compliance_ready", "confidentiality_release_ready", "identity_ready", "document_pack_ready"] as const) {
        const check = next.checks.find(item => item.key === key);
        if (check) updated[key] = check.status === "passed";
      }
      const passport = next.checks.find(check => check.key === "passport");
      if (passport && "expiry" in passport) updated.passport_expiry = passport.expiry;
      return updated;
    });
  }, []);

  useEffect(() => {
    let cancelled = false;
    setLoading(true); setError(null);
    void Promise.all([
      orderId ? fetchOrderIntake(orderId) : fetchIntakeFacts(patient.id),
      fetchContracts(`/framework-contracts?patient_id=${patient.id}`),
      fetchAgencyServices("/agency-services?active_only=true"),
      apiFetch<CaseOption[]>(`/patients/${patient.id}/cases`, { forceFresh: true }),
      fetchDocuments(`/documents?patient_id=${patient.id}`),
      fetchPatientOrderRecheck(patient.id, { forceFresh: true }),
    ]).then(([initial, nextContracts, services, nextCases, docs, recheck]) => {
      if (cancelled) return;
      if ("order_id" in initial) apply(initial);
      else { baseline.current = initial.facts; const draft = emptyIntake(initial.facts); setData(draft); setSavedKey(JSON.stringify(draft)); }
      setContracts(nextContracts); setCatalog(services); setCases(nextCases); setDocuments(docs); setReadiness(recheck);
    }).catch((e: unknown) => { if (!cancelled) setError(e instanceof Error ? e.message : "Failed to load order preparation"); })
      .finally(() => { if (!cancelled) setLoading(false); });
    return () => { cancelled = true; };
  }, [apply, orderId, patient.id, retry]);

  const run = useCallback(async (operation: () => Promise<void>) => {
    if (busyRef.current) return;
    busyRef.current = true; setBusy(true); setError(null);
    try { await operation(); setAutoFailed(false); return true; }
    catch (e) { setError(e instanceof Error ? e.message : "Failed to save order preparation"); setAutoFailed(true); return false; }
    finally { busyRef.current = false; setBusy(false); }
  }, []);

  const persist = useCallback(async (draft: IntakeDraft, action: IntakeAction = "save") => {
    let current = workspaceRef.current;
    if (!current) {
      if (!baseline.current) throw new Error("Patient context is not loaded");
      current = await createOrderIntake(patient.id, requestId, baseline.current);
      workspaceRef.current = current;
    }
    const next = await saveOrderIntake(current.order_id, current.revision, draft, action);
    apply(next);
    onSaved?.();
    return next;
  }, [apply, onSaved, patient.id, requestId]);

  const dirty = data !== null && JSON.stringify(data) !== savedKey;
  useEffect(() => {
    if (!data || !dirty || busy || loading || autoFailed) return;
    const timer = window.setTimeout(() => { void run(async () => { await persist(data); }); }, 1200);
    return () => window.clearTimeout(timer);
  }, [autoFailed, busy, data, dirty, loading, persist, run]);

  function patch(patchData: Partial<IntakeDraft>) {
    setData(current => current ? { ...current, ...patchData } : current); setAutoFailed(false);
  }
  function patchFact(key: keyof IntakeFacts, value: string | boolean | null) {
    if (data) patch({ facts: { ...data.facts, [key]: value } });
  }
  async function refreshDocuments() {
    const [docs, nextContracts, recheck] = await Promise.all([fetchDocuments(`/documents?patient_id=${patient.id}`), fetchContracts(`/framework-contracts?patient_id=${patient.id}`), fetchPatientOrderRecheck(patient.id, { forceFresh: true })]);
    setDocuments(docs); setContracts(nextContracts); setReadiness(recheck);
    if (workspaceRef.current) apply(await fetchOrderIntake(workspaceRef.current.order_id));
  }
  async function prepare(draft: IntakeDraft) {
    const saved = await persist(draft, "prepare");
    await createQuote(saved.order_id, {});
    const fresh = await fetchOrderIntake(saved.order_id); apply(fresh);
    return fresh;
  }
  async function generate(kind: string) {
    if (!data) return;
    const prepared = await prepare(data);
    const previous = documents.find(doc => doc.order_id === prepared.order_id && doc.generated_template_id === kind && doc.is_latest_version && doc.status !== "archived");
    const f = data.facts;
    // Only `cost_estimate` supports Russian/English/Spanish; all German legal
    // templates accept `de` only (the server refuses `ru` with 422).
    const templateLanguage = kind === "cost_estimate" ? lang : "de";
    await generateDocument({ template_id: kind, patient_id: patient.id, order_id: prepared.order_id,
      language: templateLanguage, replace_document_id: previous?.id,
      bindings: { period_from: data.date_from, period_to: data.date_to, examination_purpose: data.needs_description,
        aml_enhanced_due_diligence: kind === "enhanced_due_diligence" ? {
          ...data.aml_review, internal_risk_analysis: false, individual_review: true,
          pep_contract_partner: f.pep_contract_partner === true, pep_beneficial_owner: f.pep_beneficial_owner === true,
          pep_office_function: f.pep_office, pep_asset_origin: f.pep_asset_origin,
          high_risk_country_transaction: false, high_risk_country_resident: false,
          unusual_complex_or_large: false, unusual_pattern: false, no_lawful_purpose: false,
        } : undefined },
    });
    await refreshDocuments();
  }

  const step = data?.step ?? 0;
  const specializationById = new Map([...(data?.catalog_snapshot?.specializations ?? []), ...workCatalog.specializations].map(item => [item.id, item]));
  const selectedSpecializations = (data?.specialization_ids ?? []).flatMap(id => { const item = specializationById.get(id); return item ? [item] : []; });
  const workTypeById = new Map([...(data?.catalog_snapshot?.work_types ?? []), ...workCatalog.workTypes].map(item => [item.id, item]));
  const selectedWorkTypes = (data?.selected_work_type_ids ?? []).flatMap(id => { const item = workTypeById.get(id); return item ? [item] : []; });
  const workTypesStepLabel = { ru: STEPS[WORK_TYPES_STEP][0], de: STEPS[WORK_TYPES_STEP][1] };
  const costEstimateHint = costEstimateWorkTypeHint(costEstimateWorkTypeStatus({
    specializationCount: data?.specialization_ids?.length ?? 0,
    availableWorkTypeCount: workCatalog.workTypes.length,
    selectedWorkTypeCount: selectedWorkTypes.length,
    loading: workCatalog.loading,
    failed: Boolean(workCatalog.error),
  }), tx, workTypesStepLabel);
  // The catalog's manual order first; a snapshot service no longer in the active catalog follows.
  const orderCatalogIds = new Set(catalog.map(item => item.id));
  const orderCatalog = [...catalog, ...[...new Map((data?.catalog_snapshot?.services ?? []).map(item => [item.id, item])).values()].filter(item => !orderCatalogIds.has(item.id))];
  const amount = intakeTotal(data?.lines ?? []);
  const amountLabel = formatMoneyAmount(amount);
  const periodLabel = data?.date_from || data?.date_to ? `${formatIntakeDate(data.date_from)} – ${formatIntakeDate(data.date_to)}` : tx("Период не указан", "Zeitraum nicht angegeben");
  const pep = data?.facts.pep_contract_partner === true || data?.facts.pep_beneficial_owner === true;
  const minor = isMinorPatient(patient.birth_date);
  const availableDocKinds = DOC_KINDS.filter(([kind]) => {
    if (kind === "enhanced_due_diligence" && !pep) return false;
    if (minor && (kind === "privacy_consents" || kind === "confidentiality_release")) return false;
    if (!minor && (kind === "consent_data_release_child" || kind === "consent_data_release_single")) return false;
    return true;
  });
  const selectedDocumentKind = availableDocKinds.some(([kind]) => kind === documentKind) ? documentKind : "single_order";
  // The VKS cannot be created without medical work types; agency services never replace them.
  const documentBlockedHint = selectedDocumentKind === "cost_estimate" ? costEstimateHint : null;
  const selectedContract = contracts.find(contract => contract.id === data?.contract_id);
  const factsChanged = data && workspace ? changedFacts(workspace.baseline_facts, data.facts) : [];
  const prettyFact = (key: keyof IntakeFacts, value: string | boolean | null | undefined) => {
    if (value === undefined || value === null || value === "") return tx("Не указано", "Nicht angegeben");
    if (typeof value === "boolean") return value ? tx("Да", "Ja") : tx("Нет", "Nein");
    if (key === "insurance_type") return ({ private: tx("Частная", "Privat"), public: tx("Государственная", "Gesetzlich"), foreign: tx("Иностранная", "Ausländisch"), self_pay: tx("Без страховки / самостоятельно", "Selbstzahler") })[value] ?? value;
    // Stored as an ISO code or a legacy name such as "Germany".
    if (key === "address_country") return countryNameForDisplay(value, lang) || value;
    return value;
  };
  const reviewEvidence = () => void run(async () => {
    if (data && workspaceRef.current) {
      const fresh = await fetchOrderIntake(workspaceRef.current.order_id);
      const docs = await fetchDocuments(`/documents?order_id=${fresh.order_id}`);
      const kinds: Record<string, DocumentComplianceKind> = {
        privacy_consents: "dsgvo",
        consent_data_release_child: "dsgvo",
        consent_data_release_single: "dsgvo",
        confidentiality_release: "confidentiality_release",
        enhanced_due_diligence: "enhanced_due_diligence",
      };
      for (const doc of docs) {
        const kind = kinds[doc.generated_template_id ?? ""];
        if (kind && doc.signed_at && doc.is_latest_version && fresh.current_document_ids.includes(doc.id) && doc.compliance_kind !== kind) {
          await markDocumentSigned(doc.id, kind, doc.signed_at);
        }
      }
      await persist(data, "review_documents");
    }
    await refreshDocuments();
  });
  const patientDocuments = data && readiness ? <OrderPatientDocumentReview readiness={readiness} documents={documents} dateTo={data.date_to} lang={lang} busy={busy}
    onRefresh={reviewEvidence}
    onOpenDocuments={() => void run(async () => { await persist(data); onClose(); staffGo(`/patients/${patient.id}?tab=documents`); })}
    onSaveExpiry={expiry => run(async () => {
      if (dirty) await persist(data);
      await apiFetch(`/patients/${patient.id}/update`, { method: "POST", body: JSON.stringify({ passport_expiry: expiry }) });
      await refreshDocuments();
      onSaved?.();
    })} /> : null;
  const existingContracts = data ? <OrderExistingContractsTable contracts={contracts} selectedId={data.contract_id} lang={lang} busy={busy} onSelect={contract_id => patch({ contract_id })} /> : null;

  return <OrderWizardShell dirty={dirty} busy={busy} loading={loading} disabled={busy || loading || !data}
    onClose={onClose} lang={lang} step={step} steps={STEPS.map(labels => labels[language])}
    onStepChange={index => { if (data) void run(async () => { await persist({ ...data, step: index }); }); }}
    title={workspace?.order_number ?? tx("Новый заказ пациента", "Neuer Patientenauftrag")}
    description={`${patient.first_name} ${patient.last_name} · ${patient.patient_id}`}
    error={error === "API route not found" ? tx("Сервис оформления заказа пока недоступен. Повторите загрузку позже.", "Die Auftragsvorbereitung ist derzeit nicht verfügbar. Bitte laden Sie später erneut.")
      : error === COST_ESTIMATE_WORK_TYPES_REQUIRED ? costEstimateWorkTypeHint("not_selected", tx, workTypesStepLabel) : error}
    footer={<>
      <div className="mb-2 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-[11px] text-muted-foreground">
        <span>{tx("Этап", "Schritt")} {step + 1} {tx("из", "von")} {STEPS.length}</span>
        <span role="status" className="inline-flex items-center gap-1.5">{busy ? <><LoaderCircle className="size-3 animate-spin" />{tx("Сохранение…", "Wird gespeichert…")}</> : dirty ? tx("Есть изменения", "Ungespeicherte Änderungen") : workspace ? <><Check className="size-3 text-emerald-700" />{tx("Черновик сохранён", "Entwurf gespeichert")}</> : ""}</span>
      </div>
      <div className="flex w-full flex-wrap items-center justify-between gap-2 [&_button]:h-9">
      <Button type="button" variant="outline" disabled={busy || !data || step === 0} onClick={() => void run(async () => { if (data) await persist({ ...data, step: step - 1 }); })}><ArrowLeft className="size-3.5" />{tx("Назад", "Zurück")}</Button>
      <div className="flex flex-wrap items-center justify-end gap-2">
      {!data ? <Button type="button" variant="outline" disabled={busy} onClick={onClose}>{tx("Закрыть", "Schließen")}</Button> : null}
      {data ? <Button type="button" variant="outline" disabled={busy} onClick={() => void run(async () => { await persist(data); })}><Save className="size-4" />{tx("Сохранить", "Speichern")}</Button> : null}
      {data && step < 5 ? <Button type="button" disabled={busy} onClick={() => void run(async () => { await persist({ ...data, step: step + 1 }); })}>{tx("Далее", "Weiter")}<ArrowRight className="size-4" /></Button> : null}
      {data && step === 5 ? <Button type="button" disabled={busy || dirty || !workspace || workspace.checks.some(check => check.status === "blocked")}
        onClick={() => void run(async () => { const done = await persist(data, "confirm"); onCreated(done.order_id); })}><Check className="size-4" />{tx("Оформить заказ", "Auftrag bestätigen")}</Button> : null}
      </div>
    </div></>}>
    {autoFailed && workspace ? <Button type="button" variant="outline" disabled={busy} onClick={() => void run(async () => { apply(await fetchOrderIntake(workspace.order_id)); })}><RefreshCw className="size-4" />{tx("Загрузить сохранённую версию", "Gespeicherte Version laden")}</Button> : null}
    {loading ? <p role="status" className="flex gap-2 py-8"><LoaderCircle className="size-4 animate-spin" />{tx("Загрузка…", "Wird geladen…")}</p> : !data ?
      <Button type="button" variant="outline" onClick={() => setRetry(v => v + 1)}><RefreshCw className="size-4" />{tx("Повторить загрузку", "Erneut laden")}</Button> :
      <fieldset disabled={busy} className="min-w-0 space-y-3 disabled:opacity-75">
        {step === 0 ? <>
          {patientDocuments}
          <OrderWizardSection flush icon={FolderArchive} title={tx("Сохранённые договоры пациента", "Gespeicherte Patientenverträge")}>{existingContracts}</OrderWizardSection>
          <OrderWizardSection icon={History} title={tx("Что изменилось с прошлого обращения?", "Was hat sich seit dem letzten Aufenthalt geändert?")}>
            <dl className="grid gap-x-6 sm:grid-cols-2 lg:grid-cols-3">
              {(Object.keys(FACT_LABELS) as (keyof IntakeFacts)[]).filter(key => !["pep_office", "pep_asset_origin"].includes(key) || pep).map(key =>
                <div key={key} className="min-w-0 border-b border-border/50 py-2.5"><dt className="text-xs text-muted-foreground">{FACT_LABELS[key][language]}</dt><dd className="mt-1 break-words text-xs font-medium">{prettyFact(key, data.facts[key])}</dd></div>)}
            </dl>
            <div className="mt-4 flex flex-wrap gap-2">
              <Button type="button" variant="outline" onClick={() => setEditingFacts(value => !value)}>{tx("Изменить сведения", "Angaben ändern")}</Button>
              <Button type="button" onClick={() => void run(async () => { await persist(data, "confirm_facts"); setEditingFacts(false); })}><Check className="size-4" />{factsChanged.length ? tx("Подтвердить изменения", "Änderungen bestätigen") : tx("Данные актуальны", "Angaben sind aktuell")}</Button>
              <Button type="button" variant="outline" onClick={() => void run(async () => {
                if (workspaceRef.current) await persist(data, "reload_facts");
                else { const fresh = await fetchIntakeFacts(patient.id); baseline.current = fresh.facts; patch({ facts: fresh.facts }); }
              })}><RefreshCw className="size-4" />{tx("Загрузить актуальные данные", "Aktuelle Daten laden")}</Button>
            </div>
            {workspace?.facts_confirmed_at ? <p className="mt-3 text-xs text-muted-foreground">{tx("Последнее подтверждение", "Zuletzt bestätigt")}: {formatIntakeDate(workspace.facts_confirmed_at)}</p> : null}
          </OrderWizardSection>
          {editingFacts ? <OrderWizardSection icon={UserRoundPen} title={tx("Обновить данные", "Angaben aktualisieren")}>
            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
              {(Object.keys(FACT_LABELS) as (keyof IntakeFacts)[]).filter(key => !["pep_office", "pep_asset_origin"].includes(key) || pep).map(key =>
                <Field key={key} label={FACT_LABELS[key][language]}>{key.startsWith("pep_") && ["pep_contract_partner", "pep_beneficial_owner"].includes(key) ?
                  <NativeComboboxSelect aria-label={FACT_LABELS[key][language]} disabled={busy} className="h-9 w-full text-xs" value={data.facts[key] === null ? "" : String(data.facts[key])} onChange={event => patchFact(key, event.target.value === "" ? null : event.target.value === "true")}><option value="">{tx("Нужно уточнить", "Noch zu klären")}</option><option value="false">{tx("Нет", "Nein")}</option><option value="true">{tx("Да", "Ja")}</option></NativeComboboxSelect> : key === "insurance_type" ?
                  <NativeComboboxSelect aria-label={FACT_LABELS[key][language]} disabled={busy} className="h-9 w-full text-xs" value={data.facts[key]} onChange={event => patchFact(key, event.target.value)}>{["", "private", "public", "foreign", "self_pay"].map(value => <option key={value} value={value}>{prettyFact(key, value)}</option>)}</NativeComboboxSelect> : key === "address_country" ?
                  <CountrySelect aria-label={FACT_LABELS[key][language]} disabled={busy} className="h-9 w-full text-xs" lang={lang} value={data.facts[key]} onChange={code => patchFact(key, code ?? "")} /> :
                  <Input aria-label={FACT_LABELS[key][language]} value={String(data.facts[key] ?? "")} maxLength={key === "email" || key === "phone_primary" ? 255 : 2000} onChange={event => patchFact(key, event.target.value)} />}</Field>)}
            </div>
            {factsChanged.length ? <div className="mt-4 rounded-lg border border-amber-200 bg-amber-50 p-3 text-sm"><p className="mb-2 font-medium">{tx("Будет изменено в карточке пациента", "Änderungen in der Patientenakte")}</p>{factsChanged.map(key => <p key={key}>{FACT_LABELS[key][language]}: {prettyFact(key, workspace!.baseline_facts[key])} → {prettyFact(key, data.facts[key])}</p>)}</div> : null}
          </OrderWizardSection> : null}
        </> : null}

        {step === 1 ? <><OrderWizardSection icon={ClipboardPlus} title={tx("Новое обращение", "Neuer Behandlungsanlass")}>
          <div className="grid gap-4 sm:grid-cols-2">
            <div className="sm:col-span-2"><Field label={tx("Цель и потребности этого заказа", "Ziel und Bedarf dieses Auftrags")}><textarea className={textareaClass} rows={4} value={data.needs_description} onChange={event => patch({ needs_description: event.target.value })} /></Field></div>
            <Field label={tx("Дата начала", "Beginn")}><Input type="date" value={data.date_from ?? ""} onChange={event => patch({ date_from: event.target.value || null })} /></Field>
            <Field label={tx("Дата окончания", "Ende")}><Input type="date" value={data.date_to ?? ""} min={data.date_from ?? undefined} onChange={event => patch({ date_to: event.target.value || null })} /></Field>
            <div className="sm:col-span-2"><Field label={tx("Клинический эпизод", "Behandlungsfall")}><NativeComboboxSelect aria-label={tx("Клинический эпизод", "Behandlungsfall")} disabled={busy} className="h-9 w-full text-xs" value={data.case_id ?? ""} onChange={event => patch({ case_id: event.target.value || null })}><option value="">{tx("Новый эпизод при оформлении", "Neuer Fall bei Bestätigung")}</option>{cases.map(item => <option key={item.id} value={item.id}>{item.case_id} · {item.hauptanfragegrund}</option>)}</NativeComboboxSelect></Field></div>
          </div>
          {clinicalContent ? <><Button type="button" variant="outline" className="mt-4" aria-expanded={clinicalOpen} onClick={() => setClinicalOpen(value => !value)}>{tx("Медицинские данные и история", "Medizinische Daten und Verlauf")}</Button>{clinicalOpen ? <div className="mt-3 min-w-0">{clinicalContent}</div> : null}</> : <Button type="button" variant="outline" className="mt-4" onClick={() => void run(async () => { await persist(data); onClose(); staffGo(`/patients/${patient.id}?tab=clinical`); })}>{tx("Открыть медицинские данные", "Medizinische Daten öffnen")}</Button>}
        </OrderWizardSection>
          <OrderIntakeWorkTypes data={data} {...workCatalog} lang={lang} disabled={busy} onChange={patch} />
        </> : null}

        {step === 2 ? <>
          <OrderWizardLinesTable lines={data.lines} catalog={orderCatalog} effectiveOn={data.date_from} dateTo={data.date_to} specialties={selectedSpecializations.map(item => item.name_de || item.name_en || item.code)} lang={lang} busy={busy} onChange={lines => patch({ lines })}>
            {data.needs_description ? <div className="rounded-lg border border-amber-200 bg-amber-50/80 px-3 py-2 text-xs text-amber-950">{data.needs_description}</div> : null}
            {selectedWorkTypes.length ? <div className="space-y-2"><h4 className="flex items-center gap-2 text-xs font-semibold"><SectionHeading icon={Timer}>{tx("Виды работ и часы", "Leistungsarten und Stunden")}</SectionHeading></h4><SelectedWorkTypesSummary workTypes={selectedWorkTypes} specializationLabels={new Map(selectedSpecializations.map(item => [item.id, intakeSpecializationName(item, lang)]))} lang={lang} tx={tx} /></div> : null}
          </OrderWizardLinesTable>
          <OrderWizardSection icon={CreditCard} title={tx("Условия оплаты", "Zahlungsbedingungen")}>
            <OrderPrepaymentFields value={data} maxAmount={amount} lang={lang} onChange={patch} />
            <Button type="button" variant="outline" className="h-auto min-h-9 whitespace-normal text-left" onClick={() => void run(async () => { await prepare(data); })}><Save className="size-3.5 shrink-0" />{tx("Сохранить услуги и подготовить смету", "Leistungen speichern und Kostenvoranschlag erstellen")}</Button>
          </OrderWizardSection>
        </> : null}

        {step === 3 ? <OrderWizardSection icon={FileSignature} title={tx("Рамочный договор", "Rahmenvertrag")}>
          <Badge variant="outline" className="border-primary/20 bg-primary/10 text-primary">{periodLabel}</Badge>
          <Field label={tx("Рамочный договор", "Rahmenvertrag")}><NativeComboboxSelect aria-label={tx("Рамочный договор", "Rahmenvertrag")} disabled={busy} className="h-9 w-full text-xs" value={data.contract_id ?? ""} onChange={event => patch({ contract_id: event.target.value || null })}><option value="">{tx("Выберите договор", "Vertrag auswählen")}</option>{contracts.map(contract => <option key={contract.id} value={contract.id}>{contract.contract_number} · {CONTRACT_USABILITY_LABELS[contractUsability(contract)][language]}</option>)}</NativeComboboxSelect></Field>
          {existingContracts}
          {selectedContract ? <p className={`mt-3 text-sm ${isContractUsable(selectedContract) ? "text-emerald-700" : "text-amber-700"}`}>{isContractUsable(selectedContract) ? tx("Договор подписан.", "Der Vertrag ist unterzeichnet.") : tx("Этот договор нельзя использовать: нужен подписанный и не расторгнутый рамочный договор.", "Dieser Vertrag kann nicht verwendet werden: Erforderlich ist ein unterzeichneter, nicht gekündigter Rahmenvertrag.")}</p> : null}
          <details className="group mt-3 rounded-lg border border-border p-3"><summary className="flex cursor-pointer list-none items-center justify-between gap-2 rounded-md focus-visible:outline-2 focus-visible:outline-ring [&::-webkit-details-marker]:hidden"><SectionHeading icon={FilePlus2}>{tx("Создать новый рамочный договор", "Neuen Rahmenvertrag erstellen")}</SectionHeading><ChevronDown aria-hidden="true" className="size-4 shrink-0 text-muted-foreground group-open:rotate-180" /></summary><Button type="button" className="mt-3" onClick={() => void run(async () => {
            const draft = await persist(data);
            const contract = await createContract({ patient_id: patient.id, status: "draft", client_reference: `order-intake:${draft.order_id}:framework` });
            setContracts(await fetchContracts(`/framework-contracts?patient_id=${patient.id}`));
            await persist({ ...draft.data, contract_id: contract.id });
          })}><Plus className="size-4" />{tx("Создать договор", "Vertrag erstellen")}</Button></details>
        </OrderWizardSection> : null}

        {step === 4 ? <>
          {patientDocuments}
          <OrderWizardSection flush icon={FolderArchive} title={tx("Сохранённые договоры пациента", "Gespeicherte Patientenverträge")}>{existingContracts}</OrderWizardSection>
          {pep ? <OrderWizardSection icon={ShieldCheck} title={tx("Актуальная проверка PEP", "Aktuelle PEP-Prüfung")}><div className="grid gap-3 sm:grid-cols-2">{([
            ["risk_reason", "Причина проверки", "Prüfungsgrund"], ["manager_approval_name", "Согласовал руководитель", "Freigabe durch Führungskraft"],
            ["continuous_monitoring", "Порядок дальнейшего контроля", "Laufende Überwachung"], ["reviewer_name", "Проверил", "Geprüft von"],
          ] as const).map(([key, ru, de]) => <Field key={key} label={tx(ru, de)}><Input value={data.aml_review[key]} onChange={event => patch({ aml_review: { ...data.aml_review, [key]: event.target.value } })} /></Field>)}<Field label={tx("Дата проверки", "Prüfdatum")}><Input type="date" value={data.aml_review.review_date ?? ""} onChange={event => patch({ aml_review: { ...data.aml_review, review_date: event.target.value || null } })} /></Field></div></OrderWizardSection> : null}
          <OrderWizardSection flush icon={Files} title={tx("Документы этого заказа", "Dokumente dieses Auftrags")}>
            <div className="flex flex-wrap items-center gap-2 border-b border-border/60 p-2.5">
              <div className="w-full min-w-0 sm:w-80"><NativeComboboxSelect aria-label={tx("Документ для подготовки", "Dokument zur Erstellung")} disabled={busy} className="h-9 w-full text-xs" value={selectedDocumentKind} onChange={event => setDocumentKind(event.target.value)}>
                {availableDocKinds.map(([kind, ru, de]) => <option key={kind} value={kind}>{tx(ru, de)}</option>)}
              </NativeComboboxSelect></div>
              <Button type="button" variant="outline" size="sm" disabled={Boolean(documentBlockedHint)} aria-describedby={documentBlockedHint ? "order-wizard-document-hint" : undefined} onClick={() => void run(async () => generate(selectedDocumentKind))}><Plus className="size-3.5" />{tx("Создать документ", "Dokument erstellen")}</Button>
              <Button type="button" variant="outline" size="sm" className="sm:ml-auto" onClick={reviewEvidence}><RefreshCw className="size-3.5" />{tx("Обновить проверки", "Prüfungen aktualisieren")}</Button>
            </div>
            {documentBlockedHint ? <div id="order-wizard-document-hint" role="status" className="flex flex-wrap items-center gap-2 border-b border-amber-200 bg-amber-50 px-3 py-2.5 text-xs text-amber-900">
              <span className="min-w-0 flex-1">{documentBlockedHint}</span>
              <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => void run(async () => { await persist({ ...data, step: WORK_TYPES_STEP }); })}>{tx("Перейти к видам работ", "Zu den Leistungsarten")}</Button>
            </div> : null}
            <OrderWizardDocumentsTable documents={documents.filter(doc => doc.order_id === workspace?.order_id && doc.is_latest_version && doc.status !== "archived")} currentIds={workspace?.current_document_ids ?? []} lang={lang} busy={busy}
              documentTitle={doc => { const label = DOC_KINDS.find(([kind]) => kind === doc.generated_template_id); return label ? label[language + 1] : doc.auto_name; }}
              onDownload={doc => void run(async () => { await downloadDocumentFile(doc.id, doc.auto_name); })}
              onReview={reviewEvidence}
              // The scan is stored as the signed version with its compliance kind;
              // the preparation re-reads its checks.
              onSigned={() => void run(async () => { await persist(data, "review_documents"); await refreshDocuments(); })}
            />
          </OrderWizardSection>
        </> : null}

        {step === 5 ? <OrderWizardSection icon={ListChecks} title={tx("Проверка перед оформлением", "Prüfung vor Abschluss")}>
          <dl className="grid gap-3 rounded-lg border border-border/60 bg-muted/20 p-3 sm:grid-cols-3 [&_dd]:mt-1 [&_dd]:font-mono [&_dd]:text-sm [&_dd]:font-medium"><div><dt className="text-xs text-muted-foreground">{tx("Период", "Zeitraum")}</dt><dd>{periodLabel}</dd></div><div><dt className="text-xs text-muted-foreground">{tx("Стоимость", "Gesamtpreis")}</dt><dd>{amountLabel}</dd></div><div><dt className="text-xs text-muted-foreground">{tx("Договор", "Vertrag")}</dt><dd>{selectedContract?.contract_number ?? "—"}</dd></div></dl>
          <OrderWizardChecksTable checks={workspace?.checks ?? []} lang={lang} busy={busy} onStepChange={nextStep => void run(async () => { await persist({ ...data, step: nextStep }); })} />
          <Button type="button" variant="outline" className="mt-4" onClick={reviewEvidence}><RefreshCw className="size-4" />{tx("Проверить снова", "Erneut prüfen")}</Button>        </OrderWizardSection> : null}
      </fieldset>}
  </OrderWizardShell>;
}
