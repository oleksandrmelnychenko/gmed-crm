import { SectionHeading } from "@/components/ui/section-heading";
import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { ClipboardCheck, Link2, ReceiptText, CalendarClock, ListOrdered, NotebookPen, FileText, Building2, Check, FileUp, LoaderCircle, RotateCcw, Users } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Banner, Field } from "@/components/ui-shell";
import { PdfPreview } from "@/components/pdf-pages-preview";
import { useLang } from "@/lib/i18n";
import { ApiRequestError } from "@/lib/api";
import { formatRecognizedMoney } from "@/lib/money";
import type { OrderOption, PatientOption } from "../model/types";
import { blankImportFields, importFieldIsRecognized, importFieldsFromPreview, importFieldsWithDefaultCurrency, importInvoiceDateInFuture, importTotalsMatch, invoiceSourceCanSave, isInvoiceXml, normalizeInvoiceFile, type InvoiceImportFields, type InvoiceImportPreview, type InvoiceImportScope } from "../model/import-model";
import { translatedInvoiceRefusal } from "../model/invoice-errors";
import { appDateKey } from "@/lib/app-time-zone";
import { confirmCompanyInvoiceImport, confirmInvoiceImport, discardInvoiceImportSource, parseInvoiceFile, uploadInvoiceSource } from "../data/invoice-import-api";
import { matchInvoicePatient, matchInvoiceRecipient } from "../model/patient-match";
import { XmlInvoiceOriginal } from "./xml-invoice-original";
import { StructuredInvoiceDetails } from "./structured-invoice-details";
import { InvoiceSupplierField, type InvoiceSupplierProvider } from "./invoice-supplier-field";
import { InvoiceImportAmounts } from "./invoice-import-amounts";
import { fetchOrder } from "@/pages/orders/data/order-api";
import { supplierInvoiceServiceOptions, supplierInvoiceServiceRequired } from "@/pages/orders/model/order-model";
import type { Leistung } from "@/pages/orders/model/types";
import { defaultInvoiceVatCalculation, invoiceVatRate, validInvoiceVatRate } from "../model/import-amounts";
import { runAsyncAction } from "../model/async-action";

const ALLOWED_UPLOAD_MIME_TYPES = new Set(["application/pdf", "image/png", "image/jpeg"]);
const CURRENCY_CODE_RE = /^[A-Z]{3}$/;

function buildUniqueKeys<T>(items: readonly T[], baseKey: (item: T) => string): Array<{ key: string; item: T }> {
  const counts = new Map<string, number>();
  return items.map((item) => {
    const base = baseKey(item);
    const seen = counts.get(base) ?? 0;
    counts.set(base, seen + 1);
    return { key: seen === 0 ? base : `${base}#${seen}`, item };
  });
}

type Props = {
  patients: PatientOption[];
  orders: OrderOption[];
  initialPatientId?: string;
  initialOrderId?: string;
  optionsError?: string | null;
  onClose: () => void;
  onCreated: (result: { id: string; scope: InvoiceImportScope; orderId?: string }) => void;
};

