import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type FormEvent,
  type SetStateAction,
} from "react";
import {
  CalendarClock,
  ClipboardList,
  NotebookPen,
  ReceiptText,
  Wallet,
} from "lucide-react";
import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { toast } from "@/components/ui/toast";
import {
  Banner,
  Field,
  inputClass as inputClassName,
  selectClass as selectClassName,
  textareaClass as textareaClassName,
} from "@/components/ui-shell";
import { ApiRequestError, apiFetch } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { parseMoneyInput } from "@/lib/money";
import {
  discardInvoiceImportSource,
  parseInvoiceFile,
  uploadInvoiceSource,
} from "@/pages/invoices/data/invoice-import-api";
import {
  invoiceSourceCanSave,
  isInvoiceXml,
  type InvoiceImportPreview,
} from "@/pages/invoices/model/import-model";
import { localizeInvoiceError } from "@/pages/invoices/model/invoice-errors";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import { runWithFinally } from "../../model/async-task";
import {
  blankExternalInvoiceForm,
  externalInvoiceCreateStatuses,
  optString,
  supplierInvoiceServiceOptions,
  supplierInvoiceServiceRequired,
} from "../../model/order-model";
import { createOrderPageLabels } from "../../model/orders-page-helpers";
import type {
  ExternalInvoiceFormState,
  ExternalInvoicePaidBy,
  ExternalInvoiceStatus,
  OrderDetail,
  ProviderOption,
} from "../../model/types";
import type { VisitClinicInvoiceTarget } from "../order-after-visits";
import type { BasketOutlayDraft } from "../order-basket-panel";
import {
  OrderExternalInvoiceUpload,
  applyRecognizedInvoiceToOrderForm,
  buildOrderExternalInvoiceUploadFields,
  matchProviderBySupplierName,
  resolveExternalInvoiceSupplierName,
  validateOrderInvoiceFile,
} from "../order-external-invoice-upload";
import { OrderSheetSection } from "../shared/orders-primitives";

export type OrderExternalInvoiceSheetProps = {
  open: boolean;
  orderId: string | null;
  orderDetail: OrderDetail | null;
  detailPatientId: string | null;
  initialVisitTarget: VisitClinicInvoiceTarget | null;
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  canDecidePayment: boolean;
  basketEditable: boolean;
  onClose: () => void;
  onCreated: () => void;
  onMoveToBasket: (draft: BasketOutlayDraft) => void;
};

function parseErrorText(uploadFile: File, status: number | undefined, lang: string): string {
  if (isInvoiceXml(uploadFile)) {
    return lang === "de"
      ? "Rechnungs-XML konnte nicht geprüft werden. Eine lesbare UBL- oder CII-Datei ist erforderlich; Prüfung wiederholen oder andere Datei wählen."
      : "Не удалось проверить XML счёта. Нужен читаемый XML UBL или CII; повторите проверку или выберите другой файл.";
  }
  if (status === 429) {
    return lang === "de"
      ? "Die Erkennung ist ausgelastet. Datei bleibt angehängt — erneut versuchen oder Angaben manuell eintragen."
      : "Сервис распознавания занят. Файл останется прикреплённым — повторите попытку или заполните поля вручную.";
  }
  if (status === 503 || status === 404) {
    return lang === "de"
      ? "Erkennungsdienst vorübergehend nicht verfügbar. Datei bleibt angehängt — Angaben bitte manuell eintragen."
      : "Сервис распознавания временно недоступен. Файл останется прикреплённым — заполните поля вручную.";
  }
  return lang === "de"
    ? "Rechnung konnte nicht automatisch erkannt werden. Datei bleibt angehängt — Angaben bitte manuell eintragen."
    : "Не удалось автоматически распознать счёт. Файл останется прикреплённым — заполните поля вручную.";
}

