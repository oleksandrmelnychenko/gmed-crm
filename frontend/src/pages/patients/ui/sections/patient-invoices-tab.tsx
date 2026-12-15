import {
  Suspense,
  lazy,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";

import { knownNoMailEmailError } from "@/components/email-domain-warning";
import { TabsContent } from "@/components/ui/tabs";
import { Banner } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { useLang } from "@/lib/i18n";
import { moneyInputPayload, parseMoneyInput } from "@/lib/money";
import { hasCapability } from "@/lib/permissions";
import { useStaffNavigate } from "@/lib/use-staff-navigate";

import { runWithFinally } from "../../model/async-task";
import type {
  OrderItem,
  PatientAccountStatement,
  PatientBalanceAdjustment,
  PatientBalanceAdjustmentResponse,
  PatientFinancialLedger,
  PatientFinancialSummary,
  PatientServicePackageItem,
} from "../../model/detail-tab-types";

import { AccountStatementSection } from "./invoices-tab/account-statement-section";
import { AccountingLedgerSection } from "./invoices-tab/accounting-ledger-section";
import { FinanceFiltersToolbar } from "./invoices-tab/finance-filters-toolbar";
import {
  BLANK_ASSIGN_PACKAGE_FORM,
  BLANK_CONSUMPTION_FORM,
  PATIENT_CHAT_STAFF_ROLES,
  buildPackageGroups,
  createBlankBalanceAdjustmentForm,
  createPatientInvoicesFinanceState,
  createPortalAccountForm,
  packageErrorMessage,
  patientInvoicesFinanceReducer,
  type AssignPackageForm,
  type BalanceAdjustmentForm,
  type ConsumptionForm,
  type FinanceFilters,
  type PackageCatalogItem,
  type PatientInvoicesTabProps,
  type PortalAccountActivationForm,
  type PortalAccountActivationResponse,
} from "./invoices-tab/helpers";
import { InvoicesTableSection } from "./invoices-tab/invoices-table-section";
import { ServicePackagesSection } from "./invoices-tab/service-packages-section";

const LazyBalanceAdjustmentDialog = lazy(async () => {
  const mod = await import("./invoices-tab/balance-adjustment-dialog");
  return { default: mod.BalanceAdjustmentDialog };
});

const LazyPortalAccountSheet = lazy(async () => {
  const mod = await import("./invoices-tab/portal-account-sheet");
  return { default: mod.PortalAccountSheet };
});

const LazyAssignPackageDialog = lazy(async () => {
  const mod = await import("./invoices-tab/assign-package-dialog");
  return { default: mod.AssignPackageDialog };
});

const LazyWithdrawOverageDialog = lazy(async () => {
  const mod = await import("./invoices-tab/withdraw-overage-dialog");
  return { default: mod.WithdrawOverageDialog };
});

const LazyConsumePackageSheet = lazy(async () => {
  const mod = await import("./invoices-tab/consume-package-sheet");
  return { default: mod.ConsumePackageSheet };
});

function usePatientInvoicesTabContent({
  l,
  commonNotSet,
  tabLoading,
  invoices,
  financialSummary,
  financialLedger,
  servicePackages,
  patientId,
  patientName,
  patientEmail,
  assignments,
  canManageInvoices,
  onBalanceChanged,
  onReload,
  onOpenInvoice,
  onManageInvoice,
  statusColors,
  statusLabel,
  formatDate,
  formatDateTime,
  formatMoney,
  moneyValueNumber,
  invoiceTypeLabel,
}: PatientInvoicesTabProps) {
  const { t, lang } = useLang();
  const { user } = useAuth();
  const { staffGo } = useStaffNavigate();
  const canManageBalance = user?.role === "ceo" || user?.role === "billing";
  const canManagePortalAccount =
    user?.role === "ceo" || user?.role === "patient_manager";
  const canManagePackages = hasCapability(user, "invoices.create");
  const [balanceAdjustments, setBalanceAdjustments] = useState<PatientBalanceAdjustment[]>([]);
  const [overageDecisionError, setOverageDecisionError] = useState("");
  const [withdrawTarget, setWithdrawTarget] = useState<PatientServicePackageItem | null>(null);
  const [withdrawReason, setWithdrawReason] = useState("");
  const [withdrawBusy, setWithdrawBusy] = useState(false);
  const [withdrawError, setWithdrawError] = useState("");
  const [balanceAdjustmentOpen, setBalanceAdjustmentOpen] = useState(false);
  const [balanceAdjustmentForm, setBalanceAdjustmentForm] = useState<BalanceAdjustmentForm>(() =>
    createBlankBalanceAdjustmentForm(),
  );
  const [balanceAdjustmentBusy, setBalanceAdjustmentBusy] = useState(false);
  const balanceAdjustmentBusyRef = useRef(false);
  const assignBusyRef = useRef(false);
  const consumeBusyRef = useRef(false);
  const withdrawBusyRef = useRef(false);
  const [balanceAdjustmentError, setBalanceAdjustmentError] = useState("");
  const [reversingBalanceAdjustmentId, setReversingBalanceAdjustmentId] = useState("");
  const [balanceAdjustmentReversalReason, setBalanceAdjustmentReversalReason] = useState("");
  const [balanceAdjustmentReversalRequestId, setBalanceAdjustmentReversalRequestId] = useState("");
  const linkedPortalAssignment = assignments.find(
    (item) => item.user_role === "patient" && !item.revoked_at && item.source !== "lead_guardian",
  );
  const [activatedPortalAccount, setActivatedPortalAccount] =
    useState<PortalAccountActivationResponse | null>(null);
  const [portalAccountOpen, setPortalAccountOpen] = useState(false);
  const [portalAccountBusy, setPortalAccountBusy] = useState(false);
  const [portalAccountError, setPortalAccountError] = useState("");
  const [portalCredentialsCopied, setPortalCredentialsCopied] = useState(false);
  const [portalAccountForm, setPortalAccountForm] = useState<PortalAccountActivationForm>(() =>
    createPortalAccountForm(linkedPortalAssignment?.user_email ?? patientEmail ?? ""),
  );
  const [financeState, dispatchFinanceState] = useReducer(
    patientInvoicesFinanceReducer,
    undefined,
    createPatientInvoicesFinanceState,
  );
  const {
    financeFilters,
    refreshedFinancialSummary,
    refreshedFinancialLedger,
    refreshedAccountStatement,
    refreshedServicePackages,
    packageCatalog,
    patientOrders,
    financeBusy,
    financeError,
    assignOpen,
    assignForm,
    assignBusy,
    assignError,
    consumeTargetId,
    consumeForm,
    consumeBusy,
    consumeError,
    approvalBusyKey,
  } = financeState;

  const setFinanceFilters = (nextValue: SetStateAction<FinanceFilters>) => {
    dispatchFinanceState((current) => ({
      financeFilters:
        typeof nextValue === "function"
          ? nextValue(current.financeFilters)
          : nextValue,
    }));
  };
  const setRefreshedServicePackages = (
    nextValue: SetStateAction<PatientServicePackageItem[] | null>,
  ) => {
    dispatchFinanceState((current) => ({
      refreshedServicePackages:
        typeof nextValue === "function"
          ? nextValue(current.refreshedServicePackages)
          : nextValue,
    }));
  };
  const setFinanceError = (nextValue: SetStateAction<string>) => {
    dispatchFinanceState((current) => ({
      financeError:
        typeof nextValue === "function"
          ? nextValue(current.financeError)
          : nextValue,
    }));
  };
  const setAssignOpen = (nextValue: SetStateAction<boolean>) => {
    dispatchFinanceState((current) => ({
      assignOpen:
        typeof nextValue === "function"
          ? nextValue(current.assignOpen)
          : nextValue,
    }));
  };
  const setAssignForm = (nextValue: SetStateAction<AssignPackageForm>) => {
    dispatchFinanceState((current) => ({
      assignForm:
        typeof nextValue === "function"
          ? nextValue(current.assignForm)
          : nextValue,
    }));
  };
  const setAssignError = (nextValue: SetStateAction<string>) => {
    dispatchFinanceState((current) => ({
      assignError:
        typeof nextValue === "function"
          ? nextValue(current.assignError)
          : nextValue,
    }));
  };
  const setConsumeTargetId = (nextValue: SetStateAction<string>) => {
    dispatchFinanceState((current) => ({
      consumeTargetId:
        typeof nextValue === "function"
          ? nextValue(current.consumeTargetId)
          : nextValue,
    }));
  };
  const setConsumeForm = (nextValue: SetStateAction<ConsumptionForm>) => {
    dispatchFinanceState((current) => ({
      consumeForm:
        typeof nextValue === "function"
          ? nextValue(current.consumeForm)
          : nextValue,
    }));
  };
  const setConsumeError = (nextValue: SetStateAction<string>) => {
    dispatchFinanceState((current) => ({
      consumeError:
        typeof nextValue === "function"
          ? nextValue(current.consumeError)
          : nextValue,
    }));
  };
  const setAssignBusy = (nextValue: SetStateAction<boolean>) => {
    dispatchFinanceState((current) => ({
      assignBusy:
        typeof nextValue === "function"
          ? nextValue(current.assignBusy)
          : nextValue,
    }));
  };
  const setConsumeBusy = (nextValue: SetStateAction<boolean>) => {
    dispatchFinanceState((current) => ({
      consumeBusy:
        typeof nextValue === "function"
          ? nextValue(current.consumeBusy)
          : nextValue,
    }));
  };
  const setApprovalBusyKey = (nextValue: SetStateAction<string>) => {
    dispatchFinanceState((current) => ({
      approvalBusyKey:
        typeof nextValue === "function"
          ? nextValue(current.approvalBusyKey)
          : nextValue,
    }));
  };
  const closeConsumeSheet = () => {
    setConsumeTargetId("");
    setConsumeForm(BLANK_CONSUMPTION_FORM);
    setConsumeError("");
  };

  const financeQuery = useMemo(() => {
    const params = new URLSearchParams();
    if (financeFilters.from) params.set("from", financeFilters.from);
    if (financeFilters.to) params.set("to", financeFilters.to);
    if (financeFilters.orderId) params.set("order_id", financeFilters.orderId);
    if (financeFilters.packageId) params.set("package_id", financeFilters.packageId);
    return params;
  }, [financeFilters]);
  const financeQueryString = financeQuery.toString();
  const loadFiltersErrorRef = useRef(t.patient_invoices_error_load_filters);
  useEffect(() => {
    loadFiltersErrorRef.current = t.patient_invoices_error_load_filters;
  }, [t.patient_invoices_error_load_filters]);

  useEffect(() => {
    if (!patientId) return;
    let cancelled = false;
    const controller = new AbortController();
    const { signal } = controller;

    void apiFetch<OrderItem[]>(`/patients/${patientId}/orders`, { signal })
      .catch(() => [])
      .then((orders) => {
        if (cancelled || signal.aborted) return;
        dispatchFinanceState({ patientOrders: orders });
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [patientId]);

  useEffect(() => {
    if (!assignOpen || !canManagePackages || packageCatalog.length > 0) return;
    let cancelled = false;
    const controller = new AbortController();
    const { signal } = controller;

    void apiFetch<PackageCatalogItem[]>("/service-packages", {
      cacheTtlMs: 60_000,
      signal,
    })
      .catch(() => [])
      .then((catalog) => {
        if (cancelled || signal.aborted) return;
        dispatchFinanceState({ packageCatalog: catalog });
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [assignOpen, canManagePackages, packageCatalog.length]);

  useEffect(() => {
    if (!patientId) return;
    let cancelled = false;
    const controller = new AbortController();
    const { signal } = controller;

    async function loadFinanceContext() {
      dispatchFinanceState({
        financeBusy: true,
        financeError: "",
      });
      const suffix = financeQueryString;
      const hasFilters = suffix.length > 0;
      const queryPart = hasFilters ? `?${suffix}` : "";
      const summaryPromise = hasFilters
        ? apiFetch<PatientFinancialSummary>(
            `/patients/${patientId}/financial-summary?${suffix}`,
            { signal },
          )
        : Promise.resolve<PatientFinancialSummary | null>(null);
      const ledgerPromise = hasFilters
        ? apiFetch<PatientFinancialLedger>(
            `/patients/${patientId}/financial-ledger?${suffix}`,
            { signal },
          )
        : Promise.resolve<PatientFinancialLedger | null>(null);
      const statementUrl = `/patients/${patientId}/account-statement${queryPart}`;
      const adjustmentsUrl = `/patients/${patientId}/balance-adjustments${queryPart}`;

      let result: [
        PatientFinancialSummary | null,
        PatientFinancialLedger | null,
        PatientAccountStatement,
        PatientBalanceAdjustmentResponse,
      ];
      try {
        result = await Promise.all([
          summaryPromise,
          ledgerPromise,
          apiFetch<PatientAccountStatement>(statementUrl, { signal }),
          apiFetch<PatientBalanceAdjustmentResponse>(adjustmentsUrl, { signal }),
        ]);
      } catch (error) {
        if (cancelled) return;
        if (signal.aborted) return;
        dispatchFinanceState({
          financeError:
            error instanceof Error
              ? error.message
              : loadFiltersErrorRef.current,
          financeBusy: false,
        });
        return;
      }
      if (cancelled) return;
      if (signal.aborted) return;
      const [summary, ledger, statement, adjustments] = result;
      setBalanceAdjustments(adjustments.items);
      setBalanceAdjustmentForm((current) =>
        current.amount || current.reason
          ? current
          : { ...current, currency: statement.currency },
      );
      dispatchFinanceState({
        refreshedFinancialSummary: summary,
        refreshedFinancialLedger: ledger,
        refreshedAccountStatement: statement,
        financeBusy: false,
      });
    }

    void loadFinanceContext();
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [financeQueryString, patientId]);

  async function refreshPackages() {
    if (!patientId) return;
    const packages = await apiFetch<PatientServicePackageItem[]>(
      `/patients/${patientId}/service-packages`,
    );
    setRefreshedServicePackages(packages);
  }

  async function refreshBalanceWorkspace() {
    if (!patientId) return;
    const suffix = financeQuery.toString();
    const [statement, adjustments] = await Promise.all([
      apiFetch<PatientAccountStatement>(
        `/patients/${patientId}/account-statement${suffix ? `?${suffix}` : ""}`,
      ),
      apiFetch<PatientBalanceAdjustmentResponse>(
        `/patients/${patientId}/balance-adjustments${suffix ? `?${suffix}` : ""}`,
      ),
    ]);
    dispatchFinanceState({ refreshedAccountStatement: statement });
    setBalanceAdjustments(adjustments.items);
  }

  async function handleCreateBalanceAdjustment(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (
      balanceAdjustmentBusyRef.current ||
      balanceAdjustmentBusy ||
      !patientId ||
      !(parseMoneyInput(balanceAdjustmentForm.amount) > 0) ||
      !balanceAdjustmentForm.reason.trim()
    ) {
      return;
    }
    const adjustmentBody = JSON.stringify({
      request_id: balanceAdjustmentForm.requestId,
      direction: balanceAdjustmentForm.direction,
      category: balanceAdjustmentForm.category,
      amount: moneyInputPayload(balanceAdjustmentForm.amount),
      currency: balanceAdjustmentForm.currency,
      effective_on: balanceAdjustmentForm.effectiveOn,
      order_id: balanceAdjustmentForm.orderId || null,
      reason: balanceAdjustmentForm.reason.trim(),
      note: balanceAdjustmentForm.note.trim() || null,
      portal_visible: balanceAdjustmentForm.portalVisible,
    });
    const resetCurrency =
      accountStatement?.currency ?? balanceAdjustmentForm.currency;
    balanceAdjustmentBusyRef.current = true;
    setBalanceAdjustmentBusy(true);
    setBalanceAdjustmentError("");
    await runWithFinally(
      async () => {
        try {
          await apiFetch(`/patients/${patientId}/balance-adjustments`, {
            method: "POST",
            body: adjustmentBody,
          });
          await refreshBalanceWorkspace();
        } catch (error) {
          setBalanceAdjustmentError(
            error instanceof Error
              ? error.message
              : lang === "de"
                ? "Kontokorrektur konnte nicht gespeichert werden"
                : "Не удалось сохранить корректировку",
          );
          return;
        }
        onBalanceChanged?.();
        setBalanceAdjustmentForm(createBlankBalanceAdjustmentForm(resetCurrency));
        setBalanceAdjustmentOpen(false);
      },
      () => {
        balanceAdjustmentBusyRef.current = false;
        setBalanceAdjustmentBusy(false);
      },
    );
  }

  async function handleReverseBalanceAdjustment(adjustmentId: string) {
    if (
      balanceAdjustmentBusyRef.current ||
      balanceAdjustmentBusy ||
      !patientId ||
      !balanceAdjustmentReversalReason.trim()
    ) {
      return;
    }
    const reversalBody = JSON.stringify({
      request_id: balanceAdjustmentReversalRequestId,
      reason: balanceAdjustmentReversalReason.trim(),
    });
    balanceAdjustmentBusyRef.current = true;
    setBalanceAdjustmentBusy(true);
    setBalanceAdjustmentError("");
    await runWithFinally(
      async () => {
        try {
          await apiFetch(
            `/patients/${patientId}/balance-adjustments/${adjustmentId}/reversal`,
            {
              method: "POST",
              body: reversalBody,
            },
          );
          await refreshBalanceWorkspace();
        } catch (error) {
          setBalanceAdjustmentError(
            error instanceof Error
              ? error.message
              : lang === "de"
                ? "Kontokorrektur konnte nicht storniert werden"
                : "Не удалось сторнировать корректировку",
          );
          return;
        }
        onBalanceChanged?.();
        setReversingBalanceAdjustmentId("");
        setBalanceAdjustmentReversalReason("");
        setBalanceAdjustmentReversalRequestId("");
      },
      () => {
        balanceAdjustmentBusyRef.current = false;
        setBalanceAdjustmentBusy(false);
      },
    );
  }

  async function handleAssignPackage(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (assignBusyRef.current || assignBusy || !patientId || !assignForm.packageId) return;
    const assignBody = JSON.stringify({
      package_id: assignForm.packageId,
      order_id: assignForm.orderId || null,
      starts_on: assignForm.startsOn || null,
      ends_on: assignForm.endsOn || null,
      payer_contact_name: assignForm.payerName.trim() || null,
      payer_contact_relationship: assignForm.payerRelationship.trim() || null,
      notes: assignForm.notes.trim() || null,
    });
    assignBusyRef.current = true;
    setAssignBusy(true);
    setAssignError("");
    await runWithFinally(
      async () => {
        try {
          await apiFetch(`/patients/${patientId}/service-packages`, {
            method: "POST",
            body: assignBody,
          });
          setAssignForm(BLANK_ASSIGN_PACKAGE_FORM);
          setAssignOpen(false);
          await refreshPackages();
        } catch (error) {
          setAssignError(packageErrorMessage(error, lang, t.patient_invoices_error_assign_package));
          return;
        }
        onReload?.();
      },
      () => {
        assignBusyRef.current = false;
        setAssignBusy(false);
      },
    );
  }

  function openPortalAccountActivation() {
    setPortalAccountError("");
    setPortalCredentialsCopied(false);
    setActivatedPortalAccount(null);
    setPortalAccountForm(
      createPortalAccountForm(linkedPortalAssignment?.user_email ?? patientEmail ?? ""),
    );
    setPortalAccountOpen(true);
  }

  function closePortalAccountActivation() {
    setPortalAccountOpen(false);
    setPortalAccountError("");
    setPortalCredentialsCopied(false);
    setPortalAccountForm((current) => ({
      ...current,
      password: "",
      passwordConfirm: "",
    }));
  }

  async function handleActivatePortalAccount(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!patientId || portalAccountBusy) return;
    if (!isValidEmailAddress(portalAccountForm.email)) {
      setPortalAccountError(
        lang === "de" ? "Bitte geben Sie eine gültige E-Mail-Adresse ein." : "Укажите корректный email.",
      );
      return;
    }
    const portalEmailNoMail = knownNoMailEmailError(portalAccountForm.email, lang);
    if (portalEmailNoMail) {
      setPortalAccountError(portalEmailNoMail);
      return;
    }
    if (portalAccountForm.password !== portalAccountForm.passwordConfirm) {
      setPortalAccountError(
        lang === "de" ? "Die Passwörter stimmen nicht überein." : "Пароли не совпадают.",
      );
      return;
    }

    const activationBody = JSON.stringify({
      email: portalAccountForm.email.trim(),
      password: portalAccountForm.password || undefined,
    });
    setPortalAccountBusy(true);
    setPortalAccountError("");
    await runWithFinally(
      async () => {
        let response: PortalAccountActivationResponse;
        try {
          response = await apiFetch<PortalAccountActivationResponse>(
            `/patients/${patientId}/portal-account/activate`,
            {
              method: "POST",
              body: activationBody,
            },
          );
        } catch (error) {
          setPortalAccountError(
            error instanceof Error
              ? error.message
              : lang === "de"
                ? "Das Patientenkonto konnte nicht aktiviert werden."
                : "Не удалось активировать аккаунт пациента.",
          );
          return;
        }
        setActivatedPortalAccount(response);
        onReload?.();
      },
      () => {
        setPortalAccountBusy(false);
      },
    );
  }

  async function copyPortalCredentials() {
    if (activatedPortalAccount?.reused) return;
    const text = `${activatedPortalAccount?.email ?? portalAccountForm.email}\n${portalAccountForm.password}`;
    try {
      await navigator.clipboard.writeText(text);
      setPortalCredentialsCopied(true);
    } catch {
      setPortalCredentialsCopied(false);
    }
  }

  async function handleConsumePackage(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (consumeBusyRef.current || consumeBusy || !patientId || !consumeTargetId) return;
    const quantity = Number(consumeForm.quantity.replace(",", "."));
    if (!Number.isFinite(quantity) || quantity <= 0) {
      setConsumeError(t.patient_invoices_error_quantity_positive);
      return;
    }
    const consumeBody = JSON.stringify({
      package_item_id: consumeForm.packageItemId || null,
      order_id: consumeForm.orderId || null,
      quantity,
      notes: consumeForm.notes.trim() || null,
    });
    consumeBusyRef.current = true;
    setConsumeBusy(true);
    setConsumeError("");
    await runWithFinally(
      async () => {
        try {
          await apiFetch(
            `/patients/${patientId}/service-packages/${consumeTargetId}/consume`,
            {
              method: "POST",
              body: consumeBody,
            },
          );
          setConsumeForm(BLANK_CONSUMPTION_FORM);
          setConsumeTargetId("");
          await refreshPackages();
        } catch (error) {
          setConsumeError(packageErrorMessage(error, lang, t.patient_invoices_error_record_consumption));
        }
      },
      () => {
        consumeBusyRef.current = false;
        setConsumeBusy(false);
      },
    );
  }

  async function handleOverageDecision(
    patientServicePackageId: string,
    packageItemId: string | null | undefined,
    approvalStatus: "approved" | "declined",
  ) {
    if (!patientId) return;
    const busyKey = `${patientServicePackageId}:${packageItemId ?? "summary"}:${approvalStatus}`;
    const approvalBody = JSON.stringify({
      package_item_id: packageItemId ?? null,
      approval_status: approvalStatus,
    });
    setApprovalBusyKey(busyKey);
    setOverageDecisionError("");
    await runWithFinally(
      async () => {
        try {
          await apiFetch(
            `/patients/${patientId}/service-packages/${patientServicePackageId}/overage-approval`,
            {
              method: "POST",
              body: approvalBody,
            },
          );
          await refreshPackages();
        } catch (error) {
          setOverageDecisionError(packageErrorMessage(error, lang, t.common_error));
          await refreshPackages();
        }
      },
      () => {
        setApprovalBusyKey("");
      },
    );
  }

  async function handleWithdrawApprovedOverage() {
    if (withdrawBusyRef.current || withdrawBusy || !patientId || !withdrawTarget) return;
    const withdrawBody = JSON.stringify({
      package_item_id: withdrawTarget.package_item_id ?? null,
      approval_status: "declined",
      withdraw_approved: true,
      notes: withdrawReason.trim(),
    });
    withdrawBusyRef.current = true;
    setWithdrawBusy(true);
    setWithdrawError("");
    await runWithFinally(
      async () => {
        try {
          await apiFetch(
            `/patients/${patientId}/service-packages/${withdrawTarget.patient_service_package_id}/overage-approval`,
            {
              method: "POST",
              body: withdrawBody,
            },
          );
          setWithdrawTarget(null);
          setWithdrawReason("");
          await refreshPackages();
        } catch (error) {
          setWithdrawError(packageErrorMessage(error, lang, t.common_error));
        }
      },
      () => {
        withdrawBusyRef.current = false;
        setWithdrawBusy(false);
      },
    );
  }

  const effectiveServicePackages = refreshedServicePackages ?? servicePackages;
  const portalAccountEmail =
    activatedPortalAccount?.email ?? linkedPortalAssignment?.user_email ?? patientEmail ?? "";
  const portalAccountIsActive =
    activatedPortalAccount?.is_active ?? linkedPortalAssignment?.user_active ?? false;
  const portalAccountUserId =
    activatedPortalAccount?.user_id ?? linkedPortalAssignment?.user_id ?? "";
  const canOpenPatientChat = Boolean(
    portalAccountIsActive &&
      portalAccountUserId &&
      user?.id &&
      PATIENT_CHAT_STAFF_ROLES.has(user.role) &&
      assignments.some(
        (item) => item.user_id === user.id && item.user_role !== "patient" && !item.revoked_at,
      ),
  );
  const hasEligiblePortalPackage = effectiveServicePackages.some((item) =>
    ["draft", "active", "paused"].includes(item.status),
  );
  const filteredServicePackages = useMemo(
    () =>
      effectiveServicePackages.filter((item) => {
        if (financeFilters.orderId && item.order_id !== financeFilters.orderId) return false;
        if (financeFilters.packageId && item.package_id !== financeFilters.packageId) return false;
        if (financeFilters.from && item.ends_on && item.ends_on < financeFilters.from) return false;
        if (financeFilters.to && item.starts_on && item.starts_on > financeFilters.to) return false;
        return true;
      }),
    [effectiveServicePackages, financeFilters],
  );
  const packageGroupItems = useMemo(
    () => buildPackageGroups(effectiveServicePackages),
    [effectiveServicePackages],
  );
  const consumeTargetGroup = useMemo(
    () => packageGroupItems.find(([id]) => id === consumeTargetId)?.[1] ?? null,
    [consumeTargetId, packageGroupItems],
  );
  const assignablePackages = useMemo(() => {
    const assignedPackageIds = new Set(
      effectiveServicePackages.map((item) => item.package_id),
    );
    return packageCatalog.filter(
      (item) => item.is_active && !assignedPackageIds.has(item.id),
    );
  }, [effectiveServicePackages, packageCatalog]);
  const filterPackageOptions = useMemo(() => {
    const packagesById = new Map<string, string>();
    for (const item of effectiveServicePackages) {
      packagesById.set(item.package_id, item.package_name);
    }
    return Array.from(packagesById, ([id, name]) => ({ id, name })).sort((left, right) =>
      left.name.localeCompare(right.name),
    );
  }, [effectiveServicePackages]);
  const effectiveFinancialSummary = refreshedFinancialSummary ?? financialSummary;
  const effectiveFinancialLedger = refreshedFinancialLedger ?? financialLedger;
  const accountStatement = refreshedAccountStatement;
  const ledgerEntries = effectiveFinancialLedger?.entries ?? [];
  const hasFinanceFilters = Boolean(
    financeFilters.from ||
      financeFilters.to ||
      financeFilters.orderId ||
      financeFilters.packageId,
  );
  const filteredInvoices = useMemo(() => {
    if (!hasFinanceFilters) return invoices;
    const invoiceIds = new Set(
      (effectiveFinancialSummary?.breakdown_by_order ?? []).map((item) => item.invoice_id),
    );
    return invoices.filter((invoice) => invoiceIds.has(invoice.id));
  }, [effectiveFinancialSummary, hasFinanceFilters, invoices]);

  return (
    <TabsContent value="invoices" className="min-h-[400px] space-y-3">
      {financeError ? (
        <Banner tone="error" withIcon>
          {financeError}
        </Banner>
      ) : null}

      <FinanceFiltersToolbar
        patientId={patientId}
        financeFilters={financeFilters}
        financeBusy={financeBusy}
        financeQuery={financeQuery}
        patientOrders={patientOrders}
        filterPackageOptions={filterPackageOptions}
        t={t}
        onFinanceFiltersChange={setFinanceFilters}
        onFinanceError={setFinanceError}
      />

      <InvoicesTableSection
        tabLoading={tabLoading}
        filteredInvoices={filteredInvoices}
        commonNotSet={commonNotSet}
        canManageInvoices={canManageInvoices}
        statusColors={statusColors}
        statusLabel={statusLabel}
        formatDate={formatDate}
        formatDateTime={formatDateTime}
        formatMoney={formatMoney}
        moneyValueNumber={moneyValueNumber}
        invoiceTypeLabel={invoiceTypeLabel}
        t={t}
        onOpenInvoice={onOpenInvoice}
        onManageInvoice={onManageInvoice}
      />

      {accountStatement ? (
        <AccountStatementSection
          accountStatement={accountStatement}
          balanceAdjustments={balanceAdjustments}
          canManageBalance={canManageBalance}
          balanceAdjustmentBusy={balanceAdjustmentBusy}
          balanceAdjustmentError={balanceAdjustmentError}
          reversingBalanceAdjustmentId={reversingBalanceAdjustmentId}
          balanceAdjustmentReversalReason={balanceAdjustmentReversalReason}
          lang={lang}
          t={t}
          formatDate={formatDate}
          formatMoney={formatMoney}
          onOpenBalanceAdjustment={() => {
            setBalanceAdjustmentError("");
            setBalanceAdjustmentOpen(true);
          }}
          onStartReversal={(adjustmentId) => {
            setReversingBalanceAdjustmentId(adjustmentId);
            setBalanceAdjustmentReversalReason("");
            setBalanceAdjustmentReversalRequestId(crypto.randomUUID());
          }}
          onReversalReasonChange={setBalanceAdjustmentReversalReason}
          onCancelReversal={() => {
            setReversingBalanceAdjustmentId("");
            setBalanceAdjustmentReversalRequestId("");
          }}
          onSubmitReversal={(adjustmentId) => void handleReverseBalanceAdjustment(adjustmentId)}
        />
      ) : null}

      {balanceAdjustmentOpen && canManageBalance ? (
        <Suspense fallback={null}>
          <LazyBalanceAdjustmentDialog
            open={balanceAdjustmentOpen && canManageBalance}
            lang={lang}
            form={balanceAdjustmentForm}
            busy={balanceAdjustmentBusy}
            error={balanceAdjustmentError}
            patientOrders={patientOrders}
            onFormChange={setBalanceAdjustmentForm}
            onOpenChange={(open) => {
              setBalanceAdjustmentOpen(open);
              if (!open) setBalanceAdjustmentError("");
            }}
            onSubmit={handleCreateBalanceAdjustment}
          />
        </Suspense>
      ) : null}

      {portalAccountOpen && canManagePortalAccount ? (
        <Suspense fallback={null}>
          <LazyPortalAccountSheet
            open={portalAccountOpen && canManagePortalAccount}
            lang={lang}
            patientName={patientName}
            portalAccountIsActive={portalAccountIsActive}
            hasLinkedPortalAssignment={Boolean(linkedPortalAssignment)}
            activatedPortalAccount={activatedPortalAccount}
            form={portalAccountForm}
            busy={portalAccountBusy}
            error={portalAccountError}
            credentialsCopied={portalCredentialsCopied}
            onFormChange={setPortalAccountForm}
            onOpenChange={(open) => {
              if (open) setPortalAccountOpen(true);
              else closePortalAccountActivation();
            }}
            onClose={closePortalAccountActivation}
            onSubmit={handleActivatePortalAccount}
            onCopyCredentials={() => void copyPortalCredentials()}
          />
        </Suspense>
      ) : null}

      {assignOpen && canManagePackages ? (
        <Suspense fallback={null}>
          <LazyAssignPackageDialog
            open={assignOpen && canManagePackages}
            form={assignForm}
            busy={assignBusy}
            error={assignError}
            assignablePackages={assignablePackages}
            patientOrders={patientOrders}
            l={l}
            t={t}
            onFormChange={setAssignForm}
            onOpenChange={setAssignOpen}
            onSubmit={handleAssignPackage}
          />
        </Suspense>
      ) : null}

      {withdrawTarget ? (
        <Suspense fallback={null}>
          <LazyWithdrawOverageDialog
            open={Boolean(withdrawTarget)}
            reason={withdrawReason}
            busy={withdrawBusy}
            error={withdrawError}
            t={t}
            onReasonChange={setWithdrawReason}
            onClose={() => setWithdrawTarget(null)}
            onSubmit={() => void handleWithdrawApprovedOverage()}
          />
        </Suspense>
      ) : null}

      {Boolean(consumeTargetId) && canManagePackages ? (
        <Suspense fallback={null}>
          <LazyConsumePackageSheet
            open={Boolean(consumeTargetId) && canManagePackages}
            consumeTargetId={consumeTargetId}
            consumeTargetGroup={consumeTargetGroup}
            form={consumeForm}
            busy={consumeBusy}
            error={consumeError}
            patientOrders={patientOrders}
            l={l}
            t={t}
            onFormChange={setConsumeForm}
            onClose={closeConsumeSheet}
            onSubmit={handleConsumePackage}
          />
        </Suspense>
      ) : null}

      <ServicePackagesSection
        tabLoading={tabLoading}
        patientId={patientId}
        effectiveServicePackages={effectiveServicePackages}
        filteredServicePackages={filteredServicePackages}
        canManagePackages={canManagePackages}
        canManageInvoices={canManageInvoices}
        canManagePortalAccount={canManagePortalAccount}
        portalAccountIsActive={portalAccountIsActive}
        portalAccountEmail={portalAccountEmail}
        hasEligiblePortalPackage={hasEligiblePortalPackage}
        canOpenPatientChat={canOpenPatientChat}
        portalAccountUserId={portalAccountUserId}
        approvalBusyKey={approvalBusyKey}
        overageDecisionError={overageDecisionError}
        commonNotSet={commonNotSet}
        statusColors={statusColors}
        statusLabel={statusLabel}
        formatDate={formatDate}
        formatMoney={formatMoney}
        moneyValueNumber={moneyValueNumber}
        lang={lang}
        t={t}
        onOpenAssign={() => setAssignOpen(true)}
        onOpenPortalAccount={openPortalAccountActivation}
        onOpenChat={(peerId) => staffGo(`/chat?peer=${encodeURIComponent(peerId)}`)}
        onDecision={(packageId, itemId, approvalStatus) =>
          void handleOverageDecision(packageId, itemId, approvalStatus)
        }
        onWithdrawApproved={(item) => {
          setWithdrawTarget(item);
          setWithdrawReason("");
          setWithdrawError("");
        }}
        onRecordConsumption={(item) => {
          setConsumeTargetId(item.patient_service_package_id);
          setConsumeForm({
            ...BLANK_CONSUMPTION_FORM,
            packageItemId: item.package_item_id ?? "",
            orderId: item.order_id ?? "",
          });
          setConsumeError("");
        }}
      />

      <AccountingLedgerSection
        tabLoading={tabLoading}
        ledgerEntries={ledgerEntries}
        commonNotSet={commonNotSet}
        lang={lang}
        t={t}
        formatDate={formatDate}
        formatMoney={formatMoney}
      />
    </TabsContent>
  );
}

export function PatientInvoicesTab(...args: Parameters<typeof usePatientInvoicesTabContent>) {
  return usePatientInvoicesTabContent(...args);
}
