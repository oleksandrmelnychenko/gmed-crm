import {
  useRef,
  useState,
  type ChangeEvent,
} from "react";
import {
  CheckCircle2,
  CodeXml,
  FileUp,
  LoaderCircle,
  Pill,
  PillBottle,
  RefreshCw,
  ScanLine,
  TriangleAlert,
  CircleAlert,
} from "lucide-react";
import { StatusChip } from "@/components/ui/status-chip";

import { SectionHeading } from "@/components/ui/section-heading";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ApiRequestError } from "@/lib/api";
import {
  confirmMedicationBmpImport,
  previewMedicationBmpImport,
  type ConfirmMedicationBmpImportResult,
  type MedicationBmpImportPreview,
  type MedicationBmpIssue,
  type MedicationBmpMedication,
} from "@/lib/api/medication-bmp-import";
import { useLang } from "@/lib/i18n";
import { pluralWord } from "@/lib/i18n/plural";
import {
  isMedicationBmpScannerAvailable,
  MedicationBmpScannerError,
  scanMedicationBmpCarrier,
} from "@/lib/mobile/bmp-carrier-scanner";
import { cn } from "@/lib/utils";

import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

type Language = "ru" | "de";
export type BmpImportOperation =
  | "idle"
  | "previewing"
  | "confirming"
  | "scanning"
  | "stale"
  | "identity_mismatch"
  | "idempotency_conflict"
  | "file_too_large"
  | "camera_permission_denied"
  | "scanner_invalid"
  | "scanner_error"
  | "error";

type Bilingual = (ru: string, de: string) => string;

export const MEDICATION_BMP_MAX_BYTES = 128 * 1024;

export function decodeMedicationBmpCarrierBytes(bytes: ArrayBuffer): string {
  let decoded: string;
  try {
    decoded = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    decoded = new TextDecoder("iso-8859-1", { fatal: false }).decode(bytes);
  }
  return decoded.replace(/^\uFEFF/, "");
}