export function InvoiceImportSheet(props: Props) {
  const { patients, orders, optionsError, onClose, onCreated } = props;
  const initialPatientId = props.initialPatientId ?? "";
  const initialOrderId = props.initialOrderId ?? "";
  const { lang } = useLang();
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;
  const replaceOriginalFailed = tx("Не удалось заменить оригинал. Обновите список счетов и повторите.", "Das Original konnte nicht ersetzt werden. Rechnungsliste aktualisieren und erneut versuchen.");
  const [scope, setScope] = useState<InvoiceImportScope>(
    initialPatientId || initialOrderId ? "patient_order" : "company",
  );
  const [manualPatientId, setManualPatientId] = useState<string | null>(initialPatientId || orders.find((order) => order.id === initialOrderId)?.patient_id || null);
  const [orderId, setOrderId] = useState(initialOrderId);
  const [orderServiceId, setOrderServiceId] = useState("");
  const [orderServices, setOrderServices] = useState<{ orderId: string; services: Leistung[] } | null>(null);
  const [orderServicesReload, setOrderServicesReload] = useState(0);
  const [fields, setFields] = useState(() => importFieldsWithDefaultCurrency(blankImportFields()));
  const [vatCalculation, setVatCalculation] = useState(defaultInvoiceVatCalculation);
  const [systemSupplier, setSystemSupplier] = useState(false);
  const [supplierProvider, setSupplierProvider] = useState<InvoiceSupplierProvider | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [previewUrl, setPreviewUrl] = useState("");
  const [preview, setPreview] = useState<InvoiceImportPreview | null>(null);
  const [parsing, setParsing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [parseError, setParseError] = useState("");
  const [documentId, setDocumentId] = useState("");
  const [notes, setNotes] = useState("");
  const [confirmedBinding, setConfirmedBinding] = useState<{ scope: InvoiceImportScope; patientId: string; orderId: string } | null>(null);
  const [showText, setShowText] = useState(false);
  const [originalPage, setOriginalPage] = useState(1);
  const fileInput = useRef<HTMLInputElement>(null);
  const request = useRef<AbortController | null>(null);
  const generation = useRef(0);
  const saveInProgress = useRef(false);
  const mounted = useRef(true);
  const uncommittedDocumentId = useRef("");

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      generation.current += 1;
      request.current?.abort();
      const orphan = uncommittedDocumentId.current;
      if (orphan) {
        uncommittedDocumentId.current = "";
        void discardInvoiceImportSource(orphan).catch(() => {});
      }
    };
  }, []);

  useEffect(() => {
    if (!previewUrl) return;
    return () => {
      URL.revokeObjectURL(previewUrl);
    };
  }, [previewUrl]);

  useEffect(() => {
    if (scope !== "patient_order" || !orderId) return;
    let active = true;
    fetchOrder(orderId)
      .then((order) => { if (active) setOrderServices({ orderId, services: Array.isArray(order?.leistungen) ? order.leistungen : [] }); })
      .catch(() => { if (active) setOrderServices({ orderId, services: [] }); });
    return () => { active = false; };
  }, [scope, orderId, orderServicesReload]);

  const patientMatch = useMemo(() => preview ? preview.structured
    ? matchInvoiceRecipient(preview.recipient?.name, patients) : matchInvoicePatient(preview.text, patients) : null, [preview, patients]);
  const patientsById = useMemo(() => new Map(patients.map((patient) => [patient.id, patient])), [patients]);
  const patientId = manualPatientId ?? patientMatch?.patientId ?? "";
  const bindingPatientId = scope === "patient_order" ? patientId : "";
  const bindingOrderId = scope === "patient_order" ? orderId : "";
  const confirmed = confirmedBinding?.scope === scope
    && confirmedBinding.patientId === bindingPatientId
    && confirmedBinding.orderId === bindingOrderId;
  const selectedPatient = patientsById.get(patientId);
  const patientOrders = useMemo(() => orders.filter((order) => order.patient_id === patientId), [orders, patientId]);
  const selectedOrder = patientOrders.find((order) => order.id === orderId);
  const serviceOptions = scope === "patient_order" && selectedOrder && orderServices?.orderId === orderId
    ? supplierInvoiceServiceOptions(orderServices.services)
    : [];
  const linkedOrderServiceId = serviceOptions.some((service) => service.id === orderServiceId) ? orderServiceId : "";
  const orderServicesLoaded = Boolean(orderId) && orderServices?.orderId === orderId;
  const orderServiceRequired = orderServicesLoaded && supplierInvoiceServiceRequired(orderServices?.services);
  const supplierRequired = scope === "company" || !orderId;
  const totalsValid = importTotalsMatch(fields);
  const contextReady = scope === "company"
    ? Boolean(fields.supplier_name.trim())
    : Boolean(selectedPatient && (!orderId || (selectedOrder && orderServicesLoaded && (!orderServiceRequired || linkedOrderServiceId))));
  const supplierReady = (!systemSupplier || Boolean(supplierProvider)) && (!supplierRequired || Boolean(fields.supplier_name.trim()));
  const vatRateValid = vatCalculation.selection === "manual" || validInvoiceVatRate(invoiceVatRate(vatCalculation));
  const invoiceDateInFuture = importInvoiceDateInFuture(fields);
  const ready = Boolean(invoiceSourceCanSave(file, preview) && contextReady && supplierReady && vatRateValid
    && fields.external_invoice_number.trim() && fields.invoice_date && !invoiceDateInFuture
    && CURRENCY_CODE_RE.test(fields.currency.trim().toUpperCase()) && totalsValid && confirmed);

  function setConfirmed(value: boolean) {
    setConfirmedBinding(value ? { scope, patientId: bindingPatientId, orderId: bindingOrderId } : null);
  }

  function updateField(key: keyof InvoiceImportFields, value: string) {
    setFields((current) => ({ ...current, [key]: value }));
    setConfirmed(false);
  }

  async function recognize(nextFile: File) {
    setVatCalculation(defaultInvoiceVatCalculation());
    setSupplierProvider(null);
    setSystemSupplier(false);
    request.current?.abort();
    const controller = new AbortController();
    request.current = controller;
    const version = ++generation.current;
    setParsing(true);
    setParseError("");
    setPreview(null);
    setConfirmed(false);
    await runAsyncAction(
      async () => {
        const result = await parseInvoiceFile(nextFile, controller.signal);
        if (version !== generation.current) return;
        setPreview(result);
        setFields(importFieldsWithDefaultCurrency(importFieldsFromPreview(result)));
        setConfirmed(false);
      },
      (failure) => {
        if (version !== generation.current || controller.signal.aborted) return;
        const status = failure instanceof ApiRequestError ? failure.status : undefined;
        setParseError(isInvoiceXml(nextFile)
          ? tx("Не удалось проверить XML инвойса. Нужен читаемый XML UBL или CII; повторите проверку либо выберите другой файл. Сохранение XML доступно после успешной проверки.", "Rechnungs-XML konnte nicht geprüft werden. Eine lesbare UBL- oder CII-Datei ist erforderlich; Prüfung wiederholen oder andere Datei wählen. XML kann erst nach erfolgreicher Prüfung gespeichert werden.")
          : status === 429
          ? tx("Сервис распознавания занят. Повторите через несколько секунд или заполните поля вручную.", "Die Erkennung ist ausgelastet. In einigen Sekunden erneut versuchen oder Angaben manuell eintragen.")
          : status === 503 || status === 404
            ? tx("Не удалось распознать счёт: сервис временно недоступен. Можно повторить или заполнить поля по оригиналу.", "Rechnung konnte nicht erkannt werden: Der Dienst ist vorübergehend nicht verfügbar. Erneut versuchen oder Angaben aus dem Original eintragen.")
            : tx("Не удалось распознать счёт. Можно повторить или заполнить поля по оригиналу.", "Rechnung konnte nicht erkannt werden. Erneut versuchen oder Angaben aus dem Original eintragen."));
      },
      () => {
        if (version === generation.current) setParsing(false);
      },
    );
  }

  async function discardUncommittedSource(sourceId: string): Promise<boolean> {
    if (!sourceId) return true;
    if (mounted.current) {
      setDocumentId((current) => (current === sourceId ? "" : current));
    }
    let settledOrOk = true;
    await runAsyncAction(
      async () => {
        await discardInvoiceImportSource(sourceId);
      },
      (failure) => {
        const settled = failure instanceof ApiRequestError && (failure.status === 404 || failure.status === 409);
        if (!settled) settledOrOk = false;
      },
    );
    if (!settledOrOk) return false;
    if (uncommittedDocumentId.current === sourceId) uncommittedDocumentId.current = "";
    return true;
  }

  async function selectFile(nextFile?: File) {
    if (!nextFile || saving || saveInProgress.current) return;
    nextFile = normalizeInvoiceFile(nextFile);
    const xml = isInvoiceXml(nextFile);
    if (!(ALLOWED_UPLOAD_MIME_TYPES.has(nextFile.type) || xml) || nextFile.size === 0 || nextFile.size > (xml ? 5 : 25) * 1024 * 1024) {
      setError(tx("Выберите PDF, PNG или JPG до 25 МБ либо XML UBL/CII до 5 МБ.", "PDF, PNG oder JPG bis 25 MB oder UBL/CII-XML bis 5 MB auswählen."));
      return;
    }
    const pendingOriginal = uncommittedDocumentId.current;
    if (pendingOriginal) {
      saveInProgress.current = true;
      setSaving(true);
      setError("");
      let discarded = true;
      await runAsyncAction(
        async () => {
          if (!(await discardUncommittedSource(pendingOriginal))) {
            discarded = false;
            if (mounted.current) setError(replaceOriginalFailed);
          }
        },
        () => {
          discarded = false;
          if (mounted.current) setError(replaceOriginalFailed);
        },
        () => {
          saveInProgress.current = false;
          if (mounted.current) setSaving(false);
        },
      );
      if (!discarded) return;
    }
    if (!mounted.current) return;
    const nextPreviewUrl = URL.createObjectURL(nextFile);
    setPreviewUrl(nextPreviewUrl);
    setFile(nextFile);
    if (manualPatientId === null) setOrderId("");
    setFields(importFieldsWithDefaultCurrency(blankImportFields()));
    setPreview(null);
    setNotes("");
    setConfirmed(false);
    setError("");
    setShowText(false);
    setOriginalPage(1);
    void recognize(nextFile);
  }

  function handleDialogClose() {
    if (saveInProgress.current) return;
    const orphan = uncommittedDocumentId.current || documentId;
    uncommittedDocumentId.current = "";
    if (orphan) {
      void discardInvoiceImportSource(orphan).catch(() => {});
    }
    onClose();
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    if (!ready || !file || parsing || saveInProgress.current) return;
    saveInProgress.current = true;
    if (scope === "patient_order") setManualPatientId(patientId);
    setSaving(true);
    setError("");
    let uploadedSourceId = "";
    await runAsyncAction(
      async () => {
        const pendingOriginal = uncommittedDocumentId.current;
        if (pendingOriginal && !(await discardUncommittedSource(pendingOriginal))) {
          setError(replaceOriginalFailed);
          return;
        }
        const uploaded = await uploadInvoiceSource(file, scope, patientId, orderId, fields);
        const sourceId = uploaded.id;
        uploadedSourceId = sourceId;
        if (!mounted.current) {
          void discardInvoiceImportSource(sourceId).catch(() => {});
          return;
        }
        uncommittedDocumentId.current = sourceId;
        setDocumentId(sourceId);
        const created = scope === "company"
          ? await confirmCompanyInvoiceImport(sourceId, fields, notes, systemSupplier ? supplierProvider?.id : undefined)
          : await confirmInvoiceImport(sourceId, patientId, orderId, fields, notes, systemSupplier ? supplierProvider?.id : undefined, linkedOrderServiceId);
        uncommittedDocumentId.current = "";
        if (mounted.current) setDocumentId("");
        onCreated({ id: created.id, scope, orderId: scope === "patient_order" ? orderId || undefined : undefined });
      },
      async (failure) => {
        const orphanedId = uploadedSourceId || uncommittedDocumentId.current;
        if (orphanedId) {
          await discardUncommittedSource(orphanedId);
        }
        const serviceMissing = failure instanceof ApiRequestError && failure.code === "external_invoice_service_required";
        if (mounted.current && serviceMissing) {
          setOrderServicesReload((value) => value + 1);
          setError(tx("Выберите услугу заказа, которую оплачивает этот счёт.", "Bitte die Leistung des Auftrags wählen, die diese Rechnung bezahlt."));
        } else if (mounted.current) {
          const generic = scope === "company"
            ? tx("Не удалось сохранить счёт компании. Проверьте реквизиты и повторите.", "Unternehmensrechnung konnte nicht gespeichert werden. Angaben prüfen und erneut versuchen.")
            : tx("Не удалось сохранить счёт. Проверьте реквизиты, привязку к клиенту и повторите.", "Rechnung konnte nicht gespeichert werden. Angaben und Patientenzuordnung prüfen und erneut versuchen.");
          setError(failure instanceof ApiRequestError && failure.status === 409
            ? tx("Такой счёт уже добавлен. Проверьте номер и оригинал документа.", "Diese Rechnung wurde bereits erfasst. Nummer und Originaldokument prüfen.")
            : failure instanceof ApiRequestError && failure.status === 422
              ? translatedInvoiceRefusal(failure, lang, generic)
              : generic);
        }
      },
      () => {
        saveInProgress.current = false;
        if (mounted.current) setSaving(false);
      },
    );
  }

  const labels: Record<keyof InvoiceImportFields, string> = {
    supplier_name: tx("Поставщик / клиника", "Lieferant / Klinik"),
    external_invoice_number: tx("Номер инвойса", "Rechnungsnummer"),
    invoice_date: tx("Дата инвойса", "Rechnungsdatum"), due_date: tx("Оплатить до", "Fällig am"),
    amount_net: tx("Сумма без НДС", "Nettobetrag"), amount_vat: tx("Сумма НДС", "Umsatzsteuerbetrag"),
    amount_gross: tx("Итого с НДС", "Gesamtbetrag inkl. USt."), currency: tx("Валюта", "Währung"),
  };
  const missingFields = (Object.keys(labels) as (keyof InvoiceImportFields)[])
    .filter((key) => key !== "due_date"
      && !(key === "supplier_name" && !supplierRequired)
      && !fields[key].trim());
  const invoiceDateFutureText = tx("Дата инвойса не может быть в будущем", "Das Rechnungsdatum darf nicht in der Zukunft liegen");
  const saveHint = !file
    ? tx("Выберите файл инвойса", "Rechnungsdatei auswählen")
    : parsing
      ? tx("Дождитесь завершения распознавания", "Erkennung abwarten")
      : !invoiceSourceCanSave(file, preview)
        ? tx("Сначала успешно распознайте документ", "Dokument zuerst erfolgreich erkennen")
        : systemSupplier && !supplierProvider
          ? tx("Выберите поставщика из системы или снимите отметку для ручного ввода", "Anbieter aus dem System auswählen oder Markierung für die manuelle Eingabe entfernen")
        : !vatRateValid
          ? tx("Укажите ставку НДС от 0 до 100 %", "Umsatzsteuersatz von 0 bis 100 % angeben")
        : missingFields.length > 0
          ? `${tx("Заполните поля", "Bitte ergänzen")}: ${missingFields.map((key) => labels[key]).join(", ")}`
          : invoiceDateInFuture
            ? invoiceDateFutureText
          : !totalsValid
            ? tx("Проверьте суммы: без НДС + НДС = итого", "Beträge prüfen: Netto + Umsatzsteuer = Brutto")
            : scope === "patient_order" && !selectedPatient
              ? tx("Выберите клиента", "Patient auswählen")
              : scope === "patient_order" && orderId && !selectedOrder
                ? tx("Выберите доступный заказ или сохраните без заказа", "Verfügbaren Auftrag auswählen oder ohne Auftrag speichern")
                : scope === "patient_order" && orderId && selectedOrder && !orderServicesLoaded
                  ? tx("Загрузка позиций заказа…", "Auftragspositionen werden geladen…")
                  : scope === "patient_order" && orderId && selectedOrder && orderServiceRequired && !linkedOrderServiceId
                    ? tx("Выберите услугу заказа, которую оплачивает этот счёт", "Bitte die Leistung des Auftrags wählen, die diese Rechnung bezahlt")
                    : !confirmed
                      ? tx("Подтвердите проверку реквизитов", "Prüfung der Angaben bestätigen")
                      : tx("Инвойс готов к сохранению", "Rechnung kann gespeichert werden");
  const recognitionMessage = preview?.warnings.includes("no_readable_text")
    ? tx("Не удалось прочитать текст документа. Заполните поля по оригиналу.", "Der Dokumenttext konnte nicht gelesen werden. Angaben aus dem Original eintragen.")
    : !preview?.extraction_complete
    ? tx("Не весь документ удалось прочитать.", "Das Dokument konnte nicht vollständig gelesen werden.")
    : preview.warnings.includes("low_ocr_confidence")
      ? tx("Часть текста распознана с низкой уверенностью.", "Ein Teil des Textes wurde unsicher erkannt.")
      : tx("Распознавание завершено.", "Erkennung abgeschlossen.");
  const documentKindMessage = preview?.document_kind && preview.document_kind !== "invoice"
    ? ({
        receipt: tx("Распознан чек или кассовый документ.", "Beleg oder Kassendokument erkannt."),
        cost_estimate: tx("Распознана предварительная смета, а не финальный инвойс.", "Kostenvoranschlag statt Schlussrechnung erkannt."),
        fee_agreement: tx("Распознано соглашение о гонораре, а не финальный инвойс.", "Honorarvereinbarung statt Schlussrechnung erkannt."),
        booking_confirmation: tx("Распознано подтверждение бронирования, а не финальный инвойс.", "Buchungsbestätigung statt Schlussrechnung erkannt."),
      } as const)[preview.document_kind]
    : null;

  return (
    <Dialog open dirty={Boolean(file)} onOpenChange={(open) => { if (!open) handleDialogClose(); }}>
      <DialogContent className="left-1/2 right-auto top-1/2 bottom-auto flex h-[min(940px,calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom)))] max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem)] max-w-[1480px] -translate-x-1/2 -translate-y-1/2 flex-col gap-0 overflow-hidden rounded-xl border-border/70 bg-card p-0 shadow-2xl sm:h-[min(calc(var(--vvh,100dvh)-2rem),940px)] sm:w-[min(96vw,1480px)] sm:max-w-[1480px] sm:pb-0">
        <form onSubmit={save} className="flex min-h-0 flex-1 flex-col" aria-label={tx("Импорт инвойса", "Rechnungsimport")}>
          <DialogHeader className="shrink-0 gap-0 border-b border-border/70 bg-muted/20 px-5 py-4 pr-14 sm:px-6">
            <DialogTitle><SectionHeading icon={ClipboardCheck}>{tx("Проверка входящего инвойса", "Eingangsrechnung prüfen")}</SectionHeading></DialogTitle>
          </DialogHeader>
          <div className="grid min-h-0 flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] lg:grid-cols-[minmax(0,1.08fr)_minmax(28rem,0.92fr)] lg:overflow-hidden">
            <section aria-label={tx("Оригинал инвойса", "Originalrechnung")} className="flex min-h-0 flex-col border-b bg-muted/15 lg:border-r lg:border-b-0">
              <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-border/70 bg-card px-4 py-3 sm:px-5">
                <div className="flex min-w-0 items-center gap-2 text-sm font-semibold"><SectionHeading icon={FileText}>{file?.name || tx("Оригинал документа", "Originaldokument")}</SectionHeading></div>
                <Button type="button" size="sm" className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0" disabled={saving} onClick={() => { if (fileInput.current) { fileInput.current.value = ""; fileInput.current.click(); } }}><FileUp className="size-4" />{file ? tx("Заменить", "Ersetzen") : tx("Выбрать файл", "Datei wählen")}</Button>
              </div>
              <input ref={fileInput} type="file" className="sr-only" aria-label={tx("Файл инвойса", "Rechnungsdatei")} accept="application/pdf,image/png,image/jpeg,application/xml,text/xml,.xml" onChange={(event) => { void selectFile(event.target.files?.[0]); event.target.value = ""; }} />
              {previewUrl ? (
                file && isInvoiceXml(file) ? <XmlInvoiceOriginal file={file} url={previewUrl} /> : file?.type === "application/pdf"
                  ? <div className="m-3 flex max-h-[min(22rem,42dvh)] min-h-[14rem] flex-1 overflow-hidden rounded-lg border border-border/70 bg-card shadow-sm lg:max-h-none lg:min-h-0"><PdfPreview source={file} page={originalPage} className="h-full w-full flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] bg-muted/40 p-3" /></div>
                  : <div className="m-3 flex max-h-[min(22rem,42dvh)] min-h-0 flex-1 items-start justify-center overflow-auto overscroll-contain [-webkit-overflow-scrolling:touch] rounded-lg border border-border/70 bg-card p-4 shadow-sm lg:max-h-none"><img src={previewUrl} alt={tx("Оригинал инвойса", "Originalrechnung")} className="h-auto max-w-full object-contain" /></div>
              ) : (
                <button type="button" className="m-5 flex flex-1 flex-col items-center justify-center gap-3 rounded-xl border-2 border-dashed px-6 py-12 text-center hover:bg-muted/50" onClick={() => fileInput.current?.click()}
                  onDragOver={(event) => event.preventDefault()} onDrop={(event) => { event.preventDefault(); void selectFile(event.dataTransfer.files[0]); }}>
                  <FileUp className="size-9 text-muted-foreground" /><span className="text-sm font-medium">{tx("Перетащите инвойс или выберите файл", "Rechnung hier ablegen oder Datei wählen")}</span><span className="text-xs text-muted-foreground">PDF · PNG · JPG · 25 MB / XML · 5 MB</span>
                </button>
              )}
            </section>
            <section aria-label={tx("Данные и клиент", "Angaben und Patient")} className="space-y-4 bg-muted/10 p-4 sm:p-5 lg:overflow-y-auto">
              <div className="space-y-3 rounded-xl border border-border/70 bg-card p-4 shadow-sm">
                <h3 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={Link2}>{tx("К чему относится входящий счёт", "Zuordnung der Eingangsrechnung")}</SectionHeading></h3>
                <div className="grid gap-2 sm:grid-cols-2">
                  <Button
                    type="button"
                    variant="ghost"
                    data-workspace-tab
                    aria-pressed={scope === "company"}
                    className="h-auto min-h-11 justify-start whitespace-normal px-3 py-2 text-left"
                    disabled={saving || Boolean(documentId)}
                    onClick={() => { setScope("company"); setConfirmed(false); }}
                  >
                    <Building2 className="size-4 shrink-0" />
                    <span><span className="block font-semibold">{tx("Расход компании", "Unternehmensausgabe")}</span><span className="block text-xs font-normal opacity-80">{tx("Счёт выставлен непосредственно GMED", "Rechnung direkt an GMED")}</span></span>
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    data-workspace-tab
                    aria-pressed={scope === "patient_order"}
                    className="h-auto min-h-11 justify-start whitespace-normal px-3 py-2 text-left"
                    disabled={saving || Boolean(documentId)}
                    onClick={() => { setScope("patient_order"); setConfirmed(false); }}
                  >
                    <Users className="size-4 shrink-0" />
                    <span><span className="block font-semibold">{tx("Расход клиента", "Patientenbezogene Ausgabe")}</span><span className="block text-xs font-normal opacity-80">{tx("Счёт относится к клиенту; заказ необязателен", "Rechnung gehört zum Patienten; Auftrag ist optional")}</span></span>
                  </Button>
                </div>
              </div>
              {scope === "patient_order" && optionsError ? <Banner tone="error" withIcon>{tx("Не удалось загрузить клиентов и заказы. Обновите страницу.", "Patienten und Aufträge konnten nicht geladen werden. Seite neu laden.")}</Banner> : null}
              {error ? <Banner tone="error" withIcon>{error}</Banner> : null}
              {scope === "patient_order" ? <div className="space-y-3 rounded-xl border border-border/70 bg-card p-4 shadow-sm">
                <h3 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={Users}>{tx("Привязка к клиенту", "Patientenzuordnung")}</SectionHeading></h3>
                {manualPatientId === null && patientMatch && !parsing ? <p className="text-xs text-muted-foreground" role="status">{patientMatch.status === "matched"
                  ? tx("Клиент подставлен из документа. Проверьте привязку; заказ можно выбрать при необходимости.", "Patient aus dem Dokument zugeordnet. Zuordnung prüfen; bei Bedarf einen Auftrag auswählen.")
                  : patientMatch.status === "ambiguous"
                    ? tx("Данные подходят нескольким клиентам или противоречат друг другу. Выберите клиента вручную.", "Die Angaben passen zu mehreren Patienten oder widersprechen sich. Patienten manuell auswählen.")
                    : tx("Не удалось определить клиента по документу. Выберите его вручную.", "Patient konnte nicht anhand des Dokuments zugeordnet werden. Bitte manuell auswählen.")}</p> : null}
                <Field label={tx("Клиент", "Patient")}><NativeComboboxSelect aria-label={tx("Клиент", "Patient")} value={patientId} disabled={saving || Boolean(documentId)} onChange={(event) => { setManualPatientId(event.target.value); setOrderId(""); setConfirmed(false); }}>
                  <option value="">{tx("Найти клиента по имени или ID", "Patient nach Name oder ID suchen")}</option>
                  {patients.map((patient) => <option key={patient.id} value={patient.id}>{[[patient.first_name, patient.last_name].filter(Boolean).join(" "), patient.patient_id].filter(Boolean).join(" · ")}</option>)}
                </NativeComboboxSelect></Field>
                <Field label={tx("Заказ клиента (необязательно)", "Auftrag des Patienten (optional)")}><NativeComboboxSelect aria-label={tx("Заказ клиента", "Auftrag des Patienten")} value={orderId} disabled={!patientId || saving || Boolean(documentId)} onChange={(event) => { setOrderId(event.target.value); setOrderServiceId(""); setConfirmed(false); }}>
                  <option value="">{tx("Без заказа", "Ohne Auftrag")}</option>
                  {orderId && !selectedOrder ? <option value={orderId} disabled>{tx("Заказ недоступен", "Auftrag nicht verfügbar")}</option> : null}
                  {patientOrders.map((order) => <option key={order.id} value={order.id}>{order.order_number}</option>)}
                </NativeComboboxSelect></Field>
                {serviceOptions.length > 0 ? <Field label={tx("Услуга заказа", "Leistung des Auftrags")} required={orderServiceRequired}><NativeComboboxSelect aria-label={tx("Услуга заказа", "Leistung des Auftrags")} value={linkedOrderServiceId} disabled={saving} onChange={(event) => { setOrderServiceId(event.target.value); setConfirmed(false); }}>
                  <option value="">{orderServiceRequired ? tx("Выберите услугу", "Leistung wählen") : tx("Услуга не привязана", "Keine Leistung zugeordnet")}</option>
                  {serviceOptions.map((service) => <option key={service.id} value={service.id}>{service.description}</option>)}
                </NativeComboboxSelect></Field> : null}
                {patientId && !orderId ? <div className="space-y-2 rounded-lg border border-amber-200 bg-amber-50/60 p-3 text-xs text-amber-900 dark:border-amber-500/30 dark:bg-amber-500/10 dark:text-amber-200">
                  <Badge variant="outline" className="border-amber-200 bg-amber-50 text-amber-800">{tx("Без заказа", "Ohne Auftrag")}</Badge>
                  <p>{tx("Инвойс будет виден в «Счета → Входящие» и «Баланс компании → Поставщики» с привязкой к клиенту. В экономику заказов он не включается.", "Die Rechnung erscheint unter „Rechnungen → Eingangsrechnungen“ und „Unternehmenssaldo → Lieferanten“ mit Patientenzuordnung. Sie wird keinem Auftrag wirtschaftlich zugerechnet.")}</p>
                </div> : null}
              </div> : null}
              <div className="space-y-3 rounded-xl border border-border/70 bg-card p-4 shadow-sm">
                <div className="flex items-center justify-between gap-2"><h3 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={ReceiptText}>{tx("Реквизиты инвойса", "Rechnungsangaben")}</SectionHeading></h3>
                  {file && !documentId && !saving ? <Button type="button" size="sm" variant="ghost" disabled={parsing} onClick={() => void recognize(file)}><RotateCcw className="size-3.5" />{tx("Распознать", "Erkennen")}</Button> : null}
                </div>
                {parsing ? <div className="flex items-center justify-between gap-2 rounded-lg bg-muted/50 p-3 text-xs" role="status"><span className="flex items-center gap-2"><LoaderCircle className="size-4 animate-spin" />{tx("Распознаём документ…", "Dokument wird erkannt…")}</span><Button variant="ghost" size="sm" type="button" onClick={() => { generation.current += 1; request.current?.abort(); setParsing(false); }}>{tx("Заполнить вручную", "Manuell ausfüllen")}</Button></div> : null}
                {parseError ? <Banner tone="warning" withIcon>{parseError}</Banner> : null}
                {preview && !parsing && !preview.structured ? <div className="rounded-lg border bg-muted/30 p-3 text-xs" role="status">{recognitionMessage}</div> : null}
                {documentKindMessage && !parsing ? <Banner tone="warning" withIcon>{documentKindMessage}</Banner> : null}
                {preview && !parsing ? <StructuredInvoiceDetails preview={preview} labels={labels} /> : null}
                {preview && !parsing && missingFields.length > 0 ? <Banner tone="warning" withIcon>{tx("Заполните поля", "Bitte ergänzen")}: {missingFields.map((key) => labels[key]).join(", ")}.</Banner> : null}
                {preview?.warnings.includes("tax_treatment_requires_review") ? <Banner tone="warning" withIcon>{preview.structured
                  ? tx("Reverse Charge: суммы и НДС прочитаны из XML. Налоговый режим для бухгалтерского учёта требует проверки.", "Reverse Charge: Beträge und Umsatzsteuer wurden aus XML gelesen. Die steuerliche Behandlung in der Buchhaltung ist zu prüfen.")
                  : preview.warnings.includes("invoice_vat_explicitly_not_charged")
                  ? tx("Reverse Charge: в самом счёте НДС не начислен. Суммы подставлены по документу; налоговый режим для бухгалтерского учёта требует проверки.", "Reverse Charge: Die Rechnung weist keine Umsatzsteuer aus. Beträge wurden aus dem Dokument übernommen; die steuerliche Behandlung in der Buchhaltung ist zu prüfen.")
                  : tx("В документе указан Reverse Charge; налоговый режим автоматически не определяется.", "Das Dokument nennt Reverse Charge; die steuerliche Behandlung wird nicht automatisch bestimmt.")}</Banner> : null}
                {preview?.warnings.includes("conflicting_tax_statement") ? <Banner tone="warning" withIcon>{tx("Текст о НДС противоречит суммам в документе.", "Der Steuerhinweis widerspricht den Beträgen im Dokument.")}</Banner> : null}
                {preview?.warnings.includes("amount_net_derived_from_totals") ? <p className="text-xs text-muted-foreground">{tx("Сумма без НДС рассчитана как итог минус указанный НДС.", "Netto wurde aus Brutto abzüglich der ausgewiesenen Umsatzsteuer berechnet.")}</p> : null}
                <fieldset disabled={parsing || saving} className="grid gap-3 sm:grid-cols-2">
                  {(Object.keys(labels) as (keyof InvoiceImportFields)[]).filter(key => !key.startsWith("amount_") && key !== "currency").map((key) => <Field key={key} label={labels[key]}>
                    {key === "supplier_name" ? <InvoiceSupplierField
                      label={labels[key]} name={fields.supplier_name} system={systemSupplier} provider={supplierProvider} disabled={parsing || saving} required={supplierRequired}
                      onNameChange={value => updateField("supplier_name", value)}
                      onModeChange={value => { setSystemSupplier(value); setSupplierProvider(null); setConfirmed(false); }}
                      onProviderChange={provider => { setSupplierProvider(provider); updateField("supplier_name", provider?.name ?? ""); }}
                    /> : <Input aria-label={labels[key]} value={fields[key]} required={key !== "due_date"} type={key.endsWith("date") ? "date" : "text"}
                      max={key === "invoice_date" ? appDateKey() : undefined}
                      aria-invalid={key === "invoice_date" && invoiceDateInFuture ? true : undefined}
                      onChange={(event) => updateField(key, event.target.value)} />}
                    {key === "invoice_date" && invoiceDateInFuture ? <p className="text-xs leading-4 text-destructive">{invoiceDateFutureText}.</p> : null}
                    {preview?.field_sources?.[key] && importFieldIsRecognized(key, fields[key], preview) ? <p className="text-xs leading-4 text-muted-foreground" title={preview.field_sources[key].text}>
                      {preview.field_sources[key].method === "document_without_vat"
                        ? tx("По фразе в счёте: «без НДС».", "Laut Rechnung: ohne Umsatzsteuer.")
                        : tx(`Рассчитано от даты счёта: +${preview.field_sources[key].days} дней.`, `Ab Rechnungsdatum berechnet: +${preview.field_sources[key].days} Tage.`)}
                    </p> : null}
                  </Field>)}
                </fieldset>
                <InvoiceImportAmounts fields={fields} labels={labels} calculation={vatCalculation} preview={preview} disabled={parsing || saving}
                  onChange={(nextFields, nextCalculation) => { setFields(nextFields); setVatCalculation(nextCalculation); setConfirmed(false); }} />
                {!parsing && fields.amount_gross && !totalsValid ? <p className="text-xs text-amber-700">{tx("Укажите все суммы: без НДС + НДС должно равняться итогу. Если НДС нет, укажите 0.", "Alle Beträge angeben: Netto + Umsatzsteuer muss Brutto entsprechen. Ohne Umsatzsteuer 0 eintragen.")}</p> : null}
              </div>
              {preview?.payment && (preview.payment.terms?.length || preview.payment.method || preview.payment.amount_due != null) ? <div className="space-y-2 rounded-xl border border-border/70 bg-card p-4 text-xs shadow-sm">
                <h3 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={CalendarClock}>{tx("Условия оплаты из документа", "Zahlungsbedingungen laut Dokument")}</SectionHeading></h3>
                {preview.payment.terms
                  ? buildUniqueKeys(preview.payment.terms, (term) => term).map(({ key, item: term }) => (
                      <p key={key}>{term}</p>
                    ))
                  : null}
                {preview.payment.amount_due != null ? <p className="font-medium">{tx("К оплате по XML", "Zahlbetrag laut XML")}: <span className="money">{formatRecognizedMoney(preview.payment.amount_due, preview.fields.currency)}</span></p> : null}
                {preview.payment.prepaid != null ? <p>{tx("Предоплата по XML", "Vorauszahlung laut XML")}: <span className="money">{formatRecognizedMoney(preview.payment.prepaid, preview.fields.currency)}</span></p> : null}
                {preview.payment.rounding != null ? <p>{tx("Округление", "Rundung")}: <span className="money">{formatRecognizedMoney(preview.payment.rounding, preview.fields.currency)}</span></p> : null}
                {preview.warnings.includes("payable_differs_from_total") ? <p>{tx("К оплате и итог инвойса различаются. В инвойс переносится полная сумма; передоплата из XML не создаёт платёж автоматически.", "Zahlbetrag und Rechnungsbrutto unterscheiden sich. Übernommen wird der volle Rechnungsbetrag; eine XML-Vorauszahlung erzeugt nicht automatisch eine Zahlung.")}</p> : null}
                {preview.payment.method === "direct_debit" ? <p>{tx("Автоматическое списание", "Lastschrift")}{preview.payment.collection_date ? ` · ${preview.payment.collection_date.split("-").reverse().join(".")}` : ""}</p> : null}
              </div> : null}
              {preview?.line_items?.length ? <div className="space-y-3 rounded-xl border border-border/70 bg-card p-4 shadow-sm"><h3 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={ListOrdered}>{tx("Позиции в документе", "Positionen im Dokument")}</SectionHeading> <span className="rounded-full border border-border/70 bg-muted/40 px-2 py-0.5 text-xs font-medium tabular-nums">{preview.line_items.length}</span></h3>
                {preview.warnings.includes("line_items_total_mismatch") ? <Banner tone="warning" withIcon>{tx("Сумма распознанных позиций не совпадает с итогом.", "Die Summe der erkannten Positionen stimmt nicht mit dem Gesamtbetrag überein.")}</Banner> : null}
                {preview.warnings.includes("line_item_amount_recovered_from_subtotal") ? <Banner tone="warning" withIcon>{tx("В одной позиции OCR потерял десятичный разделитель. Сумма восстановлена только по точному совпадению с напечатанным подытогом.", "Bei einer Position hat die OCR das Dezimaltrennzeichen verloren. Der Betrag wurde nur anhand der exakten Übereinstimmung mit der gedruckten Zwischensumme rekonstruiert.")}</Banner> : null}
                <div className="divide-y rounded-lg border text-xs">{buildUniqueKeys(preview.line_items, (line) => `${String(line.name ?? line.description ?? "")}:${String(line.price_subtotal ?? line.amount ?? "")}:${String(line.qty ?? "")}:${String(line.unit_price ?? "")}:${String(line.page ?? "")}`).map(({ key, item: line }) => <div key={key} className="space-y-1.5 p-3">
                  <div className="flex justify-between gap-3"><span>{String(line.name ?? line.description ?? "")}</span><span className="shrink-0 font-mono">{formatRecognizedMoney(line.price_subtotal ?? line.amount, preview.fields.currency)}</span></div>
                  <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-muted-foreground">
                    {line.qty != null ? <span>{tx("Кол-во", "Menge")}: {String(line.qty)}{line.unit_price != null ? ` · ${tx("Цена", "Preis")}: ${formatRecognizedMoney(line.unit_price, preview.fields.currency)}` : ""}{line.price_base_quantity != null && Number(line.price_base_quantity) !== 1 ? ` ${tx("за", "je")} ${String(line.price_base_quantity)}` : ""}</span> : null}
                    {line.vat_rate != null ? <span>{tx("НДС", "USt.")}: {String(line.vat_rate)} %</span> : null}
                    {line.service_period ? <span>{String(line.service_period)}</span> : null}
                    {file?.type === "application/pdf" && typeof line.page === "number" && Number.isInteger(line.page) && line.page > 0 ? <button type="button" className="underline underline-offset-2 hover:text-foreground" onClick={() => setOriginalPage(line.page as number)}>{tx("Стр.", "Seite")} {line.page}</button> : null}
                  </div>
                </div>)}</div></div> : null}
              <div className="space-y-3 rounded-xl border border-border/70 bg-card p-4 shadow-sm">
                <h3 className="flex items-center gap-2 text-sm font-semibold"><SectionHeading icon={NotebookPen}>{tx("Проверка и примечание", "Prüfung und Notiz")}</SectionHeading></h3>
                {preview?.text ? <div><Button type="button" variant="outline" size="sm" onClick={() => setShowText(!showText)}>{showText ? tx("Скрыть текст", "Text ausblenden") : tx("Показать распознанный текст", "Erkannten Text anzeigen")}</Button>{showText ? <pre className="mt-2 max-h-64 overflow-auto whitespace-pre-wrap rounded-lg border border-border/70 bg-muted/30 p-3 text-xs">{preview.text}</pre> : null}</div> : null}
                <Field label={tx("Примечание", "Notiz")}><textarea aria-label={tx("Примечание", "Notiz")} value={notes} disabled={saving} onChange={(event) => setNotes(event.target.value)} rows={3} className="w-full rounded-md border bg-field px-3 py-2 text-base pointer-coarse:text-base lg:text-sm" /></Field>
                <label className="flex items-start gap-2 rounded-lg border border-border/60 bg-muted/25 p-3 text-xs leading-5"><input type="checkbox" className="mt-0.5 size-4 shrink-0 accent-orange-500" checked={confirmed} disabled={parsing || saving || !contextReady} onChange={(event) => setConfirmed(event.target.checked)} /><span>{scope === "company"
                  ? tx("Я сверил реквизиты с оригиналом и проверил, что счёт выставлен нашей компании.", "Ich habe die Angaben mit dem Original verglichen und geprüft, dass die Rechnung an unser Unternehmen gestellt ist.")
                  : tx("Я сверил реквизиты с оригиналом и проверил, что выбран верный клиент и заказ.", "Ich habe die Angaben mit dem Original verglichen und Patient sowie Auftrag geprüft.")}</span></label>
              </div>
            </section>
          </div>
          <footer className="flex shrink-0 flex-col items-stretch gap-2 border-t border-border/70 bg-muted/20 px-5 py-3 pb-[max(0.75rem,var(--safe-area-bottom))] sm:flex-row sm:items-center sm:justify-between sm:gap-3 sm:px-6">
            <span className={`min-w-0 text-xs sm:truncate ${ready ? "text-emerald-700 dark:text-emerald-400" : "text-muted-foreground"}`}>{saveHint}</span>
            <Button type="submit" className="min-h-10 w-full pointer-coarse:min-h-11 sm:ml-auto sm:w-auto sm:min-w-48 lg:pointer-fine:min-h-0" disabled={!ready || parsing || saving}>{saving ? <LoaderCircle className="size-4 animate-spin" /> : <Check className="size-4" />}{saving ? tx("Сохраняем…", "Wird gespeichert…") : tx("Подтвердить и сохранить", "Bestätigen und speichern")}</Button>
          </footer>
        </form>
      </DialogContent>
    </Dialog>
  );
}