function validateExternalInvoiceSubmission(params: {
  orderId: string | null;
  file: File | null;
  preview: InvoiceImportPreview | null;
  detailPatientId: string | null;
  form: ExternalInvoiceFormState;
  serviceRequired: boolean;
  lang: string;
  l: ReturnType<typeof createOrderPageLabels>["l"];
}): { error: string } | { normalizedNet: number; normalizedVat: number; amountGross: number } {
  const { orderId, file, preview, detailPatientId, form, serviceRequired, lang, l } = params;
  if (!orderId) return { error: l("orders_error_select_order_first") };
  if (file && !invoiceSourceCanSave(file, preview)) {
    return {
      error:
        lang === "de"
          ? "Die ausgewählte XML-Datei konnte nicht erfolgreich geprüft werden. Bitte Prüfung wiederholen oder eine andere Datei wählen."
          : "Выбранный XML-файл не прошёл проверку. Повторите проверку или выберите другой файл.",
    };
  }
  if (file && !detailPatientId) {
    return {
      error:
        lang === "de"
          ? "Zum Anhängen einer Rechnungsdatei muss der Auftrag zuerst einem Patienten zugeordnet sein."
          : "Чтобы прикрепить файл счёта, заказ должен быть привязан к пациенту.",
    };
  }
  if (!form.externalInvoiceNumber.trim()) {
    return { error: l("orders_error_external_invoice_number_required") };
  }
  if (serviceRequired && !form.orderLeistungId) {
    return {
      error:
        lang === "de"
          ? "Bitte die Leistung des Auftrags wählen, die diese Rechnung bezahlt."
          : "Выберите услугу заказа, которую оплачивает этот счёт.",
    };
  }
  const amountNet = parseMoneyInput(form.amountNet);
  const amountVat = parseMoneyInput(form.amountVat);
  const amountGross = parseMoneyInput(form.amountGross);
  if (!form.amountGross.trim() || !Number.isFinite(amountGross) || amountGross < 0) {
    return { error: l("orders_error_gross_amount_numeric") };
  }
  if (form.amountNet.trim() && (!Number.isFinite(amountNet) || amountNet < 0)) {
    return { error: l("orders_error_net_amount_numeric") };
  }
  if (form.amountVat.trim() && (!Number.isFinite(amountVat) || amountVat < 0)) {
    return { error: l("orders_error_vat_amount_numeric") };
  }
  if (
    form.invoiceDate.trim() &&
    form.dueDate.trim() &&
    form.dueDate.trim() < form.invoiceDate.trim()
  ) {
    return {
      error:
        lang === "de"
          ? "Das Fälligkeitsdatum darf nicht vor dem Rechnungsdatum liegen."
          : "Срок оплаты не может быть раньше даты счёта.",
    };
  }
  const normalizedNet = form.amountNet.trim() ? amountNet : 0;
  const normalizedVat = form.amountVat.trim() ? amountVat : 0;
  if (Math.abs(normalizedNet + normalizedVat - amountGross) > 0.005) {
    return {
      error:
        lang === "de"
          ? "Bruttobetrag muss dem Nettobetrag zuzüglich Mehrwertsteuer entsprechen."
          : "Сумма с налогом должна быть равна сумме без налога плюс налог.",
    };
  }
  return { normalizedNet, normalizedVat, amountGross };
}