function randomIdempotencyKey(): string {
  if (typeof globalThis.crypto?.randomUUID === "function") {
    return globalThis.crypto.randomUUID();
  }
  return `bmp-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

export function resolveMedicationBmpIdempotencyKey(
  current: string | null,
  create: () => string = randomIdempotencyKey,
): string {
  return current || create();
}

function errorCode(error: unknown): string {
  if (!(error instanceof ApiRequestError)) return "";
  const bodyCode = error.body?.code;
  return typeof bodyCode === "string" ? bodyCode : (error.code ?? "");
}

export function medicationBmpOperationForError(error: unknown): BmpImportOperation {
  const code = errorCode(error);
  if (code === "bmp_preview_stale") return "stale";
  if (code === "bmp_patient_identity_mismatch") return "identity_mismatch";
  if (code === "bmp_idempotency_conflict") return "idempotency_conflict";
  return "error";
}

export function canConfirmMedicationBmpPreview(
  preview: MedicationBmpImportPreview,
): boolean {
  const medications = preview.sections.flatMap((section) => section.medications);
  return preview.permissions.can_confirm
    && preview.identity_match.status === "matched"
    && preview.summary.blocked_medications === 0
    && medications.length > 0
    && medications.every((item) => (
      item.importable && item.substances.some((substance) => substance.name.trim())
    ));
}

function issueText(issue: MedicationBmpIssue, language: Language): string {
  const localized = language === "de" ? issue.message_de : issue.message_ru;
  if (localized.trim()) return localized;
  return language === "de"
    ? "Dieser Punkt muss vor dem Import geprüft werden."
    : "Этот пункт необходимо проверить перед импортом.";
}

function IssueChips({
  issues,
  language,
}: {
  issues: MedicationBmpIssue[];
  language: Language;
}) {
  if (issues.length === 0) return null;
  return (
    <div className="flex flex-wrap gap-1.5">
      {issues.map((issue) => (
        <span
          key={`${issue.code}:${issue.path}:${issue.message_de}:${issue.message_ru}`}
          className={cn(
            "inline-flex max-w-full items-center gap-1.5 rounded-full border px-2 py-1 text-[11px] leading-4",
            issue.blocking
              ? "border-rose-200 bg-rose-50 text-rose-700"
              : "border-amber-200 bg-amber-50 text-amber-800",
          )}
        >
          <span aria-hidden className={cn(
            "size-1.5 shrink-0 rounded-full",
            issue.blocking ? "bg-rose-500" : "bg-amber-500",
          )} />
          <span className="break-words">{issueText(issue, language)}</span>
        </span>
      ))}
    </div>
  );
}

function doseText(item: MedicationBmpMedication, tx: Bilingual): string {
  const parts = [
    item.dose.morning,
    item.dose.noon,
    item.dose.evening,
    item.dose.night,
  ];
  const schedule = parts.some(Boolean)
    ? `${parts.map((value) => value ?? "–").join(" · ")}${item.unit?.value ? ` ${item.unit.value}` : ""}`
    : item.dose.free_text;
  const weekday = item.dose.weekly_day !== null
    ? tx(`День недели: ${item.dose.weekly_day}`, `Wochentag: ${item.dose.weekly_day}`)
    : null;
  return [schedule, weekday].filter(Boolean).join(" · ") || "—";
}

function MedicationRow({
  item,
  language,
}: {
  item: MedicationBmpMedication;
  language: Language;
}) {
  const tx: Bilingual = (ru, de) => (language === "de" ? de : ru);
  const substance = item.substances.length > 0
    ? item.substances
      .map((entry) => [entry.name, entry.strength].filter(Boolean).join(" "))
      .join(", ")
    : null;
  return (
    <article className={cn(
      "rounded-lg border bg-card px-3 py-2.5",
      item.importable ? "border-border" : "border-rose-200",
    )}>
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <p className="break-words text-sm font-semibold text-foreground">
              {item.trade_name || substance || tx("Без торгового названия", "Ohne Handelsname")}
            </p>
            {item.pzn ? (
              <Badge variant="outline" className="rounded-full font-mono text-[10px] font-normal">
                PZN {item.pzn}
              </Badge>
            ) : null}
          </div>
          {substance ? (
            <p className="mt-0.5 break-words text-xs text-muted-foreground">{substance}</p>
          ) : (
            <p className="mt-1 inline-flex items-center gap-1.5 text-xs font-medium text-rose-700">
              <span aria-hidden className="size-1.5 rounded-full bg-rose-500" />
              {tx("Требуется уточнить: не указано ACT-значение", "ACT-Bedeutung fehlt: Klärung erforderlich")}
            </p>
          )}
        </div>
        <span className={cn(
          "inline-flex items-center gap-1.5 rounded-full border px-2 py-1 text-[11px]",
          item.importable
            ? "border-emerald-200 bg-emerald-50 text-emerald-700"
            : "border-rose-200 bg-rose-50 text-rose-700",
        )}>
          <span aria-hidden className={cn(
            "size-1.5 rounded-full",
            item.importable ? "bg-emerald-500" : "bg-rose-500",
          )} />
          {item.importable ? tx("Готово к импорту", "Importierbar") : tx("Заблокировано", "Blockiert")}
        </span>
      </div>
      <dl className="mt-2 grid gap-2 text-xs sm:grid-cols-3">
        <div>
          <dt className="text-muted-foreground">{tx("Форма", "Form")}</dt>
          <dd className="mt-0.5 break-words text-foreground">{item.form?.value || "—"}</dd>
        </div>
        <div>
          <dt className="text-muted-foreground">{tx("Схема приёма", "Einnahmeschema")}</dt>
          <dd className="mt-0.5 break-words text-foreground">{doseText(item, tx)}</dd>
        </div>
        <div>
          <dt className="text-muted-foreground">{tx("Указание / причина", "Hinweis / Grund")}</dt>
          <dd className="mt-0.5 break-words text-foreground">
            {[item.instructions, item.reason, item.additional_text].filter(Boolean).join(" · ") || "—"}
          </dd>
        </div>
      </dl>
      <div className="mt-2">
        <IssueChips issues={item.blocking_reasons} language={language} />
      </div>
    </article>
  );
}

function IdentityReview({
  preview,
  language,
}: {
  preview: MedicationBmpImportPreview;
  language: Language;
}) {
  const tx: Bilingual = (ru, de) => (language === "de" ? de : ru);
  const status = preview.identity_match.status;
  const matched = status === "matched";
  const mismatch = status === "mismatch";
  const fieldLabels: Record<string, string> = {
    given_name: tx("Имя", "Vorname"),
    family_name: tx("Фамилия", "Nachname"),
    birth_date: tx("Дата рождения", "Geburtsdatum"),
  };
  return (
    <section
      role={matched ? "status" : "alert"}
      aria-label={tx("Проверка пациента", "Patientenabgleich")}
      className={cn(
        "rounded-xl border p-3",
        matched
          ? "border-emerald-200 bg-emerald-50/60"
          : mismatch
            ? "border-rose-300 bg-rose-50"
            : "border-amber-200 bg-amber-50/70",
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <span aria-hidden className={cn(
            "size-2 rounded-full",
            matched ? "bg-emerald-500" : mismatch ? "bg-rose-500" : "bg-amber-500",
          )} />
          <h3 className="text-sm font-semibold text-foreground">
            {matched
              ? tx("Пациент подтверждён", "Patient stimmt überein")
              : mismatch
                ? tx("Данные пациента не совпадают", "Patientendaten stimmen nicht überein")
                : tx("Недостаточно данных для сопоставления", "Nicht genügend Daten für den Abgleich")}
          </h3>
        </div>
        {!matched ? (
          <Badge variant="outline" className={cn(
            "rounded-full text-[10px]",
            mismatch ? "border-rose-200 text-rose-700" : "border-amber-200 text-amber-800",
          )}>
            {tx("Импорт заблокирован", "Import blockiert")}
          </Badge>
        ) : null}
      </div>
      {!matched ? (
        <StatusChip role="status" tone="warning" className="flex items-start mt-1.5"><CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" /><span>
          {tx(
            "BMP нельзя применить к этому профилю, пока идентичность пациента не будет однозначно подтверждена.",
            "Der BMP kann diesem Profil nicht zugeordnet werden, solange die Patientenidentität nicht eindeutig bestätigt ist.",
          )}
        </span></StatusChip>
      ) : null}
      {preview.identity_match.fields.length > 0 ? (
        <div className="mt-3 overflow-hidden rounded-lg border bg-card">
          <div className="hidden grid-cols-1 gap-2 border-b bg-muted/30 px-3 py-2 text-[10px] font-semibold text-muted-foreground sm:grid sm:grid-cols-[minmax(90px,.7fr)_minmax(0,1fr)_minmax(0,1fr)]">
            <span>{tx("Поле", "Feld")}</span>
            <span>{tx("В BMP", "Im BMP")}</span>
            <span>{tx("В профиле", "Im Profil")}</span>
          </div>
          {preview.identity_match.fields.map((field) => (
            <div
              key={field.field}
              className="grid grid-cols-1 gap-1.5 border-b px-3 py-2 text-xs last:border-b-0 sm:grid-cols-[minmax(90px,.7fr)_minmax(0,1fr)_minmax(0,1fr)] sm:gap-2"
            >
              <span className="font-medium text-muted-foreground sm:font-normal">{fieldLabels[field.field]}</span>
              <span className={cn("break-words", !field.matches && "font-medium text-rose-700")}>
                <span className="mr-1.5 text-[10px] font-semibold text-muted-foreground sm:hidden">
                  {tx("В BMP", "Im BMP")}:
                </span>
                {field.carrier_value || "—"}
              </span>
              <span className={cn("break-words", !field.matches && "font-medium text-rose-700")}>
                <span className="mr-1.5 text-[10px] font-semibold text-muted-foreground sm:hidden">
                  {tx("В профиле", "Im Profil")}:
                </span>
                {field.patient_value || "—"}
              </span>
            </div>
          ))}
        </div>
      ) : null}
      <div className="mt-2">
        <IssueChips issues={preview.identity_match.blocking_reasons} language={language} />
      </div>
    </section>
  );
}

export function MedicationBmpImportPreviewContent({
  preview,
  language,
}: {
  preview: MedicationBmpImportPreview;
  language: Language;
}) {
  const tx: Bilingual = (ru, de) => (language === "de" ? de : ru);
  const address = [
    preview.issuer.street,
    [preview.issuer.postal_code, preview.issuer.city].filter(Boolean).join(" "),
  ].filter(Boolean).join(", ");
  return (
    <div className="space-y-3">
      <div className="grid gap-3 md:grid-cols-2">
        <section className="rounded-xl border bg-card p-3">
          <p className="text-[10px] font-semibold text-muted-foreground">
            {tx("План", "Plan")}
          </p>
          <p className="mt-1 break-words text-sm font-semibold text-foreground">
            BMP {preview.plan.version} · {preview.plan.printed_at || "—"}
          </p>
          <p className="mt-0.5 break-all font-mono text-[10px] text-muted-foreground">
            {preview.plan.instance_id || "—"}
          </p>
        </section>
        <section className="rounded-xl border bg-card p-3">
          <p className="text-[10px] font-semibold text-muted-foreground">
            {tx("Автор плана", "Aussteller")}
          </p>
          <p className="mt-1 break-words text-sm font-semibold text-foreground">
            {preview.issuer.name || "—"}
          </p>
          <p className="mt-0.5 break-words text-xs text-muted-foreground">
            {address || tx("Адрес не указан", "Adresse nicht angegeben")}
          </p>
        </section>
      </div>

      <IdentityReview preview={preview} language={language} />

      {preview.warnings.length > 0 ? (
        <section className="rounded-xl border border-amber-200 bg-amber-50/50 p-3">
          <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={TriangleAlert}>{tx("Предупреждения BMP", "BMP-Hinweise")}</SectionHeading></h3>
          <div className="mt-2">
            <IssueChips issues={preview.warnings} language={language} />
          </div>
        </section>
      ) : null}

      <section className="overflow-hidden rounded-xl border bg-muted/50">
        <header className="flex flex-wrap items-center justify-between gap-2 border-b bg-card px-3 py-2.5">
          <div className="flex items-center gap-2">
            <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={Pill}>{tx("Медикаменты в BMP", "Medikamente im BMP")}</SectionHeading></h3>
          </div>
          <div className="flex flex-wrap gap-1.5">
            <Badge variant="outline" className="rounded-full text-[10px]">
              {tx("Всего", "Gesamt")}: {preview.summary.medications_total}
            </Badge>
            {preview.summary.blocked_medications > 0 ? (
              <Badge variant="outline" className="rounded-full border-rose-200 bg-rose-50 text-[10px] text-rose-700">
                {tx("Заблокировано", "Blockiert")}: {preview.summary.blocked_medications}
              </Badge>
            ) : null}
          </div>
        </header>
        <div className="space-y-3 p-3">
          {preview.sections.map((section) => (
            <div key={`${section.index}:${section.code ?? section.title ?? "section"}`} className="space-y-1.5">
              <p className="px-0.5 text-[10px] font-semibold text-muted-foreground">
                {section.title || (
                  section.category === "besondere"
                    ? tx("По особым показаниям", "Zu besonderen Zeiten")
                    : section.category === "selbst"
                      ? tx("Самолечение", "Selbstmedikation")
                      : tx("Постоянная терапия", "Dauermedikation")
                )}
              </p>
              {section.medications.map((item) => (
                <MedicationRow key={`${section.index}:${item.index}`} item={item} language={language} />
              ))}
            </div>
          ))}
          {preview.summary.medications_total === 0 ? (
            <p className="py-4 text-center text-xs text-muted-foreground">
              {tx("В BMP нет медикаментов для импорта.", "Der BMP enthält keine importierbaren Medikamente.")}
            </p>
          ) : null}
        </div>
      </section>

      <section className="rounded-xl border border-amber-200 bg-amber-50/60 px-3 py-2.5 text-xs leading-5 text-amber-900">
        <p className="font-semibold">{tx("Замена текущего плана", "Aktuellen Plan ersetzen")}</p>
        <p>
          {formatMedicationBmpReplaceSummary(
            preview.summary.current_medications_replaced,
            language,
          )}
        </p>
      </section>
    </div>
  );
}

export function formatMedicationBmpReplaceSummary(
  count: number,
  language: Language,
): string {
  if (language === "de") {
    return count === 1
      ? "Nach der Bestätigung wird 1 aktueller Eintrag durch die BMP-Daten ersetzt. Ein Teilimport ist nicht möglich."
      : `Nach der Bestätigung werden alle ${count} aktuellen Einträge durch die BMP-Daten ersetzt. Ein Teilimport ist nicht möglich.`;
  }
  const phrase = pluralWord("ru", count, {
    ru: [
      `${count} текущая запись будет заменена`,
      `все ${count} текущие записи будут заменены`,
      `все ${count} текущих записей будут заменены`,
    ],
    de: ["", ""],
  });
  return `После подтверждения ${phrase} данными из BMP. Частичный импорт невозможен.`;
}

export function medicationBmpOperationMessage(
  operation: BmpImportOperation,
  language: Language,
): string {
  const tx: Bilingual = (ru, de) => (language === "de" ? de : ru);
  if (operation === "stale") {
    return tx(
      "Предпросмотр устарел: план пациента изменился. Создайте новый предпросмотр перед подтверждением.",
      "Die Vorschau ist veraltet: Der Medikationsplan wurde geändert. Erstellen Sie vor der Bestätigung eine neue Vorschau.",
    );
  }
  if (operation === "identity_mismatch") {
    return tx(
      "Сервер повторно обнаружил несовпадение пациента. Обновите предпросмотр и проверьте профиль.",
      "Der Server hat erneut abweichende Patientendaten erkannt. Aktualisieren Sie die Vorschau und prüfen Sie das Profil.",
    );
  }
  if (operation === "idempotency_conflict") {
    return tx(
      "Эта попытка подтверждения относится к другому предпросмотру. Создайте новый предпросмотр.",
      "Dieser Bestätigungsversuch gehört zu einer anderen Vorschau. Erstellen Sie eine neue Vorschau.",
    );
  }
  if (operation === "file_too_large") {
    return tx(
      "Файл BMP превышает допустимый размер 128 КиБ. Выберите исходный XML носителя BMP.",
      "Die BMP-Datei überschreitet die zulässigen 128 KiB. Wählen Sie das ursprüngliche XML des BMP-Datenträgers.",
    );
  }
  if (operation === "camera_permission_denied") {
    return tx(
      "Для сканирования BMP разрешите приложению доступ к камере в настройках Android.",
      "Erlauben Sie der App in den Android-Einstellungen den Kamerazugriff, um den BMP zu scannen.",
    );
  }
  if (operation === "scanner_invalid") {
    return tx(
      "Распознанный Data Matrix не содержит поддерживаемый BMP. Наведите камеру на код печатного плана медикаментов.",
      "Der erkannte Data Matrix enthält keinen unterstützten BMP. Richten Sie die Kamera auf den Code des ausgedruckten Medikationsplans.",
    );
  }
  if (operation === "scanner_error") {
    return tx(
      "Не удалось запустить сканирование BMP. Повторите попытку или загрузите декодированный XML.",
      "Der BMP-Scanner konnte nicht gestartet werden. Versuchen Sie es erneut oder laden Sie dekodiertes XML hoch.",
    );
  }
  return tx(
    "Не удалось обработать BMP. Проверьте XML и повторите попытку.",
    "Der BMP konnte nicht verarbeitet werden. Prüfen Sie das XML und versuchen Sie es erneut.",
  );
}

export function MedicationBmpImportSheet(props: {
  patientId: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onImported?: (result: ConfirmMedicationBmpImportResult) => void;
}) {
  const { patientId, open, onOpenChange, onImported } = props;
  const { lang } = useLang();
  const language: Language = lang === "de" ? "de" : "ru";
  const tx: Bilingual = (ru, de) => (language === "de" ? de : ru);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const idempotencyKeyRef = useRef<string | null>(null);
  const [carrierXml, setCarrierXml] = useState("");
  const [fileName, setFileName] = useState("");
  const [preview, setPreview] = useState<MedicationBmpImportPreview | null>(null);
  const [result, setResult] = useState<ConfirmMedicationBmpImportResult | null>(null);
  const [acknowledged, setAcknowledged] = useState(false);
  const [operation, setOperation] = useState<BmpImportOperation>("idle");
  const scannerAvailable = isMedicationBmpScannerAvailable();

  const busy = operation === "previewing" || operation === "confirming" || operation === "scanning";
  const confirmable = preview ? canConfirmMedicationBmpPreview(preview) : false;
  const requiresFreshPreview = operation === "stale"
    || operation === "identity_mismatch"
    || operation === "idempotency_conflict";

  function resetPreview(nextXml = carrierXml) {
    setCarrierXml(nextXml);
    setPreview(null);
    setResult(null);
    setAcknowledged(false);
    setOperation("idle");
    idempotencyKeyRef.current = null;
  }

  function closeSheet() {
    if (busy) return;
    onOpenChange(false);
    setCarrierXml("");
    setFileName("");
    setPreview(null);
    setResult(null);
    setAcknowledged(false);
    setOperation("idle");
    idempotencyKeyRef.current = null;
  }

  async function handleFile(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    if (file.size > MEDICATION_BMP_MAX_BYTES) {
      setFileName(file.name);
      resetPreview("");
      setOperation("file_too_large");
      return;
    }
    try {
      const text = decodeMedicationBmpCarrierBytes(await file.arrayBuffer());
      setFileName(file.name);
      resetPreview(text);
    } catch {
      setOperation("error");
    }
  }

  async function createPreview() {
    if (!carrierXml.trim()) return;
    setOperation("previewing");
    setResult(null);
    setAcknowledged(false);
    idempotencyKeyRef.current = null;
    try {
      const response = await previewMedicationBmpImport(patientId, carrierXml.trim());
      setPreview(response);
      setOperation("idle");
    } catch (error) {
      setPreview(null);
      setOperation(medicationBmpOperationForError(error));
    }
  }

  async function scanCarrier() {
    setOperation("scanning");
    setPreview(null);
    setResult(null);
    setAcknowledged(false);
    idempotencyKeyRef.current = null;
    try {
      const scan = await scanMedicationBmpCarrier({
        instruction: tx(
          "Поместите Data Matrix с плана BMP в центр рамки",
          "Data Matrix des BMP mittig im Rahmen platzieren",
        ),
        cancel: tx("Отмена", "Abbrechen"),
        torchOn: tx("Включить свет", "Licht an"),
        torchOff: tx("Выключить свет", "Licht aus"),
        invalid: tx(
          "Это не поддерживаемый BMP Data Matrix",
          "Dies ist kein unterstützter BMP Data Matrix",
        ),
      });
      setCarrierXml(scan.carrierXml);
      setFileName(tx("BMP · скан камеры", "BMP · Kamera-Scan"));
      setOperation("previewing");
      const response = await previewMedicationBmpImport(patientId, scan.carrierXml.trim());
      setPreview(response);
      setOperation("idle");
    } catch (error) {
      if (error instanceof MedicationBmpScannerError) {
        if (error.code === "scan_cancelled") {
          setOperation("idle");
          return;
        }
        if (error.code === "camera_permission_denied") {
          setOperation("camera_permission_denied");
          return;
        }
        if (error.code === "invalid_bmp_carrier") {
          setOperation("scanner_invalid");
          return;
        }
        setOperation("scanner_error");
        return;
      }
      setOperation(medicationBmpOperationForError(error));
    }
  }

  async function confirmImport() {
    if (!preview || !acknowledged || !canConfirmMedicationBmpPreview(preview)) return;
    const idempotencyKey = resolveMedicationBmpIdempotencyKey(idempotencyKeyRef.current);
    idempotencyKeyRef.current = idempotencyKey;
    setOperation("confirming");
    try {
      const response = await confirmMedicationBmpImport(patientId, {
        carrier_xml: carrierXml.trim(),
        preview_fingerprint: preview.preview_fingerprint,
        idempotency_key: idempotencyKey,
        staff_acknowledged: true,
      });
      setResult(response);
      setOperation("idle");
      if (onImported) onImported(response);
    } catch (error) {
      const nextOperation = medicationBmpOperationForError(error);
      if (nextOperation !== "error") setAcknowledged(false);
      setOperation(nextOperation);
    }
  }

  if (!open) return null;

  return (
    <PatientSheetScaffold
      icon={PillBottle}
      open
      onOpenChange={(nextOpen) => {
        if (nextOpen) onOpenChange(true);
        else closeSheet();
      }}
        width="detail-wide"
        title={tx("Импорт плана медикаментов BMP", "BMP-Medikationsplan importieren")}
        description={tx(
          "В Android-приложении отсканируйте Data Matrix с печатного BMP или загрузите уже декодированный XML. До подтверждения план не изменяется.",
          "Scannen Sie in der Android-App den Data Matrix des ausgedruckten BMP oder laden Sie bereits dekodiertes XML hoch. Vor der Bestätigung wird der Plan nicht geändert.",
        )}
        footer={result ? (
          <Button type="button" size="sm" className="h-8 rounded-lg" onClick={closeSheet}>
            {tx("Готово", "Fertig")}
          </Button>
        ) : (
          <>
            <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" disabled={busy} onClick={closeSheet}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            {preview ? (
              <Button
                type="button"
                size="sm"
                className="h-8 rounded-lg"
                disabled={busy || requiresFreshPreview || !acknowledged || !confirmable}
                onClick={() => void confirmImport()}
              >
                {operation === "confirming" ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
                {tx("Подтвердить импорт", "Import bestätigen")}
              </Button>
            ) : (
              <Button
                type="button"
                size="sm"
                className="h-8 rounded-lg"
                disabled={busy || !carrierXml.trim()}
                onClick={() => void createPreview()}
              >
                {operation === "previewing" ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
                {tx("Проверить BMP", "BMP prüfen")}
              </Button>
            )}
          </>
        )}
      >
        {result ? (
          <section className="rounded-xl border border-emerald-200 bg-emerald-50/60 p-4" role="status">
            <div className="flex items-start gap-2.5">
              <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-emerald-700" />
              <div>
                <h3 className="text-sm font-semibold text-foreground">{tx("BMP импортирован", "BMP importiert")}</h3>
                <p className="mt-1 text-xs leading-5 text-muted-foreground">
                  {tx(
                    `Импортировано: ${result.imported_medications}. Заменено текущих записей: ${result.superseded_medications}.`,
                    `Importiert: ${result.imported_medications}. Ersetzte aktuelle Einträge: ${result.superseded_medications}.`,
                  )}
                </p>
                {result.idempotent_replay ? (
                  <p className="mt-1 text-[11px] text-muted-foreground">
                    {tx("Показан результат безопасного повторного запроса.", "Ergebnis einer sicheren Wiederholung.")}
                  </p>
                ) : null}
              </div>
            </div>
          </section>
        ) : (
          <>
            <section className="rounded-xl border bg-card p-3">
              <div className="flex flex-wrap items-start justify-between gap-2">
                <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={CodeXml}>{tx("Декодированный XML", "Dekodiertes XML")}</SectionHeading></h3>
                <div className="flex flex-wrap items-center gap-2">
                  {scannerAvailable ? (
                    <Button type="button" size="sm" className="h-8 rounded-lg" disabled={busy} onClick={() => void scanCarrier()}>
                      {operation === "scanning" ? <LoaderCircle className="size-3.5 animate-spin" /> : <ScanLine className="size-3.5" />}
                      {tx("Сканировать BMP", "BMP scannen")}
                    </Button>
                  ) : null}
                  <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" disabled={busy} onClick={() => fileInputRef.current?.click()}>
                    <FileUp className="size-3.5" />
                    {tx("Загрузить XML", "XML laden")}
                  </Button>
                </div>
                <input
                  ref={fileInputRef}
                  type="file"
                  accept=".xml,text/xml,application/xml"
                  className="sr-only"
                  aria-label={tx("Загрузить XML BMP", "BMP-XML laden")}
                  onChange={(event) => void handleFile(event)}
                />
              </div>
              {fileName ? (
                <p className="mt-2 break-all text-[11px] text-muted-foreground">{fileName}</p>
              ) : null}
              <textarea
                value={carrierXml}
                disabled={busy}
                spellCheck={false}
                aria-label={tx("XML носителя BMP", "XML des BMP-Datenträgers")}
                placeholder={'<MP v="028" ...>…</MP>'}
                className="mt-3 min-h-36 w-full resize-y rounded-lg border border-border bg-field px-3 py-2 font-mono text-xs text-foreground outline-none focus:ring-2 focus:ring-ring/40"
                onChange={(event) => {
                  setFileName("");
                  resetPreview(event.target.value);
                }}
              />
            </section>

            {operation === "stale"
              || operation === "identity_mismatch"
              || operation === "idempotency_conflict"
              || operation === "file_too_large"
              || operation === "camera_permission_denied"
              || operation === "scanner_invalid"
              || operation === "scanner_error"
              || operation === "error" ? (
                <div role="alert" className="rounded-xl border border-rose-200 bg-rose-50 px-3 py-2.5 text-xs leading-5 text-rose-800">
                  <p>{medicationBmpOperationMessage(operation, language)}</p>
                  {preview && operation !== "error" ? (
                    <Button type="button" size="sm" variant="outline" className="mt-2 h-8 rounded-lg border-rose-200 bg-card" onClick={() => void createPreview()}>
                      <RefreshCw className="size-3.5" />
                      {tx("Обновить предпросмотр", "Vorschau aktualisieren")}
                    </Button>
                  ) : null}
                </div>
              ) : null}

            {preview ? (
              <>
                <MedicationBmpImportPreviewContent preview={preview} language={language} />
                <label className={cn(
                  "flex items-start gap-2.5 rounded-xl border px-3 py-3 text-xs leading-5",
                  confirmable ? "border-border bg-card" : "border-muted bg-muted/25 text-muted-foreground",
                )}>
                  <input
                    type="checkbox"
                    className="mt-0.5 size-4 shrink-0 accent-[var(--brand)]"
                    checked={acknowledged}
                    disabled={!confirmable || busy}
                    onChange={(event) => setAcknowledged(event.target.checked)}
                  />
                  <span>
                    {tx(
                      "Я проверил(а) пациента, автора и все строки BMP. Я понимаю, что импорт полностью заменит текущий план медикаментов и не является рекомендацией по лечению.",
                      "Ich habe Patient, Aussteller und alle BMP-Zeilen geprüft. Mir ist bewusst, dass der Import den aktuellen Medikationsplan vollständig ersetzt und keine Behandlungsempfehlung darstellt.",
                    )}
                  </span>
                </label>
                {!confirmable ? (
                  <StatusChip role="status" tone="warning" className="flex items-start"><CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" /><span>
                    {!preview.permissions.can_confirm
                      ? tx(
                          "Сервер не разрешает подтверждение этой версии BMP. Проверьте блокирующие пункты и права доступа.",
                          "Der Server erlaubt die Bestätigung dieser BMP-Version nicht. Prüfen Sie blockierende Punkte und Zugriffsrechte.",
                        )
                      : tx(
                          "Подтверждение станет доступно только после устранения всех блокирующих пунктов. Торговое название или PZN не заменяют отсутствующее ACT-значение.",
                          "Die Bestätigung wird erst möglich, wenn alle blockierenden Punkte geklärt sind. Handelsname oder PZN ersetzen keine fehlende ACT-Bedeutung.",
                        )}
                  </span></StatusChip>
                ) : null}
              </>
            ) : null}
          </>
        )}
        </PatientSheetScaffold>
  );
}

export function MedicationBmpImportAction(props: {
  patientId: string;
  disabled?: boolean;
  onImported?: (result: ConfirmMedicationBmpImportResult) => void;
}) {
  const { patientId, onImported } = props;
  const disabled = props.disabled ?? false;
  const { lang } = useLang();
  const [open, setOpen] = useState(false);

  return (
    <>
      <Button
        type="button"
        size="sm"
        variant="outline"
        className="h-8 rounded-lg"
        disabled={disabled}
        onClick={() => setOpen(true)}
      >
        <FileUp className="size-3.5" />
        {lang === "de" ? "BMP-XML importieren" : "Импорт BMP-XML"}
      </Button>

      {open ? (
        <MedicationBmpImportSheet
          patientId={patientId}
          open={open}
          onOpenChange={setOpen}
          onImported={onImported}
        />
      ) : null}
    </>
  );
}
