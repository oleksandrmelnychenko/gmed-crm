import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { Download, Eye, Files, FileSignature, FileText, LoaderCircle, Info, Mail, Paperclip, Pencil, Plus, Send, ShieldCheck, Trash2, Inbox, FileClock, ServerCog, MailPlus, PencilLine, Briefcase, Users, CircleAlert } from "lucide-react";
import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner, StatusBadge } from "@/components/ui-shell";
import { StatusChip } from "@/components/ui/status-chip";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { ApiRequestError } from "@/lib/api";
import { formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { downloadDocumentFile } from "../data/document-api";
import { runWithErrorHandling } from "../model/async-runner";
import { PaperSignatureSection } from "./paper-signature-section";
import { SignatureConnectionDialog } from "./signature-connection-dialog";
import { SignatureSignerFields } from "./signature-signer-fields";
import { SignatureSigners } from "./signature-signers";
import { SignatureProgressChips } from "./signature-progress-chips";
import { OnboardingSignatureManifest } from "./onboarding-signature-manifest";
import { OutdatedSignatureDocuments } from "./signature-status";
import { signatureSignerProgress } from "./signature-signer-status";
import { SignaturePackageComposer, emptyPackageSelection, expiryInstant, resolvePackage, type PackageSelection } from "./signature-package-composer";
import {
  CONSENT_CHOICE_REASONS, abandonSignatureRequest, combinedSignerPolicy, createSignaturePackage, packageMinimumLevel, downloadSignatureReport, fetchLeadRepresentativeSigners, fetchPackageCandidates, fetchSignatureState, knownClientSigners,
  isSignaturePending, recordPaperSignature, recordSignatureDelivery, resolveSignatureReview, signatureAction, signatureErrorText, signatureFrameCoverage, signatureReasonValid, signerPolicyError,
  validSigners, type DeliveryChannel, type PackageCandidates, type SignatureRequest, type SignatureState, type SignatureStatus, type Signer, type SignerPolicy, type SignerRole,
} from "../data/document-signature-api";

const emptySigner = (role: SignerRole): Signer => ({ first_name: "", last_name: "", email: "", role });
const initialSigners = (policy: SignerPolicy | "conflict" = "flexible") =>
  policy === "client_only"
    ? [emptySigner("client")]
    : policy === "agency_only"
      ? [emptySigner("agency")]
    : policy === "payer_and_agency" || policy === "payer_package"
      ? [emptySigner("payer"), emptySigner("agency")]
    : [emptySigner("client"), emptySigner("agency")];

export function signersForPolicy(suggested: Signer[] | undefined, policy: SignerPolicy | "conflict" = "flexible") {
  const list = suggested ?? [];
  const patientSide = list.filter(signer => signer.role === "client");
  const agencySide = list.filter(signer => signer.role === "agency");
  const payers = list.filter(signer => signer.role === "payer");
  const others = list.filter(signer => !["client", "agency", "payer"].includes(signer.role));
  const orEmpty = (signers: Signer[], role: SignerRole) => signers.length ? signers : [emptySigner(role)];
  if (policy === "client_only") return patientSide.length > 0 ? patientSide : initialSigners("client_only");
  if (policy === "agency_only") return agencySide.length > 0 ? agencySide : initialSigners("agency_only");
  if (policy === "payer_and_agency" || policy === "payer_package") return [...orEmpty(payers, "payer"), ...orEmpty(agencySide, "agency")];
  if (policy === "both_parties") return [...orEmpty(patientSide, "client"), ...others, ...orEmpty(agencySide, "agency")];
  return list.length > 0 ? list : initialSigners(policy);
}

function mergeSuggestions(...groups: (Signer[] | undefined)[]) {
  const seen = new Set<string>();
  return groups.flatMap(group => group ?? []).filter(signer => {
    const key = signer.email.trim().toLowerCase();
    if (!key) return true;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}

const statuses: Record<SignatureStatus, [string, string]> = {
  submitting: ["Отправка приглашений", "Einladungen werden versendet"],
  submission_unknown: ["Проверяем отправку — повторно не отправляйте", "Versand wird geprüft – bitte nicht erneut senden"],
  pending: ["Ожидание подписей", "Unterschriften ausstehend"],
  completed: ["PDF и отчёт сохранены", "PDF und Protokoll gespeichert"],
  needs_review: ["Документ изменился во время подписания — нужна проверка", "Dokument während der Unterschrift geändert – Prüfung erforderlich"],
  declined: ["Подписание отклонено", "Unterschrift abgelehnt"],
  withdrawn: ["Запрос отозван", "Anfrage zurückgezogen"],
  expired: ["Срок запроса истёк", "Anfrage abgelaufen"],
  error: ["Ошибка подписания", "Signatur fehlgeschlagen"],
};

const closedKindLabels: Record<NonNullable<SignatureRequest["closed_kind"]>, [string, string]> = {
  auto_expired: ["Закрыт автоматически: Skribble не подтвердил запрос", "Automatisch geschlossen: Skribble hat die Anfrage nicht bestätigt"],
  abandoned: ["Закрыт сотрудником", "Von Mitarbeitenden geschlossen"],
  review_accepted: ["Подпись принята после проверки", "Unterschrift nach Prüfung anerkannt"],
  review_rejected: ["Подпись отклонена после проверки", "Unterschrift nach Prüfung verworfen"],
};

const deliveryChannels: Record<DeliveryChannel, [string, string]> = {
  skribble: ["Письмо Skribble о завершении", "Abschluss-E-Mail von Skribble"],
  email: ["Наш e-mail", "Eigene E-Mail"],
  portal: ["Портал пациента", "Patientenportal"],
  in_person: ["Лично", "Persönlich übergeben"],
  post: ["Почтой", "Per Post"],
};

const roleLabels: Record<SignerRole, [string, string]> = {
  client: ["Пациент / законный представитель", "Patient/in / gesetzliche Vertretung"],
  minor: ["Несовершеннолетний пациент (по желанию)", "Minderjährige/r Patient/in (optional)"],
  payer: ["Плательщик (принимает расходы)", "Zahler/in"],
  agency: ["Представитель GMED", "GMED-Vertretung"],
  other: ["Другая сторона", "Weitere Partei"],
};

type PendingReasonAction = {
  requestId: string;
  kind: "abandon" | "accept_review" | "reject_review";
  question: string;
};

const ineligibleMessages: Record<string, [string, string]> = {
  pdf_required: ["Для электронной подписи нужен сохранённый PDF. Сначала загрузите PDF-версию документа.", "Für die elektronische Unterschrift wird eine gespeicherte PDF benötigt. Laden Sie zuerst die PDF-Version hoch."],
  document_unavailable: ["Документ архивирован или его файл удалён.", "Das Dokument ist archiviert oder seine Datei wurde gelöscht."],
  document_superseded: ["Это предыдущая версия. Откройте текущую версию документа для подписи.", "Dies ist eine frühere Version. Öffnen Sie die aktuelle Dokumentversion zur Unterschrift."],
  document_already_signed: ["Этот документ уже отмечен как подписанный.", "Dieses Dokument ist bereits als unterzeichnet markiert."],
  informational_document_not_signable: [
    "Это информационный документ: его не подписывают. Он автоматически уходит как приложение для ознакомления вместе с договором, заказом или согласием — отправьте на подпись их.",
    "Dies ist ein Informationsdokument: Es wird nicht unterschrieben. Es geht automatisch als Anlage zur Kenntnisnahme mit dem Vertrag, dem Auftrag oder der Einwilligung mit – senden Sie diese zur Unterschrift.",
  ],
  electronic_form_excluded: ["Для этого документа закон исключает электронную форму — нужна подпись на бумаге.", "Für dieses Dokument ist die elektronische Form gesetzlich ausgeschlossen – Unterschrift auf Papier erforderlich."],
  consent_choice_missing: [
    "В документе нет выбора согласий. Выберите их в кабинете или за клиента в анкете («Заполнить анкету за клиента»), затем создайте документ заново — или используйте бумажную подпись.",
    "Das Dokument enthält keine Auswahl der Einwilligungen. Lassen Sie sie im Kundenkabinett treffen oder tragen Sie sie im Kundenformular für den Kunden ein und erstellen Sie das Dokument neu – oder nutzen Sie die Unterschrift auf Papier.",
  ],
  consent_choice_changed: [
    "Выбор согласий изменился после создания документа (пациентом или исправлением сотрудника) — создайте документ заново или используйте бумажную подпись.",
    "Die Auswahl der Einwilligungen hat sich nach dem Erstellen des Dokuments geändert (durch den Patienten oder eine Korrektur der Mitarbeitenden) – erstellen Sie das Dokument neu oder nutzen Sie die Unterschrift auf Papier.",
  ],
  consent_choice_incomplete: [
    "В сохранённом выборе нет трёх обязательных согласий — такую форму электронно не подписывают. Попросите выбрать заново в кабинете или используйте бумажную подпись.",
    "In der gespeicherten Auswahl fehlen die drei erforderlichen Einwilligungen – so wird das Formular nicht elektronisch unterschrieben. Bitten Sie um eine neue Auswahl im Kundenkabinett oder nutzen Sie die Unterschrift auf Papier.",
  ],
};

function requestTone(status: SignatureStatus) {
  if (status === "completed") return "success" as const;
  if (["declined", "withdrawn", "expired", "error"].includes(status)) return "error" as const;
  return "warning" as const;
}

const pageRange = (start: number | null, count: number | null, tx: (ru: string, de: string) => string) => {
  if (!start || !count) return "";
  return count <= 1 ? tx(`стр. ${start}`, `S. ${start}`) : tx(`стр. ${start}–${start + count - 1}`, `S. ${start}–${start + count - 1}`);
};

export type PackagePreviewSelection = { documents: { id: string; title: string }[]; attachments: { id: string; title: string }[] };

const OPEN_LINK = "min-w-0 max-w-full wrap-anywhere rounded-sm text-left underline decoration-border underline-offset-2 hover:decoration-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring";

export function SignatureRequestMembers({ request, documentId, onPreview }: { request: SignatureRequest; documentId: string; onPreview?: (id: string, kind: "signing" | "review") => void }) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;
  const members = request.members ?? [];
  const packaged = request.is_package && members.length > 1;
  return <>
    {packaged ? <section className="min-w-0 space-y-1.5" data-signature-members>
      <h4><SectionHeading icon={Files}>{tx(`Пакет из ${members.length} документов — один подписанный PDF`, `Paket aus ${members.length} Dokumenten – eine signierte PDF`)}</SectionHeading></h4>
      <ol className="grid grid-cols-[max-content_minmax(0,1fr)_max-content] gap-x-2 divide-y divide-border/60 text-xs leading-5">
        {members.map(member => {
          const current = member.document_id === documentId;
          const pages = pageRange(member.page_start, member.page_count, tx);
          const title = member.accessible ? `${member.title ?? ""}${member.version ? ` · v${member.version}` : ""}` : tx("Документ без доступа", "Dokument ohne Zugriff");
          return <li key={member.document_id} data-signature-member={member.document_id} className="col-span-full grid grid-cols-subgrid items-start py-1.5 text-foreground">
            <span className="text-right tabular-nums text-muted-foreground">{member.position + 1}. </span>
            <div className="min-w-0 space-y-1">
              {member.accessible && onPreview
                ? <button type="button" data-signature-member-open={member.document_id} className={OPEN_LINK} title={tx("Показать этот документ", "Dieses Dokument anzeigen")}
                    onClick={() => onPreview(member.document_id, "signing")}>{title}</button>
                : <span className="wrap-anywhere">{title}</span>}
              {current && <div><StatusBadge tone="info">{tx("этот документ", "dieses Dokument")}</StatusBadge></div>}
            </div>
            {pages && <Badge variant="outline" className="justify-self-end whitespace-nowrap rounded-full font-sans text-[11px] tabular-nums text-muted-foreground">{pages}</Badge>}
          </li>;
        })}
      </ol>
    </section> : null}
    {request.attachments?.length ? <section className="min-w-0 space-y-1.5" data-signature-attachments>
      <h4><SectionHeading icon={Paperclip}>{tx("Для ознакомления", "Zur Kenntnisnahme")}</SectionHeading></h4>
      <ul className="divide-y divide-border/60 text-xs leading-5">
        {request.attachments.map(attachment => (
          <li key={attachment.document_id} className="flex min-w-0 items-start gap-2 py-1.5">
            <FileText aria-hidden="true" className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
            {attachment.title && onPreview
              ? <button type="button" data-signature-attachment-open={attachment.document_id} className={OPEN_LINK} title={tx("Показать этот документ", "Dieses Dokument anzeigen")}
                  onClick={() => onPreview(attachment.document_id, "review")}>{attachment.title}</button>
              : <span className="min-w-0 wrap-anywhere">{attachment.title ?? tx("документ без доступа", "Dokument ohne Zugriff")}</span>}
          </li>
        ))}
      </ul>
    </section> : null}
  </>;
}

type SignaturePanelProps = {
  documentId: string;
  onDone?: () => void;
  onSent?: (testMode: boolean) => void;
  onDirtyChange?: (dirty: boolean) => void;
  onStateChange?: (state: SignatureState) => void;
  onPreviewResult?: (request: SignatureRequest) => void;
  onComposeNew?: () => void;
  onPreviewRelated?: (id: string, kind: "signing" | "review") => void;
  onPackageSelectionChange?: (selection: PackagePreviewSelection) => void;
  previewedDocumentIds?: string[];
  expanded?: boolean;
  previewReady?: boolean;
  prefillSignersFrom?: string;
};

export function previousRequestSigners(state: Pick<SignatureState, "requests"> | null | undefined): Signer[] {
  const last = state?.requests[0];
  return (last?.signers ?? []).map(({ first_name, last_name, email, role }) => ({ first_name, last_name, email, role }));
}

const EMPTY_PREVIEWED_DOCUMENT_IDS: string[] = [];

type SignerRow = {
  key: string;
  signer: Signer;
};

let nextSignerRowSeq = 0;

function toSignerRow(signer: Signer): SignerRow {
  nextSignerRowSeq += 1;
  return { key: `signer-${nextSignerRowSeq}`, signer };
}

function toSignerRows(list: Signer[]): SignerRow[] {
  return list.map(toSignerRow);
}

type DirtyInputs = {
  confirmed: boolean;
  excludedCount: number;
  signersJson: string;
  baselineJson: string;
  selectionJson: string;
  suggestedSelectionJson: string;
};

function buildPackagePreviewSelection(
  nextCandidates: PackageCandidates | null,
  nextSelection: PackageSelection,
): PackagePreviewSelection {
  const nextResolved = resolvePackage(nextCandidates, nextSelection);
  const titleById = new Map<string, string>();
  if (nextCandidates) {
    for (const attachment of nextCandidates.attachments) {
      titleById.set(attachment.id, attachment.title);
    }
    for (const doc of nextCandidates.documents) {
      titleById.set(doc.id, doc.title);
    }
  }
  return {
    documents: nextSelection.documentIds.map((id) => ({ id, title: titleById.get(id) ?? "" })),
    attachments: nextResolved.attachmentIds.map((id) => ({ id, title: titleById.get(id) ?? "" })),
  };
}

export function DocumentSignaturePanel({
  documentId,
  onDone,
  onSent,
  onDirtyChange,
  onStateChange,
  onPreviewResult,
  onComposeNew,
  onPreviewRelated,
  onPackageSelectionChange,
  previewedDocumentIds,
  expanded,
  previewReady,
  prefillSignersFrom,
}: SignaturePanelProps) {
  const resolvedPreviewedDocumentIds = previewedDocumentIds ?? EMPTY_PREVIEWED_DOCUMENT_IDS;
  const isExpanded = expanded ?? false;
  const isPreviewReady = previewReady ?? true;
  const { lang } = useLang();
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;
  const [open, setOpen] = useState(isExpanded);
  const [state, setState] = useState<SignatureState | null>(null);
  const [candidates, setCandidates] = useState<PackageCandidates | null>(null);
  const [candidatesErrorKey, setCandidatesErrorKey] = useState<string | null>(null);
  const [selection, setSelection] = useState<PackageSelection>(() => emptyPackageSelection(documentId));
  const [signerRows, setSignerRows] = useState<SignerRow[]>(() => toSignerRows(initialSigners()));
  const baselineRef = useRef<Signer[] | null>(null);
  const [editingSignerKeys, setEditingSignerKeys] = useState<string[]>([]);
  const [excludedSignerKeys, setExcludedSignerKeys] = useState<string[]>([]);
  const [composeNew, setComposeNew] = useState(false);
  const [confirmed, setConfirmed] = useState(false);
  const [deliveryChannel, setDeliveryChannel] = useState<DeliveryChannel>("skribble");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [forbidden, setForbidden] = useState(false);
  const [revision, setRevision] = useState(0);
  const [awaitingState, setAwaitingState] = useState(false);
  const [submittedRequestId, setSubmittedRequestId] = useState<string | null>(null);
  const [scrollToRequestId, setScrollToRequestId] = useState<string | null>(null);
  const submittedRequest = state?.requests.find(request => request.id === submittedRequestId);
  const waitingForRequest = Boolean(submittedRequestId && !submittedRequest);
  const feedbackRef = useRef<HTMLDivElement>(null);
  const submittedCardRef = useRef<HTMLElement>(null);
  const [refreshCheck, setRefreshCheck] = useState<{ id: string; before?: string } | null>(null);
  const [paperSigned, setPaperSigned] = useState(false);
  const [representativeSigners, setRepresentativeSigners] = useState<Signer[]>([]);
  const [clientPickerOpen, setClientPickerOpen] = useState(false);
  const [pendingReasonAction, setPendingReasonAction] = useState<PendingReasonAction | null>(null);
  const [reasonDraft, setReasonDraft] = useState("");
  const [reasonError, setReasonError] = useState<string | null>(null);
  const busyRef = useRef(false);
  const onDoneRef = useRef(onDone);
  const onSentRef = useRef(onSent);
  const onDirtyChangeRef = useRef(onDirtyChange);
  const onStateChangeRef = useRef(onStateChange);
  const onPackageSelectionChangeRef = useRef(onPackageSelectionChange);
  const previousRequests = useRef<string | null>(null);
  const previousPending = useRef(false);
  const initialized = useRef(false);
  const signersTouched = useRef(false);
  const appliedPolicy = useRef<string>("");
  const stateRef = useRef<SignatureState | null>(null);
  const candidatesRef = useRef<PackageCandidates | null>(null);
  const selectionRef = useRef(selection);
  const signerRowsRef = useRef(signerRows);
  const submittedRequestIdRef = useRef<string | null>(null);
  const lastReportedDirtyRef = useRef(false);
  const dirtyInputsRef = useRef<DirtyInputs>({
    confirmed: false,
    excludedCount: 0,
    signersJson: "",
    baselineJson: "",
    selectionJson: "",
    suggestedSelectionJson: "",
  });

  useEffect(() => { onDoneRef.current = onDone; }, [onDone]);
  useEffect(() => { onSentRef.current = onSent; }, [onSent]);
  useEffect(() => { onDirtyChangeRef.current = onDirtyChange; }, [onDirtyChange]);
  useEffect(() => { onStateChangeRef.current = onStateChange; }, [onStateChange]);
  useEffect(() => { onPackageSelectionChangeRef.current = onPackageSelectionChange; }, [onPackageSelectionChange]);

  const signers = signerRows.map(row => row.signer);
  const excludedSignerKeySet = new Set(excludedSignerKeys);
  const editingSignerKeySet = new Set(editingSignerKeys);
  const selectedSigners = signerRows
    .filter(row => !excludedSignerKeySet.has(row.key))
    .map(row => row.signer);

  const syncDirty = useCallback((patch: Partial<DirtyInputs>) => {
    const next = { ...dirtyInputsRef.current, ...patch };
    dirtyInputsRef.current = next;
    const nextDirty =
      next.confirmed ||
      next.excludedCount > 0 ||
      next.signersJson !== next.baselineJson ||
      next.selectionJson !== next.suggestedSelectionJson;
    if (nextDirty !== lastReportedDirtyRef.current) {
      lastReportedDirtyRef.current = nextDirty;
      onDirtyChangeRef.current?.(nextDirty);
    }
  }, []);

  const emitPackageSelection = useCallback(
    (nextCandidates: PackageCandidates | null, nextSelection: PackageSelection) => {
      onPackageSelectionChangeRef.current?.(
        buildPackagePreviewSelection(nextCandidates, nextSelection),
      );
    },
    [],
  );

  const reconcilePolicySigners = useCallback(
    (
      nextState: SignatureState | null,
      nextCandidates: PackageCandidates | null,
      nextSelection: PackageSelection,
    ) => {
      if (!nextCandidates || signersTouched.current) return;
      const nextResolved = resolvePackage(nextCandidates, nextSelection);
      const nextOthers = nextResolved.selected.filter(document => document.id !== documentId);
      const nextPolicy = combinedSignerPolicy([
        nextState?.signer_policy ?? "flexible",
        ...nextOthers.map(document => document.signer_policy),
      ]);
      if (nextPolicy === appliedPolicy.current) return;
      appliedPolicy.current = nextPolicy;
      const nextSigners = signersForPolicy(
        mergeSuggestions(nextState?.suggested_signers, nextCandidates.suggested_signers),
        nextPolicy,
      );
      const nextRows = toSignerRows(nextSigners);
      signerRowsRef.current = nextRows;
      setSignerRows(nextRows);
      baselineRef.current = nextSigners;
      setExcludedSignerKeys([]);
      setEditingSignerKeys([]);
      const json = JSON.stringify(nextSigners);
      syncDirty({ excludedCount: 0, signersJson: json, baselineJson: json });
    },
    [documentId, syncDirty],
  );

  const pending = state?.requests.some(r => isSignaturePending(r.status));
  const completed = state?.requests.some(r => r.status === "completed");
  const outdatedSource = useContext(OutdatedSignatureDocuments).includes(documentId);
  const paperSourceConfirmed = Boolean(state?.paper_resign_available && selection.paperSignedDocumentIds?.includes(documentId));
  const composing = Boolean(state?.enabled && state.can_send && !pending && !waitingForRequest && (!state.ineligible_reason || paperSourceConfirmed || (composeNew && state.paper_resign_available)) && (!completed || composeNew));
  const candidatesRequestKey = composing ? `${documentId}:${revision}` : null;
  const candidatesError = candidatesRequestKey !== null && candidatesErrorKey === candidatesRequestKey;

  useEffect(() => {
    if (actionError || error || waitingForRequest) {
      feedbackRef.current?.scrollIntoView({ block: "nearest" });
    } else if (scrollToRequestId) {
      submittedCardRef.current?.scrollIntoView({ block: "start" });
    }
  }, [actionError, error, waitingForRequest, scrollToRequestId]);

  const resolved = resolvePackage(candidates, selection);
  const others = resolved.selected.filter(document => document.id !== documentId);
  const policy = combinedSignerPolicy([state?.signer_policy ?? "flexible", ...others.map(document => document.signer_policy)]);
  const minimumLevel = packageMinimumLevel([state?.minimum_level ?? "QES", ...others.map(document => document.minimum_level)]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function load() {
      await runWithErrorHandling(
        async () => {
          const next = await fetchSignatureState(documentId);
          if (cancelled) return;
          const isPending = next.requests.some(r => isSignaturePending(r.status));
          stateRef.current = next;
          setState(next);
          setError(false);
          setAwaitingState(false);
          onStateChangeRef.current?.(next);

          const activeSubmittedId = submittedRequestIdRef.current;
          const foundSubmitted = activeSubmittedId
            ? next.requests.find(request => request.id === activeSubmittedId)
            : undefined;
          let remainingSubmittedId = activeSubmittedId;
          if (foundSubmitted) {
            const foundSignerIssue = foundSubmitted.evidence.signatures?.some(
              signer => ["DECLINED", "ERROR", "EXPIRED", "WITHDRAWN"].includes(signer.status),
            );
            if (
              !foundSubmitted.last_error &&
              !foundSignerIssue &&
              (foundSubmitted.status === "pending" || foundSubmitted.status === "completed")
            ) {
              remainingSubmittedId = null;
              submittedRequestIdRef.current = null;
              setSubmittedRequestId(null);
              setScrollToRequestId(null);
              onSentRef.current?.(foundSubmitted.test_mode === true);
            } else if (!isSignaturePending(foundSubmitted.status)) {
              remainingSubmittedId = null;
              submittedRequestIdRef.current = null;
              setSubmittedRequestId(null);
              setScrollToRequestId(foundSubmitted.id);
            } else {
              setScrollToRequestId(foundSubmitted.id);
            }
          }

          if (!initialized.current || isPending) {
            const defaults = signersForPolicy(next.suggested_signers, next.signer_policy);
            const nextRows = toSignerRows(defaults);
            signerRowsRef.current = nextRows;
            setSignerRows(nextRows);
            baselineRef.current = defaults;
            setConfirmed(false);
            setEditingSignerKeys([]);
            setExcludedSignerKeys([]);
            signersTouched.current = false;
            appliedPolicy.current = next.signer_policy ?? "flexible";
            initialized.current = true;
            const json = JSON.stringify(defaults);
            syncDirty({ confirmed: false, excludedCount: 0, signersJson: json, baselineJson: json });
          } else {
            reconcilePolicySigners(next, candidatesRef.current, selectionRef.current);
          }
          const requestSnapshot = JSON.stringify(next.requests.map(r => [r.id, r.status, r.result_document_id, r.delivered_to_signers_at]));
          if ((previousRequests.current !== null && previousRequests.current !== requestSnapshot) || (previousPending.current && !isPending)) onDoneRef.current?.();
          previousRequests.current = requestSnapshot;
          previousPending.current = isPending;
          if (isPending || (remainingSubmittedId && !next.requests.some(request => request.id === remainingSubmittedId))) {
            timer = setTimeout(() => { void load(); }, 5000);
          }
        },
        (reason) => {
          if (cancelled) return;
          if (reason instanceof ApiRequestError && reason.status === 403) setForbidden(true);
          else {
            setError(true);
            timer = setTimeout(() => { void load(); }, 15_000);
          }
        },
      );
    }
    void load();
    return () => { cancelled = true; clearTimeout(timer); };
  }, [documentId, open, reconcilePolicySigners, revision, syncDirty]);

  useEffect(() => {
    if (!candidatesRequestKey) return;
    let cancelled = false;
    const requestKey = candidatesRequestKey;
    fetchPackageCandidates(documentId)
      .then(next => {
        if (cancelled) return;
        candidatesRef.current = next;
        setCandidates(next);
        setCandidatesErrorKey(null);
        const documentsById = new Map(next.documents.map(doc => [doc.id, doc]));
        const preset = next.preset_document_ids.filter(id => {
          if (id === documentId) return false;
          const doc = documentsById.get(id);
          return Boolean(doc && !doc.ineligible_reason && !doc.paper_signed);
        });
        const current = selectionRef.current;
        const paperSignedDocumentIds = current.paperSignedDocumentIds?.filter(id => {
          const doc = documentsById.get(id);
          return Boolean(doc && doc.paper_signed && !doc.ineligible_reason);
        });
        const suggested: PackageSelection = {
          ...emptyPackageSelection(documentId, next.suggested_language),
          documentIds: [documentId, ...preset],
          ...(paperSignedDocumentIds?.length ? { paperSignedDocumentIds } : {}),
        };
        const suggestedJson = JSON.stringify(suggested);
        const stillPossible = current.documentIds.every(id => {
          const doc = documentsById.get(id);
          return Boolean(doc && !doc.ineligible_reason);
        });
        let nextSelection = current;
        if (!(current.documentIds.length > 1 && stillPossible)) {
          const currentJson = JSON.stringify(current);
          if (currentJson !== suggestedJson) {
            setConfirmed(false);
            syncDirty({ confirmed: false });
          }
          nextSelection = suggested;
          selectionRef.current = suggested;
          setSelection(suggested);
        }
        syncDirty({
          selectionJson: JSON.stringify(nextSelection),
          suggestedSelectionJson: suggestedJson,
        });
        emitPackageSelection(next, nextSelection);
        reconcilePolicySigners(stateRef.current, next, nextSelection);
      })
      .catch(() => { if (!cancelled) setCandidatesErrorKey(requestKey); });
    return () => { cancelled = true; };
  }, [candidatesRequestKey, documentId, emitPackageSelection, reconcilePolicySigners, syncDirty]);

  const representativeLeadId = composing ? candidates?.scope.lead_id ?? null : null;
  useEffect(() => {
    if (!representativeLeadId) return;
    let cancelled = false;
    fetchLeadRepresentativeSigners(representativeLeadId)
      .then(next => { if (!cancelled) setRepresentativeSigners(next); })
      .catch(() => { if (!cancelled) setRepresentativeSigners([]); });
    return () => { cancelled = true; };
  }, [representativeLeadId]);

  const prefillRequested = useRef(false);
  const mounted = useRef(true);
  useEffect(() => () => { mounted.current = false; }, []);
  useEffect(() => {
    if (!prefillSignersFrom || !state || prefillRequested.current) return;
    prefillRequested.current = true;
    if (state.requests.length > 0) return;
    const signerPolicy = state.signer_policy;
    fetchSignatureState(prefillSignersFrom)
      .then(previous => {
        const recipients = previousRequestSigners(previous);
        if (!mounted.current || signersTouched.current || recipients.length === 0) return;
        const next = signersForPolicy(recipients, signerPolicy);
        const nextRows = toSignerRows(next);
        signersTouched.current = true;
        signerRowsRef.current = nextRows;
        setSignerRows(nextRows);
        baselineRef.current = next;
        setExcludedSignerKeys([]);
        setEditingSignerKeys([]);
        const json = JSON.stringify(next);
        syncDirty({ excludedCount: 0, signersJson: json, baselineJson: json });
      })
      .catch(() => undefined);
  }, [prefillSignersFrom, state, syncDirty]);

  if (forbidden) return isExpanded ? <p role="alert" className="text-sm text-destructive">{tx("Недостаточно прав для электронного подписания этого документа.", "Keine Berechtigung für die elektronische Signatur dieses Dokuments.")}</p> : null;
  async function run(action: () => Promise<unknown>, refresh = true) {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setActionError(null);
    await runWithErrorHandling(
      async () => {
        await action();
      },
      (reason) => {
        const body = reason instanceof ApiRequestError ? reason.body as ({ error?: string; code?: string; statute?: string; minimum_level?: string; rejected?: boolean; countries_label?: string } | null | undefined) : null;
        setActionError(signatureErrorText(body?.error ?? body?.code, tx, {
          statute: body?.statute,
          minimum_level: body?.minimum_level,
          rejected: body?.rejected === true,
          countries_label: body?.countries_label,
        }));
      },
      () => {
        if (refresh) {
          setAwaitingState(true);
          setRevision(value => value + 1);
        }
        busyRef.current = false;
        setBusy(false);
      },
    );
  }
  const mutationDisabled = busy || awaitingState || error || waitingForRequest;
  const policyError = signerPolicyError(policy, selectedSigners);
  const previewIds = [...selection.documentIds, ...resolved.attachmentIds];
  const previewedDocumentIdSet = new Set(resolvedPreviewedDocumentIds);
  const allPreviewed = isPreviewReady && previewIds.every(id => previewedDocumentIdSet.has(id));
  const levelOk = !(minimumLevel === "QES" && selection.level === "AES");
  const touchSigners = () => {
    signersTouched.current = true;
    setConfirmed(false);
    setActionError(null);
    syncDirty({ confirmed: false });
  };
  const editSigner = (key: string) => {
    setEditingSignerKeys(current => current.includes(key) ? current : [...current, key]);
  };
  const updateSigner = (key: string, patch: Partial<Signer>) => {
    touchSigners();
    editSigner(key);
    const nextRows = signerRowsRef.current.map(row =>
      row.key === key ? { ...row, signer: { ...row.signer, ...patch } } : row,
    );
    signerRowsRef.current = nextRows;
    setSignerRows(nextRows);
    syncDirty({ signersJson: JSON.stringify(nextRows.map(row => row.signer)) });
  };
  const selectSigner = (key: string, selected: boolean) => {
    touchSigners();
    setEditingSignerKeys(current => current.filter(k => k !== key));
    const nextExcluded = selected
      ? excludedSignerKeys.filter(k => k !== key)
      : excludedSignerKeys.includes(key) ? excludedSignerKeys : [...excludedSignerKeys, key];
    setExcludedSignerKeys(nextExcluded);
    syncDirty({ excludedCount: nextExcluded.length });
  };
  const removeSigner = (key: string) => {
    touchSigners();
    setEditingSignerKeys([]);
    const nextRows = signerRowsRef.current.filter(row => row.key !== key);
    const nextExcluded = excludedSignerKeys.filter(k => k !== key);
    signerRowsRef.current = nextRows;
    setSignerRows(nextRows);
    setExcludedSignerKeys(nextExcluded);
    syncDirty({
      excludedCount: nextExcluded.length,
      signersJson: JSON.stringify(nextRows.map(row => row.signer)),
    });
  };
  const addSigner = (role: SignerRole, person?: Signer) => {
    touchSigners();
    setClientPickerOpen(false);
    const newRow = toSignerRow(person ? { ...person, role } : emptySigner(role));
    const nextRows = [...signerRowsRef.current, newRow];
    signerRowsRef.current = nextRows;
    setSignerRows(nextRows);
    if (!person) setEditingSignerKeys(current => [...current, newRow.key]);
    syncDirty({ signersJson: JSON.stringify(nextRows.map(row => row.signer)) });
  };
  const knownClients = knownClientSigners([state?.suggested_signers, candidates?.suggested_signers, representativeSigners], signers);
  const isPackage = selection.documentIds.length > 1 || resolved.attachmentIds.length > 0;
  const canSend = !mutationDisabled && allPreviewed && Boolean(candidates) && resolved.complete && !resolved.blocked && levelOk && !policyError && confirmed && validSigners(selectedSigners);

  return (
    <details
      open={open}
      onToggle={event => setOpen(event.currentTarget.open)}
      className={isExpanded ? "" : "rounded-xl border border-border/70 bg-card p-4 shadow-xs"}
    >
      <summary className={isExpanded ? "hidden" : "cursor-pointer text-sm font-medium"}>
        <FileSignature aria-hidden="true" className="mr-2 inline size-4" />
        {tx("Электронная подпись", "Elektronische Unterschrift")}
      </summary>
      {open ? <div className={isExpanded ? "grid gap-4 text-sm" : "mt-4 grid gap-4 text-sm"}>
        {!state && !error ? <div role="status" className="flex min-h-28 items-center justify-center rounded-xl border border-border/70 bg-card text-sm text-muted-foreground"><LoaderCircle className="mr-2 size-4 animate-spin" />{tx("Загрузка…", "Wird geladen…")}</div> : null}
        {error || actionError || waitingForRequest ? <div ref={feedbackRef} className="grid gap-2">
          {error ? <Banner tone="error">{tx("Не удалось выполнить действие. Проверьте статус перед повторной отправкой.", "Aktion fehlgeschlagen. Prüfen Sie vor erneutem Versand den Status.")}</Banner> : null}
          {actionError ? <Banner tone="error">{actionError}</Banner> : null}
          {waitingForRequest && !error && !actionError ? <p role="status">{tx("Ожидаем подтверждения от Skribble…", "Warte auf die Bestätigung von Skribble…")}</p> : null}
        </div> : null}
        {state ? <>
          {!state.enabled ? <section className="rounded-xl border border-border/70 bg-card shadow-xs">
            <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
              <AdminSectionTitle icon={ServerCog}>{tx("Сервис подписи", "Signaturdienst")}</AdminSectionTitle>
              <StatusBadge tone="warning">{state.test_mode ? "DEMO" : "QES / eIDAS"}</StatusBadge>
            </div>
            <div className="flex flex-col items-start gap-3 p-4 sm:flex-row sm:items-center sm:justify-between">
              <div className="space-y-1">
                <p className="text-sm font-medium text-foreground">Skribble · Deutschland</p>
              </div>
              <SignatureConnectionDialog canConfigure={state.can_configure} onChanged={() => { setAwaitingState(true); setRevision(value => value + 1); }} />
            </div>
          </section> : <div className="flex justify-end">
            <Badge variant="outline" className="rounded-full text-[10px]">{state.test_mode ? "DEMO · Skribble" : "QES / eIDAS · Skribble"}</Badge>
          </div>}
          {state.enabled && state.test_mode ? <Banner tone="warning">{tx("Тестовый режим (DEMO): подписи не имеют юридической силы и не меняют статус договоров, заказов и согласий.", "Testmodus (DEMO): Die Unterschriften haben keine Rechtswirkung und ändern keine Verträge, Aufträge oder Einwilligungen.")}</Banner> : null}

          {state.requests.map((request, index) => {
            return <section key={request.id} ref={request.id === (submittedRequestId ?? scrollToRequestId) ? submittedCardRef : undefined} aria-label={index === 0 ? tx("Текущий запрос подписи", "Aktuelle Signaturanfrage") : tx("Предыдущий запрос подписи", "Frühere Signaturanfrage")} className="rounded-xl border border-border/70 bg-card shadow-xs" data-signature-request={request.id}>
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-3 py-2.5">
              <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1.5">
                <AdminSectionTitle icon={index === 0 ? Inbox : FileClock}>{index === 0 ? tx("Текущий запрос", "Aktuelle Anfrage") : tx("Предыдущий запрос", "Frühere Anfrage")}</AdminSectionTitle>
                <PortalDateChip timestamp={request.created_at} />
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                {request.level ? <StatusBadge tone="neutral">{request.test_mode ? "DEMO" : request.level}</StatusBadge> : null}
                <StatusBadge className="h-auto min-h-5 max-w-full whitespace-normal" tone={requestTone(request.status)}>{request.test_mode ? "TEST · " : ""}{tx(...statuses[request.status])}</StatusBadge>
              </div>
            </div>
            <div className="min-w-0 space-y-3 p-3">
              <SignatureRequestMembers request={request} documentId={documentId} onPreview={onPreviewRelated} />
              {request.expires_at || request.invitation_note ? <p className="text-xs text-foreground">{request.expires_at ? `${tx("Подписать до", "Unterschreiben bis")} ${formatAppDate(request.expires_at)}` : ""}{request.expires_at && request.invitation_note ? " · " : ""}{request.invitation_note ?? ""}</p> : null}
              {refreshCheck?.id === request.id ? <div role="status" className="text-xs leading-5 text-foreground">
                {request.updated_at && request.updated_at !== refreshCheck.before
                  ? request.last_error
                    ? tx("Проверка не завершена: не удалось получить результат от Skribble. Повторная попытка выполнится автоматически.", "Prüfung nicht abgeschlossen: Das Ergebnis konnte nicht von Skribble abgerufen werden. Ein neuer Versuch erfolgt automatisch.")
                    : request.status === "pending"
                      ? <SignatureProgressChips progress={signatureSignerProgress(request)} testMode={request.test_mode} lang={lang} />
                      : tx("Статус обновлён.", "Status aktualisiert.")
                  : tx("Проверка запрошена. Ожидаем ответ Skribble…", "Prüfung angefordert. Antwort von Skribble wird erwartet…")}
              </div> : null}
              <SignatureSigners request={request} lang={lang} />
              {request.status === "pending" && !request.last_error ? (() => {
                const frames = signatureFrameCoverage(request.signers);
                if (frames === "all") return null;
                return <p data-signature-frames={frames} className="text-xs leading-5 text-amber-700">{frames === "some"
                    ? tx("Места подписи размечены не для всех подписантов: остальные разместят подпись в документе сами.", "Die Unterschriftsfelder sind nicht für alle Personen gesetzt: Die übrigen platzieren ihre Unterschrift selbst.")
                    : tx("Места подписи в документе не размечены: подписант разместит подпись сам.", "Im Dokument sind keine Unterschriftsfelder gesetzt: Die Person platziert ihre Unterschrift selbst.")}</p>;
              })() : null}
              {request.status === "submission_unknown" && request.last_error === "provider_signers_mismatch" ? <p role="alert" className="text-xs leading-5 text-amber-700">{tx("Не удалось сопоставить подписантов в ответе Skribble. Требуется проверка подключения; повторное приглашение не отправляйте.", "Die Personen in der Skribble-Antwort konnten nicht zugeordnet werden. Die Verbindung muss geprüft werden; senden Sie keine zweite Einladung.")}</p> : null}
              {request.status === "error" && request.last_error === "provider_rate_limited" ? <p role="alert" className="text-xs leading-5 text-amber-700">{tx("Skribble временно ограничил число запросов. Приглашения не отправлены. Повторите отправку позже.", "Skribble hat die Anzahl der Anfragen vorübergehend begrenzt. Es wurden keine Einladungen versendet. Versuchen Sie den Versand später erneut.")}</p> : null}
              {request.last_error === "provider_response_too_large" ? <Banner tone="warning">{tx("Подписанный PDF больше 40 МБ и не может быть загружен. Обратитесь к администратору.", "Die signierte PDF ist größer als 40 MB und kann nicht übernommen werden. Wenden Sie sich an die Administration.")}</Banner> : null}
              {request.last_error && request.status === "pending" ? <p className="text-xs leading-5 text-foreground">{tx("Синхронизация повторится автоматически. Подписывать заново не нужно.", "Die Synchronisierung wird automatisch wiederholt. Erneutes Signieren ist nicht nötig.")}</p> : null}
              {request.status === "completed" && !request.test_mode ? request.delivered_to_signers_at
                ? <p className="text-xs text-emerald-700">{tx("Подписанная копия передана подписантам", "Signierte Kopie an die Unterzeichnenden übergeben")}: {formatAppDateTime(request.delivered_to_signers_at)}{request.delivery_channel ? ` · ${tx(...deliveryChannels[request.delivery_channel])}` : ""}</p>
                : request.can_record_delivery && state.can_send ? <div className="space-y-2 rounded-lg border border-amber-200/80 bg-amber-50/60 px-3 py-2.5 text-xs dark:border-amber-800 dark:bg-amber-950/30">
                  <p>{tx("Потребитель должен получить подписанный договор на долговечном носителе (§ 312f BGB). Отметьте, как копия передана.", "Verbraucher müssen den signierten Vertrag auf einem dauerhaften Datenträger erhalten (§ 312f BGB). Halten Sie fest, wie die Kopie übergeben wurde.")}</p>
                  <div className="flex flex-wrap items-center gap-2">
                    <NativeComboboxSelect className="h-10 min-w-0 flex-1 bg-field text-base lg:h-8 lg:text-xs pointer-coarse:h-11 pointer-coarse:text-base" aria-label={tx("Способ передачи", "Übergabeweg")} value={deliveryChannel} disabled={mutationDisabled} onChange={event => setDeliveryChannel(event.target.value as DeliveryChannel)}>
                      {(Object.keys(deliveryChannels) as DeliveryChannel[]).map(channel => <option key={channel} value={channel}>{tx(...deliveryChannels[channel])}</option>)}
                    </NativeComboboxSelect>
                    <Button type="button" size="sm" variant="outline" disabled={mutationDisabled} onClick={() => void run(() => recordSignatureDelivery(request.id, deliveryChannel))}>{tx("Отметить передачу", "Übergabe vermerken")}</Button>
                  </div>
                </div> : null : null}
              <div className="flex flex-wrap justify-end gap-2 pt-1">
                {request.last_error?.startsWith("review_") || request.last_error?.startsWith("signing_") ? <p role="alert" className="w-full text-xs text-destructive">{tx("Комплект требует проверки: один из документов изменился или результат отправки не подтверждён. Не отправляйте повторно; проверьте статус или отзовите запрос.", "Das Paket muss geprüft werden: Eines der Dokumente wurde geändert oder der Versand ist unbestätigt. Nicht erneut senden; Status prüfen oder Anfrage zurückziehen.")}</p> : null}
                {request.result_document_id && onPreviewResult ? <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => onPreviewResult(request)}><Eye className="size-4" />{request.is_package ? tx("Открыть подписанный пакет", "Signiertes Paket öffnen") : tx("Открыть PDF", "PDF öffnen")}</Button> : null}
                {request.result_document_id ? <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => void run(() => downloadDocumentFile(request.result_document_id!, `${request.test_mode ? "TEST-" : ""}${request.is_package ? "signed-package" : "signed"}.pdf`), false)}><Download className="size-4" />{tx("Скачать PDF", "PDF herunterladen")}</Button> : null}
                {request.has_report ? <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => void run(() => downloadSignatureReport(request.id), false)}>{tx("Отчёт о подписях", "Signaturprotokoll")}</Button> : null}
                {isSignaturePending(request.status) && state.enabled && state.can_send ? <Button type="button" variant="outline" size="sm" disabled={mutationDisabled} onClick={() => void run(async () => { await signatureAction(request.id, "refresh"); setRefreshCheck({ id: request.id, before: request.updated_at }); })}>{busy ? <LoaderCircle className="size-4 animate-spin" /> : null}{tx("Проверить статус", "Status prüfen")}</Button> : null}
                {(request.can_withdraw ?? request.status === "pending") && state.enabled && state.can_send ? <Button type="button" variant="ghost" size="sm" className="text-destructive hover:text-destructive" disabled={mutationDisabled} onClick={() => void run(() => signatureAction(request.id, "withdraw"))}>{tx("Отозвать запрос", "Anfrage zurückziehen")}</Button> : null}
                {request.can_abandon && (state.can_send || state.can_configure) ? <Button type="button" variant="ghost" size="sm" className="text-destructive hover:text-destructive" disabled={mutationDisabled} onClick={() => {
                  setPendingReasonAction({
                    requestId: request.id,
                    kind: "abandon",
                    question: tx("Почему запрос закрывается? (10–2000 символов)", "Warum wird die Anfrage aufgegeben? (10–2000 Zeichen)"),
                  });
                  setReasonDraft("");
                  setReasonError(null);
                }}>{tx("Закрыть запрос как ошибочный", "Anfrage als fehlgeschlagen schließen")}</Button> : null}
                {request.can_resolve_review && state.can_send ? <>
                  <Button type="button" variant="outline" size="sm" disabled={mutationDisabled} onClick={() => {
                    setPendingReasonAction({
                      requestId: request.id,
                      kind: "accept_review",
                      question: tx("Почему подпись принимается, хотя документ изменился?", "Warum wird die Unterschrift trotz Änderung anerkannt?"),
                    });
                    setReasonDraft("");
                    setReasonError(null);
                  }}>{tx("Принять подпись", "Unterschrift anerkennen")}</Button>
                  <Button type="button" variant="ghost" size="sm" className="text-destructive hover:text-destructive" disabled={mutationDisabled} onClick={() => {
                    setPendingReasonAction({
                      requestId: request.id,
                      kind: "reject_review",
                      question: tx("Почему подпись отклоняется?", "Warum wird die Unterschrift verworfen?"),
                    });
                    setReasonDraft("");
                    setReasonError(null);
                  }}>{tx("Отклонить подпись", "Unterschrift verwerfen")}</Button>
                </> : null}
                {pendingReasonAction && pendingReasonAction.requestId === request.id ? (
                  <div className="w-full space-y-2 rounded-lg border border-border/70 bg-muted/30 p-3 text-left" data-testid="signature-reason-form">
                    <label className="grid gap-1.5 text-xs font-medium text-foreground">
                      <span>{pendingReasonAction.question}</span>
                      <textarea
                        rows={3}
                        maxLength={2000}
                        value={reasonDraft}
                        disabled={mutationDisabled}
                        onChange={event => {
                          setReasonDraft(event.target.value);
                          if (reasonError) setReasonError(null);
                        }}
                        className="min-h-20 w-full rounded-md border border-input bg-field px-2.5 py-2 text-base font-normal text-foreground focus:outline-none focus:ring-2 focus:ring-ring/40 lg:text-sm pointer-coarse:text-base"
                      />
                    </label>
                    {reasonError ? <p role="alert" className="text-xs text-destructive">{reasonError}</p> : null}
                    <div className="flex flex-wrap justify-end gap-2">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="min-h-10 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                        disabled={mutationDisabled}
                        onClick={() => {
                          setPendingReasonAction(null);
                          setReasonDraft("");
                          setReasonError(null);
                        }}
                      >
                        {tx("Отмена", "Abbrechen")}
                      </Button>
                      <Button
                        type="button"
                        size="sm"
                        variant={pendingReasonAction.kind === "accept_review" ? "default" : "destructive"}
                        className="min-h-10 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                        disabled={mutationDisabled}
                        onClick={() => {
                          if (!signatureReasonValid(reasonDraft)) {
                            setReasonError(tx("Причина должна содержать от 10 до 2000 символов.", "Die Begründung muss 10 bis 2000 Zeichen lang sein."));
                            return;
                          }
                          const trimmed = reasonDraft.trim();
                          const action = pendingReasonAction;
                          setPendingReasonAction(null);
                          setReasonDraft("");
                          setReasonError(null);
                          if (action.kind === "abandon") {
                            void run(() => abandonSignatureRequest(action.requestId, trimmed));
                          } else {
                            void run(() => resolveSignatureReview(action.requestId, action.kind === "accept_review" ? "accept" : "reject", trimmed));
                          }
                        }}
                      >
                        {tx("Подтвердить", "Bestätigen")}
                      </Button>
                    </div>
                  </div>
                ) : null}
                {request.closed_kind ? <p className="w-full text-xs leading-5 text-foreground">{tx(...closedKindLabels[request.closed_kind])}{request.closed_at ? ` · ${formatAppDateTime(request.closed_at)}` : ""}{request.close_reason && request.closed_kind !== "auto_expired" ? ` · ${request.close_reason}` : ""}</p> : null}
              </div>
            </div>
          </section>;
          })}

          {outdatedSource ? <Banner tone="warning" data-testid="signature-document-outdated">{tx("Эта версия устарела: данные изменились после её создания. Создайте новую версию документа и подпишите её.", "Diese Fassung ist veraltet: Die Angaben haben sich nach ihrer Erstellung geändert. Erstellen Sie eine neue Fassung und lassen Sie sie unterschreiben.")}</Banner> : null}
          {!outdatedSource && state.can_send && !pending && state.ineligible_reason && !state.requests.some(r => r.result_document_id) ? <div className={CONSENT_CHOICE_REASONS.has(state.ineligible_reason) ? "flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-900 dark:border-amber-900/50 dark:bg-amber-950/40 dark:text-amber-200" : "flex items-start gap-2 rounded-xl border border-border/70 bg-card px-4 py-3 text-sm text-foreground"}><Info aria-hidden="true" className="mt-0.5 size-4 shrink-0" /><span>{tx(...(ineligibleMessages[state.ineligible_reason] ?? ["Документ сейчас недоступен для подписания.", "Das Dokument kann derzeit nicht unterzeichnet werden."]))}{state.electronic_form_excluded ? ` (${state.electronic_form_excluded})` : ""}</span></div> : null}

          {!outdatedSource && state.enabled && state.can_send && !pending && !state.ineligible_reason && completed && !composeNew ? <Button type="button" variant="outline" disabled={mutationDisabled} onClick={() => { setComposeNew(true); onComposeNew?.(); }}><Plus className="size-4" />{tx("Новый запрос подписи", "Neue Signaturanfrage")}</Button> : null}
          {!composing && state.onboarding_manifest ? <OnboardingSignatureManifest manifest={state.onboarding_manifest} onPreview={onPreviewRelated ? id => onPreviewRelated(id, "signing") : undefined} /> : null}
          {!outdatedSource && state.enabled && state.can_send && !pending && state.paper_resign_available && !composing ? <Button type="button" disabled={mutationDisabled} onClick={() => {
            const current = selectionRef.current;
            const nextSelection: PackageSelection = {
              ...current,
              paperSignedDocumentIds: [...new Set([...(current.paperSignedDocumentIds ?? []), documentId])],
            };
            selectionRef.current = nextSelection;
            setSelection(nextSelection);
            setComposeNew(true);
            setConfirmed(false);
            syncDirty({ confirmed: false, selectionJson: JSON.stringify(nextSelection) });
            emitPackageSelection(candidatesRef.current, nextSelection);
            onComposeNew?.();
          }}>{tx("Электронно подписать бумажную копию", "Papierkopie zusätzlich elektronisch unterschreiben")}</Button> : null}
          {composing ? <section className="rounded-xl border border-border/70 bg-card shadow-xs">
            <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
              <AdminSectionTitle icon={MailPlus}>{tx("Новый запрос подписи", "Neue Signaturanfrage")}</AdminSectionTitle>
              <StatusBadge tone="neutral">{selection.level}</StatusBadge>
            </div>
            <div className="space-y-4 p-4">
              {candidatesError ? <Banner tone="error">{tx("Не удалось загрузить документы пациента. Повторите открытие окна.", "Die Dokumente der Person konnten nicht geladen werden. Öffnen Sie das Fenster erneut.")}</Banner> : null}
              {!candidates && !candidatesError ? <p role="status" className="text-xs text-muted-foreground"><LoaderCircle className="mr-2 inline size-4 animate-spin" />{tx("Загрузка документов…", "Dokumente werden geladen…")}</p> : null}
              {candidates ? <SignaturePackageComposer documentId={documentId} candidates={candidates} selection={selection} disabled={busy || awaitingState} previewedDocumentIds={resolvedPreviewedDocumentIds} onPreview={onPreviewRelated} onChange={next => {
                selectionRef.current = next;
                setSelection(next);
                setConfirmed(false);
                setActionError(null);
                syncDirty({ confirmed: false, selectionJson: JSON.stringify(next) });
                emitPackageSelection(candidates, next);
                reconcilePolicySigners(stateRef.current, candidates, next);
              }} /> : null}

              <section aria-label={tx("Подписанты", "Unterzeichnende Personen")} className="space-y-3 rounded-xl border border-border/70 bg-card p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <AdminSectionTitle icon={policy === "client_only" ? PencilLine : policy === "agency_only" ? Briefcase : Users}>{policy === "client_only" ? tx("Подпись пациента", "Unterschrift der Patientenseite") : policy === "agency_only" ? tx("Подпись GMED", "GMED-Unterschrift") : tx("Подписанты", "Unterzeichnende Personen")}</AdminSectionTitle>
                  <Badge variant="outline" className="rounded-full text-[10px]" aria-label={`${tx("Выбрано подписантов", "Ausgewählte Personen")}: ${selectedSigners.length} / ${signers.length}`}>{selectedSigners.length} / {signers.length}</Badge>
                </div>
                {policy === "payer_and_agency" || policy === "payer_package" ? <div className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-900"><Info aria-hidden="true" className="mt-0.5 size-4 shrink-0" /><span>{tx("Заявление о принятии расходов подписывает плательщик в своём поле подписи, затем GMED.", "Die Kostenübernahmeerklärung unterschreibt die zahlende Person in ihrem eigenen Unterschriftsfeld, danach GMED.")}</span></div> : null}
                {policy === "both_parties" && isPackage ? <div className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-900"><Info aria-hidden="true" className="mt-0.5 size-4 shrink-0" /><span>{tx("Сторона пациента получит одно приглашение со всеми документами и подпишет первой; GMED получит пакет после неё.", "Die Patientenseite erhält eine Einladung mit allen Dokumenten und unterschreibt zuerst; GMED erhält das Paket danach.")}</span></div> : null}
                {signerRows.map((row, index) => {
                  const { key: rowKey, signer } = row;
                  const selected = !excludedSignerKeySet.has(rowKey);
                  const editing = selected && (!validSigners([signer]) || editingSignerKeySet.has(rowKey));
                  const name = `${signer.first_name} ${signer.last_name}`.trim() || `${tx("Подписант", "Unterzeichnende Person")} ${index + 1}`;
                  return <div key={rowKey} className={`min-w-0 rounded-lg border p-3 ${selected ? "border-[var(--brand)]/40 bg-card" : "border-border/70 bg-muted/20"}`}>
                    <div className="flex min-w-0 items-start gap-2">
                      <label className="flex min-w-0 flex-1 cursor-pointer items-start gap-3">
                        <input type="checkbox" aria-label={`${tx("Выбрать подписанта", "Person auswählen")} ${index + 1}: ${name}`} checked={selected} disabled={busy || awaitingState} onChange={event => selectSigner(rowKey, event.target.checked)} className="mt-1 size-4 shrink-0 accent-[var(--brand)]" />
                        <span className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
                          <span className="break-words text-sm font-semibold">{name}</span>
                          <StatusChip className="border-violet-200 bg-violet-50 text-violet-700">{tx(...roleLabels[signer.role])}</StatusChip>
                          {signer.email ? <StatusChip tone="warning" className="break-all"><Mail aria-hidden="true" />{signer.email}</StatusChip> : null}
                        </span>
                      </label>
                      <div className="flex shrink-0 items-center gap-1">
                        {!editing ? <Button type="button" variant="ghost" size="icon-sm" className="min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0" disabled={busy || awaitingState || !selected} aria-label={`${tx("Изменить подписанта", "Person bearbeiten")} ${index + 1}`} onClick={() => editSigner(rowKey)}><Pencil className="size-3.5" /></Button> : null}
                        {signerRows.length > 1 ? <Button type="button" variant="ghost" size="icon-sm" className="min-h-10 min-w-10 text-destructive pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0" disabled={busy || awaitingState} aria-label={`${tx("Удалить подписанта", "Person entfernen")} ${index + 1}`} onClick={() => removeSigner(rowKey)}><Trash2 className="size-3.5" /></Button> : null}
                      </div>
                    </div>
                    {editing ? <div className="mt-3 space-y-2 border-t border-border/60 pt-3">
                      <SignatureSignerFields signer={signer} index={index} disabled={busy || awaitingState} embedded policy={policy === "conflict" ? "flexible" : policy} onChange={patch => updateSigner(rowKey, patch)} />
                      {validSigners([signer]) ? <div className="flex justify-end"><Button type="button" variant="outline" size="sm" disabled={busy || awaitingState} onClick={() => setEditingSignerKeys(current => current.filter(k => k !== rowKey))}>{tx("Готово", "Fertig")}</Button></div> : null}
                    </div> : null}
                  </div>;
                })}
                {signers.length < 6 ? <div className="flex flex-wrap gap-2">
                  {policy !== "agency_only" && policy !== "payer_and_agency" && policy !== "payer_package" ? <Button type="button" variant="outline" size="sm" disabled={busy} aria-expanded={knownClients.length > 0 ? clientPickerOpen : undefined} data-testid="signature-add-client" onClick={() => knownClients.length > 0 ? setClientPickerOpen(open => !open) : addSigner("client")}><Plus className="size-4" />{tx("Законный представитель / сторона пациента", "Gesetzliche Vertretung / Patientenseite")}</Button> : null}
                  {policy !== "agency_only" && policy !== "payer_and_agency" && policy !== "payer_package" ? <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => addSigner("minor")}><Plus className="size-4" />{tx("Несовершеннолетний пациент (с ~14 лет)", "Minderjährige/r Patient/in (ab ca. 14 J.)")}</Button> : null}
                  {policy === "payer_and_agency" || policy === "payer_package" ? <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => addSigner("payer")}><Plus className="size-4" />{tx("Плательщик", "Zahler/in")}</Button> : null}
                  {policy !== "client_only" ? <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => addSigner("agency")}><Plus className="size-4" />{tx("Представитель GMED", "GMED-Vertretung")}</Button> : null}
                  {policy === "flexible" ? <Button type="button" variant="outline" size="sm" disabled={busy} onClick={() => addSigner("other")}><Plus className="size-4" />{tx("Добавить подписанта", "Person hinzufügen")}</Button> : null}
                </div> : null}
                {clientPickerOpen && knownClients.length > 0 && signers.length < 6 ? <div className="space-y-1.5 rounded-lg border border-border/70 bg-card p-2" role="group" aria-label={tx("Известные представители", "Bekannte Vertretungen")} data-testid="signature-known-clients">
                  <p className="px-1 text-xs text-muted-foreground">{tx("Кого добавить:", "Wen hinzufügen:")}</p>
                  {knownClients.map(person => {
                    const label = `${person.first_name} ${person.last_name}`.trim();
                    return <Button key={`${label}|${person.email}`} type="button" variant="ghost" size="sm" className="h-auto w-full justify-start whitespace-normal py-1.5 text-left" disabled={busy} onClick={() => addSigner("client", person)}>
                      <span className="min-w-0"><span className="block break-words text-sm font-medium">{label}</span>{person.email ? <span className="block break-all text-xs text-muted-foreground">{person.email}</span> : <span className="block text-xs text-muted-foreground">{tx("e-mail не указан — заполните", "keine E-Mail – bitte ergänzen")}</span>}</span>
                    </Button>;
                  })}
                  <Button type="button" variant="ghost" size="sm" className="w-full justify-start" disabled={busy} onClick={() => addSigner("client")}><Plus className="size-4" />{tx("Другой человек", "Andere Person")}</Button>
                </div> : null}
                {policyError && selectedSigners.length > 0 ? <Banner tone="warning">{signatureErrorText(policyError, tx)}</Banner> : null}
              </section>
            </div>
            <div className="border-t border-border/60 bg-muted/10 p-4">
              {!allPreviewed ? <StatusChip role="status" tone="warning" className="flex items-start mb-3"><CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" /><span>{tx("Просмотрите все PDF пакета слева — без этого отправка недоступна.", "Sehen Sie alle PDFs des Pakets links an – vorher ist kein Versand möglich.")}</span></StatusChip> : null}
              <label className="flex items-start gap-3 rounded-xl border border-amber-200/80 bg-amber-50/60 px-3.5 py-3 text-xs leading-5 dark:border-amber-800 dark:bg-amber-950/30"><input type="checkbox" checked={confirmed} disabled={busy} onChange={e => { const next = e.target.checked; setConfirmed(next); syncDirty({ confirmed: next }); }} className="mt-1 size-4 shrink-0 accent-[var(--brand)]" /><ShieldCheck className="mt-0.5 size-4 shrink-0 text-[var(--brand)]" /><span>{isPackage ? tx("Я проверил все PDF пакета, порядок документов и адреса. Отправить пакет выбранным подписантам через Skribble.", "Ich habe alle PDFs des Pakets, ihre Reihenfolge und die Adressen geprüft. Dieses Paket über Skribble versenden.") : tx("Я проверил сохранённый PDF и адреса. Отправить этот документ выбранным подписантам через Skribble.", "Ich habe die gespeicherte PDF und die Adressen geprüft. Dieses Dokument über Skribble an die ausgewählten Personen senden.")}</span></label>
              <div className="mt-3 flex justify-end">
                <Button type="button" className="h-9 rounded-lg" disabled={!canSend} onClick={() => void run(async () => {
                  const selectedDocumentIdSet = new Set(selection.documentIds);
                  const created = await createSignaturePackage({
                    document_ids: selection.documentIds, signers: selectedSigners, attachment_ids: resolved.attachmentIds,
                    paper_signed_document_ids: selection.paperSignedDocumentIds?.filter(id => selectedDocumentIdSet.has(id)),
                    level: selection.level, expires_at: expiryInstant(selection.expiresOn), message: selection.message, language: selection.language,
                  });
                  submittedRequestIdRef.current = created.id;
                  setSubmittedRequestId(created.id);
                  previousPending.current = true;
                  const baselineSigners = baselineRef.current ?? initialSigners();
                  const resetRows = toSignerRows(baselineSigners);
                  signerRowsRef.current = resetRows;
                  setSignerRows(resetRows);
                  setExcludedSignerKeys([]);
                  setConfirmed(false);
                  setComposeNew(false);
                  const nextSelection: PackageSelection = { ...selectionRef.current, paperSignedDocumentIds: undefined };
                  selectionRef.current = nextSelection;
                  setSelection(nextSelection);
                  const baselineJson = JSON.stringify(baselineSigners);
                  syncDirty({
                    confirmed: false,
                    excludedCount: 0,
                    signersJson: baselineJson,
                    baselineJson,
                    selectionJson: JSON.stringify(nextSelection),
                  });
                  emitPackageSelection(candidatesRef.current, nextSelection);
                })}>{busy ? <LoaderCircle className="size-4 animate-spin" /> : <Send className="size-4" />}{busy ? tx("Отправка…", "Wird versendet…") : isPackage ? tx("Отправить пакет на подпись", "Paket zur Unterschrift senden") : tx("Отправить на подпись", "Zur Unterschrift senden")}</Button>
              </div>
            </div>
          </section> : null}
          {paperSigned ? <p role="status" data-paper-signature-stored className="rounded-xl border border-emerald-200/80 bg-emerald-50/60 px-4 py-3 text-sm text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/30 dark:text-emerald-200">{tx("Скан сохранён как подписанная версия документа.", "Der Scan wurde als unterschriebene Fassung des Dokuments gespeichert.")}</p> : null}
          {state.can_sign_on_paper && !pending && !paperSigned ? <PaperSignatureSection lang={lang === "de" ? "de" : "ru"} electronicFormExcluded={state.electronic_form_excluded} disabled={mutationDisabled}
            onSubmit={async (scan, signedOn) => {
              let stored = false;
              await run(async () => {
                await recordPaperSignature(documentId, scan, signedOn);
                stored = true;
                setPaperSigned(true);
                onDoneRef.current?.();
              });
              return stored;
            }} /> : null}
        </> : null}
      </div> : null}
    </details>
  );
}