function ExternalInvoiceBaseFieldsSection({
  t,
  lang,
  title,
  form,
  providers,
  taxonomyNodes,
  serviceRequired,
  serviceOptions,
  createStatuses,
  basketEditable,
  externalInvoiceStatusLabel,
  normalizeLeistungDescription,
  onFormChange,
  onMoveToBasket,
}: {
  t: ReturnType<typeof useLang>["t"];
  lang: string;
  title: string;
  form: ExternalInvoiceFormState;
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  serviceRequired: boolean;
  serviceOptions: ReturnType<typeof supplierInvoiceServiceOptions>;
  createStatuses: ReturnType<typeof externalInvoiceCreateStatuses>;
  basketEditable: boolean;
  externalInvoiceStatusLabel: ReturnType<typeof createOrderPageLabels>["externalInvoiceStatusLabel"];
  normalizeLeistungDescription: ReturnType<typeof createOrderPageLabels>["normalizeLeistungDescription"];
  onFormChange: Dispatch<SetStateAction<ExternalInvoiceFormState>>;
  onMoveToBasket: () => void;
}) {
  return (
    <OrderSheetSection icon={ClipboardList} title={title}>
      <div className="grid gap-3 md:grid-cols-4">
        <Field
          htmlFor="order-external-invoice-externalInvoiceNumber"
          label={t.orders_external_invoice_number}
          className="md:col-span-2"
        >
          <Input
            id="order-external-invoice-externalInvoiceNumber"
            value={form.externalInvoiceNumber}
            onChange={(event) =>
              onFormChange((current) => ({
                ...current,
                externalInvoiceNumber: event.target.value,
              }))
            }
            className={inputClassName}
          />
        </Field>
        <div className="md:col-span-2">
          <ProviderSelectWithTaxonomyFilter
            value={form.providerId}
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            providerPlaceholder={t.common_not_set}
            taxonomyPlaceholder={t.providers_category}
            taxonomyAllLabel={t.providers_all}
            taxonomyLabel={t.providers_category}
            providerSelectLabel={t.common_provider}
            containerClassName="grid-cols-1 sm:grid-cols-2"
            taxonomySelectClassName={selectClassName}
            providerSelectClassName={selectClassName}
            providerLabel={(provider) => provider.name}
            onChange={(providerId) =>
              onFormChange((current) => ({ ...current, providerId }))
            }
          />
        </div>
        <Field
          htmlFor="order-external-invoice-orderLeistungId"
          label={lang === "de" ? "Zugeordnete Leistung" : "Связанная услуга"}
          className="md:col-span-2"
          required={serviceRequired}
        >
          <NativeComboboxSelect
            id="order-external-invoice-orderLeistungId"
            value={form.orderLeistungId}
            onChange={(event) =>
              onFormChange((current) => ({
                ...current,
                orderLeistungId: event.target.value,
              }))
            }
            className={selectClassName}
          >
            <option value="">
              {lang === "de"
                ? "Noch keiner Leistung zugeordnet"
                : "Пока не связана с услугой"}
            </option>
            {serviceOptions.map((leistung) => (
              <option key={leistung.id} value={leistung.id}>
                {normalizeLeistungDescription(leistung.description)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field
          htmlFor="order-external-invoice-invoiceDate"
          label={t.orders_external_invoice_date}
        >
          <Input
            type="date"
            id="order-external-invoice-invoiceDate"
            value={form.invoiceDate}
            onChange={(event) =>
              onFormChange((current) => ({
                ...current,
                invoiceDate: event.target.value,
              }))
            }
            className={inputClassName}
          />
        </Field>
        <Field
          htmlFor="order-external-invoice-dueDate"
          label={t.orders_external_invoice_due_date}
        >
          <Input
            type="date"
            id="order-external-invoice-dueDate"
            value={form.dueDate}
            onChange={(event) =>
              onFormChange((current) => ({ ...current, dueDate: event.target.value }))
            }
            className={inputClassName}
          />
        </Field>
        <Field
          htmlFor="order-external-invoice-status"
          label={t.orders_external_invoice_status}
        >
          <NativeComboboxSelect
            id="order-external-invoice-status"
            value={form.status}
            onChange={(event) =>
              onFormChange((current) => ({
                ...current,
                status: event.target.value as ExternalInvoiceStatus,
                paidBy:
                  event.target.value === "paid"
                    ? current.paidBy === "unpaid"
                      ? "patient"
                      : current.paidBy
                    : "unpaid",
              }))
            }
            className={selectClassName}
          >
            {createStatuses.map((status) => (
              <option key={status} value={status}>
                {externalInvoiceStatusLabel(status)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field
          htmlFor="order-external-invoice-paidBy"
          label={lang === "de" ? "Bezahlt durch" : "Кто оплатил"}
        >
          <NativeComboboxSelect
            id="order-external-invoice-paidBy"
            value={form.paidBy}
            disabled={form.status !== "paid"}
            onChange={(event) => {
              if (event.target.value === "agency") {
                onMoveToBasket();
                return;
              }
              onFormChange((current) => ({
                ...current,
                paidBy: event.target.value as ExternalInvoicePaidBy,
              }));
            }}
            className={selectClassName}
          >
            <option value="unpaid">
              {lang === "de" ? "Noch unbezahlt" : "Не оплачено"}
            </option>
            <option value="patient">
              {lang === "de" ? "Patient" : "Пациент"}
            </option>
            {basketEditable ? <option value="agency">GMED</option> : null}
          </NativeComboboxSelect>
        </Field>
        <label className="flex items-center gap-3 rounded-lg border border-border px-3 py-2 text-sm text-foreground md:col-span-2">
          <input
            type="checkbox"
            checked={form.serviceDelivered}
            onChange={(event) =>
              onFormChange((current) => ({
                ...current,
                serviceDelivered: event.target.checked,
              }))
            }
            className="size-4 rounded border-border"
          />
          <span>
            {lang === "de"
              ? "Leistung wurde dem Patienten bereits erbracht"
              : "Услуга пациенту уже оказана"}
          </span>
        </label>
      </div>
    </OrderSheetSection>
  );
}

export function OrderExternalInvoiceSheet(props: OrderExternalInvoiceSheetProps) {
  if (!props.open) return null;
  return (
    <OrderExternalInvoiceSheetContent
      key={props.initialVisitTarget?.id ?? "blank"}
      orderId={props.orderId}
      orderDetail={props.orderDetail}
      detailPatientId={props.detailPatientId}
      initialVisitTarget={props.initialVisitTarget}
      providers={props.providers}
      taxonomyNodes={props.taxonomyNodes}
      canDecidePayment={props.canDecidePayment}
      basketEditable={props.basketEditable}
      onClose={props.onClose}
      onCreated={props.onCreated}
      onMoveToBasket={props.onMoveToBasket}
    />
  );
}

function OrderExternalInvoiceSheetContent({
  orderId,
  orderDetail,
  detailPatientId,
  initialVisitTarget,
  providers,
  taxonomyNodes,
  canDecidePayment,
  basketEditable,
  onClose,
  onCreated,
  onMoveToBasket,
}: Omit<OrderExternalInvoiceSheetProps, "open">) {
  const { t, lang } = useLang();
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const { l, externalInvoiceStatusLabel, normalizeLeistungDescription } = labels;

  const providersById = useMemo(
    () => new Map(providers.map((provider) => [provider.id, provider])),
    [providers],
  );

  const initialVisitState = useMemo(() => {
    if (!initialVisitTarget) {
      return {
        form: {
          ...blankExternalInvoiceForm(),
          currency: orderDetail?.currency || "EUR",
        },
        supplierName: "",
        appointmentId: null as string | null,
        visitSummary: null as string | null,
      };
    }
    const matchedProviderId =
      initialVisitTarget.providerId && providersById.has(initialVisitTarget.providerId)
        ? initialVisitTarget.providerId
        : (matchProviderBySupplierName(providers, initialVisitTarget.providerName)
            ?.id ?? "");
    const visitSummary = [
      initialVisitTarget.date
        ? formatAppDate(initialVisitTarget.date) || initialVisitTarget.date
        : "",
      initialVisitTarget.providerName?.trim() || "",
    ]
      .filter(Boolean)
      .join(" · ");
    return {
      form: {
        ...blankExternalInvoiceForm(),
        currency: orderDetail?.currency || "EUR",
        providerId: matchedProviderId,
        status: "received" as ExternalInvoiceStatus,
        serviceDelivered: initialVisitTarget.completed,
      },
      supplierName:
        !matchedProviderId && initialVisitTarget.providerName?.trim()
          ? initialVisitTarget.providerName.trim()
          : "",
      appointmentId: initialVisitTarget.id,
      visitSummary: visitSummary || null,
    };
  }, [initialVisitTarget, orderDetail?.currency, providers, providersById]);

  const [form, setForm] = useState<ExternalInvoiceFormState>(
    () => initialVisitState.form,
  );
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [preview, setPreview] = useState<InvoiceImportPreview | null>(null);
  const [parsing, setParsing] = useState(false);
  const [parseError, setParseError] = useState<string | null>(null);
  const [fileError, setFileError] = useState<string | null>(null);
  const [recognizedCount, setRecognizedCount] = useState(0);
  const [supplierName, setSupplierName] = useState(
    () => initialVisitState.supplierName,
  );
  const [matchedProviderName, setMatchedProviderName] = useState<string | null>(
    null,
  );

  const serviceRequired = useMemo(
    () => supplierInvoiceServiceRequired(orderDetail?.leistungen),
    [orderDetail?.leistungen],
  );
  const serviceOptions = useMemo(
    () => supplierInvoiceServiceOptions(orderDetail?.leistungen, form.orderLeistungId),
    [form.orderLeistungId, orderDetail?.leistungen],
  );
  const createStatuses = useMemo(
    () => externalInvoiceCreateStatuses(canDecidePayment),
    [canDecidePayment],
  );

  const inFlightRef = useRef(false);
  const mountedRef = useRef(true);
  const parseAbortRef = useRef<AbortController | null>(null);
  const parseGenRef = useRef(0);
  const sourceDocIdRef = useRef<string | null>(null);
  const sourceDocOrderIdRef = useRef<string | null>(null);

  const discardUncommittedDoc = useCallback(() => {
    const docId = sourceDocIdRef.current;
    sourceDocIdRef.current = null;
    sourceDocOrderIdRef.current = null;
    if (docId) {
      void discardInvoiceImportSource(docId).catch(() => {});
    }
  }, []);

  const clearUploadState = useCallback(() => {
    parseGenRef.current += 1;
    parseAbortRef.current?.abort();
    parseAbortRef.current = null;
    discardUncommittedDoc();
    setFile(null);
    setPreview(null);
    setParsing(false);
    setParseError(null);
    setFileError(null);
    setRecognizedCount(0);
    setSupplierName("");
    setMatchedProviderName(null);
  }, [discardUncommittedDoc]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      parseGenRef.current += 1;
      parseAbortRef.current?.abort();
      parseAbortRef.current = null;
      discardUncommittedDoc();
    };
  }, [discardUncommittedDoc]);

  async function parseExternalInvoiceUpload(uploadFile: File) {
    parseAbortRef.current?.abort();
    const controller = new AbortController();
    parseAbortRef.current = controller;
    const version = ++parseGenRef.current;
    setParsing(true);
    setParseError(null);
    setPreview(null);
    setRecognizedCount(0);
    setMatchedProviderName(null);
    await runWithFinally(
      async () => {
        try {
          const result = await parseInvoiceFile(uploadFile, controller.signal);
          if (!mountedRef.current || version !== parseGenRef.current) return;
          const previewMapping = applyRecognizedInvoiceToOrderForm(
            blankExternalInvoiceForm(),
            result,
            providers,
          );
          setPreview(result);
          setRecognizedCount(previewMapping.recognizedCount);
          setSupplierName(previewMapping.supplierName);
          setMatchedProviderName(previewMapping.matchedProvider?.name ?? null);
          setForm(
            (current) => applyRecognizedInvoiceToOrderForm(current, result, providers).form,
          );
        } catch (err) {
          if (
            !mountedRef.current ||
            version !== parseGenRef.current ||
            controller.signal.aborted
          ) {
            return;
          }
          const status = err instanceof ApiRequestError ? err.status : undefined;
          setParseError(parseErrorText(uploadFile, status, lang));
        }
      },
      () => {
        if (mountedRef.current && version === parseGenRef.current) {
          setParsing(false);
        }
      },
    );
  }

  function handleSelectFile(rawFile: File) {
    if (saving) return;
    const validation = validateOrderInvoiceFile(rawFile);
    if (!validation.ok) {
      setFileError(
        lang === "de"
          ? "Bitte PDF, PNG oder JPG bis 25 MB oder UBL/CII-XML bis 5 MB auswählen."
          : "Выберите PDF, PNG или JPG до 25 МБ либо XML UBL/CII до 5 МБ.",
      );
      return;
    }
    discardUncommittedDoc();
    setFileError(null);
    setError(null);
    setFile(validation.file);
    setPreview(null);
    setParseError(null);
    setRecognizedCount(0);
    setMatchedProviderName(null);
    setForm((current) =>
      current.status === "expected" ? { ...current, status: "received" } : current,
    );
    void parseExternalInvoiceUpload(validation.file);
  }

  function handleClearFile() {
    if (saving) return;
    clearUploadState();
  }

  function moveToBasket() {
    const provider = providersById.get(form.providerId);
    const recognizedSupplier = supplierName.trim();
    const number = form.externalInvoiceNumber.trim();
    const supplierLabel = provider?.name?.trim() || recognizedSupplier;
    const description = [supplierLabel, number ? `Nr. ${number}` : ""]
      .filter(Boolean)
      .join(", ");
    onClose();
    onMoveToBasket({
      key: Date.now(),
      description,
      amount: form.amountGross.trim(),
      providerId: provider?.id || undefined,
      providerName: provider?.name?.trim() || undefined,
      supplierName: supplierLabel || undefined,
      invoiceNumber: number || undefined,
      invoiceDate: form.invoiceDate || undefined,
    });
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (inFlightRef.current || saving || parsing) return;

    const validated = validateExternalInvoiceSubmission({
      orderId,
      file,
      preview,
      detailPatientId,
      form,
      serviceRequired,
      lang,
      l,
    });
    if ("error" in validated) {
      setError(validated.error);
      return;
    }
    if (!orderId) return;
    const { normalizedNet, normalizedVat, amountGross } = validated;

    inFlightRef.current = true;
    setSaving(true);
    setError(null);
    await runWithFinally(
      async () => {
        try {
          let sourceDocumentId =
            file && sourceDocOrderIdRef.current === orderId
              ? sourceDocIdRef.current
              : null;
          if (file && !sourceDocumentId && detailPatientId) {
            const uploadFields = buildOrderExternalInvoiceUploadFields(
              form,
              providers,
              supplierName,
            );
            const uploaded = await uploadInvoiceSource(
              file,
              "patient_order",
              detailPatientId,
              orderId,
              uploadFields,
            );
            if (!mountedRef.current) {
              void discardInvoiceImportSource(uploaded.id).catch(() => {});
              return;
            }
            sourceDocumentId = uploaded.id;
            sourceDocIdRef.current = uploaded.id;
            sourceDocOrderIdRef.current = orderId;
          }

          const resolvedSupplierName = resolveExternalInvoiceSupplierName(
            form,
            supplierName,
          );
          const created = await apiFetch<{ id?: string }>(
            `/orders/${orderId}/external-invoices`,
            {
              method: "POST",
              body: JSON.stringify({
                provider_id: optString(form.providerId),
                supplier_name: resolvedSupplierName,
                source_document_id: sourceDocumentId,
                order_leistung_id: optString(form.orderLeistungId),
                external_invoice_number: form.externalInvoiceNumber.trim(),
                invoice_date: optString(form.invoiceDate),
                due_date: optString(form.dueDate),
                amount_net: normalizedNet,
                amount_vat: normalizedVat,
                amount_gross: amountGross,
                currency: optString(form.currency) ?? "EUR",
                status: form.status,
                paid_by: form.paidBy,
                service_delivered: form.serviceDelivered,
                notes: optString(form.notes),
              }),
            },
          );
          sourceDocIdRef.current = null;
          sourceDocOrderIdRef.current = null;
          const appointmentIdToLink = initialVisitState.appointmentId;
          if (appointmentIdToLink && created?.id) {
            try {
              await apiFetch(
                `/orders/${orderId}/external-invoices/${created.id}/appointments`,
                {
                  method: "POST",
                  body: JSON.stringify({ appointment_ids: [appointmentIdToLink] }),
                },
              );
            } catch {
              toast.warning(
                lang === "de"
                  ? "Rechnung wurde erfasst, konnte dem Termin aber nicht automatisch zugeordnet werden. Bitte im Bereich „Termine & Durchführung“ manuell zuordnen."
                  : "Счёт сохранён, но не удалось автоматически привязать его к визиту. Привяжите его вручную в блоке «Визиты и исполнение».",
              );
            }
          }
          inFlightRef.current = false;
          onClose();
          onCreated();
        } catch (err) {
          setError(
            localizeInvoiceError(err, lang, l("orders_error_create_external_invoice")),
          );
        }
      },
      () => {
        inFlightRef.current = false;
        setSaving(false);
      },
    );
  }

  return (
    <Sheet
      open
      onOpenChange={(nextOpen) => {
        if (!nextOpen && !inFlightRef.current) {
          onClose();
        }
      }}
    >
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 sm:max-w-[860px]"
      >
        <form onSubmit={handleSubmit} className="flex h-full min-h-0 flex-col">
          <AdminSheetScaffold
            icon={ReceiptText}
            title={t.orders_external_invoice_create_title}
            description={t.orders_external_invoice_create_description}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.orders_external_invoice_add}
                submittingLabel={t.orders_external_invoice_add}
                submitting={saving}
                submitDisabled={saving || parsing}
                onCancel={() => {
                  if (!inFlightRef.current) onClose();
                }}
              />
            }
            headerClassName="px-4 py-3"
            bodyClassName="min-h-0 overscroll-y-contain space-y-4 px-5 py-4"
          >
            {error ? (
              <Banner tone="error" withIcon>
                {error}
              </Banner>
            ) : null}

            {initialVisitState.appointmentId ? (
              <div
                role="status"
                data-testid="order-external-invoice-visit-banner"
                className="flex items-start gap-2 rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs text-sky-900 dark:border-sky-900 dark:bg-sky-950/30 dark:text-sky-200"
              >
                <CalendarClock
                  aria-hidden="true"
                  className="mt-0.5 size-3.5 shrink-0"
                />
                <span>
                  {initialVisitState.visitSummary
                    ? lang === "de"
                      ? `Die Rechnung wird nach dem Speichern automatisch dem Termin zugeordnet: ${initialVisitState.visitSummary}.`
                      : `После сохранения счёт будет автоматически привязан к визиту: ${initialVisitState.visitSummary}.`
                    : lang === "de"
                      ? "Die Rechnung wird nach dem Speichern automatisch dem ausgewählten Termin zugeordnet."
                      : "После сохранения счёт будет автоматически привязан к выбранному визиту."}
                </span>
              </div>
            ) : null}

            <OrderExternalInvoiceUpload
              lang={lang}
              file={file}
              parsing={parsing}
              preview={preview}
              parseError={parseError}
              fileError={fileError}
              recognizedCount={recognizedCount}
              recognizedSupplierName={supplierName}
              matchedProviderName={matchedProviderName}
              disabled={saving}
              onSelectFile={handleSelectFile}
              onRetryParse={() => {
                if (file) {
                  void parseExternalInvoiceUpload(file);
                }
              }}
              onClearFile={handleClearFile}
            />

            <ExternalInvoiceBaseFieldsSection
              t={t}
              lang={lang}
              title={l("orders_grunddaten")}
              form={form}
              providers={providers}
              taxonomyNodes={taxonomyNodes}
              serviceRequired={serviceRequired}
              serviceOptions={serviceOptions}
              createStatuses={createStatuses}
              basketEditable={basketEditable}
              externalInvoiceStatusLabel={externalInvoiceStatusLabel}
              normalizeLeistungDescription={normalizeLeistungDescription}
              onFormChange={setForm}
              onMoveToBasket={moveToBasket}
            />

            <OrderSheetSection icon={Wallet} title={l("orders_kosten")}>
              <div className="grid gap-3 md:grid-cols-4">
                <Field
                  htmlFor="order-external-invoice-amountNet"
                  label={t.orders_external_invoice_net}
                >
                  <Input
                    id="order-external-invoice-amountNet"
                    value={form.amountNet}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        amountNet: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>
                <Field
                  htmlFor="order-external-invoice-amountVat"
                  label={t.orders_external_invoice_vat}
                >
                  <Input
                    id="order-external-invoice-amountVat"
                    value={form.amountVat}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        amountVat: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>
                <Field
                  htmlFor="order-external-invoice-amountGross"
                  label={t.orders_external_invoice_gross}
                >
                  <Input
                    id="order-external-invoice-amountGross"
                    value={form.amountGross}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        amountGross: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>
                <Field
                  htmlFor="order-external-invoice-currency"
                  label={t.orders_service_group_currency}
                >
                  <Input
                    id="order-external-invoice-currency"
                    value={form.currency}
                    onChange={(event) =>
                      setForm((current) => ({
                        ...current,
                        currency: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>
              </div>
            </OrderSheetSection>

            <OrderSheetSection icon={NotebookPen} title={t.patients_notes}>
              <Field
                htmlFor="order-external-invoice-notes"
                label={t.patients_notes}
              >
                <textarea
                  id="order-external-invoice-notes"
                  value={form.notes}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      notes: event.target.value,
                    }))
                  }
                  className={textareaClassName}
                />
              </Field>
            </OrderSheetSection>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
